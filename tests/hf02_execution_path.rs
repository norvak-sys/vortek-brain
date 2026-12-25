//! HF02/R2: the same case table through the real binary and its stdio protocol.
//! The session starts in ECO, where a conversation turn stops at "mode_blocked" before any model is
//! contacted; the GPU path is switched off and the profile directories point to an empty folder.
//! A live route reads the Core export if this machine has one, or says that it cannot. Readings are
//! never printed.

use std::{
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
};

const CASES: &str = include_str!("data/hf02_routing.tsv");

/// Errors the telemetry bridge can end a live turn with.
const NO_READING: &[&str] = &[
    "unavailable",
    "export_disabled",
    "expired",
    "bad_binding",
    "pairing_changed",
    "stale_seq",
    "bad_signature",
    "clock_fault",
];

fn route(event: &str, data: &serde_json::Value) -> String {
    if event == "error" {
        let code = data["code"].as_str().unwrap_or_default();
        return match code {
            "mode_blocked" => "chat".into(),
            "denied" => "denied".into(),
            "memory_unavailable" => "recall".into(),
            c if NO_READING.contains(&c) => "live".into(),
            other => format!("error:{other}"),
        };
    }
    match data["kind"].as_str().unwrap_or_default() {
        "clarification" => "clarify".into(),
        "knowledge" => format!("known:{}", data["source"].as_str().unwrap_or_default()),
        "deterministic" | "local_focus" if data["source"]["source"] == "Ferrum Core" => {
            "live".into()
        }
        other => format!("done:{other}"),
    }
}

#[test]
fn every_case_ends_on_the_expected_execution_path() {
    let profile = std::env::temp_dir().join(format!("hf02-exec-{}", std::process::id()));
    std::fs::create_dir_all(&profile).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_ferrum-jarvis"))
        .arg("--evolution")
        .env("LOCALAPPDATA", &profile)
        .env("APPDATA", &profile)
        .env("USERPROFILE", &profile)
        .env("FERRUM_GPU_ENABLED", "0")
        .env("FERRUM_OLLAMA_PORT", "1025")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut id = 0;
    let mut ask = |text: &str| {
        id += 1;
        let request = serde_json::json!({"op":"ask","id":id,"text":text});
        writeln!(input, "{request}").unwrap();
        input.flush().unwrap();
        loop {
            let line = output.next().expect("session ended").unwrap();
            let message: serde_json::Value = serde_json::from_str(&line).unwrap();
            let event = message["event"].as_str().unwrap_or_default().to_owned();
            if message["id"] == id && (event == "done" || event == "error")
                || message["id"] == 0 && event == "error"
            {
                return route(&event, &message["data"]);
            }
        }
    };
    let mut failures = vec![];
    let mut count = 0;
    for line in CASES
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
    {
        let [category, expected, before, q] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("bad row: {line}");
        };
        count += 1;
        ask("/neu");
        if before != "-" {
            ask(before);
        }
        let got = ask(q);
        let wanted = match expected.split(':').next().unwrap() {
            kind @ ("live" | "recall") => kind,
            _ => expected,
        };
        if got != wanted {
            failures.push(format!(
                "[{category}] {q} (after: {before}): expected {wanted}, got {got}"
            ));
        }
    }
    drop(ask);
    drop(input);
    assert!(child.wait().unwrap().success());
    let _ = std::fs::remove_dir_all(&profile);
    println!(
        "{count} cases through the binary, {} failures",
        failures.len()
    );
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
