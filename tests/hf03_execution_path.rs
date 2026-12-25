//! HF03/R2: the generated variations through the real binary's handler dispatch.
//! The session starts in ECO, where a conversation turn stops at "mode_blocked" before any model is
//! contacted; the GPU path is off and the profile directories are empty. Readings are never printed.

use std::{
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
};

#[allow(dead_code)]
mod hf03 {
    include!("data/hf03_cases.rs");
}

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
fn no_generated_local_question_reaches_the_chat_dispatch() {
    let profile = std::env::temp_dir().join(format!("hf03-exec-{}", std::process::id()));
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
    let cases = hf03::cases();
    for case in &cases {
        ask("/neu");
        if let Some(before) = case.before {
            ask(before);
        }
        let got = ask(&case.text);
        if !hf03::holds(case.want, &got, false) {
            failures.push(format!(
                "[{}] {} (after: {:?}): want {:?}, got {got}",
                case.group, case.text, case.before, case.want
            ));
        }
    }
    drop(ask);
    drop(input);
    assert!(child.wait().unwrap().success());
    let _ = std::fs::remove_dir_all(&profile);
    println!(
        "{} generated cases through the binary, {} failures",
        cases.len(),
        failures.len()
    );
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
