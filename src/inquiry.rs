//! What a sentence says about hardware: one decision for the dialogue planner and the chat permit.
//!
//! Speech recognition delivers questions without "?" and often with the question word in the middle
//! ("Mein PC hat wie viel VRAM"). The sentence is judged by its parts, in any order: an asking form,
//! a component, a reference to this very computer, and the frame around them. Conversation needs
//! positive evidence (an assertion with a finite verb, advice, an explanation, a hypothesis, a
//! refusal). The absence of a question word, verb or question mark is never such evidence: a nominal
//! phrase that names this computer, or a quantity of one of its parts, is measured, looked up or
//! asked back. A question for a value of this computer is never turned into conversation by a single
//! other word.
//! The result only chooses a route. It reads nothing and grants nothing: stored facts come from the
//! personal profile, current values only from the authorised telemetry, and without either the
//! answer says so.

/// The component a question is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Gpu,
    Vram,
    Cpu,
    Ram,
    Board,
    Cooling,
    /// Power supply, drives, screen, case: nothing measures them.
    Peripheral,
    /// "Speicher" without saying which one.
    Memory,
    /// The computer as a whole.
    System,
}

/// The kind of value that was asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reading {
    Heat,
    Load,
    Use,
    /// Power draw: not measured.
    Power,
    /// A value from before: not recorded.
    Past,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceQuestion {
    /// What is built into this computer.
    Inventory(Part),
    /// What it is doing, or did.
    Measurement(Part, Reading),
    /// "Wie schnell ist mein Prozessor": could be either, so the dialogue asks back.
    Unclear(Part),
    /// Asks something about this device without saying what. The planner may know the sentence;
    /// otherwise it asks back.
    Open(Part),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    /// Conversation about hardware. Nothing is read and nothing is claimed about this computer.
    Talk,
    Device(DeviceQuestion),
}

/// Lower case words, with the spellings speech recognition splits or glues joined or split again.
pub fn tokens(text: &str) -> Vec<String> {
    let joined = text
        .to_lowercase()
        .replace("°c", " grad celsius ")
        .replace('°', " grad ")
        .replace('%', " prozent ")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let mut padded = format!(" {joined} ");
    for (heard, meant) in [
        ("g p u", "gpu"),
        ("ge pe u", "gpu"),
        ("c p u", "cpu"),
        ("zeh pe u", "cpu"),
        ("zippe uhr", "cpu"),
        ("zippe uh", "cpu"),
        ("zippe u", "cpu"),
        ("zipper u", "cpu"),
        ("v ram", "vram"),
        ("grafik karte", "grafikkarte"),
        ("grafikarte", "grafikkarte"),
        ("grafikate", "grafikkarte"),
        ("grafik speicher", "grafikspeicher"),
        ("video speicher", "videospeicher"),
        ("arbeits speicher", "arbeitsspeicher"),
        ("main board", "mainboard"),
        ("wie fiel", "wie viel"),
    ] {
        padded = padded.replace(&format!(" {heard} "), &format!(" {meant} "));
    }
    let mut words: Vec<String> = vec![];
    for word in padded.split_whitespace() {
        // "Grafikkartentemperatur", "Prozessorauslastung", "Lüfterdrehzahl"
        let glued = ["temperatur", "auslastung", "drehzahl"]
            .iter()
            .find_map(|end| {
                let head = word.strip_suffix(end)?;
                part_of(head).map(|_| (head.to_owned(), (*end).to_owned()))
            });
        match glued {
            Some((head, end)) => words.extend([head, end]),
            None => words.push(word.to_owned()),
        }
    }
    while matches!(
        words.first().map(String::as_str),
        Some("hey" | "hallo" | "hi" | "jarvis" | "vortek")
    ) {
        words.remove(0);
    }
    words
}

fn any(t: &[String], words: &[&str]) -> bool {
    t.iter().any(|w| words.contains(&w.as_str()))
}

fn starts(t: &[String], stems: &[&str]) -> bool {
    t.iter().any(|w| stems.iter().any(|s| w.starts_with(s)))
}

/// Whole words in a row.
fn phrase(t: &[String], phrases: &[&str]) -> bool {
    let joined = format!(" {} ", t.join(" "));
    phrases.iter().any(|p| joined.contains(&format!(" {p} ")))
}

fn opens(t: &[String], phrases: &[&str]) -> bool {
    let joined = format!("{} ", t.join(" "));
    phrases.iter().any(|p| joined.starts_with(&format!("{p} ")))
}

const HEAT: &[&str] = &["warm", "heiß", "heiss", "kalt"];
const VAGUE: &[&str] = &["stark", "schnell", "laut", "voll", "hoch"];
const SIZES: &[&str] = &["viel", "viele", "groß", "gross"];
const ARTICLES: &[&str] = &["ein", "eine", "einen", "einem", "einer"];
const POSSESSIVE: &[&str] = &["mein", "meine", "meinem", "meinen", "meiner", "meines"];
const PRONOUNS: &[&str] = &["ich", "du", "er", "sie", "es", "man", "wir"];
const REFERRING: &[&str] = &[
    "die", "sie", "er", "der", "das", "es", "deren", "dessen", "davon", "dem", "ihr", "ihre",
    "ihren", "sein", "seine", "seinen",
];
const CURRENT: &[&str] = &[
    "gerade",
    "aktuell",
    "aktuelle",
    "aktuellen",
    "aktueller",
    "momentan",
    "jetzt",
    "live",
    "derzeit",
];
const VALUE_NOUNS: &[&str] = &[
    "temperatur",
    "temperaturen",
    "auslastung",
    "takt",
    "taktfrequenz",
    "drehzahl",
    "stromverbrauch",
    "leistungsaufnahme",
    "status",
    "temp",
    "temps",
    "hitze",
    "belegung",
];

/// "so warm wie nie" compares, "egal wie viel" and "wie viel ich auch aufräume" concede.
fn rhetorical(t: &[String], i: usize) -> bool {
    let word = |k: usize| t.get(k).map(String::as_str).unwrap_or_default();
    let compared = i > 0
        && matches!(
            t[i - 1].as_str(),
            "egal" | "so" | "genauso" | "ebenso" | "gleich"
        )
        || i > 1 && matches!(t[i - 2].as_str(), "egal" | "so" | "genauso" | "ebenso");
    let pronoun_also = |k: usize| PRONOUNS.contains(&word(k)) && word(k + 1) == "auch";
    let conceded = pronoun_also(i + 2)
        || part_of(word(i + 2)).is_some() && pronoun_also(i + 3)
        || (i + 2..i + 5).any(|k| word(k) == "auch" && word(k + 1) == "immer");
    compared || conceded
}

/// "wie viel …" / "wie warm …" asked as a question.
fn how(t: &[String], after: &[&str]) -> bool {
    t.iter().enumerate().any(|(i, w)| {
        (matches!(w.as_str(), "wieviel" | "wieviele") && after.contains(&"viel")
            || w == "wie" && t.get(i + 1).is_some_and(|n| after.contains(&n.as_str())))
            && !rhetorical(t, i)
    })
}

fn part_of(word: &str) -> Option<Part> {
    Some(match word {
        "vram" | "grafikspeicher" | "videospeicher" => Part::Vram,
        "gpu" | "grafikkarte" | "grafikkarten" | "graka" | "grafik" | "rtx" | "gtx" | "nvidia"
        | "geforce" | "radeon" | "grafikchip" | "grafikprozessor" => Part::Gpu,
        "cpu" | "prozessor" | "prozessors" | "kerne" | "threads" | "ryzen" | "hauptprozessor" => {
            Part::Cpu
        }
        "ram" | "arbeitsspeicher" | "hauptspeicher" => Part::Ram,
        "mainboard" | "motherboard" => Part::Board,
        "netzteil" | "ssd" | "nvme" | "festplatte" | "monitor" | "bildschirm" | "gehäuse"
        | "gehaeuse" | "tastatur" | "maus" => Part::Peripheral,
        "speicher" | "gigabyte" | "gb" => Part::Memory,
        "pc" | "pcs" | "rechner" | "rechners" | "computer" | "computers" | "laptop" | "laptops"
        | "notebook" | "notebooks" | "system" | "setup" | "hardware" | "kiste" | "maschine" => {
            Part::System
        }
        w if ["lüfter", "luefter", "kühlung", "kuehlung", "ventilator"]
            .iter()
            .any(|s| w.contains(s)) =>
        {
            Part::Cooling
        }
        _ => return None,
    })
}

fn mentions_hardware(t: &[String]) -> bool {
    const COMPOUNDS: &[&str] = &[
        "computer",
        "rechner",
        "laptop",
        "notebook",
        "grafikkarte",
        "prozessor",
        "arbeitsspeicher",
        "netzteil",
        "mainboard",
        "gehäuse",
        "monitor",
        "festplatte",
        "kühlung",
        "lüfter",
        "system",
    ];
    t.iter()
        .any(|w| part_of(w).is_some() || COMPOUNDS.iter().any(|c| w.contains(c)))
}

/// The most specific component named. Two different chips at once stay the computer as a whole.
fn component(t: &[String]) -> Option<Part> {
    let parts: Vec<Part> = t.iter().filter_map(|w| part_of(w)).collect();
    let has = |p: Part| parts.contains(&p);
    let gpu = has(Part::Gpu) || has(Part::Vram);
    if gpu && has(Part::Cpu) {
        return Some(Part::System);
    }
    if has(Part::Vram) || has(Part::Gpu) && has(Part::Memory) {
        return Some(Part::Vram);
    }
    [
        Part::Gpu,
        Part::Cpu,
        Part::Ram,
        Part::Board,
        Part::Cooling,
        Part::Peripheral,
        Part::Memory,
        Part::System,
    ]
    .into_iter()
    .find(|p| has(*p))
}

/// This computer, not computers in general.
fn local(t: &[String]) -> bool {
    any(t, POSSESSIVE)
        || phrase(t, &["bei mir"])
        || any(t, &["ich"]) && any(t, &["habe", "hab", "nutze", "besitze"])
        || any(t, &["verbaut", "drin", "eingebaut"])
        || t.windows(2).any(|w| {
            matches!(
                w[0].as_str(),
                "der" | "dem" | "im" | "das" | "den" | "diesem" | "dieser" | "dieses"
            ) && part_of(&w[1]) == Some(Part::System)
        })
}

/// "Welche Grafikkarte", "was für eine Karte", "wie heißt mein Prozessor", "… ist welche".
fn names_it(t: &[String]) -> bool {
    let target = |i: usize| -> bool {
        t.get(i..).is_some_and(|rest| {
            rest.iter()
                .take(3)
                .find(|w| !ARTICLES.contains(&w.as_str()) && !POSSESSIVE.contains(&w.as_str()))
                .is_some_and(|w| {
                    part_of(w).is_some() || matches!(w.as_str(), "karte" | "modell" | "typ")
                })
        })
    };
    let last_is_which = t.len() > 2
        && t.last().is_some_and(|w| w.starts_with("welch"))
        && !any(t, &["und", "weil", "aber"]);
    last_is_which
        || t.iter().enumerate().any(|(i, w)| {
            w.starts_with("welch") && target(i + 1)
                || w == "was" && t.get(i + 1).is_some_and(|n| n == "für") && target(i + 2)
                || w == "was"
                    && t.get(i + 1)
                        .is_some_and(|n| matches!(n.as_str(), "ist" | "steckt" | "habe" | "hab"))
                    && t[i + 2..]
                        .iter()
                        .any(|w| POSSESSIVE.contains(&w.as_str()) || w == "ich")
                    && !any(t, &["los", "mit"])
                || matches!(w.as_str(), "heißt" | "heisst" | "lautet") && i > 0 && t[i - 1] == "wie"
        })
}

/// "Nenn mir meinen Prozessor", "die Größe meines VRAM brauche ich".
fn requests_it(t: &[String]) -> bool {
    const VERBS: &[&str] = &[
        "nenn", "nenne", "zeig", "zeige", "verrat", "verrate", "sag", "sage",
    ];
    const FILLERS: &[&str] = &["mir", "mal", "doch", "bitte", "uns", "kurz"];
    let direct = t.iter().enumerate().any(|(i, w)| {
        VERBS.contains(&w.as_str()) && {
            let mut rest = t[i + 1..]
                .iter()
                .skip_while(|w| FILLERS.contains(&w.as_str()));
            rest.next()
                .is_some_and(|w| POSSESSIVE.contains(&w.as_str()))
                && rest.next().is_some_and(|w| part_of(w).is_some())
                && rest.next().is_none()
        }
    });
    let property = any(
        t,
        &[
            "größe",
            "groesse",
            "modell",
            "typ",
            "bezeichnung",
            "menge",
            "kapazität",
            "angabe",
        ],
    );
    let wanted = any(
        t,
        &[
            "brauche",
            "wissen",
            "wüsste",
            "interessiert",
            "nenn",
            "nenne",
            "sag",
            "suche",
        ],
    );
    direct || property && wanted
}

/// "Habe ich eine RTX", "hat mein PC 32 GB", "sag mir, ob ich eine NVIDIA habe".
fn asks_whether(t: &[String], question_mark: bool) -> bool {
    let specific = t.iter().any(|w| {
        matches!(
            w.as_str(),
            "rtx"
                | "gtx"
                | "nvidia"
                | "amd"
                | "radeon"
                | "geforce"
                | "intel"
                | "ryzen"
                | "gb"
                | "gigabyte"
        ) || w.chars().any(|c| c.is_ascii_digit())
    });
    let verb_first = t.first().is_some_and(|w| {
        matches!(
            w.as_str(),
            "habe" | "hab" | "hat" | "steckt" | "ist" | "sind"
        )
    });
    specific
        && (verb_first || question_mark && !opens(t, &["ich habe", "ich hab"]) || any(t, &["ob"]))
        && any(
            t,
            &["habe", "hab", "hat", "steckt", "verbaut", "ist", "sind"],
        )
}

/// A question or a request for something, wherever it stands.
/// The question mark is not one of the signals: "Meine Grafikkarte ist heiß?" stays a report.
fn asks(text: &str, t: &[String]) -> bool {
    const NOT_AFTER_WIE: &[&str] = &[
        "nie",
        "immer",
        "gewohnt",
        "früher",
        "gestern",
        "neu",
        "geschmiert",
        "verrückt",
        "sonst",
        "ein",
        "eine",
        "einen",
        "bescheuert",
    ];
    const VERB_FIRST: &[&str] = &[
        "ist",
        "sind",
        "hat",
        "habe",
        "hab",
        "läuft",
        "laeuft",
        "steckt",
        "dreht",
        "drehen",
        "taktet",
        "liegt",
        "arbeitet",
        "überhitzt",
        "kocht",
        "glüht",
        "schwitzt",
        "wird",
        "macht",
        "gibt",
        "stimmt",
    ];
    let wie = t.iter().enumerate().any(|(i, w)| {
        matches!(w.as_str(), "wie" | "wieviel" | "wieviele")
            && !rhetorical(t, i)
            && !t
                .get(i + 1)
                .is_some_and(|n| NOT_AFTER_WIE.contains(&n.as_str()))
    });
    let was = t.iter().enumerate().any(|(i, w)| {
        w == "was"
            && (i == 0
                || matches!(t[i - 1].as_str(), "und" | "also" | "mir" | "dann")
                || t.get(i + 1).is_some_and(|n| {
                    matches!(
                        n.as_str(),
                        "ist"
                            | "macht"
                            | "für"
                            | "steckt"
                            | "sagt"
                            | "zeigt"
                            | "habe"
                            | "hab"
                            | "hat"
                    )
                }))
    });
    let verb_first = text
        .split([',', ';', ':', '.', '!', '?'])
        .map(tokens)
        .any(|c| {
            c.iter()
                .find(|w| !matches!(w.as_str(), "und" | "also" | "aber"))
                .is_some_and(|w| VERB_FIRST.contains(&w.as_str()))
        });
    wie || was
        || verb_first
        || t.last().is_some_and(|w| w == "oder")
        || starts(t, &["welch"])
        || any(
            t,
            &[
                "ob",
                "sag",
                "sage",
                "nenn",
                "nenne",
                "zeig",
                "zeige",
                "verrat",
                "verrate",
                "lies",
                "miss",
                "messe",
                "prüf",
                "prüfe",
                "check",
                "checke",
                "erzähl",
                "erzähle",
                "gib",
                "wissen",
                "wüsste",
                "weißt",
                "interessiert",
                "interessieren",
                "interessierst",
                "frage",
                "frag",
            ],
        )
        || phrase(
            t,
            &[
                "kannst du",
                "hast du",
                "schau mal",
                "schau mir",
                "guck mal",
                "guck mir",
                "melde mir",
            ],
        )
}

/// Polite forms only sound hypothetical: "würde mich interessieren", "könntest du mir sagen".
fn polite(t: &[String]) -> Vec<String> {
    const ASIDES: &[&[&str]] = &[
        &["falls", "möglich"],
        &["wenn", "möglich"],
        &["falls", "es", "geht"],
        &["wenn", "es", "geht"],
        &["wenn", "du", "kannst"],
    ];
    let mut kept: Vec<String> = t
        .iter()
        .enumerate()
        .filter(|(i, w)| {
            let soon = |words: &[&str], reach: usize| {
                t[i + 1..]
                    .iter()
                    .take(reach)
                    .any(|n| words.contains(&n.as_str()))
            };
            let courtesy = w.starts_with("würde")
                && soon(&["interessieren", "wissen", "sagen", "nennen", "zeigen"], 4)
                || w.starts_with("könnte") && soon(&["du", "ihr"], 1)
                || w.as_str() == "hätte" && soon(&["gern", "gerne"], 3)
                || w.as_str() == "wäre" && soon(&["wissen", "interessant", "nett"], 4);
            !courtesy && !(w.as_str() == "morgen" && *i > 0 && t[i - 1] == "guten")
        })
        .map(|(_, w)| w.clone())
        .collect();
    for aside in ASIDES {
        while let Some(at) = kept
            .windows(aside.len())
            .position(|w| w.iter().zip(*aside).all(|(a, b)| a == b))
        {
            kept.drain(at..at + aside.len());
        }
    }
    kept
}

/// Advice, needs, purchases and prices.
fn advice(t: &[String]) -> bool {
    any(
        t,
        &[
            "reicht", "lohnt", "passt", "passen", "kostet", "kosten", "besser", "beste", "geeignet",
        ],
    ) || phrase(
        t,
        &[
            "gut für",
            "gut genug",
            "gut geeignet",
            "wie gut",
            "ist das gut",
        ],
    ) || starts(
        t,
        &[
            "empf",
            "kauf",
            "aufrüst",
            "upgrad",
            "übertakt",
            "untertakt",
            "overclock",
            "undervolt",
        ],
    ) || !any(t, VALUE_NOUNS) && starts(t, &["brauch", "benötig"])
}

/// What should or may be, how to do something, and what would or will be: not the present state.
fn supposed(t: &[String]) -> bool {
    any(
        t,
        &[
            "soll",
            "sollte",
            "darf",
            "würde",
            "würden",
            "würdest",
            "wäre",
            "wären",
            "hätte",
            "hätten",
            "könnte",
            "könnten",
            "angenommen",
            "falls",
            "nachher",
            "später",
            "bald",
        ],
    ) || any(t, &["morgen"]) && !phrase(t, &["heute morgen"])
        || opens(
            t,
            &["wie kann", "wie kriege", "wie bekomme", "wie funktioniert"],
        )
        || phrase(
            t,
            &["kann ich", "soll ich", "was kann", "was soll", "was hilft"],
        )
        || any(t, &["hypothetisch"])
        || opens(t, &["wenn"]) && t.iter().any(|w| w.chars().any(|c| c.is_ascii_digit()))
}

/// Explanations, jokes and opinions.
fn remarked(t: &[String]) -> bool {
    any(
        t,
        &[
            "erkläre",
            "erklär",
            "erklaere",
            "unterschied",
            "vergleiche",
            "vergleich",
            "funktioniert",
            "funktionieren",
            "bedeutet",
            "witz",
            "witze",
            "scherz",
            "gedicht",
            "haiku",
            "geschichte",
            "metapher",
            "analogie",
            "tipp",
            "tipps",
            "ratschläge",
            "hältst",
            "findest",
            "denkst",
            "meinst",
            "gefällt",
            "glaubst",
        ],
    ) || phrase(t, &["ist das normal", "ist es normal"])
}

/// One clause asks for the present state by itself, whatever another clause adds ("…, ist das gut").
/// "Wie warm" gives way only to what is merely supposed; a size also to advice; a terse request to
/// any remark.
fn asks_plainly(text: &str) -> bool {
    text.split([',', ';', ':', '.', '!', '?'])
        .map(|c| polite(&tokens(c)))
        .filter(|c| !supposed(c))
        .any(|c| {
            how(&c, HEAT)
                || how(&c, &["ausgelastet", "belastet"])
                || how(&c, SIZES) && !advice(&c)
                || bare(&c) && any(&c, VALUE_NOUNS) && !advice(&c) && !remarked(&c)
        })
}

/// The sentence without its side remarks ("…, obwohl ich nichts spiele"), which restrict a question
/// but do not change what it asks.
fn main_clause(text: &str) -> Vec<String> {
    let clauses: Vec<Vec<String>> = text
        .split([',', ';', ':', '.', '!', '?'])
        .map(|c| polite(&tokens(c)))
        .filter(|c| !c.is_empty())
        .collect();
    let several = clauses.len() > 1;
    let mut main = vec![];
    for clause in &clauses {
        let cut = (0..clause.len()).find(|&i| {
            matches!(clause[i].as_str(), "obwohl" | "weil" | "bevor" | "während")
                || matches!(clause[i].as_str(), "auch" | "selbst")
                    && clause.get(i + 1).is_some_and(|n| n == "wenn")
        });
        // Without punctuation a leading side remark has no visible end, so it stays.
        let cut = cut.filter(|&i| several || component(&clause[..i]).is_some());
        main.extend_from_slice(&clause[..cut.unwrap_or(clause.len())]);
    }
    main
}

/// A quantity or a unit of one: what a measurement is named by when no verb or question word is.
fn value_ref(t: &[String]) -> bool {
    any(t, VALUE_NOUNS)
        || starts(t, &["temperatur", "messwert", "sensorwert", "wärme"])
        || any(
            t,
            &[
                "grad",
                "celsius",
                "prozent",
                "watt",
                "gb",
                "gib",
                "gigabyte",
                "mhz",
                "ghz",
                "rpm",
                "umdrehungen",
                "wert",
                "werte",
                "sensor",
                "sensoren",
                "stromverbrauch",
                "verbrauch",
            ],
        )
}

/// A finite verb, so the sentence asserts something. Infinitives and participles alone do not.
fn predicated(t: &[String]) -> bool {
    any(
        t,
        &[
            "ist",
            "sind",
            "bin",
            "war",
            "waren",
            "wird",
            "werden",
            "wurde",
            "hat",
            "haben",
            "habe",
            "hab",
            "hatte",
            "läuft",
            "laeuft",
            "laufen",
            "lief",
            "geht",
            "gehen",
            "ging",
            "macht",
            "machen",
            "sieht",
            "bleibt",
            "meldet",
            "zeigt",
            "achtet",
            "wirkt",
            "klingt",
            "braucht",
            "brauche",
            "nutzt",
            "nutze",
            "besitze",
            "zieht",
            "dreht",
            "drehen",
            "funktioniert",
            "funktionieren",
            "stürzt",
            "startet",
            "ruckelt",
            "hängt",
            "friert",
            "piept",
            "rauscht",
            "brummt",
            "pfeift",
            "surrt",
            "rattert",
            "knackt",
            "flackert",
            "spinnt",
            "bootet",
            "crasht",
            "heizt",
            "schwitzt",
            "kocht",
            "glüht",
            "überhitzt",
            "stinkt",
            "raucht",
            "qualmt",
            "reagiert",
            "lädt",
            "dauert",
            "steigt",
            "sinkt",
            "schwankt",
            "stimmt",
            "nervt",
            "kommt",
            "gibt",
            "verbraucht",
            "frisst",
            "achte",
            "fiept",
            "summt",
            "klackert",
            "vibriert",
            "laggt",
            "stockt",
            "rebootet",
            "hängen",
            "bleiben",
            "liegen",
            "stehen",
            "kommen",
            "steigen",
            "sinken",
            "schwanken",
            "bestimmt",
            "beeinflusst",
            "verkürzt",
            "liegt",
            "steht",
            "tut",
            "lebt",
            "schaltet",
            "fährt",
            "taktet",
            "arbeitet",
            "liebe",
            "mag",
            "finde",
            "sitze",
            "suche",
            "zocke",
            "benutze",
            "denke",
            "glaube",
            "weiß",
            "will",
            "möchte",
            "kann",
            "kannst",
            "muss",
            "soll",
            "darf",
        ],
    )
}

/// A statement about a quantity says something about it: a number, a judgement or a denial.
fn assessed(t: &[String]) -> bool {
    t.iter().any(|w| w.chars().any(|c| c.is_ascii_digit()))
        || any(
            t,
            &[
                "heiß",
                "heiss",
                "warm",
                "kalt",
                "kühl",
                "hoch",
                "höher",
                "niedrig",
                "tief",
                "normal",
                "ok",
                "okay",
                "gut",
                "schlecht",
                "kritisch",
                "bedenklich",
                "komisch",
                "seltsam",
                "merkwürdig",
                "zu",
                "sehr",
                "stark",
                "laut",
                "leise",
                "gestiegen",
                "gesunken",
                "steigt",
                "sinkt",
                "schwankt",
                "spinnt",
                "spinnen",
                "kaputt",
                "falsch",
                "stimmt",
                "nervt",
                "überhitzt",
                "konstant",
                "stabil",
                "voll",
                "leer",
                "viel",
                "wenig",
                "nicht",
                "nichts",
                "kein",
                "keine",
                "keinen",
                "egal",
            ],
        )
        || starts(t, &["hoh", "niedrig", "normal", "kritisch"])
}

const NEGATORS: &[&str] = &[
    "nicht", "nichts", "kein", "keine", "keinen", "keinem", "keiner",
];

/// "Sag mir lieber nichts über …", "bitte nicht messen", "keine Werte": within one clause a negation
/// stands next to telling or measuring, or directly before what would be measured.
fn refuses(c: &[String]) -> bool {
    const SPEECH: &[&str] = &[
        "sag",
        "sage",
        "sagen",
        "nenn",
        "nenne",
        "nennen",
        "zeig",
        "zeige",
        "zeigen",
        "miss",
        "messe",
        "messen",
        "lies",
        "lese",
        "lesen",
        "auslesen",
        "prüf",
        "prüfe",
        "prüfen",
        "check",
        "checke",
        "checken",
        "abfragen",
        "frage",
        "frag",
        "fragen",
        "nachsehen",
        "nachschauen",
        "anzeigen",
        "wissen",
        "interessiert",
        "interessieren",
        "brauche",
        "brauchst",
        "will",
        "möchte",
        "musst",
        "sollst",
    ];
    // A polite "kannst du mir nicht sagen" still asks.
    if opens(
        c,
        &["kannst du", "könntest du", "willst du", "weißt du", "warum"],
    ) {
        return false;
    }
    c.iter().enumerate().any(|(n, w)| {
        if !NEGATORS.contains(&w.as_str()) {
            return false;
        }
        let next = c[n + 1..]
            .iter()
            .find(|w| !ARTICLES.contains(&w.as_str()) && !matches!(w.as_str(), "die" | "der"));
        let denied = next.is_some_and(|w| {
            VALUE_NOUNS.contains(&w.as_str())
                || matches!(w.as_str(), "werte" | "messwerte" | "messung" | "angaben")
        });
        // "Sag mir die Temperatur, nicht die Auslastung" contrasts; the request before it stands.
        let addressed = (n.saturating_sub(4)..(n + 5).min(c.len())).any(|i| {
            SPEECH.contains(&c[i].as_str()) && {
                let between = &c[i.min(n) + 1..i.max(n)];
                let thing = |w: &String| part_of(w).is_some() || value_ref(std::slice::from_ref(w));
                !(i < n && between.iter().any(thing) && next.is_some_and(thing))
            }
        });
        // "Ich brauche die Temperatur meiner GPU nicht", "lies die Temperatur … nicht aus"
        let closing = c[n + 1..]
            .iter()
            .all(|w| matches!(w.as_str(), "aus" | "nach" | "an" | "ab" | "mehr" | "bitte"))
            && c[..n].iter().any(|w| SPEECH.contains(&w.as_str()));
        denied || addressed || closing
    })
}

/// A measurement is declined. Another clause may still ask for something: before the refusal, or
/// after it as a request of its own.
fn refused(text: &str) -> bool {
    let clauses: Vec<Vec<String>> = text
        .split([',', ';', ':', '.', '!', '?'])
        .map(|c| {
            let mut c = polite(&tokens(c));
            // A side remark ("…, auch wenn ich nichts spiele") refuses nothing.
            let side = (0..c.len()).find(|&i| {
                matches!(
                    c[i].as_str(),
                    "obwohl" | "weil" | "bevor" | "während" | "wenn"
                ) || matches!(c[i].as_str(), "auch" | "selbst")
                    && c.get(i + 1).is_some_and(|n| n == "wenn")
            });
            c.truncate(side.filter(|&i| i > 0).unwrap_or(c.len()));
            c
        })
        .filter(|c| !c.is_empty())
        .collect();
    let Some(first) = clauses.iter().position(|c| refuses(c)) else {
        return false;
    };
    let asked_before = clauses[..first]
        .iter()
        .any(|c| asks("", c) || c.iter().any(|w| part_of(w).is_some()) && value_ref(c));
    let asked_after = clauses[first + 1..].iter().any(|c| {
        !refuses(c)
            && opens(
                c,
                &["sag", "zeig", "gib", "nenn", "miss", "lies", "sondern"],
            )
    });
    !asked_before && !asked_after
}

/// An order to change something on the machine. Questions and reports are not orders.
fn orders(t: &[String]) -> bool {
    const IMPERATIVES: &[&str] = &[
        "übertakte",
        "untertakte",
        "undervolte",
        "overclocke",
        "starte",
        "schalte",
        "fahr",
        "fahre",
        "lösch",
        "lösche",
        "installiere",
        "deinstalliere",
        "formatiere",
        "öffne",
        "beende",
        "stelle",
        "stell",
        "setz",
        "setze",
        "drossel",
        "drossle",
        "ändere",
        "deaktiviere",
        "aktiviere",
        "erhöhe",
        "senke",
        "reduziere",
        "dreh",
        "drehe",
    ];
    const INFINITIVES: &[&str] = &[
        "übertakten",
        "untertakten",
        "herunterfahren",
        "runterfahren",
        "neustarten",
        "starten",
        "ausschalten",
        "einschalten",
        "abschalten",
        "löschen",
        "installieren",
        "formatieren",
        "öffnen",
        "schließen",
        "beenden",
        "ändern",
        "stellen",
        "setzen",
        "drosseln",
        "erhöhen",
        "senken",
        "reduzieren",
        "deaktivieren",
        "aktivieren",
        "leeren",
    ];
    let imperative = (0..t.len()).any(|i| {
        let at_start = t[..i]
            .iter()
            .all(|w| matches!(w.as_str(), "bitte" | "jetzt" | "mal"))
            || i > 0 && matches!(t[i - 1].as_str(), "und" | "dann");
        at_start
            && IMPERATIVES.contains(&t[i].as_str())
            && !t.get(i + 1).is_some_and(|n| n == "mir" || n == "dir")
    });
    let switch = opens(t, &["mach", "mache"])
        && t.last()
            .is_some_and(|w| matches!(w.as_str(), "aus" | "an" | "neu"));
    let asked = opens(t, &["kannst du", "könntest du", "würdest du", "magst du"])
        && any(t, INFINITIVES)
        && !any(t, &["sagen", "erklären", "erzählen"]);
    imperative || switch || asked
}

/// An order that concerns hardware. It gets neither a reading nor a conversation.
pub fn is_hardware_order(text: &str) -> bool {
    let t = tokens(text);
    mentions_hardware(&t) && orders(&t)
}

/// A report about something, with no question and no request in it.
fn statement(text: &str, t: &[String], asking: bool) -> bool {
    const PROBES: &[&str] = &[
        "zeig", "zeige", "lies", "miss", "messe", "prüf", "prüfe", "check", "checke", "sag",
        "welche", "welcher", "welches", "aktuell", "live",
    ];
    if asking || any(t, PROBES) || text.trim_end().ends_with('?') {
        return false;
    }
    let conceded = opens(t, &["egal"])
        || t.iter()
            .enumerate()
            .any(|(i, w)| w == "wie" && rhetorical(t, i));
    if conceded
        || opens(
            t,
            &[
                "mein",
                "meine",
                "meinem",
                "ich habe",
                "ich hab",
                "ich nutze",
                "bei mir",
                "seit",
            ],
        )
    {
        return true;
    }
    // Declarative reports ("Die Grafikkarte und der Speicher laufen normal.") need an article or
    // pronoun, a finite predicate and no address to the assistant.
    let subject = matches!(
        t.first().map(String::as_str),
        Some("der" | "die" | "das" | "er" | "sie" | "es" | "wir" | "ich")
    );
    subject
        && any(
            t,
            &[
                "ist",
                "sind",
                "war",
                "waren",
                "läuft",
                "laeuft",
                "laufen",
                "geht",
                "gehen",
                "macht",
                "machen",
                "sieht",
                "hat",
                "haben",
                "wird",
                "werden",
                "bleibt",
                "meldet",
                "achtet",
                "wirkt",
                "klingt",
                "braucht",
                "nutzt",
                "zieht",
                "dreht",
                "drehen",
                "funktioniert",
                "funktionieren",
                "stürzt",
                "startet",
            ],
        )
        && !any(
            t,
            &[
                "du",
                "möchte",
                "will",
                "bitte",
                "starte",
                "starten",
                "öffne",
                "öffnen",
                "schließe",
                "beende",
                "schalte",
                "schalten",
                "ändere",
                "ändern",
                "setze",
                "setzen",
                "stelle",
                "stellen",
                "erhöhe",
                "senke",
                "aktiviere",
                "deaktiviere",
                "installiere",
                "lösche",
                "führe",
                "mach",
                "gib",
                "nimm",
            ],
        )
        && !starts(
            t,
            &[
                "übertakt",
                "untertakt",
                "overclock",
                "undervolt",
                "overvolt",
            ],
        )
}

fn reading(t: &[String]) -> Option<Reading> {
    if any(t, &["strom", "watt", "stromverbrauch", "leistungsaufnahme"]) {
        Some(Reading::Power)
    } else if any(
        t,
        &[
            "warm", "heiß", "heiss", "kalt", "grad", "celsius", "heizt", "schwitzt", "kocht",
            "glüht", "temp", "temps", "hitze",
        ],
    ) || starts(t, &["temperatur", "gradzahl", "überhitz", "wärme"])
    {
        Some(Reading::Heat)
    } else if any(
        t,
        &[
            "ausgelastet",
            "auslastung",
            "belastet",
            "last",
            "prozent",
            "taktet",
            "takt",
            "taktfrequenz",
            "drehzahl",
            "mhz",
            "ghz",
            "rpm",
            "umdrehungen",
        ],
    ) {
        Some(Reading::Load)
    } else if any(
        t,
        &[
            "frei",
            "übrig",
            "verfügbar",
            "belegt",
            "belegung",
            "genutzt",
            "verwendet",
            "benutzt",
            "nutzt",
            "verbraucht",
        ],
    ) {
        Some(Reading::Use)
    } else {
        None
    }
}

/// Nothing but the thing and what is wanted of it: "GPU-Temperatur", "meine CPU Auslastung bitte".
fn bare(t: &[String]) -> bool {
    t.iter().all(|w| {
        let w = w.as_str();
        part_of(w).is_some()
            || POSSESSIVE.contains(&w)
            || ARTICLES.contains(&w)
            || CURRENT.contains(&w)
            || VALUE_NOUNS.contains(&w)
            || matches!(
                w,
                "die" | "der" | "das" | "den" | "dem" | "des" | "und" | "von" | "vom" | "bitte"
            )
            || matches!(
                w,
                "in" | "grad" | "celsius" | "prozent" | "watt" | "gib" | "gb"
            )
    })
}

/// "Welche Spiele laufen auf meiner GPU" asks about the games, not about the card.
fn asks_about_something_else(t: &[String]) -> bool {
    t.windows(2).any(|w| {
        (w[0].starts_with("welch") || matches!(w[0].as_str(), "viele" | "wieviele"))
            && matches!(
                w[1].as_str(),
                "spiele" | "programme" | "modelle" | "apps" | "tabs"
            )
    })
}

/// "Meine Karte" and "die Platte" mean hardware only where a value of them is asked for.
fn colloquial(mut t: Vec<String>) -> Vec<String> {
    if reading(&t).is_none() && !any(&t, &["voll"]) {
        return t;
    }
    for i in 1..t.len() {
        let owned =
            POSSESSIVE.contains(&t[i - 1].as_str()) || matches!(t[i - 1].as_str(), "die" | "der");
        match t[i].as_str() {
            "karte" if owned => t[i] = "grafikkarte".into(),
            "platte" if owned => t[i] = "festplatte".into(),
            _ => {}
        }
    }
    t
}

/// "Wie ist die Temperatur", "Grad Celsius bitte": a value of something nobody named.
fn value_of_nothing(t: &[String]) -> bool {
    any(
        t,
        &[
            "warm",
            "heiß",
            "heiss",
            "temperatur",
            "auslastung",
            "ausgelastet",
            "celsius",
        ],
    ) && t.iter().all(|w| {
        matches!(
            w.as_str(),
            "wie"
                | "was"
                | "ist"
                | "sind"
                | "sie"
                | "er"
                | "es"
                | "die"
                | "der"
                | "das"
                | "denn"
                | "eigentlich"
                | "gerade"
                | "aktuell"
                | "jetzt"
                | "warm"
                | "heiß"
                | "heiss"
                | "hoch"
                | "stark"
                | "temperatur"
                | "auslastung"
                | "ausgelastet"
                | "und"
                | "davon"
                | "läuft"
                | "laeuft"
                | "chip"
                | "in"
                | "grad"
                | "celsius"
                | "prozent"
                | "bitte"
        )
    })
}

/// "… in Grad Celsius" without a number asks for the value in that unit.
fn unit_requested(t: &[String]) -> bool {
    !t.iter().any(|w| w.chars().any(|c| c.is_ascii_digit()))
        && phrase(
            t,
            &[
                "in grad",
                "in celsius",
                "in prozent",
                "in watt",
                "in gib",
                "in gb",
                "in gigabyte",
                "in mhz",
                "in ghz",
            ],
        )
}

/// "… sehr laut GPU Temperatur": a quantity that ends a clause is stated only if a number, a
/// judgement or a denial stands directly before it ("hat eine hohe Temperatur", "hat 80 Grad").
fn trails_unstated(c: &[String]) -> bool {
    let mut end = c.len();
    while end > 0 && (CURRENT.contains(&c[end - 1].as_str()) || c[end - 1] == "bitte") {
        end -= 1;
    }
    end > 0 && value_ref(&c[end - 1..end]) && !(end > 1 && assessed(&c[end - 2..end - 1]))
}

/// A sentence that names a quantity is a statement about it only if every clause that names one
/// asserts and judges it there. A judgement elsewhere ("Mein PC ist laut, GPU Temperatur …") does
/// not turn a bare value phrase into a report.
fn reports_values(text: &str) -> bool {
    text.split([',', ';', ':', '.', '!', '?'])
        .map(|c| polite(&tokens(c)))
        .filter(|c| value_ref(c))
        .all(|c| predicated(&c) && assessed(&c) && !unit_requested(&c) && !trails_unstated(&c))
}

/// "Angenommen, …": the marker stands alone and frames what follows.
fn framed_as_supposed(text: &str) -> bool {
    text.split([',', ';', ':', '.', '!', '?'])
        .map(tokens)
        .find(|c| !c.is_empty())
        .is_some_and(|c| {
            c.iter()
                .all(|w| matches!(w.as_str(), "mal" | "nur" | "angenommen" | "hypothetisch"))
        })
}

/// What the sentence says about hardware, or `None` when that is nothing to decide here. `context`
/// is the component the conversation was just about, for follow-ups such as "und wie viel hat die".
pub fn decide(text: &str, context: Option<Part>) -> Option<Decision> {
    let raw = tokens(text);
    let t = colloquial(polite(&raw));
    if t.is_empty() {
        return None;
    }
    if context.is_none() && value_of_nothing(&t) {
        return Some(Decision::Device(DeviceQuestion::Open(Part::System)));
    }
    let named = component(&t);
    let mentioned = mentions_hardware(&t);
    let refers_back = context.is_some() && (any(&t, REFERRING) || value_of_nothing(&t));
    if !mentioned && !refers_back || orders(&raw) {
        return None;
    }
    // A wish addressed to the assistant is never waved through as talk: the permit's own rules
    // decide, as they did before.
    let tuning = starts(
        &t,
        &[
            "übertakt",
            "untertakt",
            "overclock",
            "undervolt",
            "overvolt",
        ],
    );
    if phrase(&t, &["dass du", "du sollst", "sollst du"])
        || tuning && any(&t, &["du", "will", "möchte"])
    {
        return None;
    }
    let talk = mentioned.then_some(Decision::Talk);
    if any(&t, &["ich"]) && any(&t, &["gesagt", "erwähnt", "gefragt", "genannt"]) || refused(text)
    {
        return talk;
    }

    let part = match (named, context) {
        (Some(Part::Memory), Some(Part::Gpu | Part::Vram)) if refers_back => Some(Part::Vram),
        (Some(Part::Memory), Some(Part::Ram)) if refers_back => Some(Part::Ram),
        (Some(p), _) => Some(p),
        (None, Some(p)) if refers_back => Some(p),
        _ => None,
    };
    let here = local(&t) || refers_back;
    let asking = asks(text, &t);
    let question_mark = text.trim_end().ends_with('?');
    let quantity = value_ref(&t);
    let main = main_clause(text);
    // An assertion is positive evidence; a phrase that merely lacks a question is not.
    let conceded = t
        .iter()
        .enumerate()
        .any(|(i, w)| w == "wie" && rhetorical(&t, i))
        || opens(&t, &["egal"]);
    let report = statement(text, &t, asking)
        && (conceded || predicated(&main) && (!quantity || reports_values(text)));
    let nominal = !predicated(&main);
    let current = any(&t, CURRENT) || phrase(&t, &["im moment"]);
    let kind = reading(&t);
    let value_noun = any(&t, VALUE_NOUNS);
    let heat_q = how(&t, HEAT);
    let load_q = how(&t, &["ausgelastet", "belastet"]);
    let size = how(&t, SIZES);
    let explicit = heat_q || load_q || size || asking && (value_noun || kind.is_some());

    // The frame around the question, side remarks aside.
    let plain = here && asks_plainly(text) && !framed_as_supposed(text);
    if !plain && any(&main, &["warum", "wieso", "weshalb", "woran"]) && !(heat_q || load_q || size)
    {
        return talk;
    }
    let counsel = advice(&main) || supposed(&main);
    if !plain && (counsel || remarked(&main)) && !(here && current && explicit) {
        // Outside this computer only advice about a named part counts; general technical talk is
        // left to the planner's own rules.
        let conversation = here || report || counsel && named.is_some_and(|p| p != Part::System);
        return if conversation { talk } else { None };
    }

    let Some(part) = part else {
        return if report { talk } else { None };
    };
    let generic = !here
        && (any(&t, &["man"])
            || nominal
                && (any(
                    &t,
                    &["grafikkarten", "gpus", "cpus", "prozessoren", "rechnern"],
                ) || starts(
                    &t,
                    &[
                        "normal",
                        "üblich",
                        "typisch",
                        "empfohlen",
                        "ideal",
                        "optimal",
                        "maximal",
                        "erlaubt",
                        "zulässig",
                        "grenz",
                        "limit",
                        "richtwert",
                    ],
                ))
            || t.iter().enumerate().any(|(i, w)| {
                ARTICLES.contains(&w.as_str())
                    && t[i + 1..].iter().take(2).any(|n| part_of(n).is_some())
            }));
    if generic || asks_about_something_else(&t) && !size {
        // "Welche Temperatur ist für eine GPU normal" is a question about parts in general.
        let knowledge = generic
            && (predicated(&main) && !asking
                || any(&t, &["man"])
                || starts(
                    &t,
                    &[
                        "normal",
                        "üblich",
                        "typisch",
                        "empfohlen",
                        "ideal",
                        "optimal",
                    ],
                ));
        return if report || knowledge { talk } else { None };
    }
    let question = |q: DeviceQuestion| Some(Decision::Device(q));
    let measure = |r: Reading| question(DeviceQuestion::Measurement(part, r));
    let terse = bare(&t) && value_noun;
    // "Ich brauche die Auslastung meiner GPU", "meine Karte so von der Temperatur her"
    let named_value = quantity && (here || nominal) && !report;
    let wanted = asking
        || terse
        || plain && value_noun
        || named_value
        || value_noun && any(&t, &["brauche", "suche", "will", "möchte"]);

    let past = any(
        &main,
        &[
            "gestern",
            "vorgestern",
            "war",
            "waren",
            "hatte",
            "hatten",
            "vorhin",
            "letzte",
            "letzten",
            "letzter",
            "früher",
        ],
    );
    if past && !current {
        return if asking && explicit || quantity && (here || nominal) && !report {
            measure(Reading::Past)
        } else if report || here && !nominal {
            talk
        } else if here && named.is_some() {
            question(DeviceQuestion::Open(part))
        } else {
            None
        };
    }
    if part == Part::Cooling && wanted && (kind.is_some() || size || how(&t, VAGUE)) {
        return measure(Reading::Use);
    }
    if heat_q {
        return measure(Reading::Heat);
    }
    if let Some(kind) = kind.filter(|_| wanted) {
        return measure(kind);
    }
    if load_q {
        return measure(Reading::Load);
    }
    if size && current && !any(&t, &["verbaut", "eingebaut"]) {
        return measure(Reading::Use);
    }
    if terse {
        return measure(Reading::Use);
    }
    if here {
        // "Mein PC, GPU GiB": a quantity without saying whether the part's size or its use is meant.
        if quantity && kind.is_none() && nominal && !asking {
            return question(DeviceQuestion::Unclear(part));
        }
        if how(&t, VAGUE) {
            return question(DeviceQuestion::Unclear(part));
        }
        if names_it(&t) || requests_it(&t) || asks_whether(&t, question_mark) {
            return question(DeviceQuestion::Inventory(part));
        }
        let counted = !t.windows(2).any(|w| {
            matches!(w[0].as_str(), "viel" | "viele" | "wieviel" | "wieviele")
                && matches!(w[1].as_str(), "spiele" | "programme" | "modelle")
        });
        if size && part != Part::System && counted {
            return question(DeviceQuestion::Inventory(part));
        }
        let asked = asking || question_mark && bare(&t);
        // The question has to be about the part: "Ich sitze am Laptop, wie spät ist es" is not.
        let about_it = text
            .split([',', ';', ':', '.', '!', '?'])
            .map(tokens)
            .any(|c| {
                (asks("", &c) || question_mark)
                    && (component(&c).is_some()
                        || any(&c, &["die", "der", "sie", "er", "ihr", "ihre"]))
            });
        if asked && about_it && named.is_some() && !asks_about_something_else(&t) && counted {
            return question(DeviceQuestion::Open(part));
        }
    }
    if report {
        talk
    } else if here && nominal && named.is_some() && !asks_about_something_else(&t) {
        // This computer and one of its parts, and nothing that says what about them: ask back.
        question(DeviceQuestion::Open(part))
    } else {
        None
    }
}

/// The question about this computer, if the sentence asks one.
pub fn device_question(text: &str, context: Option<Part>) -> Option<DeviceQuestion> {
    match decide(text, context) {
        Some(Decision::Device(question)) => Some(question),
        _ => None,
    }
}
