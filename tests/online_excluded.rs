//! Regression: the legacy online provider is not part of this build.
use ferrum_jarvis::online::{FccConfig, OnlinePaths, OnlineProvider};
use std::{path::Path, process::Command, process::Stdio};

#[test]
fn no_provider_can_be_constructed() {
    let paths = OnlinePaths::for_roots(Path::new("C:/nowhere"), Path::new("C:/nowhere"));
    assert!(OnlinePaths::default_paths().is_err());
    assert!(FccConfig::load(&paths).is_err());
    assert!(OnlineProvider::load(paths).is_err());
}

#[test]
fn the_provider_module_has_no_network_or_credential_code() {
    let source = include_str!("../src/online.rs");
    for marker in ["TcpStream", "std::net", "127.0.0.1", "Bearer", "CryptUnprotectData", "http://"] {
        assert!(!source.contains(marker), "{marker}");
    }
}

#[test]
fn the_former_command_line_switches_are_refused() {
    for args in [&["--evolution", "--allow-fcc"][..], &["--ai03g-set-token"][..]] {
        let status = Command::new(env!("CARGO_BIN_EXE_ferrum-jarvis"))
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert!(!status.success(), "{args:?}");
    }
}
