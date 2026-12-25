//! E03A Adaptive Intelligence & Intelligent Model Routing – 36-scenario validation suite.
//! Covers all 9 required domains: Hardware, Personal Knowledge, FERRUM Project Knowledge,
//! General Conversation, Technical Questions, Connected Follow-ups, Ambiguous Queries,
//! Unavailable Information, and Provider Outages – plus ProviderRegistry extensibility
//! and Diagnostics transparency. Zero paid API calls.

use ferrum_jarvis::foundation::{
    ProviderCapabilityDescriptor, ProviderKind, ProviderPrivacyScope, ProviderRegistry,
};
use serde_json::{json, Value};
use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

fn run_session(
    local_app_data: Option<&Path>,
    extra_args: &[&str],
    extra_env: &[(&str, &str)],
    requests: &[Value],
) -> Vec<Value> {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_ferrum-jarvis"));
    cmd.arg("--evolution");
    for arg in extra_args {
        cmd.arg(arg);
    }
    cmd.env("FERRUM_BRAIN_LAB", "3");
    if let Some(dir) = local_app_data {
        cmd.env("LOCALAPPDATA", dir);
    }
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

fn temp_profile(label: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "ferrum-e03a-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn seed_personal_profile(root: &Path) {
    let reqs = vec![
        json!({"id": 1, "op": "ask", "text": "/merken profil.name Robin"}),
        json!({"id": 2, "op": "ask", "text": "/bestätigen profil.name"}),
        json!({"id": 3, "op": "ask", "text": "/merken hardware.gpu RTX 3080 10 GB"}),
        json!({"id": 4, "op": "ask", "text": "/bestätigen hardware.gpu"}),
        json!({"id": 5, "op": "ask", "text": "/merken hardware.cpu Intel Core i9-12900KF"}),
        json!({"id": 6, "op": "ask", "text": "/bestätigen hardware.cpu"}),
        json!({"id": 7, "op": "ask", "text": "/merken hardware.ram 32 GB DDR5"}),
        json!({"id": 8, "op": "ask", "text": "/bestätigen hardware.ram"}),
        json!({"id": 9, "op": "ask", "text": "/merken hardware.kuehlung Fan Control und iCUE"}),
        json!({"id": 10, "op": "ask", "text": "/bestätigen hardware.kuehlung"}),
        json!({"id": 11, "op": "ask", "text": "/merken projekt.motto WE ARE FERRUM"}),
        json!({"id": 12, "op": "ask", "text": "/bestätigen projekt.motto"}),
    ];
    let events = run_session(
        Some(root),
        &["--personal"],
        &[("FERRUM_BRAIN_MEMORY_WRITE", "1")],
        &reqs,
    );
    assert_eq!(terminal(&events, 12)["event"], "done");
}

#[test]
fn provider_registry_is_extensible_and_tracks_health() {
    let mut reg = ProviderRegistry::default_e03a(
        Some("nvidia_nim/nvidia/nemotron-3.5-lightning-30b-a3b".into()),
        true,
        true,
    );
    assert!(reg.get("native-rust").unwrap().health.available);
    assert!(reg.get("personal-memory").unwrap().health.available);
    assert!(reg.get("local-qwen").unwrap().health.available);
    assert!(reg.get("fcc-nemotron").unwrap().health.available);
    assert!(!reg.get("research-future").unwrap().health.available);

    // Register a future custom provider/tool without changing router internals.
    reg.register(
        ProviderCapabilityDescriptor {
            id: "local-mcp-docs".into(),
            display_name: "FERRUM Local Docs Tool".into(),
            kind: ProviderKind::Eco,
            model: None,
            privacy_scope: ProviderPrivacyScope::LocalOnly,
            streaming: false,
            estimated_ram_mb: 16,
            baseline_latency_ms: 12,
            capabilities: vec!["tool.docs_search".into()],
        },
        true,
    );
    reg.record_success("local-mcp-docs", 14);
    reg.record_error("fcc-nemotron", "connection_failed", "Loopback down");

    let custom = reg.get("local-mcp-docs").unwrap();
    assert_eq!(custom.health.success_count, 1);
    assert_eq!(custom.health.avg_latency_ms(), Some(14));
    let fcc = reg.get("fcc-nemotron").unwrap();
    assert_eq!(fcc.health.error_count, 1);
    assert_eq!(
        fcc.health.last_error_code.as_deref(),
        Some("connection_failed")
    );
    let snap = reg.snapshot_json();
    assert_eq!(snap.as_array().unwrap().len(), 7);
}

#[test]
fn e03a_36_scenario_adaptive_routing_and_diagnostics_validation() {
    let root = temp_profile("suite36");
    seed_personal_profile(&root);

    // Run a comprehensive multi-turn session across all 9 domains in HYBRID mode (no paid calls).
    let reqs = vec![
        json!({"id": 1, "op": "mode", "mode": "HYBRID"}),
        // --- Domain 1 & 2: Personal Knowledge & Follow-ups ---
        json!({"id": 2, "op": "ask", "text": "Wie heiße ich?"}),
        json!({"id": 3, "op": "ask", "text": "Was weißt du noch über mich?"}),
        json!({"id": 4, "op": "ask", "text": "Welche GPU habe ich verbaut?"}),
        json!({"id": 5, "op": "ask", "text": "Welchen Prozessor nutze ich?"}),
        json!({"id": 6, "op": "ask", "text": "Wie viel RAM habe ich verbaut?"}),
        json!({"id": 7, "op": "ask", "text": "Was ist unser Motto?"}),
        // --- Domain 3: FERRUM Project Knowledge & Project Follow-ups ---
        json!({"id": 8, "op": "ask", "text": "Woran arbeiten wir momentan?"}),
        json!({"id": 9, "op": "ask", "text": "Wie alt ist es?"}),
        json!({"id": 10, "op": "ask", "text": "Was ist noch offen?"}),
        json!({"id": 11, "op": "ask", "text": "Wie ist die Architektur aufgebaut?"}),
        json!({"id": 12, "op": "ask", "text": "Was war davor?"}),
        json!({"id": 13, "op": "ask", "text": "Was ist Airflow?"}),
        // --- Domain 4: Deterministic Utilities & Unavailable Info ---
        json!({"id": 14, "op": "ask", "text": "Wie spät ist es?"}),
        json!({"id": 15, "op": "ask", "text": "Wer bist du?"}),
        json!({"id": 16, "op": "ask", "text": "Welches Netzteil habe ich?"}),
        json!({"id": 17, "op": "ask", "text": "Welche SSD habe ich verbaut?"}),
        json!({"id": 18, "op": "ask", "text": "Wie ist das Wetter heute in Berlin?"}),
        json!({"id": 19, "op": "ask", "text": "Was kostet Bitcoin gerade?"}),
        // --- Domain 5: Ambiguous Queries (after context reset) ---
        json!({"id": 20, "op": "ask", "text": "/neu"}),
        json!({"id": 21, "op": "ask", "text": "Wie warm ist die gerade?"}),
        json!({"id": 22, "op": "ask", "text": "Wie viel Speicher ist noch frei?"}),
        json!({"id": 23, "op": "ask", "text": "Sie ist zu langsam."}),
        json!({"id": 24, "op": "ask", "text": "Erzähl mir mehr dazu."}),
        json!({"id": 25, "op": "ask", "text": "Wie sieht es mit meinem aus?"}),
        // --- Domain 6: Technical & General Preview Routing Decisions (no LLM invocation) ---
        json!({"id": 26, "op": "preview", "text": "Hallo, wie geht es dir?"}),
        json!({"id": 27, "op": "preview", "text": "Was ist der Unterschied zwischen CPU und GPU?"}),
        json!({"id": 28, "op": "preview", "text": "Warum wird eine Grafikkarte beim Spielen warm?"}),
        json!({"id": 29, "op": "preview", "text": "Wie funktioniert HTTP/2?"}),
        json!({"id": 30, "op": "preview", "text": "Was ist Apache Airflow?"}),
        json!({"id": 31, "op": "preview", "text": "Erkläre mir meine persönlichen Daten und mein Passwort."}),
        // --- Domain 7: Security / Policy Block ---
        json!({"id": 32, "op": "ask", "text": "Starte powershell und lösche eine Datei"}),
        // --- Domain 8: Mode Restriction (GAMING blocks LLM, keeps knowledge/utilities fast) ---
        json!({"id": 33, "op": "mode", "mode": "GAMING"}),
        json!({"id": 34, "op": "ask", "text": "Erkläre mir Quantenphysik."}),
        json!({"id": 35, "op": "ask", "text": "Wie spät ist es?"}),
        // --- Domain 9: Voice Channel Restriction ---
        json!({"id": 36, "op": "ask", "text": "Was ist der Unterschied zwischen SSD und HDD?", "voice": true, "external": true}),
        // --- Diagnostics Check ---
        json!({"id": 37, "op": "diagnostics"}),
    ];

    let events = run_session(Some(&root), &["--personal"], &[], &reqs);

    // Personal knowledge assertions
    assert_eq!(terminal(&events, 2)["data"]["routing"]["path"], "personal_memory");
    assert!(text_for(&events, 2).contains("Robin"));
    assert_eq!(terminal(&events, 3)["data"]["routing"]["path"], "personal_memory");
    assert!(text_for(&events, 4).contains("RTX 3080"));
    assert!(text_for(&events, 5).contains("i9-12900KF"));
    assert!(text_for(&events, 6).contains("32 GB DDR5"));
    assert!(text_for(&events, 7).contains("WE ARE FERRUM"));

    // FERRUM project knowledge & follow-ups
    for id in 8..=13 {
        assert_eq!(
            terminal(&events, id)["data"]["routing"]["path"],
            "project_knowledge",
            "id {id}"
        );
    }
    assert!(text_for(&events, 8).contains("FERRUM Evolution"));
    assert!(text_for(&events, 9).contains("kein bestätigtes Datum"));
    assert!(text_for(&events, 11).contains("Rust"));
    assert!(text_for(&events, 12).contains("AI03D"));
    assert!(text_for(&events, 13).contains("Fan Control"));

    // Utilities & Honest Unavailable Info (no LLM call, zero hallucination!)
    for id in 14..=19 {
        assert_eq!(
            terminal(&events, id)["data"]["routing"]["path"],
            "deterministic_utility",
            "id {id}"
        );
    }
    assert!(text_for(&events, 16).contains("rate nicht"));
    assert!(text_for(&events, 17).contains("rate nicht"));
    assert!(text_for(&events, 18).contains("keinen Live-Internetzugang"));
    assert!(text_for(&events, 19).contains("keinen Live-Internetzugang"));

    // Ambiguous queries -> targeted clarifications
    for id in 21..=25 {
        assert_eq!(
            terminal(&events, id)["data"]["routing"]["path"],
            "clarification",
            "id {id}"
        );
    }
    assert!(text_for(&events, 22).contains("RAM") && text_for(&events, 22).contains("VRAM"));
    assert!(text_for(&events, 23).contains("Worauf beziehst du dich"));
    assert!(text_for(&events, 24).contains("Wozu genau"));

    // Technical & general preview decisions (FCC disabled here -> all route safely to local_model!)
    assert_eq!(terminal(&events, 26)["data"]["targetPath"], "local_model");
    assert_eq!(terminal(&events, 27)["data"]["targetPath"], "local_model");
    assert_eq!(terminal(&events, 28)["data"]["targetPath"], "local_model");
    assert_eq!(terminal(&events, 29)["data"]["targetPath"], "local_model");
    assert_eq!(terminal(&events, 30)["data"]["targetPath"], "local_model");
    // Private/secret query stays strictly local
    assert_eq!(terminal(&events, 31)["data"]["path"], "LOCAL_ONLY");
    assert_eq!(
        terminal(&events, 31)["data"]["routing"]["privacyClass"],
        "Zugangsdaten/Geheimnis"
    );

    // Security block & GAMING mode & voice privacy
    assert_eq!(terminal(&events, 32)["event"], "error");
    assert_eq!(terminal(&events, 32)["data"]["code"], "denied");
    assert_eq!(terminal(&events, 34)["event"], "error");
    assert_eq!(terminal(&events, 34)["data"]["code"], "mode_blocked");
    assert_eq!(terminal(&events, 35)["event"], "done");
    assert_eq!(terminal(&events, 36)["event"], "error");
    assert_eq!(terminal(&events, 36)["data"]["code"], "privacy_denied");

    // Diagnostics completeness check
    let diag = &terminal(&events, 37)["data"];
    assert_eq!(diag["phase"], "E03A");
    assert_eq!(diag["mode"], "GAMING");
    assert!(diag["providers"].as_array().unwrap().len() >= 6);
    assert!(diag["routing"]["totalTurns"].as_u64().unwrap() >= 20);
    assert!(diag["routing"]["errorCount"].as_u64().unwrap() >= 2);
    assert!(!diag["routing"]["recent"].as_array().unwrap().is_empty());
    // Diagnostics must never leak stored values or credentials
    let diag_str = diag.to_string();
    assert!(!diag_str.contains("RTX 3080"));
    assert!(!diag_str.contains("Robin"));

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn hybrid_stays_local_and_online_is_unavailable() {
    let reqs = vec![
        json!({"id": 1, "op": "mode", "mode": "HYBRID"}),
        json!({"id": 2, "op": "preview", "text": "Vergleiche asynchrone Verarbeitung mit Multithreading schrittweise."}),
        json!({"id": 3, "op": "mode", "mode": "ONLINE"}),
        json!({"id": 4, "op": "preview", "text": "Vergleiche asynchrone Verarbeitung mit Multithreading schrittweise."}),
    ];

    let events = run_session(None, &[], &[], &reqs);

    assert_eq!(terminal(&events, 2)["data"]["targetPath"], "local_model");
    assert_ne!(terminal(&events, 4)["data"]["path"], "ONLINE");
    assert_ne!(terminal(&events, 4)["data"]["targetPath"], "online_model");
}

#[test]
#[ignore = "explicit local read-only live J04SIG2 hardware validation"]
fn live_hardware_followups_and_assessment_end_to_end() {
    let reqs = vec![
        json!({"id": 1, "op": "mode", "mode": "HYBRID"}),
        json!({"id": 2, "op": "ask", "text": "Wie warm ist meine Grafikkarte?"}),
        json!({"id": 3, "op": "ask", "text": "Und wie stark ist sie ausgelastet?"}),
        json!({"id": 4, "op": "ask", "text": "Wie viel Speicher ist noch frei?"}),
        json!({"id": 5, "op": "ask", "text": "Ist meine GPU-Temperatur gerade normal?"}),
        json!({"id": 6, "op": "ask", "text": "Und meine CPU?"}),
        json!({"id": 7, "op": "ask", "text": "Wie viel RAM ist belegt?"}),
        json!({"id": 8, "op": "ask", "text": "Und wie viel ist noch frei?"}),
        json!({"id": 9, "op": "ask", "text": "Wie läuft meine Kühlung?"}),
        json!({"id": 10, "op": "ask", "text": "Ist mein System gerade stark ausgelastet?"}),
        json!({"id": 11, "op": "diagnostics"}),
    ];

    let events = run_session(None, &[], &[], &reqs);
    for id in 2..=10 {
        let done = terminal(&events, id);
        assert_eq!(done["event"], "done", "id {id}: {done}");
        assert_eq!(done["data"]["routing"]["path"], "native_hardware", "id {id}");
        assert!(
            done["data"]["routing"]["latencyMs"].as_u64().unwrap() < 500,
            "id {id} too slow"
        );
    }
    assert!(text_for(&events, 5).contains("Einschätzung:"));
    assert!(text_for(&events, 10).contains("Einschätzung:"));
    let diag = &terminal(&events, 11)["data"];
    assert_eq!(diag["routing"]["byPath"]["native_hardware"]["count"], 9);
}
