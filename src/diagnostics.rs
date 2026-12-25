use crate::context::{Context, Sensor, KEYS};
pub fn availability(c: &Context) -> String {
    let mut names = vec![];
    let mut missing = vec![];
    for k in KEYS {
        match c.get(k) {
            Sensor::Fresh(..) => names.push(k),
            Sensor::Missing => missing.push(format!("{k} fehlt")),
            Sensor::Invalid => missing.push(format!("{k} ungültig")),
            Sensor::Stale(_) => missing.push(format!("{k} veraltet")),
        }
    }
    let list = if names.is_empty() {
        "keine".into()
    } else {
        names.join(", ")
    };
    format!(
        "Aktuell verfügbar: {list}. Weitere Felder: {}.",
        missing.join(", ")
    )
}
pub fn age(c: &Context) -> String {
    let (mut n, mut stale, mut invalid, mut oldest) = (0, 0, 0, 0);
    for k in KEYS {
        match c.get(k) {
            Sensor::Fresh(_, a) => {
                n += 1;
                oldest = oldest.max(a)
            }
            Sensor::Stale(_) => stale += 1,
            Sensor::Invalid => invalid += 1,
            _ => (),
        }
    }
    let mut msg = format!(
        "{n} aktuell, {stale} veraltet, {invalid} ungültig, {} fehlen.",
        16 - n - stale - invalid
    );
    if n > 0 {
        msg += &format!(" Älteste aktuelle Messung: {oldest} ms.")
    }
    msg
}
pub fn health(c: &Context) -> String {
    let mut notes = vec![];
    for (k, name, limit) in [("cpuTemp", "CPU", 90.), ("gpuTemp", "GPU", 85.)] {
        if let Sensor::Fresh(v, _) = c.get(k) {
            if v >= limit {
                notes.push(format!("{name} erhöht ({v} °C, Testgrenze {limit} °C)"))
            }
        } else {
            notes.push(format!("{name}-Temperatur nicht beurteilbar"))
        }
    }
    if notes.is_empty() {
        notes.push("Keine Überschreitung der simulierten Temperaturgrenzen".into())
    }
    format!("{}. {}", notes.join(", "), age(c))
}
