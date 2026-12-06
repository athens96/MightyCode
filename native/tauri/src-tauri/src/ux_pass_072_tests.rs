//! Reproducing UX regression checks for 0.7.2 UX pass.

use mighty_core::automation::policy::Policy;
use mighty_core::automation::spec::{Action, ActionKind, FireMode, TriggerSource, TriggerSpec};
use mighty_core::automation::steps::{Step, StepKind};
use mighty_core::locale::Locale;

use crate::automation::{Item, Job, Origin, policy};

#[test]
fn policy_what_words_appends_ellipsis_when_step_recipe_summary_is_truncated() {
    let l = Locale::new("en");
    let long_cmd =
        "npm run verify-long-integration-step --workspace=packages/core-engine-runtime-checks -- --reporter=verbose --no-fail-fast";
    let job = Job {
        key: "w:t:long-recipe".into(),
        workspace: "w".into(),
        workspace_name: "Shop".into(),
        workspace_path: "/tmp".into(),
        origin: Origin::App,
        approved: true,
        error: None,
        item: Item::Trigger(TriggerSpec {
            name: "long-recipe".into(),
            on: TriggerSource::Event { name: "pr.opened".into() },
            conditions: vec![],
            enabled: true,
            policy: Policy::default(),
            action: Action {
                kind: ActionKind::Ask,
                mode: FireMode::Heartbeat,
                pane: Some("@ci".into()),
                prompt: String::new(),
                steps: vec![
                    Step { id: "check".into(), kind: StepKind::Shell, run: Some(long_cmd.into()), ..Step::default() },
                    Step {
                        id: "fix".into(),
                        kind: StepKind::Develop,
                        prompt: Some("Investigate any failing integration test cases carefully".into()),
                        ..Step::default()
                    },
                ],
                ..Action::default()
            },
        }),
    };

    let words = policy::what_words(&l, &job, None);
    assert!(words.contains("… · @ci"), "truncated step summary must end with ellipsis before pane name: {words}");
    let detail_part = words.split(" · ").collect::<Vec<_>>();
    let total_detail_chars: usize = words
        .strip_prefix("Run · ")
        .and_then(|s| s.strip_suffix(" · @ci"))
        .map(|s| s.chars().count())
        .expect("expected Run · <detail> · @ci shape");
    assert_eq!(total_detail_chars, 160, "truncated detail must cap cleanly at 160 chars: {detail_part:?}");

    let short_job = Job {
        item: Item::Trigger(TriggerSpec {
            name: "short-recipe".into(),
            on: TriggerSource::Event { name: "pr.opened".into() },
            conditions: vec![],
            enabled: true,
            policy: Policy::default(),
            action: Action {
                kind: ActionKind::Ask,
                mode: FireMode::Heartbeat,
                pane: Some("@ci".into()),
                prompt: String::new(),
                steps: vec![Step { id: "ping".into(), kind: StepKind::Shell, run: Some("echo ok".into()), ..Step::default() }],
                ..Action::default()
            },
        }),
        ..job
    };
    let short_words = policy::what_words(&l, &short_job, None);
    assert!(!short_words.contains('…'), "short recipe should not include ellipsis: {short_words}");
}
