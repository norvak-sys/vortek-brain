use crate::{
    context::{Context, Sensor, Trust},
    conversation::Intent::*,
    diagnostics,
    permissions::Permit,
};
fn state(s: Sensor) -> String {
    match s {
        Sensor::Missing => "nicht verfügbar".into(),
        Sensor::Invalid => "ungültig".into(),
        Sensor::Stale(age) => format!("veraltet ({age} ms)"),
        Sensor::Fresh(..) => "aktuell".into(),
    }
}
fn reading(c: &Context, k: &str, label: &str, unit: &str) -> String {
    let s = c.get(k);
    let value = if let Sensor::Fresh(v, a) = s {
        if c.trust() == Trust::PairedCore {
            let number = if v.fract() == 0.0 {
                v.to_string()
            } else {
                format!("{v:.1}").replace('.', ",")
            };
            format!("{number} {unit} ({a} ms)")
        } else {
            format!("{v} {unit} ({a} ms)")
        }
    } else {
        state(s)
    };
    format!("{label}: {value}")
}
fn memory(c: &Context, a: &str, b: &str, label: &str) -> String {
    let s = c.get(a);
    if let (Sensor::Fresh(x, t), Sensor::Fresh(y, _)) = (s, c.get(b)) {
        let pct = x / y * 100.;
        let sizes = if y < 1048576. {
            format!("{x} von {y} Byte")
        } else {
            format!("{:.2} von {:.2} GiB", x / 1073741824., y / 1073741824.).replace('.', ",")
        };
        format!("{label}: {sizes} ({pct:.0} %, {t} ms)")
    } else {
        format!("{label}: {}", state(s))
    }
}
pub fn answer(p: Permit, c: &Context) -> String {
    match p.intent {
        Hello => "Hallo! Ich beantworte Fragen zu synthetischen Testdaten.".into(),
        Help => concat!(
            "Fragen: Temperaturen, CPU, GPU, RAM, VRAM, Lüfter, Sensoren, ",
            "Alter, Status, Vertrauen, Gaming, Auffälligkeiten. Ende mit /ende."
        )
        .into(),
        _ if c.trust() == Trust::Rejected => {
            "Telemetrie nicht vertrauenswürdig. Keine Werte freigegeben.".into()
        }
        Temperatures => format!(
            "{} · {}",
            reading(c, "cpuTemp", "CPU", "°C"),
            reading(c, "gpuTemp", "GPU", "°C")
        ),
        CpuTemp => reading(
            c,
            "cpuTemp",
            if c.trust() == Trust::PairedCore {
                "CPU-Temperatur"
            } else {
                "CPU"
            },
            "°C",
        ),
        GpuTemp => reading(
            c,
            "gpuTemp",
            if c.trust() == Trust::PairedCore {
                "GPU-Temperatur"
            } else {
                "GPU"
            },
            "°C",
        ),
        Cpu => reading(c, "cpu", "CPU-Last", "%"),
        GpuOverview => format!(
            "{} · {} · {}",
            reading(c, "gpu", "GPU-Last", "%"),
            reading(c, "gpuTemp", "Temperatur", "°C"),
            memory(c, "vram", "vramTotal", "VRAM")
        ),
        Gpu => reading(c, "gpu", "GPU-Last", "%"),
        Ram => memory(c, "ram", "ramTotal", "RAM"),
        Vram => memory(c, "vram", "vramTotal", "VRAM"),
        Fans => (1..=4)
            .map(|i| reading(c, &format!("fan{i}"), &format!("Lüfter {i}"), "U/min"))
            .collect::<Vec<_>>()
            .join(" · "),
        Health => diagnostics::health(c),
        Available => diagnostics::availability(c),
        Age => diagnostics::age(c),
        Status => format!(
            "Profil {}. {}",
            if c.eco { "Eco" } else { "Normal" },
            diagnostics::health(c)
        ),
        Trust => if c.trust() == Trust::PairedCore {
            "J04SIG2 mit gekoppeltem öffentlichem Schlüssel geprüft."
        } else if c.trust() == Trust::TestSignature {
            "J04SIG2 mit öffentlichem Testschlüssel geprüft."
        } else {
            "Unsignierte Testdaten, keine Hardwaremessung."
        }
        .into(),
        Game => "Spielbetrieb nicht feststellbar. Das Profil allein genügt nicht.".into(),
        Unknown => unreachable!("broker rejects unknown intents"),
    }
}
