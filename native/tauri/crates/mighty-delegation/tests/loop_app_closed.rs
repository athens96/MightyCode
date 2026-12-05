//! MC-237: a loop whose app quits during a turn goes on with that turn when the app is back.

use std::collections::VecDeque;

use mighty_delegation::loops::{
    APP_CLOSED, Baseline, Changes, CheckResult, Control, Criterion, Guard, Improve, ImprovementOutcome, IterationOutcome, Lens, LoopHost,
    LoopRecord, LoopState, LoopStop, PromptWords, Start, TurnOutcome, command_criterion, criteria_hash, drive,
};
use mighty_delegation::verify::RoundResult;

#[derive(Default)]
struct Host {
    turns: VecDeque<TurnOutcome>,
    rest: VecDeque<(TurnOutcome, Vec<String>)>,
    prompts: usize,
    changes_of: Vec<Vec<String>>,
}

impl LoopHost for Host {
    async fn turn(&mut self, _prompt: String) -> TurnOutcome {
        self.prompts += 1;
        self.turns.pop_front().expect("a turn nobody scripted")
    }
    async fn rest_of_turn(&mut self) -> (TurnOutcome, Vec<String>) {
        self.rest.pop_front().expect("no turn was left running")
    }
    async fn check(&mut self, criteria: &[Criterion]) -> Vec<CheckResult> {
        let passed = |c: &Criterion| CheckResult {
            id: c.id.clone(),
            passed: Some(true),
            commands: Vec::new(),
            browser: None,
            summary: "ok".into(),
            duration_ms: 1,
        };
        criteria.iter().map(passed).collect()
    }
    async fn guard(&mut self) -> Guard {
        Guard::default()
    }
    async fn changes(&mut self, runs: &[String]) -> Changes {
        self.changes_of.push(runs.to_vec());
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
        "2026-12-04T08:19:52Z".into()
    }
    fn summarize(&mut self, _round: &RoundResult) -> String {
        String::new()
    }
    fn update(&mut self, _record: &LoopRecord) {}
    async fn snapshot(&mut self) -> Option<String> {
        Some("tree".into())
    }
}

fn record() -> LoopRecord {
    let mut criterion = command_criterion("test", "npm test");
    criterion.id = "c1".into();
    let mut record = LoopRecord::draft("l".into(), "p", "w", "goal", vec![criterion]);
    record.criteria_hash = criteria_hash(&record.criteria);
    record.state = LoopState::Running;
    record.baseline = Some(Baseline::default());
    record
}

fn done(run: &str) -> TurnOutcome {
    TurnOutcome::Done { run_id: Some(run.into()), cost_usd: Some(0.5) }
}

async fn quit_during_the_goal(host: &mut Host) -> LoopRecord {
    let mut record = record();
    host.turns.push_back(TurnOutcome::AppClosed);
    drive(host, &mut record, Start::Goal("goal".into()), &PromptWords::default()).await;
    record
}

#[tokio::test]
async fn quitting_the_app_pauses_the_loop_and_is_not_the_persons_stop() {
    let record = quit_during_the_goal(&mut Host::default()).await;
    assert_eq!((record.state, record.stop_reason), (LoopState::Paused, None));
    assert_eq!(record.pause_reason.as_deref(), Some(APP_CLOSED));
}

#[tokio::test]
async fn the_turn_that_went_on_is_the_loops_own_and_is_checked() {
    let mut host = Host::default();
    let mut record = quit_during_the_goal(&mut host).await;
    record.state = LoopState::Running;
    host.rest.push_back((done("after"), vec!["before".into()]));
    drive(&mut host, &mut record, Start::Underway, &PromptWords::default()).await;

    assert_eq!(record.state, LoopState::Passed);
    assert_eq!((host.prompts, record.iterations.len()), (1, 1), "nothing is asked again");
    let turn = &record.iterations[0];
    // The report shows the answer of `run_id`.
    assert_eq!((turn.run_id.as_deref(), turn.earlier_runs.as_slice()), (Some("after"), ["before".to_string()].as_slice()));
    assert_eq!((turn.outcome, turn.changed_files, turn.cost_usd), (IterationOutcome::Passed, 3, 0.5));
    assert_eq!(host.changes_of, [["before", "after"]]);
    assert_eq!((record.pause_reason, record.cost_usd), (None, 0.5));
}

#[tokio::test]
async fn an_app_that_quits_again_leaves_it_paused_again() {
    let mut host = Host::default();
    let mut record = quit_during_the_goal(&mut host).await;
    record.state = LoopState::Running;
    host.rest.push_back((TurnOutcome::AppClosed, Vec::new()));
    drive(&mut host, &mut record, Start::Underway, &PromptWords::default()).await;
    assert_eq!((record.state, record.pause_reason.as_deref()), (LoopState::Paused, Some(APP_CLOSED)));
    assert_eq!(record.iterations[0].outcome, IterationOutcome::Stopped);
}

#[tokio::test]
async fn a_turn_the_person_ends_after_the_restart_is_theirs() {
    let mut host = Host::default();
    let mut record = quit_during_the_goal(&mut host).await;
    record.state = LoopState::Running;
    host.rest.push_back((TurnOutcome::Person, Vec::new()));
    drive(&mut host, &mut record, Start::Underway, &PromptWords::default()).await;
    assert_eq!((record.state, record.stop_reason), (LoopState::Stopped, Some(LoopStop::Person)));
}

#[tokio::test]
async fn an_improvement_goes_on_too() {
    let mut host = Host::default();
    let mut record = record();
    record.improve = Some(Improve { lenses: vec![Lens::Ux], rounds: 1 });
    host.turns.extend([done("goal"), TurnOutcome::AppClosed]);
    drive(&mut host, &mut record, Start::Goal("goal".into()), &PromptWords::default()).await;
    assert_eq!((record.state, record.improvements[0].outcome), (LoopState::Paused, ImprovementOutcome::Unfinished));

    record.state = LoopState::Running;
    host.rest.push_back((done("ux"), Vec::new()));
    drive(&mut host, &mut record, Start::Underway, &PromptWords::default()).await;
    assert_eq!(record.state, LoopState::Passed);
    assert_eq!((record.improvements.len(), record.improvements[0].run_id.as_deref()), (1, Some("ux")));
    assert_eq!(record.iterations[0].run_id.as_deref(), Some("goal"));
}

#[test]
fn a_restart_tells_the_apps_end_from_the_persons_pause() {
    assert_eq!(record().after_restart().pause_reason.as_deref(), Some(APP_CLOSED));
    let mut asked = record();
    asked.pausing = true;
    let asked = asked.after_restart();
    assert_eq!((asked.state, asked.pausing, asked.pause_reason), (LoopState::Paused, false, None));
}
