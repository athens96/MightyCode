//! MC-197: 에이전트 창's "터미널 창의 Claude에서 코드 모드 사용 (실험)" in the saved state: off until the person turns it on, and a
//! state file that never had the switch is written back without it.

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
fn code_mode_in_terminal_panes_is_off_until_switched_on() {
    let mut snapshot = AppSnapshot::default();
    assert!(!snapshot.terminal_code_mode_on(), "an experimental feature is never on by itself");
    snapshot.terminal_code_mode = Some(true);
    assert!(snapshot.terminal_code_mode_on());
    snapshot.terminal_code_mode = Some(false);
    assert!(!snapshot.terminal_code_mode_on());
}

#[test]
fn the_choice_is_saved_only_once_it_was_made() {
    let never = read(r#"{"version":1}"#);
    assert_eq!(never.terminal_code_mode, None);
    assert!(saved(&never).get("terminalCodeMode").is_none(), "a state file from before the switch is written as it was");

    let on = read(r#"{"version":1,"terminalCodeMode":true}"#);
    assert!(on.terminal_code_mode_on());
    assert_eq!(saved(&on)["terminalCodeMode"], true);

    let off = read(r#"{"version":1,"terminalCodeMode":false}"#);
    assert!(!off.terminal_code_mode_on());
    assert_eq!(saved(&off)["terminalCodeMode"], false, "switched off again stays written");
}
