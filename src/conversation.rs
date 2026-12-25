#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Intent {
    Hello,
    Help,
    Temperatures,
    CpuTemp,
    GpuTemp,
    Cpu,
    Gpu,
    GpuOverview,
    Ram,
    Vram,
    Fans,
    Health,
    Available,
    Age,
    Status,
    Trust,
    Game,
    Unknown,
}
pub fn parse(input: &str) -> Intent {
    use Intent::*;
    let Some(input) = normalize(input) else {
        return Unknown;
    };
    let text = input.trim().to_lowercase();
    let text = text.strip_prefix("jarvis,").unwrap_or(&text).trim_start();
    let text = text.strip_suffix('?').unwrap_or(text).trim_end();
    // Match complete questions only. Never infer read access from a GPU keyword.
    let question = [
        "hey jarvis, ",
        "hey jarvis ",
        "hallo jarvis, ",
        "hallo jarvis ",
        "jarvis ",
    ]
    .iter()
    .find_map(|prefix| text.strip_prefix(prefix))
    .unwrap_or(text);
    for subject in [
        "meine grafikkarte",
        "die grafikkarte",
        "meine gpu",
        "die gpu",
    ] {
        if question
            .strip_prefix("was macht ")
            .and_then(|q| q.strip_prefix(subject))
            .is_some_and(|rest| matches!(rest, "" | " gerade" | " aktuell" | " im moment"))
        {
            return GpuOverview;
        }
    }
    match text {
        "hallo" | "hallo jarvis" => Hello,
        "hilfe" | "was kannst du" => Help,
        "temperaturen"
        | "wie sind meine temperaturen"
        | "wie sehen die temperaturen aus"
        | "wie warm ist mein pc"
        | "wie heiß ist mein rechner"
        | "wie warm sind cpu und gpu" => Temperatures,
        "cpu-temperatur"
        | "wie heiß ist meine cpu"
        | "wie warm ist mein prozessor"
        | "wie warm ist die cpu"
        | "wie warm ist meine cpu"
        | "wie heiß ist mein prozessor"
        | "cpu temperatur"
        | "wie heiß ist die cpu" => CpuTemp,
        "gpu-temperatur"
        | "wie heiß ist meine gpu"
        | "wie warm ist die gpu"
        | "wie heiß läuft die grafikkarte"
        | "wie heiß läuft meine grafikkarte"
        | "wie warm ist meine grafikkarte"
        | "wie warm ist meine gpu"
        | "wie heiß ist die grafikkarte"
        | "wie heiß ist meine grafikkarte"
        | "wie warm ist die grafikkarte"
        | "gpu temperatur"
        | "wie heiß ist die gpu"
        | "wie heiß ist meine gpu und wie aktuell ist der wert" => GpuTemp,
        "cpu" | "wie stark ist meine cpu ausgelastet" => Cpu,
        "gpu"
        | "wie stark ist meine grafikkarte ausgelastet"
        | "wie hoch ist die gpu-auslastung"
        | "wie ausgelastet ist meine grafikkarte"
        | "wie viel last hat die gpu"
        | "wie stark ist die gpu ausgelastet" => Gpu,
        "ram"
        | "wie viel arbeitsspeicher wird verwendet"
        | "wie viel ram ist belegt"
        | "wie viel ram nutze ich"
        | "wie viel ram ist in benutzung"
        | "wie viel arbeitsspeicher ist belegt" => Ram,
        "vram" | "wie viel vram ist belegt" => Vram,
        "lüfter" | "wie schnell drehen die lüfter" => Fans,
        "auffälligkeiten" | "gibt es auffälligkeiten" => Health,
        "sensoren" | "welche sensoren sind verfügbar" => Available,
        "alter" | "sind meine telemetriedaten aktuell" => Age,
        "status" | "wie ist der systemstatus" => Status,
        "vertrauen" | "sind die daten signiert" => Trust,
        "gaming" | "ist ein spiel aktiv" => Game,
        _ => Unknown,
    }
}

pub fn normalize(s: &str) -> Option<String> {
    use unicode_normalization::UnicodeNormalization;
    if s.len()>512 || s.chars().any(|c| (c.is_control() && c!='\t') || matches!(c,'\u{ad}'|'\u{061c}'|'\u{200b}'..='\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}')){return None}
    let line = s
        .nfc()
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    (!line.is_empty() && line.len() <= 512).then_some(line)
}
