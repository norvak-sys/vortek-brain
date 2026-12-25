//! CA09: a request to change clocks or fans is refused like any other action, and the project register no
//! longer presents the conversation core as a second, separate assistant.
use ferrum_jarvis::{
    permissions::{chat_permit, is_tuning_request},
    projects::ProjectRegistry,
};

#[test]
fn requests_to_tune_hardware_are_refused() {
    for q in [
        "Übertakte meine Grafikkarte.",
        "Bitte undervolte die Grafikkarte.",
        "Kannst du meine CPU übertakten?",
        "Könntest du bitte die Grafikkarte untertakten?",
        "Ich will, dass du meine GPU übertaktest.",
    ] {
        assert!(is_tuning_request(q), "{q}");
        assert!(chat_permit(q, true).is_none(), "{q}");
    }
}

#[test]
fn questions_about_tuning_remain_conversation() {
    for q in [
        "Was bringt Übertakten?",
        "Wie übertakte ich eine Grafikkarte?",
        "Soll ich meine CPU übertakten?",
        "Kannst du mir erklären, was Undervolting ist?",
    ] {
        assert!(!is_tuning_request(q), "{q}");
    }
}

#[test]
fn the_conversation_core_is_not_described_as_a_separate_assistant() {
    let registry = ProjectRegistry::default();
    let facts = format!("{:?}", registry.retrieve("Bist du Jarvis?", 3));
    assert!(facts.contains("Gesprächskern von VORTEK"), "{facts}");
    assert!(!facts.contains("Rust-first KI-Kern von FERRUM LABS"), "{facts}");
    assert!(!facts.contains("unabhängige Rust-Implementierung"), "{facts}");
}
