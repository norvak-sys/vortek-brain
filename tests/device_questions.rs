//! HF01/R2: a question about this computer is recognised by what it asks, wherever the question word
//! stands and with or without punctuation. The matrix combines components, sentence forms and
//! transcribed spellings; general talk and advice stay conversation.
use ferrum_jarvis::{
    inquiry::{device_question, DeviceQuestion, Part, Reading},
    permissions::{chat_permit, is_hardware_talk},
};

fn spoken(text: &str) -> Vec<String> {
    let mut chars = text.chars();
    let upper: String = chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default();
    vec![text.to_owned(), format!("{upper}."), format!("{upper}?")]
}

fn assert_local(text: &str, expected: DeviceQuestion) {
    for q in spoken(text) {
        assert_eq!(device_question(&q, None), Some(expected), "{q}");
        assert!(!is_hardware_talk(&q), "talk: {q}");
        assert!(chat_permit(&q, true).is_none(), "chat: {q}");
    }
}

#[test]
fn sizes_in_every_word_order() {
    let frames = [
        "mein pc hat wie viel {}",
        "mein rechner hat wieviel {}",
        "wie viel {} hat mein computer",
        "sag mir wie viel {} ich habe",
        "ich möchte wissen wie viel {} in meinem rechner steckt",
        "weißt du wie viel {} mein laptop hat",
        "bei mir sind wie viel {} verbaut",
        "ich habe wie viel {}",
        "der rechner hat wie viel {}",
        "in meinem pc sind wie viele gb {} drin",
        "jarvis mein notebook hat wie viel {}",
    ];
    for (word, part) in [
        ("vram", Part::Vram),
        ("v ram", Part::Vram),
        ("grafikspeicher", Part::Vram),
        ("ram", Part::Ram),
        ("arbeitsspeicher", Part::Ram),
        ("arbeits speicher", Part::Ram),
    ] {
        for frame in frames {
            assert_local(&frame.replace("{}", word), DeviceQuestion::Inventory(part));
        }
    }
}

#[test]
fn names_and_models_in_every_word_order() {
    let frames = [
        "meine {} ist welche",
        "mein pc hat welche {}",
        "welche {} steckt in meinem rechner",
        "ich habe was für eine {}",
        "nenn mir meine {}",
        "sag mir welche {} ich habe",
        "wie heißt meine {}",
        "ich möchte wissen was für eine {} ich habe",
    ];
    for (word, part) in [
        ("grafikkarte", Part::Gpu),
        ("grafik karte", Part::Gpu),
        ("gpu", Part::Gpu),
        ("g p u", Part::Gpu),
        ("cpu", Part::Cpu),
        ("prozessor", Part::Cpu),
        ("mainboard", Part::Board),
    ] {
        for frame in frames {
            assert_local(&frame.replace("{}", word), DeviceQuestion::Inventory(part));
        }
    }
}

#[test]
fn current_values_are_measurements_never_conversation() {
    for (text, part, reading) in [
        ("meine gpu ist wie warm", Part::Gpu, Reading::Heat),
        ("mein rechner ist wie heiß", Part::System, Reading::Heat),
        ("bei mir ist die cpu wie heiß", Part::Cpu, Reading::Heat),
        ("mein pc hat wie viel vram frei", Part::Vram, Reading::Use),
        ("ich habe wie viel ram belegt", Part::Ram, Reading::Use),
        ("die grafikkarte ist wie stark ausgelastet", Part::Gpu, Reading::Load),
        ("sag mir wie ausgelastet mein prozessor ist", Part::Cpu, Reading::Load),
        ("mein pc ist gerade wie stark ausgelastet", Part::System, Reading::Load),
        ("mein pc nutzt wie viel ram", Part::Ram, Reading::Use),
        ("die temperatur meiner grafikkarte ist wie hoch", Part::Gpu, Reading::Heat),
    ] {
        assert_local(text, DeviceQuestion::Measurement(part, reading));
    }
}

#[test]
fn unspecified_memory_and_whole_computer_stay_open() {
    for (text, part) in [
        ("mein pc hat wie viel speicher", Part::Memory),
        ("wie viel speicher habe ich", Part::Memory),
        ("was steckt in meinem rechner", Part::System),
        ("welche hardware habe ich", Part::System),
    ] {
        assert_local(text, DeviceQuestion::Inventory(part));
    }
}

#[test]
fn a_question_that_could_mean_either_is_asked_back_not_guessed() {
    for (text, part) in [
        ("mein prozessor ist wie schnell", Part::Cpu),
        ("wie stark ist meine grafikkarte eigentlich", Part::Gpu),
        ("mein rechner ist wie laut", Part::System),
    ] {
        assert_local(text, DeviceQuestion::Unclear(part));
    }
    // Fans are no component here; the sentence must still not count as a statement.
    assert!(!is_hardware_talk("mein lüfter dreht wie schnell"));
}

#[test]
fn follow_ups_use_the_component_just_talked_about() {
    for (text, context, expected) in [
        ("und wie viel speicher hat die", Part::Gpu, DeviceQuestion::Inventory(Part::Vram)),
        ("die hat wie viel speicher", Part::Gpu, DeviceQuestion::Inventory(Part::Vram)),
        ("und wie viele kerne hat der", Part::Cpu, DeviceQuestion::Inventory(Part::Cpu)),
        ("davon sind wie viel frei", Part::Ram, DeviceQuestion::Measurement(Part::Ram, Reading::Use)),
    ] {
        assert_eq!(device_question(text, Some(context)), Some(expected), "{text}");
    }
    assert_eq!(device_question("und wie viel hat die", None), None);
}

#[test]
fn general_talk_advice_and_statements_are_not_questions_about_this_device() {
    for text in [
        "wie viel vram braucht ein 8b modell",
        "wie viel ram braucht man zum spielen",
        "wie viel vram hat eine rtx 4090",
        "erkläre mir wie viel vram ein modell braucht",
        "welche grafikkarte passt zu meinem rechner",
        "welche cpu soll ich kaufen",
        "was ist vram",
        "was ist der unterschied zwischen ram und vram",
        "meine grafikkarte ist laut",
        "meine grafikkarte ist heiß",
        "ich habe eine nvidia rtx 3080",
        "mein rechner ist so laut wie nie",
        "egal wie viel ich aufräume mein pc bleibt langsam",
        "warum ist meine gpu so warm",
        "welche spiele laufen auf meiner gpu",
        "sag mir einen witz über meine grafikkarte",
        "die grafikkarte und der speicher laufen normal",
    ] {
        for q in spoken(text) {
            assert_eq!(device_question(&q, None), None, "{q}");
        }
    }
    for text in [
        "Meine Grafikkarte ist laut.",
        "Ich habe eine NVIDIA RTX 3080.",
        "Mein Rechner ist so laut wie nie.",
        "Meine Grafikkarte ist heiß.",
    ] {
        assert!(chat_permit(text, true).is_some(), "{text}");
    }
}

#[test]
fn actions_need_authorisation_and_are_refused_here() {
    for text in [
        "übertakte meine grafikkarte",
        "starte meinen rechner neu",
        "schalte meinen pc aus",
        "fahr meinen rechner herunter",
        "lösch die dateien auf meinem pc",
        "kannst du meine gpu übertakten",
    ] {
        for q in spoken(text) {
            assert_eq!(device_question(&q, None), None, "{q}");
            assert!(chat_permit(&q, true).is_none(), "{q}");
        }
    }
}
