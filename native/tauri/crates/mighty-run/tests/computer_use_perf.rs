//! Performance & prefilter soundness tests for v0.7.1 computer-use command classification.

use std::time::Instant;

use mighty_run::computer_use::{ComputerUseRole, classify_command};

#[test]
fn prefilter_preserves_obfuscated_and_ansi_c_matches_while_fast_pathing_benign_commands() {
    // Obfuscated zero-width, backslash, uppercase, and ANSI-C hex-escaped commands MUST still match.
    assert_eq!(classify_command("c\u{200B}u\u{200B}a\\-driver screenshot").map(|m| m.role), Some(ComputerUseRole::ScreenHand));
    assert_eq!(classify_command("CUA-DRIVER click Safari").map(|m| m.role), Some(ComputerUseRole::ScreenHand));
    assert_eq!(classify_command("$'\\x63ua-driver' screenshot").map(|m| m.role), Some(ComputerUseRole::ScreenHand));
    assert_eq!(classify_command("npx agent-desktop@1.4.0 snapshot").map(|m| m.role), Some(ComputerUseRole::ScreenHand));
    assert_eq!(classify_command("agent-browser open http://localhost:4100").map(|m| m.role), Some(ComputerUseRole::BrowserHand));
    assert_eq!(
        classify_command("npx @playwright/cli@0.1.25 open http://localhost:4100").map(|m| m.role),
        Some(ComputerUseRole::BrowserHand)
    );

    // High-volume benign coding commands must stay fast (zero-allocation prefilter).
    let benign = [
        "git status --short",
        "cargo test -p mighty-run --lib",
        "npm run typecheck && npm test",
        "rg -n 'fn handle_request' src/server.rs",
        "ls -la native/tauri/crates/mighty-run/src",
    ];
    let started = Instant::now();
    for _ in 0..2_000 {
        for cmd in benign {
            assert!(classify_command(cmd).is_none());
        }
    }
    assert!(
        started.elapsed().as_millis() < 250,
        "10,000 benign command classifications took {:?}, expected fast prefilter path",
        started.elapsed()
    );
}
