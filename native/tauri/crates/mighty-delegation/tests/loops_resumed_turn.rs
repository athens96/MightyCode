//! MC-245: a repair turn that went on while the app was closed, after an improvement an earlier quit had cut off, is booked to the
//! repair iteration, not to the stale unfinished improvement. Found by the 0.7.0 release review (adversary A).

use std::collections::VecDeque;

use mighty_delegation::loops::{
    APP_CLOSED, Baseline, Changes, CheckResult, Control, Criterion, Guard, Improve, ImprovementOutcome, IterationOutcome, Lens, LoopHost,
    LoopRecord, LoopState, PromptWords, Start, TurnOutcome, command_criterion, criteria_hash, drive,
};
use mighty_delegation::verify::RoundResult;

#[derive(Default)]
struct Host {
    turns: VecDeque<TurnOutcome>,
    rest: VecDeque<(TurnOutcome, Vec<String>)>,
    checks: VecDeque<bool>,
    prompts: Vec<String>,
    tree: u32,
}

impl LoopHost for Host {
    async fn turn(&mut self, prompt: String) -> TurnOutcome {
        self.prompts.push(prompt);
        self.tree += 1;
        self.turns.pop_front().expect("a turn nobody scripted")
    }
    async fn rest_of_turn(&mut self) -> (TurnOutcome, Vec<String>) {
        self.tree += 1;
        self.rest.pop_front().expect("no turn was left running")
    }
    async fn check(&mut self, criteria: &[Criterion]) -> Vec<CheckResult> {
        let pass = self.checks.pop_front().unwrap_or(true);
        criteria
            .iter()
            .map(|c| CheckResult {
                id: c.id.clone(),
                passed: Some(pass),
                commands: Vec::new(),
                browser: None,
                summary: if pass { "ok" } else { "1 failed" }.into(),
                duration_ms: 1,
            })
            .collect()
    }
    async fn guard(&mut self) -> Guard {
        Guard::default()
    }
    async fn changes(&mut self, _runs: &[String]) -> Changes {
        Changes { files: 3, added: 9, removed: 1 }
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
        format!("2026-12-04T08:19:{:02}Z", self.tree)
    }
    fn summarize(&mut self, _round: &RoundResult) -> String {
        "1 failed".into()
    }
    fn update(&mut self, _record: &LoopRecord) {}
    async fn snapshot(&mut self) -> Option<String> {
        Some(format!("tree{} commit", self.tree))
    }
}

fn record() -> LoopRecord {
    let mut criterion = command_criterion("test", "npm test");
    criterion.id = "c1".into();
    let mut record = LoopRecord::draft("l".into(), "p", "w", "goal", vec![criterion]);
    record.criteria_hash = criteria_hash(&record.criteria);
    record.state = LoopState::Running;
    record.baseline = Some(Baseline::default());
    record.improve = Some(Improve { lenses: vec![Lens::Ux], rounds: 1 });
    record
}

#[tokio::test]
async fn a_repair_turn_that_went_on_is_that_iterations_own() {
    let words = PromptWords::default();
    let mut host = Host::default();
    let mut record = record();

    // 1. The goal passes; the app quits during the improvement turn (nothing takes it back: no background run).
    host.turns.extend([TurnOutcome::Done { run_id: Some("goal".into()), cost_usd: Some(1.0) }, TurnOutcome::AppClosed]);
    drive(&mut host, &mut record, Start::Goal("goal".into()), &words).await;
    assert_eq!((record.state, record.pause_reason.as_deref()), (LoopState::Paused, Some(APP_CLOSED)));
    assert_eq!(record.improvements[0].outcome, ImprovementOutcome::Unfinished);

    // 2. The person presses 계속: the checks fail on what the improvement left, a repair turn starts, and the app quits again. This
    //    time the run goes on in the background.
    record.state = LoopState::Running;
    host.checks.push_back(false);
    host.checks.push_back(false);
    host.turns.push_back(TurnOutcome::AppClosed);
    drive(&mut host, &mut record, Start::Check, &words).await;
    assert_eq!((record.state, record.pause_reason.as_deref()), (LoopState::Paused, Some(APP_CLOSED)));
    assert_eq!(record.iterations.len(), 2, "the repair turn is iteration 2");

    // 3. The app is back and takes the repair turn's run back (loops.rs `take_back` -> Start::Underway). It ends well; the checks pass.
    record.state = LoopState::Running;
    host.rest.push_back((TurnOutcome::Done { run_id: Some("repair".into()), cost_usd: Some(0.5) }, Vec::new()));
    drive(&mut host, &mut record, Start::Underway, &words).await;

    let repair = &record.iterations[1];
    let improvement = &record.improvements[0];
    assert_eq!(
        repair.run_id.as_deref(),
        Some("repair"),
        "the turn that went on is the repair iteration's (contract: 'the turn is one iteration')"
    );
    assert_eq!(repair.outcome, IterationOutcome::Passed);
    assert_ne!(improvement.run_id.as_deref(), Some("repair"), "the improvement was given the repair turn's run");
}
