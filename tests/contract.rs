use ferrum_jarvis::{
    context::{Sensor, KEYS},
    telemetry::{Receiver, PIN_A, PIN_B},
};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs;
const DIR: &str = "fixtures/c3e1";
fn frame(name: &str) -> Vec<u8> {
    fs::read(format!("{DIR}/frames/{name}.json")).unwrap()
}
#[test]
fn frozen_package_integrity() {
    let list = include_str!("../fixtures/c3e1/SHA256SUMS");
    assert_eq!(
        format!("{:x}", Sha256::digest(list)),
        "e2ad92bee0abfb0ac6a0db05f03339d444ffeb7074b7c3b2098ca161d41f8fac"
    );
    assert_eq!(list.lines().count(), 64);
    for line in list.lines() {
        let (hash, path) = line.split_once("  ").unwrap();
        assert_eq!(
            format!(
                "{:x}",
                Sha256::digest(fs::read(format!("{DIR}/{path}")).unwrap())
            ),
            hash
        );
    }
}
#[test]
fn vectors() {
    let manifest: Value =
        serde_json::from_str(include_str!("../fixtures/c3e1/manifest.json")).unwrap();
    let mut group = "";
    let mut reader = Receiver::new(PIN_A).unwrap();
    let mut totals = [0; 3];
    for case in manifest["cases"].as_array().unwrap() {
        let id = case["id"].as_str().unwrap();
        let current = case["group"].as_str().unwrap();
        if group != current {
            group = current;
            reader = Receiver::new(if case["trustedKey"] == "A" {
                PIN_A
            } else {
                PIN_B
            })
            .unwrap()
        }
        let utc = case["nowMs"].as_u64().unwrap();
        let mono = case["monoMs"].as_u64().unwrap();
        let expected = &case["expected"];
        let result = reader.accept(
            &frame(id),
            utc,
            mono,
            case["policySeconds"].as_u64().unwrap(),
        );
        let (kind, reason) = match result {
            Ok(()) => {
                totals[0] += 1;
                ("accept", None)
            }
            Err("duplicate") => {
                totals[2] += 1;
                ("ignore", Some("duplicate"))
            }
            Err(e) => {
                totals[1] += 1;
                ("reject", Some(e))
            }
        };
        println!("{id} {kind} {reason:?}");
        assert_eq!(expected["result"], kind, "{id}");
        assert_eq!(expected["reason"].as_str(), reason, "{id}");
        if let Some(age) = expected["ageMs"].as_u64() {
            let ctx = reader.view(utc, mono).unwrap();
            let mut count = 0;
            for k in KEYS {
                let state = ctx.get(k);
                if let Sensor::Stale(ms) | Sensor::Fresh(_, ms) = state {
                    count += 1;
                    assert_eq!(ms, age, "{id} {k}");
                    if let Some(stale) = expected["stale"].as_array() {
                        assert_eq!(
                            matches!(state, Sensor::Stale(_)),
                            stale.iter().any(|a| a == k),
                            "{id} {k}"
                        )
                    }
                }
            }
            assert_eq!(count, 5, "{id}")
        }
    }
    assert_eq!(totals, [16, 12, 1])
}
const NOW: u64 = 1800000000100;
fn fresh() -> Receiver {
    let mut r = Receiver::new(PIN_A).unwrap();
    r.accept(&frame("01-ttl5"), NOW, 100, 5).unwrap();
    r
}
#[test]
fn expiry_without_followup_and_duplicate() {
    let mut r = fresh();
    assert!(matches!(
        r.accept(&frame("01-ttl5"), NOW + 500, 600, 5),
        Err("duplicate")
    ));
    assert_eq!(
        r.view(NOW + 500, 600).unwrap().get("gpuTemp"),
        Sensor::Fresh(55., 600)
    );
    assert_eq!(
        r.view(NOW + 2900, 3000).unwrap().get("gpuTemp"),
        Sensor::Stale(3000)
    );
    assert!(r.view(NOW + 4900, 5000).is_ok());
    assert_eq!(r.view(NOW + 4901, 5001).unwrap_err(), "expired");
}
#[test]
fn no_data_and_clock_faults() {
    assert_eq!(
        Receiver::new(PIN_A).unwrap().view(NOW, 100).unwrap_err(),
        "missing"
    );
    for (u, m) in [
        (NOW - 1, 110),
        (NOW + 1000, 100),
        (NOW, 99),
        (NOW + 2500, 100),
    ] {
        let mut r = fresh();
        assert_eq!(r.view(u, m).unwrap_err(), "clock_fault");
        assert!(r.view(NOW, 100).is_err());
    }
}
#[test]
fn malformed_size_and_no_fallback() {
    let mut r = Receiver::new(PIN_B).unwrap();
    assert!(Receiver::new("not a pin").is_err());
    assert_eq!(r.accept(&frame("01-ttl5"), NOW, 100, 5), Err("unknown_key"));
    assert_eq!(
        r.accept(&[0; 16385], NOW, 100, 5),
        Err("envelope_too_large")
    );
    let first = String::from_utf8(frame("01-ttl5")).unwrap();
    let mut reader = Receiver::new(PIN_A).unwrap();
    for bad in [
        first.replace("{", "{\"v\":2,"),
        first.replace("{", "{\"other\":0,"),
        first.replace("\"v\":2", "\"v\":1"),
        first[..100].into(),
    ] {
        assert!(reader.accept(bad.as_bytes(), NOW, 100, 5).is_err());
    }
    assert!(reader.view(NOW, 100).is_err());
}
