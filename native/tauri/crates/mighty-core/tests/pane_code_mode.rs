//! MC-204: 실험실's "에이전트 창의 새 세션을 코드 모드로 시작 (실험)" in the saved state: off until the person turns it on, and a state
//! file that never had the switch is written back without it.

use mighty_core::json::{JsonOut, Wire};
use mighty_core::model::AppSnapshot;
use serde_json::Value;

fn read(text: &str) -> AppSnapshot {
    AppSnapshot::read(&serde_json::from_str::<Value>(text).unwrap()).unwrap()
}

fn saved(snapshot: &AppSnapshot) -> Value {
    let mut out = JsonOut::new();
    snapshot.write_with(&mut out, false, false);
    serde_json::from_str(&out.finish()).unwrap()
}

#[test]
fn code_mode_for_new_pane_sessions_is_off_until_switched_on() {
    let mut snapshot = AppSnapshot::default();
    assert!(!snapshot.pane_code_mode_on(), "an experimental feature is never on by itself");
    snapshot.pane_code_mode = Some(true);
    assert!(snapshot.pane_code_mode_on());
    snapshot.pane_code_mode = Some(false);
    assert!(!snapshot.pane_code_mode_on());
    // The terminal's switch is another one.
    assert!(!AppSnapshot { terminal_code_mode: Some(true), ..AppSnapshot::default() }.pane_code_mode_on());
}

#[test]
fn the_choice_is_saved_only_once_it_was_made_and_reads_back() {
    let never = read(r#"{"version":1}"#);
    assert_eq!(never.pane_code_mode, None);
    assert!(saved(&never).get("paneCodeMode").is_none(), "a state file from before the switch is written as it was");

    let on = read(r#"{"version":1,"paneCodeMode":true}"#);
    assert!(on.pane_code_mode_on());
    assert_eq!(saved(&on)["paneCodeMode"], true);
    assert_eq!(read(&saved(&on).to_string()), on, "it round-trips");
    assert_ne!(on, never, "the switch is part of what tells two states apart");

    let off = read(r#"{"version":1,"paneCodeMode":false}"#);
    assert!(!off.pane_code_mode_on());
    assert_eq!(saved(&off)["paneCodeMode"], false, "switched off again stays written");

    let damaged = read(r#"{"version":1,"paneCodeMode":"yes"}"#);
    assert_eq!(damaged.pane_code_mode, None, "anything but true or false reads as never set");
}
