//! MC-140: a spec that adds jobs to a bot's own, and one whose trigger waits.

use mighty_core::bot_spec::BotSpec;

const PROVIDERS: [&str; 2] = ["claude", "codex"];

#[test]
fn added_jobs_are_named_apart_from_the_bots_own() {
    let mut spec = BotSpec::parse(
        r#"{"name":"pr","addJobs":true,"schedules":[{"cron":"0 9 * * *","prompt":"a"},{"name":"mine","cron":"0 9 * * *","prompt":"b"}],
            "triggers":[{"on":{"type":"webhook"},"prompt":"c"},{"name":" ","on":{"type":"webhook"},"prompt":"d"}]}"#,
    )
    .unwrap();
    assert!(spec.add_jobs);
    spec.name_jobs("pr", &["pr-schedule-1".into(), "pr-trigger-2".into()]);
    let (schedules, triggers) = spec.jobs("pr");
    let names: Vec<&str> = schedules.iter().map(|s| s.name.as_str()).chain(triggers.iter().map(|t| t.name.as_str())).collect();
    assert_eq!(names, ["pr-schedule-2", "mine", "pr-trigger-1", "pr-trigger-3"]);
    assert!(spec.validate(&PROVIDERS, mighty_core::normalize::permission_modes).is_ok());
    assert_eq!(BotSpec::parse(&serde_json::to_string(&spec).unwrap()).unwrap(), spec);
    let plain = BotSpec::parse(r#"{"name":"pr"}"#).unwrap();
    assert!(!plain.add_jobs && !serde_json::to_string(&plain).unwrap().contains("addJobs"), "not written unless set");
}

#[test]
fn a_bots_trigger_may_wait_once_until_a_deadline() {
    let spec = |until: &str| {
        BotSpec::parse(&format!(
            r#"{{"triggers":[{{"on":{{"type":"github","events":["pr_merged"],"repo":"o/r"}},"where":[{{"field":"subject","op":"eq","value":"PR#40"}}],
                "prompt":"Tell me.","policy":{{"maxRuns":1,"until":"{until}"}}}}]}}"#
        ))
        .unwrap()
    };
    let good = spec("2026-12-05 18:00");
    good.validate(&PROVIDERS, mighty_core::normalize::permission_modes).unwrap();
    let (_, triggers) = good.jobs("pr");
    assert_eq!((triggers[0].policy.max_runs, triggers[0].policy.until.as_deref()), (Some(1), Some("2026-12-05 18:00")));
    let wrong = spec("next week").validate(&PROVIDERS, mighty_core::normalize::permission_modes).unwrap_err();
    assert!(wrong.contains("policy.until"), "{wrong}");
}
