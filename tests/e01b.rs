use serde_json::Value;
use std::{
    io::Write,
    process::{Command, Stdio},
};
fn ask(input: &str, live: bool) -> Vec<Value> {
    let mut c = Command::new(env!("CARGO_BIN_EXE_ferrum-jarvis"));
    if !live {
        c.env("LOCALAPPDATA", "not-absolute");
    }
    let mut p = c
        .arg("--evolution")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    p.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    let o = p.wait_with_output().unwrap();
    assert!(o.status.success());
    String::from_utf8(o.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}
const VECTORS: &str = include_str!("../fixtures/e01b.jsonl");
fn end(rows: &[Value], id: u32) -> &Value {
    let ends: Vec<_> = rows
        .iter()
        .filter(|r| r["id"] == id && matches!(r["event"].as_str(), Some("done" | "error")))
        .collect();
    assert_eq!(ends.len(), 1);
    &ends[0]["data"]
}
#[test]
fn unavailable_is_not_mock() {
    let rows = ask(VECTORS, false);
    assert_eq!(end(&rows, 1)["mode"], "ECO");
    assert_eq!(end(&rows, 2)["registry"].as_array().unwrap().len(), 7);
    for id in 3..=9 {
        assert_eq!(end(&rows, id)["code"], "bad_binding");
        assert!(!rows.iter().any(|r| r["id"] == id && r["event"] == "delta"))
    }
    for (id, code) in [
        (12, "denied"),
        (13, "mode_blocked"),
        (14, "privacy_denied"),
        (15, "not_active"),
        (18, "mode_blocked"),
    ] {
        assert_eq!(end(&rows, id)["code"], code)
    }
    assert_eq!(end(&rows, 16)["mode"], "GAMING");
    assert_eq!(end(&rows, 19)["mode"], "ECO");
}
#[test]
fn invalid_requests_are_isolated() {
    let input = format!(
        "{}\n{}\n",
        "x".repeat(4098),
        r#"{"op":"status","id":1,"extra":false}
{"op":"ask","id":2,"text":"wie geht es master und starte cmd"}
{"op":"status","id":2}
{"op":"status","id":3,"id":4}
{"op":"exec","id":4}
{"op":"status","id":5}"#
    );
    let r = ask(&input, false);
    assert_eq!(
        r.iter()
            .filter(|m| m["id"] == 0 && m["event"] == "error")
            .count(),
        5
    );
    assert_eq!(end(&r, 2)["code"], "denied");
    assert_eq!(end(&r, 5)["state"], "ready");
}
#[test]
#[ignore = "explicit local read-only RC2 installation test"]
fn paired_installation() {
    let rows = ask(VECTORS, true);
    let t = end(&rows, 3);
    assert_eq!(t["values"].as_object().unwrap().len(), 16);
    assert_eq!(t["source"]["cached"], false);
    for id in 4..=9 {
        assert_eq!(end(&rows, id)["source"]["trust"], "J04SIG2");
        assert_eq!(end(&rows, id)["source"]["cached"], true);
        assert!(rows.iter().any(|r| r["id"] == id && r["event"] == "delta"))
    }
    assert!(rows.iter().any(|r| r["id"] == 7
        && r["data"]["text"]
            .as_str()
            .unwrap()
            .contains("nicht beurteilen")));
}
