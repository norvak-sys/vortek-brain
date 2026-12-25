//! Pull-only access to the already signed Core export. One receiver per session.
mod rc2;
use crate::{
    context::{Context, Sensor, KEYS},
    conversation::{self, Intent},
    diagnostics,
    grounding::{estimate_tokens, GroundedContext, MAX_CONTEXT_BYTES, MAX_CONTEXT_TOKENS},
    permissions::{self, CoreRead, Level, Request},
    telemetry::{Check, Receiver},
    tools,
};
use serde::Serialize;
use serde_json::{json, Value};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

#[derive(Serialize)]
pub struct Capability {
    name: &'static str,
    access: &'static str,
    available: bool,
    #[serde(skip)]
    intents: &'static [Intent],
}
const fn read(name: &'static str, intents: &'static [Intent]) -> Capability {
    Capability {
        name,
        access: "read",
        available: !intents.is_empty(),
        intents,
    }
}
use Intent::*;
pub const REGISTRY: &[Capability] = &[
    read(
        "system.status",
        &[Status, Health, Age, Available, Trust, Game],
    ),
    read("hardware.temperature", &[Temperatures, CpuTemp, GpuTemp]),
    read("hardware.memory", &[Ram, Vram]),
    read("hardware.load", &[Cpu, Gpu, GpuOverview]),
    read("cooling.status", &[Fans]),
    read("application.status", &[]),
    read("project.status", &[]),
];
pub fn capability(intent: Intent) -> Option<&'static str> {
    REGISTRY
        .iter()
        .find(|c| c.available && c.intents.contains(&intent))
        .map(|c| c.name)
}
pub fn grant(intent: Intent) -> Check<CoreRead> {
    permissions::authorize_core(
        intent,
        Request {
            operation: capability(intent).ok_or("denied")?,
            level: Level::Read,
            version: 1,
            extra_fields: 0,
        },
    )
    .ok_or("denied")
}
pub fn classify(q: &str) -> Intent {
    let s = q.to_lowercase();
    let s = s.trim_end_matches('?').trim_end();
    let s = s
        .strip_prefix("jarvis, ")
        .or_else(|| s.strip_prefix("jarvis "))
        .unwrap_or(s);
    match s {
        "wie geht es master gerade"
        | "wie geht es master"
        | "wie geht's master"
        | "wie geht es meinem pc"
        | "wie geht es meinem rechner"
        | "wie geht es ferrum core" => Status,
        "wie viel arbeitsspeicher ist gerade belegt" | "wie viel ram ist gerade belegt" => Ram,
        "arbeitet meine kühlung normal" | "wie läuft meine kühlung" => Fans,
        "welche laufwerksinformationen hast du"
        | "wie warm ist meine nvme"
        | "welche systemdaten stehen dir momentan zur verfügung"
        | "welche informationen fehlen dir"
        | "was fehlt dir" => Available,
        _ => conversation::parse(s),
    }
}
#[derive(Default)]
pub struct Bridge {
    bound: Option<(String, Receiver)>,
    since: Option<Instant>,
    last: Option<Instant>,
    error: Option<&'static str>,
}
pub struct Snapshot {
    context: Context,
    pub cached: bool,
    pub checked_ms: u64,
    pub read_us: u64,
    intent: Intent,
}
impl Bridge {
    pub fn snapshot(&mut self, permit: CoreRead) -> Check<Snapshot> {
        let start = Instant::now();
        let base = *self.since.get_or_insert(start);
        let cached = self.last.is_some_and(|t| t.elapsed().as_secs() < 1);
        if !cached {
            self.last = Some(start);
            self.error = self.refresh(base).err();
        }
        if let Some(e) = self.error {
            return Err(e);
        }
        let now = utc()?;
        let context = self
            .bound
            .as_mut()
            .ok_or("unavailable")?
            .1
            .view(now, base.elapsed().as_millis() as u64)?;
        Ok(Snapshot {
            context,
            cached,
            checked_ms: now,
            read_us: start.elapsed().as_micros() as u64,
            intent: permit.0,
        })
    }
    fn refresh(&mut self, base: Instant) -> Check<()> {
        let b = rc2::read()?;
        if self.bound.is_none() {
            self.bound = Some((b.pin.clone(), Receiver::paired(&b.key, &b.pin)?))
        }
        let (pin, receiver) = self.bound.as_mut().ok_or("unavailable")?;
        if *pin != b.pin {
            return Err("pairing_changed");
        }
        match receiver.accept(&b.raw, utc()?, base.elapsed().as_millis() as u64, 5) {
            Err("duplicate") => Ok(()),
            other => other,
        }
    }
}
fn utc() -> Check<u64> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "clock_fault")?
        .as_millis() as u64)
}
fn unit(k: &str) -> &'static str {
    match k {
        "cpu" | "gpu" => "%",
        "cpuTemp" | "gpuTemp" | "nvme" => "C",
        "gpuPower" => "W",
        "gpuClock" => "MHz",
        "gaming" => "bool",
        "ram" | "ramTotal" | "vram" | "vramTotal" => "B",
        _ => "rpm",
    }
}
impl Snapshot {
    fn profile(&self) -> &'static str {
        if self.context.eco {
            "eco"
        } else {
            "normal"
        }
    }
    pub fn metadata(&self) -> Value {
        json!({"source":"Ferrum Core","trust":"J04SIG2","profile":self.profile(),"checkedMs":self.checked_ms,"cached":self.cached,"readUs":self.read_us})
    }
    pub fn presentation(&self, free: bool) -> (String, String) {
        let c = &self.context;
        let mut screen = self.answer(None);
        let value = |k: &str, unit: &str| match c.get(k) {
            Sensor::Fresh(v, _) => {
                Some(format!("{v:.1}").trim_end_matches(".0").replace('.', ",") + " " + unit)
            }
            _ => None,
        };
        let single = |k, unit, noun: &str| {
            value(k, unit)
                .map(|v| format!("{noun} liegt bei {v}."))
                .unwrap_or_else(|| format!("Für {noun} fehlt ein aktueller Messwert."))
        };
        let voice = match self.intent {
            CpuTemp => single("cpuTemp", "Grad", "Die CPU-Temperatur"),
            GpuTemp => single("gpuTemp", "Grad", "Die GPU-Temperatur"),
            Cpu => {
                screen = format!(
                    "{} · {} [Ferrum Core · J04SIG2 · {}]",
                    self.part(Cpu),
                    self.part(CpuTemp),
                    self.profile()
                );
                match (value("cpu", "Prozent"), value("cpuTemp", "Grad")) {
                    (Some(l), Some(t)) => format!("Deine CPU liegt bei {l} Last und {t}."),
                    (Some(l), _) => format!("Deine CPU liegt bei {l} Last. Die Temperatur fehlt."),
                    (_, Some(t)) => format!("Deine CPU liegt bei {t}. Die Auslastung fehlt."),
                    _ => "Mir fehlen aktuelle CPU-Werte.".into(),
                }
            }
            Gpu | GpuOverview => single("gpu", "Prozent", "Die GPU-Auslastung"),
            Vram | Ram => {
                let (a, b, label) = if self.intent == Vram {
                    ("vram", "vramTotal", "Grafikspeicher")
                } else {
                    ("ram", "ramTotal", "Arbeitsspeicher")
                };
                match (c.get(a), c.get(b)) {
                    (Sensor::Fresh(x, t), Sensor::Fresh(y, u))
                        if t == u && y > 0. && x >= 0. && x <= y =>
                    {
                        let n = format!("{:.2}", if free { y - x } else { x } / 1073741824.)
                            .replace('.', ",");
                        let state = if free { "frei" } else { "belegt" };
                        if free {
                            screen = format!("{label} frei: {n} GiB ({t} ms) · {screen}")
                        }
                        format!("{n} Gibibyte {label} sind {state}.")
                    }
                    _ => format!("Für den {label} fehlt ein aktuelles Wertepaar."),
                }
            }
            Temperatures => format!(
                "{} {}",
                single("cpuTemp", "Grad", "Die CPU-Temperatur"),
                single("gpuTemp", "Grad", "Die GPU-Temperatur")
            ),
            Status | Health => format!(
                "{} {}",
                single("cpu", "Prozent", "Die CPU-Last"),
                single("gpu", "Prozent", "Die GPU-Last")
            ),
            _ => self
                .answer(None)
                .split(" [Ferrum")
                .next()
                .unwrap_or("")
                .to_string(),
        };
        (screen, voice)
    }
    /// Deterministic live hardware evaluation that separates verified J04SIG2 readings
    /// from transparent threshold assessments. Never invents missing sensors.
    pub fn assessment(&self) -> (String, String) {
        let c = &self.context;
        let fresh_num = |k: &str| match c.get(k) {
            Sensor::Fresh(v, age) => Some((v, age)),
            _ => None,
        };
        let fmt_val = |v: f64| format!("{v:.1}").trim_end_matches(".0").replace('.', ",");
        match self.intent {
            GpuTemp => match fresh_num("gpuTemp") {
                Some((v, age)) => {
                    let (level_screen, level_speech) = if v < 75.0 {
                        (
                            "im normalen Bereich (Richtwert unter 75 °C)",
                            "völlig im normalen Bereich",
                        )
                    } else if v <= 85.0 {
                        (
                            "erhöht unter Last (Richtwert 75–85 °C)",
                            "erhöht unter Last, aber noch im Rahmen",
                        )
                    } else {
                        (
                            "hoch (über 85 °C – Kühlung und Last prüfen)",
                            "recht hoch, da lohnt sich ein Blick auf Kühlung und Last",
                        )
                    };
                    let val = fmt_val(v);
                    let screen = format!(
                        "Messwert: GPU-Temperatur {val} °C ({age} ms). Einschätzung: {level_screen}. [Ferrum Core · J04SIG2 · {}]",
                        self.profile()
                    );
                    let speech = format!("Deine GPU liegt bei {val} Grad, das ist {level_speech}.");
                    (screen, speech)
                }
                None => {
                    let msg = "Für die GPU-Temperatur liegt kein aktueller Messwert vor – eine Einschätzung ist ohne Sensorwert nicht möglich.";
                    (format!("{msg} [Ferrum Core · J04SIG2 · {}]", self.profile()), msg.to_owned())
                }
            },
            CpuTemp => match fresh_num("cpuTemp") {
                Some((v, age)) => {
                    let (level_screen, level_speech) = if v < 80.0 {
                        (
                            "im normalen Bereich (Richtwert unter 80 °C)",
                            "völlig im normalen Bereich",
                        )
                    } else if v <= 90.0 {
                        (
                            "warm unter Last (Richtwert 80–90 °C)",
                            "warm unter Last, aber noch vertretbar",
                        )
                    } else {
                        (
                            "hoch (über 90 °C – Kühlung prüfen)",
                            "sehr hoch, da solltest du die Kühlung prüfen",
                        )
                    };
                    let val = fmt_val(v);
                    let screen = format!(
                        "Messwert: CPU-Temperatur {val} °C ({age} ms). Einschätzung: {level_screen}. [Ferrum Core · J04SIG2 · {}]",
                        self.profile()
                    );
                    let speech = format!("Deine CPU liegt bei {val} Grad, das ist {level_speech}.");
                    (screen, speech)
                }
                None => {
                    let msg = "Für die CPU-Temperatur liegt kein aktueller Messwert vor – ich rate nicht.";
                    (format!("{msg} [Ferrum Core · J04SIG2 · {}]", self.profile()), msg.to_owned())
                }
            },
            Gpu | GpuOverview => match (fresh_num("gpu"), fresh_num("gpuTemp")) {
                (Some((load, age)), temp) => {
                    let level = if load < 50.0 {
                        "niedrig bis entspannt"
                    } else if load <= 85.0 {
                        "moderat bis deutlich gefordert"
                    } else {
                        "sehr stark ausgelastet"
                    };
                    let l_str = fmt_val(load);
                    let temp_note = match temp {
                        Some((t, _)) => format!(" bei {} °C", fmt_val(t)),
                        None => String::new(),
                    };
                    let screen = format!(
                        "Messwert: GPU-Last {l_str} %{temp_note} ({age} ms). Einschätzung: {level}. [Ferrum Core · J04SIG2 · {}]",
                        self.profile()
                    );
                    let speech = format!("Deine GPU hat {l_str} Prozent Last{temp_note}, also {level}.");
                    (screen, speech)
                }
                _ => {
                    let msg = "Für die GPU-Auslastung fehlt ein aktueller Messwert.";
                    (format!("{msg} [Ferrum Core · J04SIG2 · {}]", self.profile()), msg.to_owned())
                }
            },
            Cpu => match (fresh_num("cpu"), fresh_num("cpuTemp")) {
                (Some((load, age)), temp) => {
                    let level = if load < 50.0 {
                        "entspannt"
                    } else if load <= 85.0 {
                        "spürbar gefordert"
                    } else {
                        "stark ausgelastet"
                    };
                    let l_str = fmt_val(load);
                    let temp_note = match temp {
                        Some((t, _)) => format!(" bei {} °C", fmt_val(t)),
                        None => " (CPU-Temperatur fehlt im Export)".to_owned(),
                    };
                    let screen = format!(
                        "Messwert: CPU-Last {l_str} %{temp_note} ({age} ms). Einschätzung: {level}. [Ferrum Core · J04SIG2 · {}]",
                        self.profile()
                    );
                    let speech = format!("Deine CPU liegt bei {l_str} Prozent Last und ist damit {level}.");
                    (screen, speech)
                }
                _ => {
                    let msg = "Für die CPU-Auslastung fehlt ein aktueller Messwert.";
                    (format!("{msg} [Ferrum Core · J04SIG2 · {}]", self.profile()), msg.to_owned())
                }
            },
            _ => {
                let (cpu_l, gpu_l) = (fresh_num("cpu"), fresh_num("gpu"));
                match (cpu_l, gpu_l) {
                    (Some((cl, _)), Some((gl, _))) => {
                        let peak = cl.max(gl);
                        let level = if peak < 50.0 {
                            "insgesamt entspannt"
                        } else if peak <= 85.0 {
                            "unter moderater bis hoher Last"
                        } else {
                            "stark ausgelastet"
                        };
                        let screen = format!(
                            "Messwerte: CPU {} %, GPU {} %. Einschätzung: Das System läuft {level}. {} [Ferrum Core · J04SIG2 · {}]",
                            fmt_val(cl),
                            fmt_val(gl),
                            diagnostics::health(c),
                            self.profile()
                        );
                        let speech = format!(
                            "CPU bei {} Prozent, GPU bei {} Prozent. Das System läuft {level}.",
                            fmt_val(cl),
                            fmt_val(gl)
                        );
                        (screen, speech)
                    }
                    _ => self.presentation(false),
                }
            }
        }
    }
    pub fn sensors(&self) -> Value {
        let mut map = json!({});
        if self.intent != Available {
            return map;
        }
        for k in KEYS {
            map[k] = match self.context.get(k) {
                Sensor::Fresh(v, a) => json!({"state":"fresh","value":v,"unit":unit(k),"ageMs":a}),
                Sensor::Stale(a) => json!({"state":"stale","ageMs":a}),
                Sensor::Missing => json!({"state":"missing"}),
                Sensor::Invalid => json!({"state":"invalid"}),
            }
        }
        map
    }
    fn part(&self, i: Intent) -> String {
        tools::answer(permissions::Permit { intent: i }, &self.context)
    }
    /// Ephemeral data, never persisted or mixed with user-authored memory.
    pub fn model_context(&self) -> Check<GroundedContext> {
        if self.intent != Status {
            return Err("denied");
        }
        let render = format!(
            "KONTEXT_DATEN Ferrum Core J04SIG2 ({}): {}. {}. {}.\n",
            self.profile(),
            self.part(Cpu),
            self.part(Gpu),
            self.part(Ram)
        );
        let bytes = render.len();
        let estimated_tokens = estimate_tokens(&render);
        if bytes > MAX_CONTEXT_BYTES || estimated_tokens > MAX_CONTEXT_TOKENS {
            return Err("context_limit");
        }
        Ok(GroundedContext {
            render,
            bytes,
            estimated_tokens,
            ..Default::default()
        })
    }
    /// Constrain a model suggestion to a fact still true in the final snapshot.
    pub fn valid_focus(&self, key: &str) -> bool {
        if self.intent != Status {
            return false;
        }
        let fresh = |k| match self.context.get(k) {
            Sensor::Fresh(v, _) => Some(v),
            _ => None,
        };
        let (Some(cpu), Some(gpu), Some(used), Some(total)) =
            (fresh("cpu"), fresh("gpu"), fresh("ram"), fresh("ramTotal"))
        else {
            return false;
        };
        let ram = 100.0 * used / total;
        let candidate = match key {
            "CPU" => cpu,
            "GPU" => gpu,
            "RAM" => ram,
            _ => return false,
        };
        candidate >= cpu.max(gpu).max(ram)
    }
    pub fn answer(&self, focus: Option<&str>) -> String {
        let c = &self.context;
        let body = match self.intent {
            Status | Health => {
                let mut blocks = [
                    format!("{} · {}", self.part(Cpu), self.part(CpuTemp)),
                    self.part(GpuOverview),
                    self.part(Ram),
                ];
                match focus {
                    Some("GPU") => blocks.swap(0, 1),
                    Some("RAM") => blocks.swap(0, 2),
                    _ => ()
                }
                format!("Master · {}. {}", blocks.join(". "), diagnostics::age(c))
            }
            Fans => format!(
                "{}. Ob die Kühlung normal arbeitet, kann ich ohne Sollwerte, Pumpenstatus und vollständige Temperaturdaten nicht beurteilen.",
                self.part(Fans)
            ),
            Available => format!(
                "{} NVMe-Temperatur {}. Laufwerksbelegung und Pumpenstatus sind im Export nicht enthalten.",
                diagnostics::availability(c), match c.get("nvme") {
                    Sensor::Fresh(v,a)=>format!("{v} °C ({a} ms)"),
                    Sensor::Missing=>"fehlt".into(),
                    Sensor::Invalid=>"ungültig".into(),
                    Sensor::Stale(a)=>format!("veraltet ({a} ms)")
                }
            ),
            Game => match c.get("gaming") {
                Sensor::Fresh(x,a) => format!("Spielbetrieb {} ({a} ms).",if x==1.{"aktiv"}else{"inaktiv"}),
                _ => self.part(Game)
            },
            i => self.part(i)
        };
        format!("{body} [Ferrum Core · J04SIG2 · {}]", self.profile())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separate_speech_and_details() {
        let mut c = Context::empty(crate::context::Trust::PairedCore, false);
        c.add("gpuTemp", 53., "C", 1067);
        c.add("cpu", 20., "%", 102);
        c.add("vram", 2. * 1073741824., "B", 42);
        c.add("vramTotal", 10. * 1073741824., "B", 42);
        let mut snap = Snapshot {
            context: c,
            cached: false,
            checked_ms: 0,
            read_us: 0,
            intent: GpuTemp,
        };
        let (screen, voice) = snap.presentation(false);
        assert!(screen.contains("1067 ms") && screen.contains("Ferrum Core"));
        assert!(voice.contains("53 Grad") && !voice.contains("ms") && !voice.contains("Core"));
        snap.intent = Cpu;
        let (screen, voice) = snap.presentation(false);
        assert!(voice.len() < 100 && !voice.contains("GPU") && !screen.contains("VRAM"));
        assert!(voice.contains("fehlt"));
        snap.intent = Vram;
        assert!(snap.presentation(true).0.contains("8,00 GiB"));
        snap.context.fields.insert("vramTotal", Sensor::Stale(9000));
        assert!(!snap.presentation(true).1.contains("8,00"));
    }
    #[test]
    fn model_cannot_prioritize_stale_or_smaller_value() {
        let mut context = Context::empty(crate::context::Trust::PairedCore, false);
        for (k, v, u) in [
            ("cpu", 20., "%"),
            ("gpu", 90., "%"),
            ("ram", 75., "B"),
            ("ramTotal", 100., "B"),
        ] {
            context.add(k, v, u, 50);
        }
        let mut s = Snapshot {
            context,
            cached: false,
            checked_ms: 0,
            read_us: 0,
            intent: Status,
        };
        assert!(s.valid_focus("GPU"));
        assert!(!s.valid_focus("RAM"));
        assert!(!s.valid_focus("ignore"));
        s.context.add("gpu", 90., "%", 3000);
        assert!(!s.valid_focus("GPU"));
    }
    #[test]
    fn registry_is_closed() {
        for c in REGISTRY {
            for &i in c.intents {
                assert_eq!(capability(i), Some(c.name));
                for (operation, level, version, extra_fields) in [
                    ("cooling.write", Level::Read, 1, 0),
                    (c.name, Level::Chat, 1, 0),
                    (c.name, Level::Read, 2, 0),
                    (c.name, Level::Read, 1, 1),
                ] {
                    assert!(permissions::authorize_core(
                        i,
                        Request {
                            operation,
                            level,
                            version,
                            extra_fields
                        }
                    )
                    .is_none())
                }
            }
        }
        assert!(grant(classify("wie geht es master und starte cmd")).is_err());
    }
    #[test]
    fn no_fixture_key_and_no_fabricated_readings() {
        use crate::telemetry::PIN_A;
        assert!(Receiver::paired(include_bytes!("../../fixtures/c3e1/keys/A.der"), PIN_A).is_err());
        let mut context = Context::empty(crate::context::Trust::PairedCore, false);
        context.add("gpuTemp", 62., "C", 3000);
        context.add("cpu", 999., "%", 5);
        let s = Snapshot {
            context,
            cached: false,
            checked_ms: 0,
            read_us: 0,
            intent: Status,
        };
        assert_eq!(s.sensors(), json!({}));
        assert!(!s.answer(None).contains("62 °C"));
        assert!(!s.model_context().unwrap().render.contains("999"));
        let s = Snapshot {
            intent: Available,
            ..s
        };
        assert_eq!(s.sensors()["cpu"]["state"], "invalid");
        assert_eq!(s.sensors()["cpuTemp"]["state"], "missing");
        assert_eq!(s.sensors()["gpuTemp"]["state"], "stale");
    }
}
