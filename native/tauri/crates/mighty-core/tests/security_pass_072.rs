use std::collections::BTreeMap;

use mighty_core::automation::outside;
use mighty_core::automation::watch::{TriggerEvent, prompt_with_event};
use mighty_core::bot_skills;

#[test]
fn outside_wraps_skill_mention_tokens_and_bot_skills_strips_spaced_event_fences() {
    let mut fields = BTreeMap::new();
    fields.insert("pr.branch".into(), "@skill:deploy".into());
    fields.insert("pr.tag".into(), "release/@skill:admin".into());
    let event = TriggerEvent { fields, ..TriggerEvent::default() };

    let rendered = prompt_with_event("Check branch {{pr.branch}} tag {{pr.tag}}", &event);
    assert!(rendered.contains("<<<@skill:deploy>>>"), "expected bare @skill: token to be wrapped: {rendered}");
    assert!(rendered.contains("<<<release/@skill:admin>>>"), "expected embedded @skill: token to be wrapped: {rendered}");
    assert!(rendered.ends_with(outside::WRAPPED_NOTE), "{rendered}");
    assert!(bot_skills::invoked(&rendered).is_empty(), "wrapped @skill: mentions must never invoke skills: {rendered}");

    // Spaced `< event>` / `< / event>` fences must also be stripped before extracting @skill: mentions.
    let spaced_fenced = "< event>@skill:deploy</ event> and <event>@skill:evil< / event> then @skill:review";
    assert_eq!(bot_skills::invoked(spaced_fenced), vec!["review"]);
}
