use std::collections::BTreeMap;

pub const KEYS: [&str; 16] = [
    "cpu",
    "gpu",
    "cpuTemp",
    "gpuTemp",
    "ram",
    "ramTotal",
    "vram",
    "vramTotal",
    "fan1",
    "fan2",
    "fan3",
    "fan4",
    "nvme",
    "gaming",
    "gpuPower",
    "gpuClock",
];
pub fn limit(k: &str, eco: bool) -> u64 {
    if eco {
        12000
    } else if matches!(
        k,
        "gpu" | "gpuTemp" | "gpuPower" | "gpuClock" | "vram" | "vramTotal"
    ) {
        3000
    } else {
        2000
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trust {
    Fixture,
    TestSignature,
    PairedCore,
    Rejected,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sensor {
    Missing,
    Invalid,
    Stale(u64),
    Fresh(f64, u64),
}
#[derive(Clone, Debug)]
pub struct Context {
    pub(crate) trust: Trust,
    pub(crate) eco: bool,
    pub(crate) fields: BTreeMap<&'static str, Sensor>,
}
impl Context {
    pub fn trust(&self) -> Trust {
        self.trust
    }
    pub fn get(&self, key: &str) -> Sensor {
        if self.trust == Trust::Rejected {
            return Sensor::Invalid;
        }
        self.fields.get(key).copied().unwrap_or(Sensor::Missing)
    }
    pub(crate) fn empty(trust: Trust, eco: bool) -> Self {
        Self {
            trust,
            eco,
            fields: BTreeMap::new(),
        }
    }
    pub(crate) fn add(&mut self, k: &'static str, value: f64, unit: &str, age: u64) {
        let valid = match k {
            "cpu" | "gpu" => unit == "%" && (0.0..=100.0).contains(&value),
            "cpuTemp" | "gpuTemp" | "nvme" => unit == "C" && (-30.0..=130.0).contains(&value),
            "ram" | "ramTotal" | "vram" | "vramTotal" => {
                unit == "B"
                    && value.fract() == 0.0
                    && (0.0..=1_125_899_906_842_624.0).contains(&value)
            }
            "fan1" | "fan2" | "fan3" | "fan4" => unit == "rpm" && (0.0..=20000.0).contains(&value),
            "gpuPower" => unit == "W" && (0.0..=2000.0).contains(&value),
            "gpuClock" => unit == "MHz" && value.fract() == 0.0 && (0.0..=10000.0).contains(&value),
            "gaming" => unit == "bool" && matches!(value, 0.0 | 1.0),
            _ => false,
        };
        let sensor = if !valid || !value.is_finite() {
            Sensor::Invalid
        } else if age >= limit(k, self.eco) {
            Sensor::Stale(age)
        } else {
            Sensor::Fresh(value, age)
        };
        self.fields.insert(k, sensor);
    }
    pub(crate) fn validate_pairs(&mut self) {
        use Sensor::*;
        for (a, b) in [("ram", "ramTotal"), ("vram", "vramTotal")] {
            let ok = match (self.get(a), self.get(b)) {
                (Missing, Missing) => true,
                (Fresh(x, t), Fresh(y, u)) => x <= y && y > 0.0 && t == u,
                (Stale(t), Stale(u)) => t == u,
                _ => false,
            };
            if !ok {
                self.fields.insert(a, Invalid);
                self.fields.insert(b, Invalid);
            }
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scenario {
    Normal,
    Hot,
    Missing,
    Old,
    Invalid,
    Untrusted,
    Eco,
    Signed,
}
impl Scenario {
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "normal" => Self::Normal,
            "heiss" => Self::Hot,
            "fehlt" => Self::Missing,
            "alt" => Self::Old,
            "ungueltig" => Self::Invalid,
            "unsicher" => Self::Untrusted,
            "eco" => Self::Eco,
            "signiert" => Self::Signed,
            _ => return None,
        })
    }
    pub(crate) fn snapshot(self) -> Context {
        use Scenario::*;
        if self == Signed {
            return crate::telemetry::example()
                .unwrap_or_else(|_| Context::empty(Trust::Rejected, false));
        }
        if self == Untrusted {
            return Context::empty(Trust::Rejected, false);
        }
        let mut c = Context::empty(Trust::Fixture, self == Eco);
        let age = if self == Old { 3400 } else { 120 };
        let gib = 1073741824.;
        for (k, v, u) in [
            ("cpuTemp", if self == Hot { 96. } else { 51. }, "C"),
            ("gpuTemp", if self == Hot { 91. } else { 62. }, "C"),
            ("cpu", 23., "%"),
            ("gpu", if self == Invalid { 120. } else { 68. }, "%"),
            ("ram", 12. * gib, "B"),
            (
                "ramTotal",
                if self == Invalid { 0. } else { 32. * gib },
                "B",
            ),
            ("vram", 6. * gib, "B"),
            ("vramTotal", 10. * gib, "B"),
            ("fan1", 900., "rpm"),
            ("fan2", 920., "rpm"),
            ("fan3", 910., "rpm"),
            ("fan4", 960., "rpm"),
        ] {
            if self == Missing && matches!(k, "cpuTemp" | "gpuTemp" | "fan2" | "ramTotal") {
                continue;
            }
            c.add(k, v, u, age);
        }
        c.validate_pairs();
        c
    }
}
