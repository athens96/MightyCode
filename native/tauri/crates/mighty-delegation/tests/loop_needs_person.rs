//! MC-489: a loop's turn that stopped on something only the person may decide (MC-426's account switch) pauses the loop with that
//! reason instead of failing it; the turn counts as cut off, so 계속 goes on from it once the person chose on the pane's card.

use std::collections::VecDeque;

use mighty_delegation::loops::{
    ACCOUNT_SWITCH, Changes, CheckResult, Control, Criterion, Guard, Improve, Lens, LoopHost, LoopRecord, LoopState, LoopStop, PromptWords,
    Start, TurnOutcome, command_criterion, criteria_hash, drive, normalize_criteria,
};
use mighty_delegation::verify::{CommandResult, RoundResult};

struct NeedsHost {
    turns: VecDeque<TurnOutcome>,
    checks: VecDeque<Vec<CheckResult>>,
    person_acted: bool,
    snapshots: VecDeque<Option<String>>,
    restored: Vec<String>,
    handle_limit_calls: usize,
}

impl NeedsHost {
    fn new(turns: Vec<TurnOutcome>, checks: Vec<Vec<CheckResult>>) -> Self {
        Self {
            turns: turns.into(),
            checks: checks.into(),
            person_acted: false,
            snapshots: VecDeque::new(),
            restored: Vec::new(),
            handle_limit_calls: 0,
        }
    }
}

impl LoopHost for NeedsHost {
    async fn turn(&mut self, _prompt: String) -> TurnOutcome {
        self.turns.pop_front().unwrap_or(TurnOutcome::Done { run_id: None, cost_usd: None })
    }

    async fn check(&mut self, criteria: &[Criterion]) -> Vec<CheckResult> {
        self.checks.pop_front().unwrap_or_else(|| criteria.iter().map(|c| check(&c.id, true)).collect())
    }

    async fn guard(&mut self) -> Guard {
        Guard::default()
    }

    async fn changes(&mut self, _runs: &[String]) -> Changes {
        Changes { files: 1, added: 3, removed: 0 }
    }

    fn control(&mut self) -> Control {
        Control::Go
    }

    fn person_acted(&mut self) -> bool {
        self.person_acted
    }

    fn elapsed_minutes(&mut self) -> f64 {
        1.0
    }

    fn now(&mut self) -> String {
        "2026-12-18T00:00:00Z".into()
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
        Some("reverted".into())
    }

    async fn handle_usage_limit(
        &mut self,
        _record: &mut LoopRecord,
        _prompt: &str,
        _resets_at: Option<&str>,
        _resets_at_epoch: Option<i64>,
    ) -> bool {
        self.handle_limit_calls += 1;
        true
    }
}

fn sample_record() -> LoopRecord {
    let criteria = normalize_criteria(vec![command_criterion("tests", "npm test")]).unwrap();
    let mut rec = LoopRecord::draft("loop-needs".into(), "pane-1", "ws-1", "Goal", criteria);
    rec.criteria_hash = criteria_hash(&rec.criteria);
    rec.state = LoopState::Running;
    // A fallback agent is on: a stop only the person may decide must still never switch agents.
    rec.usage_limit_fallback = Some("auto".into());
    rec
}

fn check(id: &str, passed: bool) -> CheckResult {
    CheckResult {
        id: id.into(),
        passed: Some(passed),
        commands: vec![CommandResult {
            name: id.into(),
            command: "npm test".into(),
            passed,
            exit_code: Some(if passed { 0 } else { 1 }),
            timed_out: false,
            duration_ms: 10,
            output: if passed { "1 passed".into() } else { "1 failed".into() },
            error: None,
        }],
        browser: None,
        summary: if passed { "passed".into() } else { "failed".into() },
        duration_ms: 10,
    }
}

fn needs(run: &str) -> TurnOutcome {
    TurnOutcome::NeedsPerson { run_id: Some(run.into()), cost_usd: Some(0.1), reason: ACCOUNT_SWITCH.into() }
}

#[tokio::test]
async fn an_account_switch_stop_pauses_the_loop_for_the_person_and_counts_the_turn_as_cut_off() {
    let mut record = sample_record();
    let mut host = NeedsHost::new(vec![needs("r1")], vec![vec![check("c1", false)]]);

    drive(&mut host, &mut record, Start::Goal("Goal".into()), &PromptWords::default()).await;

    assert_eq!(record.state, LoopState::Paused, "{record:?}");
    assert_eq!(record.pause_reason.as_deref(), Some(ACCOUNT_SWITCH));
    assert_eq!(record.stop_reason, None, "a pause is not an end");
    assert_eq!(host.handle_limit_calls, 0, "the person decides; no other agent takes the turn over");
    assert!(record.iterations.is_empty(), "the stopped turn is no turn of its own");
    let cut = record.cut_off.as_ref().expect("the turn is kept as cut off");
    assert_eq!(cut.runs, vec!["r1".to_string()]);
    assert!((record.cost_usd - 0.1).abs() < 1e-9);

    // The person chose on the card, then pressed 계속: the loop goes on from the cut-off turn and the run it stopped in stays its own.
    record.state = LoopState::Running;
    let start = record.resume_start(&PromptWords::default());
    let mut host = NeedsHost::new(vec![TurnOutcome::Done { run_id: Some("r2".into()), cost_usd: Some(0.2) }], vec![]);
    drive(&mut host, &mut record, start, &PromptWords::default()).await;

    assert_eq!(record.state, LoopState::Passed, "{record:?}");
    assert_eq!(record.pause_reason, None);
    assert_eq!(record.iterations.len(), 1);
    assert_eq!(record.iterations[0].earlier_runs, vec!["r1".to_string()]);
    assert_eq!(record.iterations[0].run_id.as_deref(), Some("r2"));
    assert!((record.cost_usd - 0.3).abs() < 1e-9);
}

#[tokio::test]
async fn an_account_switch_stop_after_the_person_acted_ends_the_loop_as_theirs() {
    let mut record = sample_record();
    let mut host = NeedsHost::new(vec![needs("r1")], vec![vec![check("c1", false)]]);
    host.person_acted = true;

    drive(&mut host, &mut record, Start::Goal("Goal".into()), &PromptWords::default()).await;

    assert_eq!(record.state, LoopState::Stopped);
    assert_eq!(record.stop_reason, Some(LoopStop::Person));
}

#[tokio::test]
async fn an_account_switch_stop_in_an_improvement_takes_it_back_and_pauses() {
    let mut record = sample_record();
    record.improve = Some(Improve { lenses: vec![Lens::Security], rounds: 1 });
    let mut host = NeedsHost::new(
        vec![TurnOutcome::Done { run_id: Some("r1".into()), cost_usd: Some(0.1) }, needs("r2")],
        vec![vec![check("c1", false)], vec![check("c1", true)]],
    );
    // Before the improvement; after its stopped turn (another tree), read twice to be sure nothing is writing.
    host.snapshots =
        VecDeque::from([Some("t0 h0 refs/heads/b".into()), Some("t1 h0 refs/heads/b".into()), Some("t1 h0 refs/heads/b".into())]);

    drive(&mut host, &mut record, Start::Goal("Goal".into()), &PromptWords::default()).await;

    assert_eq!(record.state, LoopState::Paused, "{record:?}");
    assert_eq!(record.pause_reason.as_deref(), Some(ACCOUNT_SWITCH));
    assert_eq!(host.restored, vec!["t0 h0 refs/heads/b".to_string()], "what the stopped improvement changed is taken back");
    assert!(record.improvements.is_empty(), "the stopped improvement is no turn of its own");
    assert!(record.cut_off.is_some());
    assert_eq!(host.handle_limit_calls, 0);
}
