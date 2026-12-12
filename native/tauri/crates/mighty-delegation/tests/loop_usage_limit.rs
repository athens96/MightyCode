//! MC-227: Loops usage-limit agent continuation & pause tests.

use std::collections::VecDeque;

use mighty_delegation::loops::{
    Changes, CheckResult, Control, Criterion, Guard, Improve, IterationOutcome, Lens, LoopHost, LoopRecord, LoopState, LoopStop,
    PromptWords, Start, TurnOutcome, command_criterion, criteria_hash, drive, normalize_criteria,
};
use mighty_delegation::verify::{CommandResult, RoundResult};

struct FakeLoopHost {
    turns: VecDeque<TurnOutcome>,
    checks: VecDeque<Vec<CheckResult>>,
    prompts_seen: Vec<String>,
    handle_responses: VecDeque<bool>,
    limit_events: Vec<(Option<String>, Option<i64>)>,
    snapshots: VecDeque<Option<String>>,
    restored: Vec<String>,
    restore_succeeds: bool,
    changes_of: Vec<Vec<String>>,
}

impl FakeLoopHost {
    fn new(turns: Vec<TurnOutcome>, checks: Vec<Vec<CheckResult>>, handle_responses: Vec<bool>) -> Self {
        Self {
            turns: turns.into(),
            checks: checks.into(),
            prompts_seen: Vec::new(),
            handle_responses: handle_responses.into(),
            limit_events: Vec::new(),
            snapshots: VecDeque::new(),
            restored: Vec::new(),
            restore_succeeds: true,
            changes_of: Vec::new(),
        }
    }
}

impl LoopHost for FakeLoopHost {
    fn previous_round(&self, run: &str, earlier: &[String]) -> (String, Vec<String>) {
        (format!("summary of {run}"), earlier.iter().map(|id| format!("{id}.rs")).chain([format!("{run}.rs")]).collect())
    }

    async fn turn(&mut self, prompt: String) -> TurnOutcome {
        self.prompts_seen.push(prompt);
        self.turns.pop_front().unwrap_or(TurnOutcome::Done { run_id: Some("r-default".into()), cost_usd: Some(0.0) })
    }

    async fn check(&mut self, criteria: &[Criterion]) -> Vec<CheckResult> {
        self.checks.pop_front().unwrap_or_else(|| {
            criteria
                .iter()
                .map(|c| CheckResult {
                    id: c.id.clone(),
                    passed: Some(true),
                    commands: vec![CommandResult {
                        name: c.id.clone(),
                        command: "npm test".into(),
                        passed: true,
                        exit_code: Some(0),
                        timed_out: false,
                        duration_ms: 10,
                        output: "1 passed".into(),
                        error: None,
                    }],
                    browser: None,
                    summary: "passed".into(),
                    duration_ms: 10,
                })
                .collect()
        })
    }

    async fn guard(&mut self) -> Guard {
        Guard::default()
    }

    async fn changes(&mut self, runs: &[String]) -> Changes {
        self.changes_of.push(runs.to_vec());
        Changes { files: 1, added: 5, removed: 0 }
    }

    fn control(&mut self) -> Control {
        Control::Go
    }

    fn budget_allows(&mut self) -> bool {
        true
    }

    fn elapsed_minutes(&mut self) -> f64 {
        1.0
    }

    fn now(&mut self) -> String {
        "2026-12-03T12:00:00Z".into()
    }

    fn summarize(&mut self, _round: &RoundResult) -> String {
        "failed".into()
    }

    fn update(&mut self, _record: &LoopRecord) {}

    async fn snapshot(&mut self) -> Option<String> {
        self.snapshots.pop_front().flatten()
    }

    async fn restore(&mut self, snapshot: &str) -> Option<String> {
        self.restored.push(snapshot.to_string());
        self.restore_succeeds.then(|| "reverted-tree".into())
    }

    async fn handle_usage_limit(
        &mut self,
        record: &mut LoopRecord,
        _prompt: &str,
        resets_at: Option<&str>,
        resets_at_epoch: Option<i64>,
    ) -> bool {
        self.limit_events.push((resets_at.map(str::to_string), resets_at_epoch));
        let switched = self.handle_responses.pop_front().unwrap_or(false);
        if switched {
            record.switched_from_provider = Some("claude".into());
        }
        switched
    }
}

fn sample_record() -> LoopRecord {
    let criteria = normalize_criteria(vec![command_criterion("tests pass", "npm test")]).unwrap();
    let mut rec = LoopRecord::draft("loop-1".into(), "pane-1", "ws-1", "Fix login bug", criteria);
    rec.criteria_hash = criteria_hash(&rec.criteria);
    rec.state = LoopState::Running;
    rec
}

fn fail_check(id: &str) -> CheckResult {
    CheckResult {
        id: id.into(),
        passed: Some(false),
        commands: vec![CommandResult {
            name: id.into(),
            command: "npm test".into(),
            passed: false,
            exit_code: Some(1),
            timed_out: false,
            duration_ms: 10,
            output: "1 failed".into(),
            error: None,
        }],
        browser: None,
        summary: "failed".into(),
        duration_ms: 10,
    }
}

fn pass_check(id: &str) -> CheckResult {
    CheckResult {
        id: id.into(),
        passed: Some(true),
        commands: vec![CommandResult {
            name: id.into(),
            command: "npm test".into(),
            passed: true,
            exit_code: Some(0),
            timed_out: false,
            duration_ms: 10,
            output: "1 passed".into(),
            error: None,
        }],
        browser: None,
        summary: "passed".into(),
        duration_ms: 10,
    }
}

#[tokio::test]
async fn usage_limit_switches_in_place_and_retries_same_iteration() {
    let mut record = sample_record();
    record.usage_limit_fallback = Some("auto".into());
    let mut host = FakeLoopHost::new(
        vec![
            TurnOutcome::UsageLimit {
                run_id: Some("r1".into()),
                cost_usd: Some(0.15),
                resets_at: Some("5:00 PM".into()),
                resets_at_epoch: Some(2_000_000_000),
            },
            TurnOutcome::Done { run_id: Some("r2".into()), cost_usd: Some(0.25) },
        ],
        vec![vec![fail_check("c1")], vec![pass_check("c1")]],
        vec![true],
    );

    drive(&mut host, &mut record, Start::Goal("Fix login bug".into()), &PromptWords::default()).await;

    assert_eq!(record.state, LoopState::Passed);
    assert_eq!(record.stop_reason, Some(LoopStop::Passed));
    // Retrying on the fallback agent keeps the same iteration count (1, not 2) and sends the exact same prompt.
    assert_eq!(record.iterations.len(), 1);
    assert_eq!(host.prompts_seen.len(), 2);
    assert_eq!(host.prompts_seen[0], host.prompts_seen[1]);
    assert_eq!(record.switched_from_provider.as_deref(), Some("claude"));
    assert!((record.cost_usd - 0.40).abs() < 1e-6);
    assert!((record.iterations[0].cost_usd - 0.40).abs() < 1e-6);
    assert!(record.pause_reason.is_none());
    assert!(record.limit_resets_at.is_none());
}

#[tokio::test]
async fn usage_limit_pauses_with_reset_time_when_fallback_is_off_and_clears_on_resume() {
    let mut record = sample_record();
    record.limits.max_iterations = 1;
    let mut host = FakeLoopHost::new(
        vec![TurnOutcome::UsageLimit {
            run_id: Some("r1".into()),
            cost_usd: Some(0.10),
            resets_at: Some("5:00 PM".into()),
            resets_at_epoch: Some(2_000_000_000),
        }],
        vec![vec![fail_check("c1")]],
        vec![false],
    );

    drive(&mut host, &mut record, Start::Goal("Fix login bug".into()), &PromptWords::default()).await;

    assert_eq!(record.state, LoopState::Paused, "must pause instead of failing with RepairEnded");
    assert_eq!(record.stop_reason, None);
    assert_eq!(record.pause_reason.as_deref(), Some("usageLimit"));
    assert_eq!(record.limit_resets_at.as_deref(), Some("5:00 PM"));
    // Unfinished usage-limit turn does not consume an iteration slot, while cost is preserved.
    assert!(record.iterations.is_empty());
    assert!((record.cost_usd - 0.10).abs() < 1e-6);

    // Resuming clears pause_reason & limit_resets_at and completes cleanly within max_iterations = 1.
    record.state = LoopState::Running;
    let mut resume_host = FakeLoopHost::new(
        vec![TurnOutcome::Done { run_id: Some("r2".into()), cost_usd: Some(0.20) }],
        vec![vec![pass_check("c1")]],
        vec![],
    );
    let start = record.resume_start(&PromptWords::default());
    assert!(matches!(start, Start::Goal(_)));
    drive(&mut resume_host, &mut record, start, &PromptWords::default()).await;

    assert_eq!(record.state, LoopState::Passed);
    assert!(record.pause_reason.is_none());
    assert!(record.limit_resets_at.is_none());
    assert_eq!(record.iterations.len(), 1);
    assert!((record.cost_usd - 0.30).abs() < 1e-6);
}

#[tokio::test]
async fn usage_limit_switches_are_strictly_bounded_per_turn() {
    let mut record = sample_record();
    record.usage_limit_fallback = Some("auto".into());
    let mut host = FakeLoopHost::new(
        vec![
            TurnOutcome::UsageLimit { run_id: None, cost_usd: None, resets_at: Some("6pm".into()), resets_at_epoch: None },
            TurnOutcome::UsageLimit { run_id: None, cost_usd: None, resets_at: Some("6pm".into()), resets_at_epoch: None },
            TurnOutcome::UsageLimit { run_id: None, cost_usd: None, resets_at: Some("6pm".into()), resets_at_epoch: None },
            TurnOutcome::UsageLimit { run_id: None, cost_usd: None, resets_at: Some("6pm".into()), resets_at_epoch: None },
        ],
        vec![vec![fail_check("c1")]],
        vec![true, true, true, true],
    );

    drive(&mut host, &mut record, Start::Goal("Fix login bug".into()), &PromptWords::default()).await;

    assert_eq!(record.state, LoopState::Paused);
    assert_eq!(record.pause_reason.as_deref(), Some("usageLimit"));
    assert_eq!(record.limit_resets_at.as_deref(), Some("6pm"));
    // Initial attempt + at most 3 switches = 4 total turn attempts.
    assert_eq!(host.prompts_seen.len(), 4);
}

#[tokio::test]
async fn improve_phase_usage_limit_restores_partial_edits_and_pauses_cleanly() {
    let mut record = sample_record();
    record.improve = Some(Improve { lenses: vec![Lens::Security], rounds: 1 });
    let mut host = FakeLoopHost::new(
        vec![
            TurnOutcome::Done { run_id: Some("r1".into()), cost_usd: Some(0.10) },
            TurnOutcome::UsageLimit {
                run_id: Some("r2".into()),
                cost_usd: Some(0.05),
                resets_at: Some("9pm".into()),
                resets_at_epoch: None,
            },
        ],
        vec![vec![fail_check("c1")], vec![pass_check("c1")]],
        vec![false],
    );
    // Snapshot sequence: before improve ("t0"), left after aborted improve ("t1"), check before restore ("t1").
    host.snapshots =
        VecDeque::from([Some("t0 h0 refs/heads/b".into()), Some("t1 h0 refs/heads/b".into()), Some("t1 h0 refs/heads/b".into())]);

    drive(&mut host, &mut record, Start::Goal("Fix login bug".into()), &PromptWords::default()).await;

    assert_eq!(record.state, LoopState::Paused);
    assert_eq!(record.pause_reason.as_deref(), Some("usageLimit"));
    assert_eq!(record.limit_resets_at.as_deref(), Some("9pm"));
    assert_eq!(host.restored, vec!["t0 h0 refs/heads/b"]);
    assert!(record.improvements.is_empty(), "aborted improvement is popped so resume retries the lens");
    assert!((record.cost_usd - 0.15).abs() < 1e-6);
}

/// MC-230: the loop's cost is the sum of its parts, and no run of it is lost.
fn parts(record: &LoopRecord) -> f64 {
    let turns = record.iterations.iter().map(|i| i.cost_usd).chain(record.improvements.iter().map(|i| i.cost_usd));
    turns.sum::<f64>() + record.cut_off.as_ref().map_or(0.0, |cut| cut.cost_usd)
}

fn limit(run: &str, cost: f64) -> TurnOutcome {
    TurnOutcome::UsageLimit { run_id: Some(run.into()), cost_usd: Some(cost), resets_at: None, resets_at_epoch: None }
}

fn done(run: &str, cost: f64) -> TurnOutcome {
    TurnOutcome::Done { run_id: Some(run.into()), cost_usd: Some(cost) }
}

#[tokio::test]
async fn a_switched_turn_keeps_the_run_that_reached_its_limit() {
    let mut record = sample_record();
    let mut host =
        FakeLoopHost::new(vec![limit("r1", 1.0), done("r2", 2.0)], vec![vec![fail_check("c1")], vec![pass_check("c1")]], vec![true]);
    drive(&mut host, &mut record, Start::Goal("Fix".into()), &PromptWords::default()).await;
    let turn = &record.iterations[0];
    assert_eq!((turn.earlier_runs.as_slice(), turn.run_id.as_deref()), (["r1".to_string()].as_slice(), Some("r2")));
    assert_eq!(record.run_ids(), ["r1", "r2"]);
    assert_eq!(host.changes_of, [vec!["r1".to_string(), "r2".to_string()]], "what both changed is counted");
    assert_eq!((record.cost_usd, parts(&record)), (3.0, 3.0));
}

#[tokio::test]
async fn a_turn_a_pause_cut_off_is_taken_over_by_the_turn_that_goes_on() {
    let mut record = sample_record();
    let mut host = FakeLoopHost::new(vec![limit("r1", 1.0)], vec![vec![fail_check("c1")]], vec![false]);
    drive(&mut host, &mut record, Start::Goal("Fix".into()), &PromptWords::default()).await;
    assert_eq!((record.iterations.len(), record.cost_usd, parts(&record)), (0, 1.0, 1.0));

    let mut record: LoopRecord = serde_json::from_str(&serde_json::to_string(&record).unwrap()).unwrap();
    record.state = LoopState::Running;
    let mut host = FakeLoopHost::new(vec![done("r2", 2.0)], vec![vec![pass_check("c1")]], vec![]);
    let start = record.resume_start(&PromptWords::default());
    drive(&mut host, &mut record, start, &PromptWords::default()).await;
    assert_eq!((record.iterations.len(), record.run_ids()), (1, vec!["r1".to_string(), "r2".to_string()]));
    assert_eq!((record.cost_usd, parts(&record), record.cut_off), (3.0, 3.0, None));
}

#[tokio::test]
async fn a_repair_a_pause_cut_off_is_a_turn_when_it_had_already_done_it() {
    let mut record = sample_record();
    let mut host = FakeLoopHost::new(
        vec![done("r1", 1.0), limit("r2", 0.5)],
        vec![vec![fail_check("c1")], vec![fail_check("c1")], vec![fail_check("c1")]],
        vec![false],
    );
    drive(&mut host, &mut record, Start::Goal("Fix".into()), &PromptWords::default()).await;
    assert_eq!((record.state, record.iterations.len()), (LoopState::Paused, 1));
    assert_eq!((record.cost_usd, parts(&record)), (1.5, 1.5));

    record.state = LoopState::Running;
    let mut host = FakeLoopHost::new(vec![], vec![vec![pass_check("c1")]], vec![]);
    let start = record.resume_start(&PromptWords::default());
    assert_eq!(start, Start::Check);
    drive(&mut host, &mut record, start, &PromptWords::default()).await;
    assert_eq!((record.state, record.iterations.len()), (LoopState::Passed, 2));
    assert_eq!(record.iterations[1].run_id.as_deref(), Some("r2"));
    assert_eq!(record.iterations[1].outcome, IterationOutcome::Passed);
    assert_eq!((record.cost_usd, parts(&record), record.cut_off), (1.5, 1.5, None));
}

#[tokio::test]
async fn fresh_repair_receives_only_last_round_and_keeps_limit_costs() {
    let mut record = sample_record();
    record.fresh_context = true;
    let mut host = FakeLoopHost::new(
        vec![limit("r1", 1.0), done("r2", 2.0), done("r3", 3.0)],
        vec![vec![fail_check("c1")], vec![fail_check("c1")], vec![fail_check("c1")], vec![pass_check("c1")]],
        vec![true],
    );
    drive(&mut host, &mut record, Start::Goal("initial prompt only".into()), &PromptWords::default()).await;
    assert_eq!(record.state, LoopState::Passed);
    assert_eq!(host.prompts_seen[0], host.prompts_seen[1]);
    let repair = &host.prompts_seen[2];
    for text in ["Fix login bug", "tests pass", "summary of r2", "r1.rs", "r2.rs"] {
        assert!(repair.contains(text), "{repair}");
    }
    assert!(!repair.contains("initial prompt only") && !repair.contains("summary of r1"));
    assert_eq!(record.run_ids(), ["r1", "r2", "r3"]);
    assert_eq!((record.cost_usd, parts(&record)), (6.0, 6.0));
}

/// docs/loops-contract.md: the handoff holds "up to 40 changed paths ..., including files from earlier runs of the same turn".
/// A turn that switched agents once (r2 after r1) and was then paused by the limit goes on after the pause.
#[tokio::test]
async fn a_fresh_resume_after_a_pause_keeps_the_turns_earlier_files() {
    let mut record = sample_record();
    record.fresh_context = true;
    // baseline fails; r1 reaches the limit and the loop switches; r2 reaches it too and nothing is left to switch to: paused.
    let mut host = FakeLoopHost::new(vec![limit("r1", 1.0), limit("r2", 1.0)], vec![vec![fail_check("c1")]], vec![true, false]);
    drive(&mut host, &mut record, Start::Goal("Fix".into()), &PromptWords::default()).await;
    assert_eq!(record.state, LoopState::Paused);
    assert_eq!(record.cut_off.as_ref().map(|c| c.runs.clone()), Some(vec!["r1".to_string(), "r2".to_string()]));

    record.state = LoopState::Running;
    let mut host = FakeLoopHost::new(vec![done("r3", 1.0)], vec![vec![pass_check("c1")]], vec![]);
    let start = record.resume_start(&PromptWords::default());
    drive(&mut host, &mut record, start, &PromptWords::default()).await;
    let resumed = &host.prompts_seen[0];
    assert!(resumed.contains("r2.rs"), "{resumed}");
    assert!(resumed.contains("r1.rs"), "the same turn's earlier run r1 changed r1.rs: {resumed}");
}

/// An improvement that failed the checks is taken back (git restore). The next turn starts a new conversation.
#[tokio::test]
async fn a_fresh_handoff_does_not_pass_off_a_reverted_improvement() {
    let mut record = sample_record();
    record.fresh_context = true;
    record.improve = Some(Improve { lenses: vec![Lens::Security, Lens::Correctness], rounds: 1 });
    let mut host = FakeLoopHost::new(
        vec![done("r1", 1.0), done("r2", 1.0), done("r3", 1.0)],
        // baseline fails, r1 passes, the security improvement r2 breaks the check
        // (a failed check is run a second time before it counts)
        vec![vec![fail_check("c1")], vec![pass_check("c1")], vec![fail_check("c1")], vec![fail_check("c1")]],
        vec![],
    );
    host.snapshots = VecDeque::from([
        Some("t1 h0 refs/heads/b".into()), // before the security improvement
        Some("t2 h0 refs/heads/b".into()), // what r2 left
        Some("t2 h0 refs/heads/b".into()), // unchanged before the restore
        Some("t1 h0 refs/heads/b".into()), // before the correctness improvement
        Some("t1 h0 refs/heads/b".into()), // r3 changed nothing
    ]);
    drive(&mut host, &mut record, Start::Goal("Fix".into()), &PromptWords::default()).await;
    assert_eq!(host.restored.len(), 1, "r2 was taken back");
    let next = &host.prompts_seen[2];
    assert!(!next.contains("r2.rs") && next.contains("r1.rs") && next.contains(r#""revertedRuns":["r2"]"#), "{next}");
}
