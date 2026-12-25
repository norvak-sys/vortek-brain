//! J04SIG2 verifier. No path, network or key-store API.
use crate::{
    context::{Context, Sensor, Trust, KEYS},
    verify,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as URL, Engine};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, VecDeque};

pub type Check<T> = Result<T, &'static str>;
const BAD: &str = "bad_envelope";
const SAFE: u64 = 9_007_199_254_740_991;
pub const PIN_A: &str = "64dc3748d3621a58fcd447739f7576a9735a35eb3aeac25fbcdecea225a74400";
pub const PIN_B: &str = "9eb9d454fe2e3ab6da471289ef90ceccc2d717b1c2174f957d0af6724d143c4e";
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    v: u8,
    alg: String,
    kid: String,
    sid: String,
    seq: u64,
    iat: u64,
    exp: u64,
    payload: String,
    sig: String,
}
impl Envelope {
    fn input(&self) -> String {
        format!(
            "J04SIG2\n2\nES256\n{}\n{}\n{}\n{}\n{}\n{}",
            self.kid, self.sid, self.seq, self.iat, self.exp, self.payload
        )
    }
}
type Row = (f64, String, u64, u64);
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Payload {
    version: u8,
    session: String,
    seq: u64,
    at: u64,
    profile: String,
    #[serde(deserialize_with = "values")]
    values: BTreeMap<String, Option<Row>>,
}
fn values<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<BTreeMap<String, Option<Row>>, D::Error> {
    struct Unique;
    impl<'de> serde::de::Visitor<'de> for Unique {
        type Value = BTreeMap<String, Option<Row>>;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("16 unique keys")
        }
        fn visit_map<A: serde::de::MapAccess<'de>>(
            self,
            mut map: A,
        ) -> Result<Self::Value, A::Error> {
            let mut out = BTreeMap::new();
            while let Some((key, value)) = map.next_entry::<String, Option<Row>>()? {
                if !KEYS.contains(&key.as_str()) || out.insert(key, value).is_some() {
                    return Err(serde::de::Error::custom(BAD));
                }
            }
            if out.len() != KEYS.len() {
                return Err(serde::de::Error::custom(BAD));
            }
            Ok(out)
        }
    }
    d.deserialize_map(Unique)
}
#[derive(Clone, Copy)]
struct Point {
    value: f64,
    changed: u64,
    anchor: u64,
    age: u64,
}
#[derive(Clone, Copy)]
struct Time {
    utc: u64,
    mono: u64,
}
impl Time {
    fn since(self, t: Self) -> Check<u64> {
        let a = self.utc.checked_sub(t.utc).ok_or("clock_fault")?;
        let b = self.mono.checked_sub(t.mono).ok_or("clock_fault")?;
        if a.abs_diff(b) > 250 {
            return Err("clock_fault");
        }
        Ok(a.max(b))
    }
}
pub struct Receiver {
    key: Vec<u8>,
    trust: Trust,
    kid: String,
    last: Option<[u8; 32]>,
    sessions: VecDeque<(String, u64)>,
    max_iat: u64,
    origin: String,
    seen: Vec<String>,
    seq: u64,
    points: BTreeMap<&'static str, Point>,
    received: Time,
    exp: u64,
    eco: bool,
    locked: bool,
    observed: Option<Time>,
}
impl Receiver {
    pub fn new(pin: &str) -> Check<Self> {
        let key: &[u8] = match pin {
            PIN_A => include_bytes!("../fixtures/c3e1/keys/A.der"),
            PIN_B => include_bytes!("../fixtures/c3e1/keys/B.der"),
            _ => return Err("untrusted_key"),
        };
        Self::pinned(key, pin)
    }
    pub(crate) fn paired(key: &[u8], pin: &str) -> Check<Self> {
        if matches!(
            pin,
            PIN_A | PIN_B | "e56024156d95828839fe8714ae3d1a20fd7f24110c09202d72492c6f4b2b04c2"
        ) {
            return Err("untrusted_key");
        }
        let mut r = Self::pinned(key, pin)?;
        r.trust = Trust::PairedCore;
        Ok(r)
    }
    fn pinned(key: &[u8], pin: &str) -> Check<Self> {
        let hash = Sha256::digest(key);
        if format!("{hash:x}") != pin {
            return Err("untrusted_key");
        }
        Ok(Self {
            key: key.to_vec(),
            trust: Trust::TestSignature,
            kid: URL.encode(hash),
            last: None,
            sessions: VecDeque::new(),
            max_iat: 0,
            origin: String::new(),
            seen: vec![],
            seq: 0,
            points: BTreeMap::new(),
            received: Time { utc: 0, mono: 0 },
            exp: 0,
            eco: false,
            locked: false,
            observed: None,
        })
    }
    // Never let an earlier read time resurrect a stale or expired observation.
    fn observe(&mut self, now: Time) -> Check<()> {
        if let Some(old) = self.observed {
            if now.since(old).is_err() {
                self.locked = true;
                return Err("clock_fault");
            }
        }
        self.observed = Some(now);
        Ok(())
    }
    pub fn accept(&mut self, raw: &[u8], utc: u64, mono: u64, ttl: u64) -> Check<()> {
        if raw.len() > 16384 {
            return Err("envelope_too_large");
        }
        if !raw.is_ascii() || raw.contains(&b'\\') || utc > SAFE || mono > SAFE {
            return Err(BAD);
        }
        if raw.iter().find(|c| !c.is_ascii_whitespace()) != Some(&b'{') {
            return Err(BAD);
        }
        let e: Envelope = serde_json::from_slice(raw).map_err(|_| BAD)?;
        let digest: [u8; 32] = Sha256::digest(raw).into();
        if e.v != 2 {
            return Err("bad_version");
        }
        if e.alg != "ES256" {
            return Err("bad_alg");
        }
        if e.kid != self.kid {
            return Err("unknown_key");
        }
        if URL.decode(&e.sid).map_err(|_| BAD)?.len() != 16
            || [e.seq, e.iat, e.exp].iter().any(|n| *n == 0 || *n > SAFE)
        {
            return Err(BAD);
        }
        let span = e.exp.checked_sub(e.iat).ok_or("bad_exp")?;
        if !matches!(ttl, 2 | 5) || !matches!(span, 2 | 5) || span > ttl {
            return Err("bad_exp");
        }
        if e.iat * 1000 > utc + 500 {
            return Err("clock_skew");
        }
        if utc > e.exp * 1000 {
            return Err("expired");
        }
        if self.last == Some(digest) {
            return Err("duplicate");
        }
        let sig = URL.decode(&e.sig).map_err(|_| "bad_sig_length")?;
        if sig.len() != 64 {
            return Err("bad_sig_length");
        }
        let input = e.input();
        if e.payload.len() > 5462 || input.len() > 8192 {
            return Err("payload_too_large");
        }
        let body = URL.decode(&e.payload).map_err(|_| BAD)?;
        if body.len() > 4096 {
            return Err("payload_too_large");
        }
        if !verify::verify(&self.key, input.as_bytes(), &sig).map_err(|_| "crypto_error")? {
            return Err("invalid_signature");
        }
        if !body.is_ascii() || body.contains(&b'\\') {
            return Err(BAD);
        }
        if body.iter().find(|c| !c.is_ascii_whitespace()) != Some(&b'{') {
            return Err(BAD);
        }
        let p: Payload = serde_json::from_slice(&body).map_err(|_| BAD)?;
        if p.version != 2 {
            return Err("bad_version");
        }
        if !matches!(p.profile.as_str(), "normal" | "eco")
            || p.session.len() != 32
            || !p
                .session
                .bytes()
                .all(|v| v.is_ascii_hexdigit() && !v.is_ascii_uppercase())
            || p.seq == 0
            || p.seq > SAFE
            || p.at == 0
            || p.at > utc
        {
            return Err(BAD);
        }
        let pos = self.sessions.iter().position(|(id, _)| id == &e.sid);
        if pos.map_or(e.iat + 1 < self.max_iat, |i| e.seq <= self.sessions[i].1) {
            return Err("stale_seq");
        }
        self.observe(Time { utc, mono })?;
        self.track(p, Time { utc, mono })?;
        if let Some(i) = pos {
            self.sessions.remove(i);
        }
        self.sessions.push_back((e.sid, e.seq));
        if self.sessions.len() > 16 {
            self.sessions.pop_front();
        }
        self.max_iat = self.max_iat.max(e.iat);
        self.last = Some(digest);
        self.exp = e.exp * 1000;
        Ok(())
    }
    fn track(&mut self, p: Payload, now: Time) -> Check<()> {
        let same = p.session == self.origin;
        if !same && (self.seen.contains(&p.session) || self.seen.len() >= 16) {
            return Err("session");
        }
        if same && p.seq <= self.seq {
            return if self.trust == Trust::PairedCore {
                Err("stale_seq")
            } else {
                Ok(())
            };
        }
        let elapsed = if same {
            now.since(self.received)
                .inspect_err(|_| self.locked = true)?
        } else {
            0
        };
        let mut next = BTreeMap::new();
        let mut check = Context::empty(Trust::TestSignature, p.profile == "eco");
        for k in KEYS {
            let Some((value, unit, age, changed)) = &p.values[k] else {
                continue;
            };
            if *age >= p.at || *changed == 0 || *changed > p.at {
                return Err(BAD);
            }
            let mut point = Point {
                value: *value,
                changed: *changed,
                anchor: p.at - age,
                age: now.utc - p.at + age,
            };
            check.add(k, *value, unit, 0);
            if check.get(k) == Sensor::Invalid {
                return Err(BAD);
            }
            if let Some(old) = self.points.get(k).filter(|_| same) {
                if point.changed < old.changed
                    || (point.value != old.value && point.anchor <= old.anchor)
                {
                    return Err(BAD);
                }
                if point.anchor <= old.anchor + 250 {
                    point.age = point.age.max(old.age.saturating_add(elapsed));
                    point.anchor = old.anchor
                }
            }
            next.insert(k, point);
        }
        check.validate_pairs();
        for (a, b) in [("ram", "ramTotal"), ("vram", "vramTotal")] {
            if p.values[a].as_ref().map(|r| r.2) != p.values[b].as_ref().map(|r| r.2)
                || check.get(a) == Sensor::Invalid
                || next.get(a).map(|p| p.age) != next.get(b).map(|p| p.age)
            {
                return Err(BAD);
            }
        }
        if !same {
            self.seen.push(p.session.clone());
            self.origin = p.session;
            self.locked = false
        }
        self.seq = p.seq;
        self.received = now;
        self.points = next;
        self.eco = check.eco;
        Ok(())
    }
    pub fn view(&mut self, utc: u64, mono: u64) -> Check<Context> {
        if self.last.is_none() {
            return Err("missing");
        }
        self.observe(Time { utc, mono })?;
        if self.locked {
            return Err("clock_fault");
        }
        let dt = Time { utc, mono }
            .since(self.received)
            .inspect_err(|_| self.locked = true)?;
        if utc > self.exp || self.received.utc.saturating_add(dt) > self.exp {
            return Err("expired");
        }
        let mut c = Context::empty(self.trust, self.eco);
        for (&k, p) in &self.points {
            let age = p.age.saturating_add(dt);
            c.fields.insert(
                k,
                if age >= crate::context::limit(k, self.eco) {
                    Sensor::Stale(age)
                } else {
                    Sensor::Fresh(p.value, age)
                },
            );
        }
        c.validate_pairs();
        Ok(c)
    }
}
pub(crate) fn example() -> Check<Context> {
    let mut r = Receiver::new(PIN_A)?;
    r.accept(
        include_bytes!("../fixtures/c3e1/frames/01-ttl5.json"),
        1800000000100,
        100,
        5,
    )?;
    r.view(1800000000100, 100)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wrong_spki_without_kid() {
        assert!(matches!(
            Receiver::pinned(include_bytes!("../fixtures/c3e1/keys/B.der"), PIN_A),
            Err("untrusted_key")
        ));
    }
    fn payload() -> Payload {
        serde_json::from_str(
            include_str!("../fixtures/c3e1/c3a.jsonl")
                .lines()
                .next()
                .unwrap(),
        )
        .unwrap()
    }
    #[test]
    fn bad_pair_or_unit_never_commits() {
        for mode in 0..5 {
            let mut p = payload();
            match mode {
                0 => p.values.get_mut("ram").unwrap().as_mut().unwrap().0 = 17.,
                1 => p.values.get_mut("ram").unwrap().as_mut().unwrap().1 = "RPM".into(),
                2 => p.values.get_mut("ram").unwrap().as_mut().unwrap().2 = 99,
                3 => *p.values.get_mut("ramTotal").unwrap() = None,
                _ => p.values.get_mut("gpuTemp").unwrap().as_mut().unwrap().3 = 0,
            }
            let mut r = Receiver::new(PIN_A).unwrap();
            let now = Time {
                utc: p.at,
                mono: 100,
            };
            assert_eq!(r.track(p, now), Err(BAD));
            assert!(r.points.is_empty());
        }
    }
    #[test]
    fn progress_requires_more_than_250ms() {
        for delta in [250, 251] {
            let mut r = Receiver::new(PIN_A).unwrap();
            let p = payload();
            let t = p.at;
            r.track(p, Time { utc: t, mono: 100 }).unwrap();
            let mut next = payload();
            next.seq = 2;
            next.at += delta;
            r.track(
                next,
                Time {
                    utc: t + delta,
                    mono: 100 + delta,
                },
            )
            .unwrap();
            assert_eq!(
                r.points["gpuTemp"].age,
                if delta == 250 { 350 } else { 100 }
            );
        }
    }
    #[test]
    fn independently_verify_manifest_signatures() {
        let m: serde_json::Value =
            serde_json::from_str(include_str!("../fixtures/c3e1/manifest.json")).unwrap();
        for case in m["cases"].as_array().unwrap() {
            let path = std::path::Path::new("fixtures/c3e1");
            let e: Envelope = serde_json::from_slice(
                &std::fs::read(path.join(case["frame"].as_str().unwrap())).unwrap(),
            )
            .unwrap();
            let key: &[u8] = if case["signer"] == "A" {
                include_bytes!("../fixtures/c3e1/keys/A.der")
            } else {
                include_bytes!("../fixtures/c3e1/keys/B.der")
            };
            let ok =
                verify::verify(key, e.input().as_bytes(), &URL.decode(e.sig).unwrap()).unwrap();
            assert_eq!(
                ok, case["expected"]["signatureValidForV2Input"],
                "{}",
                case["id"]
            );
        }
    }
}
