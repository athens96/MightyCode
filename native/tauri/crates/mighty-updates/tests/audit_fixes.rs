//! Regression tests for audit fixes in mighty-updates.

use mighty_updates::app_update::stage::verify_staged_tree;

#[test]
fn verify_staged_tree_fails_closed_when_package_and_sidecar_are_missing() {
    let dir = std::env::temp_dir().join(format!("mighty-updates-stage-audit-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let staged = dir.join("staged");
    std::fs::create_dir_all(&staged).unwrap();
    std::fs::write(staged.join("MightyCode.exe"), b"tampered-binary").unwrap();

    let missing_pkg = dir.join("MightyCode-windows.zip");
    let verified = verify_staged_tree(&staged, &missing_pkg).expect("verify_staged_tree io");
    assert!(
        !verified,
        "verify_staged_tree must fail closed when neither staged.tree.sha256 nor package zip exists"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
