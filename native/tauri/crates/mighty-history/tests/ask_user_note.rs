//! MC-347: the ask_user note the app appends to a Codex exec prompt is not shown back as what the person typed.
use serde_json::json;

#[test]
fn the_ask_user_note_is_not_read_back_as_the_users_words() {
    let line = |m: &str| json!({"type":"event_msg","payload":{"type":"user_message","message":m}}).to_string();
    for appended in [mighty_run::checklist::CODEX_INSTRUCTION, mighty_run::checklist::ASK_USER_NOTE] {
        let typed = format!("fix the bug\n\n{appended}");
        assert_eq!(mighty_history::scan::codex_user_event(line(&typed).as_bytes()).as_deref(), Some("fix the bug"));
    }
}
