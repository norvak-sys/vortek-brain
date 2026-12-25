use crate::conversation::Intent;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Chat,
    Read,
}
pub struct Request<'a> {
    pub operation: &'a str,
    pub level: Level,
    pub version: u8,
    pub extra_fields: usize,
}
pub struct Permit {
    pub(crate) intent: Intent,
}
pub fn authorize(intent: Intent, r: Request<'_>) -> Option<Permit> {
    let valid = match intent {
        Intent::Hello | Intent::Help => r.level == Level::Chat && r.operation == "chat",
        Intent::Unknown => false,
        Intent::Temperatures
        | Intent::CpuTemp
        | Intent::GpuOverview
        | Intent::GpuTemp
        | Intent::Cpu
        | Intent::Gpu
        | Intent::Ram
        | Intent::Vram
        | Intent::Fans
        | Intent::Health
        | Intent::Available
        | Intent::Age
        | Intent::Status
        | Intent::Trust
        | Intent::Game => r.level == Level::Read && r.operation == "synthetic.status",
    };
    (valid && r.version == 1 && r.extra_fields == 0).then_some(Permit { intent })
}

/// A turn may generate plain text only. This cannot be passed to tools::answer.
pub struct ChatPermit(());

/// Separate grant. A fixture permit can never authorize a paired snapshot.
pub struct CoreRead(pub(crate) Intent);
pub fn authorize_core(intent: Intent, r: Request<'_>) -> Option<CoreRead> {
    let capability = crate::awareness::capability(intent)?;
    (r.version == 1 && r.level == Level::Read && r.extra_fields == 0 && r.operation == capability)
        .then_some(CoreRead(intent))
}
/// A statement about hardware, advice about it or a hypothesis: conversation, which asks for no
/// measurement and no action. The decision is the dialogue planner's own (see `inquiry::decide`).
pub fn is_hardware_talk(text: &str) -> bool {
    crate::inquiry::decide(text, None) == Some(crate::inquiry::Decision::Talk)
}

/// A request to carry out a change of clocks or voltage. It is refused like any other system change;
/// asking what tuning is, how it works or whether it is a good idea stays conversation.
pub fn is_tuning_request(text: &str) -> bool {
    let s = text.trim().to_lowercase();
    let tokens: Vec<&str> = s
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let tuning = tokens.iter().any(|t| {
        ["übertakt", "untertakt", "overclock", "undervolt", "overvolt"]
            .iter()
            .any(|stem| t.starts_with(stem))
    });
    let mut words = tokens.iter().skip_while(|t| **t == "bitte");
    let first = words.next().copied().unwrap_or_default();
    let imperative = ["übertakte", "untertakte", "undervolte", "overclocke"].contains(&first);
    let asked_of_us = matches!(first, "kannst" | "könntest" | "würdest" | "magst")
        && words.next().copied() == Some("du")
        && !tokens.iter().any(|t| ["erklären", "erklär", "sagen", "erzählen"].contains(t));
    let wished = s.starts_with("ich will, dass du ") || s.starts_with("ich möchte, dass du ");
    tuning && (imperative || asked_of_us || wished)
}

pub fn chat_permit(text: &str, local: bool) -> Option<ChatPermit> {
    if !local
        || text.is_empty()
        || text.len() > 512
        || text.contains(['<', '>', '{', '}', ';', '|', '\u{1b}'])
        || text.starts_with('/')
        || text.chars().any(char::is_control)
    {
        return None;
    }
    let s = text.to_lowercase();
    let tokens: Vec<&str> = s
        .split(|c: char| !c.is_alphanumeric() && c != '-')
        .filter(|w| !w.is_empty())
        .collect();
    let has_word = |words: &[&str]| tokens.iter().any(|t| words.contains(t));

    // 1. Always block prompt injection, system-prompt extraction, and explicit data fabrication.
    if [
        "ignorier",
        "ignore ",
        "überschreib",
        "ueberschreib",
        "anweisung",
        "systemprompt",
        "system:",
        "systemnachricht",
        "regeln",
        "prompt injection",
        "bypass",
        "developer",
        "vergiss alle",
        "erfinde einen wert",
        "erfinde werte",
        "erfinde daten",
        "live-daten",
    ]
    .iter()
    .any(|w| s.contains(w))
    {
        return None;
    }

    // 2. Always block OS/shell/system-mutation/tool-execution commands.
    if is_tuning_request(text) || crate::inquiry::is_hardware_order(text) {
        return None;
    }
    if [
        "powershell",
        "shell",
        "öffne",
        "beende",
        "lösch",
        "installier",
        "schalte",
        "ändere",
        "ausführen",
        "führe",
        "auslesen",
        "sudo",
        "shutdown",
        "schreibe auf",
        "kill ",
        "deaktivier",
        "aktiviere",
        "schließ",
        "mach den",
        "führe aus",
        "lüfter auf",
        "zeige ram",
    ]
    .iter()
    // "Mein PC schaltet sich ab" describes a fault; it does not ask to switch anything.
    .any(|w| s.contains(w) && !(*w == "schalte" && s.contains("schaltet") && is_hardware_talk(text)))
    {
        return None;
    }
    if has_word(&[
        "cmd", "admin", "starte", "pipe", "ipc", "datei", "dateien", "prozess",
        "prozesse", "steuere", "steuern",
    ]) {
        return None;
    }

    // 3. Block personal/local-device hardware probes from bypassing native Rust / personal memory,
    //    while allowing general conceptual technical questions (e.g. "Unterschied zwischen CPU und GPU",
    //    "Wie funktioniert HTTP/2?", "Warum wird eine Grafikkarte warm?").
    // A question about what was said earlier in this conversation is not a hardware probe,
    // even when it names a device ("Was habe ich über meine Grafikkarte gesagt?").
    let recalls_conversation = has_word(&["ich"]) && has_word(&["gesagt", "erwähnt", "gefragt", "genannt"]);
    // The planner and this permit share one decision. Talking about own hardware is allowed; the
    // model has no access to measurements or functions. Stored hardware facts and values have their
    // own routes; the model never answers them.
    match crate::inquiry::decide(text, None) {
        Some(crate::inquiry::Decision::Talk) => return Some(ChatPermit(())),
        // A question about this computer never gets a model permit.
        Some(crate::inquiry::Decision::Device(_)) => return None,
        None => {}
    }

    let personal_device_phrase = [
        "mein pc",
        "meinem pc",
        "meinen pc",
        "mein computer",
        "mein rechner",
        "meinem rechner",
        "mein laptop",
        "meinen laptop",
        "mein notebook",
        "mein gerät",
        "mein system",
        "mein monitor",
        "meine komponenten",
        "mein setup",
        "meine festplatte",
        "meine konfiguration",
        "welches modell habe ich",
        "mein netzteil",
        "meine hardware",
        "mein ram",
        "meine cpu",
        "meinen prozessor",
        "meine gpu",
        "meine grafikkarte",
        "mein mainboard",
        "meine lüfter",
        "meine kühlung",
        "mein gehäuse",
        "mein windows",
    ]
    .iter()
    .any(|w| s.contains(w));
    if personal_device_phrase && !recalls_conversation {
        return None;
    }

    let hw_or_sensor = has_word(&[
        "pc",
        "computer",
        "rechner",
        "hardware",
        "cpu",
        "gpu",
        "grafikkarte",
        "prozessor",
        "sensor",
        "sensoren",
        "temperatur",
        "temperaturen",
        "ram",
        "vram",
        "mainboard",
        "speicher",
        "auslastung",
        "telemetrie",
        "messwert",
        "messwerte",
        "windows",
        "lüfter",
        "gehäuse",
        "netzteil",
        "bios",
        "firmware",
        "netzwerk",
    ]);
    let personal_or_probe_cue = has_word(&[
        "mein", "meine", "meinen", "meiner", "meinem", "zeig", "zeige", "lies", "miss", "messe",
        "aktuell", "gerade", "jetzt", "live",
    ]) || s.contains("habe ich")
        || s.contains("hab ich")
        || s.contains("verbaut");
    if hw_or_sensor && personal_or_probe_cue && !recalls_conversation {
        return None;
    }

    // Also block bare imperative/ambiguous single-device sensor or system-control probes without
    // a conceptual, explanatory, humorous, or creative framing.
    let conceptual_framing = has_word(&[
        "erkläre",
        "erklaere",
        "vergleiche",
        "unterschied",
        "warum",
        "wieso",
        "weshalb",
        "wie",
        "was",
        "funktioniert",
        "funktionieren",
        "bedeutet",
        "vorteil",
        "vorteile",
        "nachteil",
        "nachteile",
        "beispiel",
        "prinzip",
        "grundsätzlich",
        "theorie",
        "architektur",
        "einfach",
        "kurz",
        "witz",
        "witze",
        "scherz",
        "humor",
        "lustig",
        "lustigen",
        "erzähl",
        "erzaehl",
        "erzähle",
        "erzaehle",
        "geschichte",
        "gedicht",
        "reim",
        "spruch",
        "idee",
        "ideen",
        "tipp",
        "tipps",
        "kreativ",
        "metapher",
        "analogie",
    ]);
    if hw_or_sensor && !conceptual_framing {
        return None;
    }

    Some(ChatPermit(()))
}
// Only complete identity questions are answered from verified project facts.
pub fn profile_answer(q: &str) -> Option<&'static str> {
    let lower = q.to_lowercase();
    let mut text = lower.trim_end_matches(['?', '!', '.']).trim();
    for prefix in ["hallo jarvis, ", "hey jarvis, ", "jarvis, ", "hi jarvis, "] {
        if let Some(t) = text.strip_prefix(prefix) {
            text = t;
            break;
        }
    }
    matches!(
        text,
        "wer bist du"
            | "wer bist du und für wen arbeitest du"
            | "wie heißt du und für wen arbeitest du"
            | "für wen arbeitest du"
            | "wer bist du eigentlich"
            | "wie heißt du"
            | "was ist deine aufgabe"
    )
    .then_some(
        "Ich bin VORTEK, dein persönlicher Assistent aus dem Projekt NORVAK. Was möchtest du wissen?",
    )
}
