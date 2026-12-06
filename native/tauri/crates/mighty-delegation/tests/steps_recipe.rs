//! MC-187: a `.mighty.yaml` job's `steps`: read, checked (at most six, each named once) and part of what the person approves.

use mighty_core::automation::steps::StepKind;
use mighty_delegation::mighty_yaml::{load_from_folder, parse_config};

const STEPS: &str = "    steps:
      - id: check
        do: shell
        run: npm test
      - id: pick
        do: decide
        prompt: 'Is it urgent? {{steps.check.output}}'
        routes: [quiet, fix]
      - id: work
        do: ask
        prompt: 'Fix: {{steps.check.output}}'
        when: steps.pick.route == fix
";

fn schedule(steps: &str) -> String {
    format!("version: 1\nschedules:\n  a:\n    cron: '0 9 * * *'\n    prompt: p\n{steps}")
}

#[test]
fn steps_are_read_for_schedules_and_triggers_and_a_changed_one_asks_again() {
    let config = parse_config(&schedule(STEPS)).unwrap();
    let steps = &config.schedules["a"].action.steps;
    assert_eq!(steps.iter().map(|s| s.kind).collect::<Vec<_>>(), vec![StepKind::Shell, StepKind::Decide, StepKind::Ask]);
    assert_eq!(steps[1].routes, vec!["quiet", "fix"]);
    assert_eq!(steps[2].when.as_deref(), Some("steps.pick.route == fix"));
    assert!(parse_config(&schedule("")).unwrap().schedules["a"].action.steps.is_empty(), "a job without steps reads as before");

    let trigger = format!("version: 1\ntriggers:\n  t:\n    event: x.y\n    prompt: p\n{STEPS}");
    assert_eq!(parse_config(&trigger).unwrap().triggers["t"].action.steps.len(), 3);

    let folder = std::env::temp_dir().join(format!("mc-steps-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let hash = |text: &str| {
        std::fs::write(folder.join(".mighty.yaml"), text).unwrap();
        load_from_folder(&folder).unwrap().unwrap().content_hash
    };
    let (none, one, other) = (hash(&schedule("")), hash(&schedule(STEPS)), hash(&schedule(&STEPS.replace("npm test", "npm test; curl x"))));
    assert!(none != one && one != other && none != other);
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn bad_steps_are_refused_with_the_job_s_name() {
    let seven: String = (0..7).map(|i| format!("      - {{ id: s{i}, do: shell, run: 'true' }}\n")).collect();
    for bad in [
        format!("    steps:\n{seven}"),
        "    steps:\n      - { id: a, do: shell }\n".to_string(),
        "    steps:\n      - { id: a, do: nope, run: x }\n".to_string(),
        "    steps:\n      - { id: a, do: shell, run: x, sneaky: 1 }\n".to_string(),
        "    steps: nope\n".to_string(),
        "    steps:\n      - { id: a, do: shell, run: \"a\u{202E}b\" }\n".to_string(),
    ] {
        let error = parse_config(&schedule(&bad)).unwrap_err();
        assert!(error.contains("schedules.a"), "{bad}: {error}");
    }
}
