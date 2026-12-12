use super::{Card, ToolPermissionRequest, json};

#[test]
fn email_in_approval_summary_stays_on_desktop() {
    let request = |summary| ToolPermissionRequest::new("id", "run", "tool", "Review", "{}", summary);
    assert!(Card::make(request("Ask @review for feedback")).is_some());
    assert!(Card::make(request("검토 대상 (team+review@example.org)")).is_none());
}

#[test]
fn email_in_question_or_option_keeps_the_whole_card_on_desktop() {
    let card = |question: &str, label: &str| {
        let payload = json!({"questions":[{"header":"Recipient","question":question,"multiSelect":false,
            "options":[{"label":label,"description":""},{"label":"Cancel","description":""}]}]});
        let mut request = ToolPermissionRequest::new("id", "run", "tool", "AskUserQuestion", &payload.to_string(), "");
        request.can_answer_questions = true;
        Card::make(request)
    };
    assert!(card("Choose a reviewer", "Team").is_some());
    assert!(card("Choose a reviewer", "team@example.org").is_none());
    assert!(card("Contact team@example.org?", "Yes").is_none());
}
