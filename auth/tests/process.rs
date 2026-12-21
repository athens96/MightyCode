//! Exercise what the service manager and deployment scripts actually start.
use std::{fs, process::Command};

const SERVER: &str = env!("CARGO_BIN_EXE_mighty-code-auth");
const BACKUP: &str = env!("CARGO_BIN_EXE_mighty-code-backup");

#[test]
fn deployment_can_check_both_binaries_without_keys_or_data() {
    let dir = tempfile::tempdir().unwrap();
    for (binary, name) in [(SERVER, "mighty-code-auth"), (BACKUP, "mighty-code-backup")] {
        let run = Command::new(binary)
            .current_dir(dir.path())
            .env_clear()
            .arg("--version")
            .output()
            .unwrap();
        assert!(run.status.success());
        assert!(run.stderr.is_empty());
        assert_eq!(
            String::from_utf8(run.stdout).unwrap().trim(),
            format!("{name} {}", env!("CARGO_PKG_VERSION"))
        );
        let invalid = Command::new(binary)
            .current_dir(dir.path())
            .env_clear()
            .args(["--version", "unexpected"])
            .output()
            .unwrap();
        assert!(!invalid.status.success());
        assert!(invalid.stdout.is_empty());
    }
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn a_bad_key_stops_startup_before_writing_a_database_or_reporting_ready() {
    let dir = tempfile::tempdir().unwrap();
    let key = dir.path().join("invalid-fixture.pem");
    let db = dir.path().join("unused.sqlite");
    fs::write(&key, "bad-key-fixture").unwrap();
    let run = Command::new(SERVER)
        .current_dir(dir.path())
        .env_clear()
        .env("WEB_ORIGIN", "https://web.example.test")
        .env("MC_SIGNING_KEY", key)
        .env("MC_DATABASE", &db)
        .output()
        .unwrap();
    assert!(!run.status.success());
    assert!(run.stdout.is_empty());
    assert_eq!(
        String::from_utf8(run.stderr).unwrap().trim(),
        "expected a P-256 signing key in PEM format"
    );
    assert!(!db.exists());
}
