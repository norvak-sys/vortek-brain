use serde_json::{json, Value};
use std::{
    io::Write,
    process::{Command, Stdio},
};
#[test]
fn memory_requires_local_opt_in_confirmation_and_survives_restart() {
    let root = std::env::temp_dir().join(format!(
        "ferrum-brain-lab-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    let run = |edit: bool, questions: &[&str]| {
        let mut p = Command::new(env!("CARGO_BIN_EXE_ferrum-jarvis"))
            .args(["--evolution", "--personal"])
            .env("LOCALAPPDATA", &root)
            .env("FERRUM_BRAIN_LAB", "2")
            .env("FERRUM_BRAIN_MEMORY_WRITE", if edit { "1" } else { "0" })
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = p.stdin.take().unwrap();
        for (i, q) in questions.iter().enumerate() {
            writeln!(input, "{}", json!({"id":i+1,"op":"ask","text":q})).unwrap();
        }
        drop(input);
        let out = p.wait_with_output().unwrap();
        assert!(out.status.success());
        String::from_utf8(out.stdout)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .collect::<Vec<_>>()
    };
    let propose = "/merken profil.name Testperson";
    let confirm = "/bestätigen profil.name";
    assert_eq!(run(false, &[propose])[0]["data"]["code"], "privacy_denied");
    let r = run(true, &[propose, "/neu", confirm, "Wie heiße ich?"]);
    assert!(!r.iter().any(|e| e["id"] == 4
        && e["data"]["text"]
            .as_str()
            .unwrap_or("")
            .contains("Testperson")));
    run(true, &[propose, confirm]);
    let db = std::fs::read(root.join("FERRUM LABS/Jarvis-AI03D/memory.dpapi")).unwrap();
    assert!(!String::from_utf8_lossy(&db).contains("Testperson"));
    let r = run(false, &["Wie heiße ich?"]);
    assert_eq!(r[0]["data"]["text"], "Ich nenne dich Testperson.");
    assert_eq!(r[1]["data"]["kind"], "personal");
    std::fs::remove_dir_all(root).unwrap();
}
