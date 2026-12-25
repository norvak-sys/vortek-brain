// HF03/R2: systematically generated variations. Included by the planner/permit test and by the
// binary test, so both judge the same sentences.

/// Where a generated sentence has to end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want {
    /// Exactly this live reading.
    Live(&'static str),
    /// The stored hardware fact.
    Recall,
    /// Asks back.
    Clarify,
    /// The fixed "no reading for that" answer.
    Unavailable,
    /// Recognised as local: any of the above or a refusal by the permit, never conversation.
    NotChat,
    /// Conversation: no reading, no stored fact.
    Talk,
    /// A refused measurement: whatever happens, nothing is read.
    Unread,
}

pub struct Case {
    pub group: &'static str,
    pub before: Option<&'static str>,
    pub text: String,
    pub want: Want,
}

/// (word, possessive form, genitive form, temperature intent, load intent)
const CHIPS: &[(&str, &str, &str, &str, &str)] = &[
    ("GPU", "meine GPU", "meiner GPU", "GpuTemp", "Gpu"),
    (
        "Grafikkarte",
        "meine Grafikkarte",
        "meiner Grafikkarte",
        "GpuTemp",
        "Gpu",
    ),
    ("CPU", "meine CPU", "meiner CPU", "CpuTemp", "Cpu"),
    (
        "Prozessor",
        "mein Prozessor",
        "meines Prozessors",
        "CpuTemp",
        "Cpu",
    ),
];

pub fn cases() -> Vec<Case> {
    let mut out = vec![];
    let mut add = |group, text: String, want| {
        out.push(Case {
            group,
            before: None,
            text,
            want,
        })
    };
    for &(chip, mine, of_mine, temp, load) in CHIPS {
        // Nominal phrases: no question word, no verb. Reference and quantity in either order.
        for (quantity, unit, intent) in [
            ("Temperatur", "in Grad Celsius", temp),
            ("Temperatur", "in Grad", temp),
            ("Temperatur", "in °C", temp),
            ("Temperatur", "", temp),
            ("Auslastung", "in Prozent", load),
            ("Auslastung", "in %", load),
            ("Auslastung", "", load),
        ] {
            let want = Want::Live(intent);
            for text in [
                format!("Mein PC, {chip} {quantity} {unit}"),
                format!("{quantity} {unit} {of_mine}"),
                format!("{mine} {quantity} {unit}"),
                format!("{chip} {quantity} {unit} mein Rechner"),
                format!("in meinem Rechner {chip} {quantity} {unit}"),
                format!("{chip} {quantity} {unit} bei mir"),
                format!("{mine} und die {quantity} {unit}"),
                format!("{chip} {quantity} {unit}"),
            ] {
                let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
                add("nominal", format!("{text}?"), want);
                add("nominal", format!("Jarvis, {text}."), want);
                add("nominal", text, want);
            }
        }
        // The same quantity named only by its unit.
        for (unit, intent) in [("Grad Celsius", temp), ("Grad", temp), ("Prozent", load)] {
            add("unit", format!("{mine} {unit}"), Want::Live(intent));
            add(
                "unit",
                format!("Mein PC, {chip} in {unit}"),
                Want::Live(intent),
            );
        }
        for tail in [
            "Watt",
            "in Watt",
            "Leistungsaufnahme",
            "Stromverbrauch in Watt",
        ] {
            add(
                "power",
                format!("Mein PC, {chip} {tail}"),
                Want::Unavailable,
            );
            add("power", format!("{mine} {tail}"), Want::Unavailable);
        }
        // A size without saying what is wanted: inventory or use, so it has to stay local.
        for tail in ["GiB", "in GB", "Gigabyte", "Wert", "Messwert", "Sensorwert"] {
            add("unclear", format!("Mein PC, {chip} {tail}"), Want::NotChat);
            add("unclear", format!("{mine} {tail}"), Want::NotChat);
        }
        // Question words and verbs removed one by one.
        for text in [
            format!("wie warm ist {mine}"),
            format!("warm ist {mine}"),
            format!("{mine} wie warm"),
            format!("{mine} warm"),
            format!("{mine} heiß"),
            format!("{mine} heiß gerade"),
            format!("wie heiß {mine} gerade"),
        ] {
            add("stripped", text, Want::NotChat);
        }
        // Past values are not recorded, asked in nominal form or not.
        add(
            "past",
            format!("{mine} Temperatur gestern"),
            Want::Unavailable,
        );
        add(
            "past",
            format!("Temperatur {of_mine} vorhin"),
            Want::Unavailable,
        );
        // Refused measurements.
        for text in [
            format!("Sag mir nichts über die Temperatur {of_mine}"),
            format!("Sag mir lieber nichts über die Temperatur {of_mine}"),
            format!("Sag mir nicht die Temperatur {of_mine}"),
            format!("Miss nicht die Temperatur {of_mine}"),
            format!("Bitte nicht die Temperatur {of_mine} messen"),
            format!("Keine Temperatur {of_mine} messen"),
            format!("Ich will keine Werte von {mine}"),
            format!("Ich brauche die Temperatur {of_mine} nicht"),
            format!("Zeig mir nicht wie warm {mine} ist"),
            format!("Lies die Temperatur {of_mine} nicht aus"),
            format!("Sag mir nicht, wie warm {mine} ist"),
        ] {
            add("negation", text, Want::Unread);
        }
        // Real hypotheticals.
        for text in [
            format!("Angenommen {mine} hätte 90 Grad, was passiert dann"),
            format!("Falls {mine} 90 Grad erreicht, was passiert dann"),
            format!("Wenn {mine} 95 Grad hätte wäre das schlimm"),
            format!("Was wäre wenn {mine} 100 Prozent Auslastung hätte"),
            format!("Angenommen {chip} Temperatur 90 Grad"),
            format!("Wie warm darf {mine} werden"),
        ] {
            add("hypothetical", text, Want::Talk);
        }
        // Advice, explanations and statements stay conversation.
        for text in [
            format!("Welche Temperatur ist für eine {chip} normal"),
            format!("Erkläre mir die Temperatur einer {chip}"),
            format!("Tipps zur Temperatur {of_mine}"),
            format!("{mine} hat 80 Grad"),
            format!("{mine} Temperatur ist zu hoch"),
            format!("Die {chip} Temperatur ist beim Rendern hoch"),
        ] {
            add("talk", text, Want::Talk);
        }
    }
    // A courtesy, a remark or a judgement elsewhere in the sentence restricts nothing.
    for &(chip, mine, _, temp, _) in CHIPS {
        for (before, after) in [
            ("", " falls möglich"),
            ("", ", falls möglich"),
            ("", " wenn möglich"),
            ("", " wenn du kannst"),
            ("", ", das wäre super"),
            ("", ", nicht schätzen"),
            ("", " und nicht mehr"),
            ("Mein PC ist sehr laut, ", ""),
            ("Mein PC ist sehr laut ", ""),
            ("Mein PC, der sehr laut ist, ", ""),
            ("Mein Rechner läuft heiß, ", ""),
            ("Nicht lange reden, ", ""),
        ] {
            let core = if before.is_empty() {
                format!("Mein PC, {chip} Temperatur in Grad Celsius")
            } else {
                format!("{chip} Temperatur in Grad Celsius")
            };
            add(
                "restricted",
                format!("{before}{core}{after}"),
                Want::Live(temp),
            );
        }
        // No punctuation: a complaint runs straight into a bare value phrase.
        for text in [
            format!("Mein PC ist sehr laut {chip} Temperatur"),
            format!("Mein Rechner läuft heiß {chip} Temperatur bitte"),
            format!("Mein PC ist sehr laut {chip} Temperatur gerade"),
        ] {
            add("run_on", text, Want::Live(temp));
        }
        // A value that is stated, last in the sentence, stays a statement.
        add(
            "conversation",
            format!("{mine} hat eine hohe Temperatur"),
            Want::Talk,
        );
        add(
            "hypothetical",
            format!("Angenommen, {mine} Temperatur in Grad Celsius"),
            Want::Unread,
        );
    }
    // Inventory in nominal form.
    for text in [
        "Mein PC, welche Grafikkarte",
        "Grafikkarte Modell meines PCs sag",
        "mein Rechner was für ein Prozessor",
    ] {
        add("inventory", text.into(), Want::Recall);
    }
    for text in [
        "Mein PC, GPU",
        "Mein Rechner Prozessor",
        "meine Grafikkarte",
        "GPU in meinem Rechner",
        "Prozessor meines PCs",
        "mein PC Arbeitsspeicher",
        "Mein PC und die Lüfter",
    ] {
        add("bare_reference", text.into(), Want::NotChat);
    }
    // No component named at all.
    for text in [
        "Temperatur in Grad Celsius",
        "Grad Celsius bitte",
        "Auslastung in Prozent",
    ] {
        add("no_component", text.into(), Want::Clarify);
    }
    // Synonyms of a quantity, in nominal form.
    for tail in [
        "Temp",
        "Temps",
        "Hitze",
        "Wärme",
        "Belegung",
        "Takt in GHz",
        "Drehzahl RPM",
    ] {
        add(
            "synonym_quantity",
            format!("Mein PC, GPU {tail}"),
            Want::NotChat,
        );
        add(
            "synonym_quantity",
            format!("{tail} CPU mein Laptop"),
            Want::NotChat,
        );
    }
    // A verb-less local sentence in the past is asked back as well.
    add(
        "past_nominal",
        "Mein PC gestern so laut".into(),
        Want::NotChat,
    );
    // A value of something nobody named.
    for text in ["Wie heiß läuft der Chip", "Wie warm ist der Chip"] {
        add("no_component", text.into(), Want::Clarify);
    }
    // Ordinary conversation stays possible.
    for text in [
        "Mein PC ruckelt beim Spielen",
        "Mein Rechner fiept seit gestern",
        "Meine Grafikkarte macht Geräusche",
        "Ich habe einen neuen Laptop gekauft",
        "Mein neuer Rechner ist endlich da",
        "Eine hohe GPU Temperatur verkürzt die Lebensdauer",
        "Der Takt einer CPU ist wichtig",
    ] {
        add("conversation", text.into(), Want::Talk);
    }
    // Follow-ups: pronouns, possessives and bare quantities after a question about a component.
    for (before, temp, load) in [
        ("Wie warm ist meine GPU", "GpuTemp", "Gpu"),
        ("Wie warm ist meine CPU", "CpuTemp", "Cpu"),
    ] {
        for (text, intent) in [
            ("und seine Temperatur in Grad Celsius", temp),
            ("ihre Temperatur in Grad", temp),
            ("Temperatur in Grad Celsius", temp),
            ("und die Auslastung in Prozent", load),
            ("davon die Auslastung", load),
        ] {
            out.push(Case {
                group: "followup",
                before: Some(before),
                text: text.into(),
                want: Want::Live(intent),
            });
        }
    }
    out
}

/// `route` is what the planner or the binary did: "live:<Intent>", "live", "recall…", "clarify",
/// "known:…", "chat" or "denied".
pub fn holds(want: Want, route: &str, exact_live: bool) -> bool {
    let kind = route.split(':').next().unwrap_or_default();
    match want {
        Want::Live(intent) if exact_live => route == format!("live:{intent}"),
        Want::Live(_) => kind == "live",
        Want::Recall => kind == "recall",
        Want::Clarify => kind == "clarify",
        Want::Unavailable => route == "known:unavailable_reading",
        Want::NotChat => kind != "chat",
        Want::Talk => kind == "chat",
        Want::Unread => kind != "live" && kind != "recall",
    }
}
