use std::{
    io::Write,
    process::{Command, Stdio},
};
#[test]
fn cli_rejects_external_sources_and_extra_arguments() {
    for args in [
        vec!["../any.json"],
        vec!["normal", "gpu"],
        vec!["https://example.invalid"],
        vec!["local"],
        vec!["cloud"],
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_ferrum-jarvis"))
            .args(args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
    }
}
#[test]
fn bounded_lines_and_explicit_mock_label() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_ferrum-jarvis"))
        .arg("normal")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    input.write_all(&vec![b'a'; 4096]).unwrap();
    input
        .write_all(b"GPU\n\xff\nRAM; echo test\nGPU\r\n/ende\nRAM\n")
        .unwrap();
    drop(input);
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    let rows: Vec<_> = text.lines().collect();
    assert_eq!(rows.len(), 5);
    assert!(rows[0].contains("MOCK-SIMULATION"));
    assert!(rows[1..4]
        .iter()
        .all(|l| l.starts_with("[Mock · Gesperrt]")));
    assert_eq!(rows[4], "[Mock · Antwort] GPU-Last: 68 % (120 ms)");
}
