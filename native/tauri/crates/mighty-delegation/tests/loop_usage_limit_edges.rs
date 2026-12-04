//! Correctness regression tests for loop usage-limit edge cases (Fix 3):
//! - If the person acted in the loop pane while a turn ended with `UsageLimit`, the loop must stop with `LoopStop::Person`
//!   WITHOUT switching the pane's agent or retrying under them (both in `drive` and in `improved`).
//! - If the daily budget is already exhausted when a turn ends with `UsageLimit`, the loop must NOT switch to another paid agent:
//!   `drive` stops with `LoopStop::Budget`, and `improved` restores partial edits and ends improvements with `ImproveEnd::Budget`.

use std::collections::VecDeque;

use mighty_delegation::loops::{
    Changes, CheckResult, Control, Criterion, Guard, Improve, ImproveEnd, Lens, LoopHost, LoopRecord, LoopState, LoopStop, PromptWords,
    Start, TurnOutcome, command_criterion, criteria_hash, drive, normalize_criteria,
};
use mighty_delegation::verify::{CommandResult, RoundResult};

struct EdgeHost {
    turns: VecDeque<TurnOutcome>,
    checks: VecDeque<Vec<CheckResult>>,
    person_acted_seq: VecDeque<bool>,
    budget_seq: VecDeque<bool>,
    snapshots: VecDeque<Option<String>>,
    restored: Vec<String>,
    handle_limit_calls: usize,
}

impl EdgeHost {
    fn new(turns: Vec<TurnOutcome>, checks: Vec<Vec<CheckResult>>) -> Self {
        Self {
            turns: turns.into(),
            checks: checks.into(),
            person_acted_seq: VecDeque::new(),
            budget_seq: VecDeque::new(),
            snapshots: VecDeque::new(),
            restored: Vec::new(),
            handle_limit_calls: 0,
        }
    }
}

impl LoopHost for EdgeHost {
    async fn turn(&mut self, _prompt: String) -> TurnOutcome {
        self.turns.pop_front().unwrap_or(TurnOutcome::Done { run_id: None, cost_usd: None })
    }

    async fn check(&mut self, criteria: &[Criterion]) -> Vec<CheckResult> {
        self.checks.pop_front().unwrap_or_else(|| criteria.iter().map(|c| pass_check(&c.id)).collect())
    }

    async fn guard(&mut self) -> Guard {
        Guard::default()
    }

    async fn changes(&mut self, _run_id: Option<&str>) -> Changes {
        Changes { files: 1, added: 3, removed: 0 }
    }

    fn control(&mut self) -> Control {
        Control::Go
    }

    fn person_acted(&mut self) -> bool {
        self.person_acted_seq.pop_front().unwrap_or(false)
    }

    fn budget_allows(&mut self) -> bool {
        self.budget_seq.pop_front().unwrap_or(true)
    }

    fn elapsed_minutes(&mut self) -> f64 {
        1.0
    }

    fn now(&mut self) -> String {
        "2026-12-04T00:00:00Z".into()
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
    let mut rec = LoopRecord::draft("loop-edge".into(), "pane-1", "ws-1", "Goal", criteria);
    rec.criteria_hash = criteria_hash(&rec.criteria);
    rec.state = LoopState::Running;
    rec.usage_limit_fallback = Some("auto".into());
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
async fn drive_stops_for_person_without_switching_agent_on_usage_limit() {
    let mut record = sample_record();
    let mut host = EdgeHost::new(
        vec![TurnOutcome::UsageLimit {
            run_id: Some("r1".into()),
            cost_usd: Some(0.1),
            resets_at: Some("5pm".into()),
            resets_at_epoch: None,
        }],
        vec![vec![fail_check("c1")]],
    );
    host.person_acted_seq = VecDeque::from([true]);

    drive(&mut host, &mut record, Start::Goal("Goal".into()), &PromptWords::default()).await;

    assert_eq!(record.state, LoopState::Stopped);
    assert_eq!(record.stop_reason, Some(LoopStop::Person));
    assert_eq!(host.handle_limit_calls, 0, "must never switch the pane's agent after the person took over");
}

#[tokio::test]
async fn drive_stops_for_budget_without_switching_to_another_paid_agent_on_usage_limit() {
    let mut record = sample_record();
    let mut host = EdgeHost::new(
        vec![TurnOutcome::UsageLimit {
            run_id: Some("r1".into()),
            cost_usd: Some(5.0),
            resets_at: Some("5pm".into()),
            resets_at_epoch: None,
        }],
        vec![vec![fail_check("c1")]],
    );
    host.budget_seq = VecDeque::from([false]);

    drive(&mut host, &mut record, Start::Goal("Goal".into()), &PromptWords::default()).await;

    assert_eq!(record.state, LoopState::Failed);
    assert_eq!(record.stop_reason, Some(LoopStop::Budget));
    assert_eq!(host.handle_limit_calls, 0, "must never switch to another paid agent when daily budget is exhausted");
}

#[tokio::test]
async fn improve_restores_and_ends_with_budget_when_budget_exhausted_on_usage_limit() {
    let mut record = sample_record();
    record.improve = Some(Improve { lenses: vec![Lens::Security], rounds: 1 });
    let mut host = EdgeHost::new(
        vec![
            TurnOutcome::Done { run_id: Some("r1".into()), cost_usd: Some(0.1) },
            TurnOutcome::UsageLimit {
                run_id: Some("r2".into()),
                cost_usd: Some(5.0),
                resets_at: Some("9pm".into()),
                resets_at_epoch: None,
            },
        ],
        vec![vec![fail_check("c1")], vec![pass_check("c1")]],
    );
    // Budget allows starting the improve turn, then is exhausted once the limit-hit turn ends.
    host.budget_seq = VecDeque::from([true, false]);
    // Snapshots: before improve ("t0"), after aborted turn ("t1"), check before restore ("t1").
    host.snapshots =
        VecDeque::from([Some("t0 h0 refs/heads/b".into()), Some("t1 h0 refs/heads/b".into()), Some("t1 h0 refs/heads/b".into())]);

    drive(&mut host, &mut record, Start::Goal("Goal".into()), &PromptWords::default()).await;

    // Criteria already passed before improve, so ending improvements for budget passes the loop cleanly after restoring partial edits.
    assert_eq!(record.state, LoopState::Passed);
    assert_eq!(record.improve_end, Some(ImproveEnd::Budget));
    assert_eq!(host.handle_limit_calls, 0, "must not switch to another paid agent once budget is exhausted");
    assert_eq!(host.restored, vec!["t0 h0 refs/heads/b"]);
    assert!(record.improvements.is_empty());
}
