//! E04 convergence checks for the local JARVIS brain:
//! speech vs. display text separation for project knowledge (E04 report facts)
//! and no hardcoded E03A spoken phrasing.

use serde_json::{json, Value};
use std::{
    io::Write,
    process::{Command, Stdio},
};

fn run_session(local_app_data: &std::path::Path, extra_env: &[(&str, &str)], requests: &[Value]) -> Vec<Value> {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_ferrum-jarvis"));
    cmd.arg("--evolution");
    cmd.env("FERRUM_BRAIN_LAB", "3");
    cmd.env("LOCALAPPDATA", local_app_data);
    for (k, v) in extra_env {
        cmd.env(k, v);
    }
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn ferrum-jarvis");
    {
        let mut stdin = child.stdin.take().unwrap();
        for req in requests {
            writeln!(stdin, "{req}").unwrap();
        }
    }
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "ferrum-jarvis exited with {:?}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

fn terminal(events: &[Value], id: u32) -> &Value {
    events
        .iter()
        .find(|e| e["id"] == id && matches!(e["event"].as_str(), Some("done" | "error")))
        .unwrap_or_else(|| panic!("missing terminal event for id {id}: {events:?}"))
}

fn text_for(events: &[Value], id: u32) -> String {
    events
        .iter()
        .filter(|e| e["id"] == id && e["event"] == "delta")
        .filter_map(|e| e["data"]["text"].as_str())
        .collect()
}

#[test]
fn e04_project_knowledge_keeps_speech_and_display_separate() {
    let root = std::env::temp_dir().join(format!(
        "ferrum-e04-convergence-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let knowledge = json!({
        "project": "Wir arbeiten an FERRUM Evolution in Phase E04: Intelligenz, Stimme und Oberflaeche sind vereint.",
        "history": "E03A brachte adaptives Routing.",
        "architecture": "Rust, Gateway, Voice Engine.",
        "tasks": "Offen ist die persoenliche Abnahme.",
        "airflow": "FERRUM Airflow ist unser Kuehlungsprojekt.",
        "reviewed": "2026-12-16",
        "stale": false
    })
    .to_string();
    let reqs = vec![
        json!({"id": 1, "op": "mode", "mode": "HYBRID"}),
        json!({"id": 2, "op": "ask", "text": "Woran arbeiten wir momentan?", "voice": true}),
        json!({"id": 3, "op": "ask", "text": "Woran arbeiten wir momentan?"}),
    ];
    let events = run_session(
        &root,
        &[
            ("E03A_KNOWLEDGE", knowledge.as_str()),
            ("E04_KNOWLEDGE", knowledge.as_str()),
            ("E03A_REVISION", "abc1234"),
            ("E04_REVISION", "abc1234"),
        ],
        &reqs,
    );

    // Spoken channel: delta = speech; displayText keeps the evidence including git revision.
    let voice_done = &terminal(&events, 2)["data"];
    assert_eq!(voice_done["kind"], "knowledge");
    let display = voice_done["displayText"].as_str().unwrap();
    let speech = voice_done["speech"].as_str().unwrap();
    let voice_delta = text_for(&events, 2);
    assert!(display.contains("E04"), "displayText: {display}");
    assert!(display.contains("Lokaler Git-Stand abc1234."), "displayText: {display}");
    assert!(speech.contains("E04"), "speech: {speech}");
    assert!(!speech.contains("Lokaler Git-Stand"), "speech must stay clean: {speech}");
    assert!(!speech.contains("In E03A erweitern wir"), "stale E03A hardcode leaked: {speech}");
    assert_eq!(voice_delta, speech, "voice delta must equal speech, not displayText");

    // Text channel: delta = full displayText including evidence and git revision.
    let text_done = &terminal(&events, 3)["data"];
    let text_display = text_done["displayText"].as_str().unwrap();
    let text_speech = text_done["speech"].as_str().unwrap();
    let text_delta = text_for(&events, 3);
    assert_eq!(text_delta, text_display);
    assert!(text_display.contains("E04"));
    assert!(text_display.contains("Lokaler Git-Stand abc1234."));
    assert_eq!(text_speech, text_display.split(" Lokaler Git-Stand").next().unwrap());
    assert!(!text_speech.contains("In E03A erweitern wir"));

    let _ = std::fs::remove_dir_all(&root);
}
