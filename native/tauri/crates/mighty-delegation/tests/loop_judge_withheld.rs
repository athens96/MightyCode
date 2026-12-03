//! MC-218: a judgement the loop's own work kept from the judge (on an SSH machine, a folder too large to hand over) is no pass: the
//! loop pauses with "judgeWithheld" for the person. A judgement missing for the person's side (no judge agent) still passes, said.

use std::collections::VecDeque;

use mighty_delegation::loops::{
    Baseline, Changes, CheckResult, Control, Criterion, Guard, Judgement, LoopHost, LoopRecord, LoopState, LoopStop, PromptWords,
    Start, TurnOutcome, Verdict, command_criterion, criteria_hash, drive,
};
use mighty_delegation::verify::{CommandResult, RoundResult};

struct Host {
    turns: usize,
    verdicts: VecDeque<Verdict>,
    judged: usize,
}

impl LoopHost for Host {
    async fn turn(&mut self, _prompt: String) -> TurnOutcome {
        self.turns += 1;
        TurnOutcome::Done { run_id: Some("r".into()), cost_usd: Some(0.1) }
    }
    async fn check(&mut self, criteria: &[Criterion]) -> Vec<CheckResult> {
        criteria
            .iter()
            .map(|c| CheckResult {
                id: c.id.clone(),
                passed: Some(true),
                commands: vec![CommandResult {
                    name: c.id.clone(),
                    command: "x".into(),
                    passed: true,
                    exit_code: Some(0),
                    timed_out: false,
                    duration_ms: 1,
                    output: String::new(),
                    error: None,
                }],
                browser: None,
                summary: String::new(),
                duration_ms: 1,
            })
            .collect()
    }
    async fn guard(&mut self) -> Guard {
        Guard { tests_at_start: 5, tests_now: 10, ..Guard::default() }
    }
    async fn changes(&mut self, _run_id: Option<&str>) -> Changes {
        Changes { files: 1, added: 1, removed: 0 }
    }
    fn control(&mut self) -> Control {
        Control::Go
    }
    fn budget_allows(&mut self) -> bool {
        true
    }
    fn elapsed_minutes(&mut self) -> f64 {
        0.0
    }
    fn now(&mut self) -> String {
        "2026-12-03T00:00:00Z".into()
    }
    fn summarize(&mut self, _round: &RoundResult) -> String {
        String::new()
    }
    fn update(&mut self, _record: &LoopRecord) {}
    async fn judge(&mut self, _record: &LoopRecord) -> Option<Judgement> {
        self.judged += 1;
        Some(Judgement {
            at: String::new(),
            verdict: self.verdicts.pop_front().unwrap_or(Verdict::Met),
            reason: "the remote copy is too large".into(),
            agent: None,
            model: None,
            same_agent: false,
            cost_usd: 0.0,
        })
    }
}

fn record() -> LoopRecord {
    let criterion = command_criterion("c1", "npm test");
    let mut record = LoopRecord::draft("l".into(), "p", "w", "goal", vec![criterion]);
    record.criteria_hash = criteria_hash(&record.criteria);
    record.state = LoopState::Running;
    record.baseline = Some(Baseline::default());
    record.judge = Some("auto".into());
    record
}

fn run(host: &mut Host, record: &mut LoopRecord, start: Start) {
    let words = PromptWords { rules: "Rules.".into(), ..PromptWords::default() };
    tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(drive(host, record, start, &words));
}

#[test]
fn a_judgement_the_work_withheld_pauses_the_loop_and_never_passes_it() {
    let mut host = Host { turns: 0, verdicts: VecDeque::from([Verdict::Withheld]), judged: 0 };
    let mut record = record();
    run(&mut host, &mut record, Start::Goal("g".into()));
    assert_eq!((record.state, record.pause_reason.as_deref()), (LoopState::Paused, Some("judgeWithheld")));
    assert_ne!(record.stop_reason, Some(LoopStop::Passed));
    assert_eq!(record.judgements.iter().map(|j| j.verdict).collect::<Vec<_>>(), [Verdict::Withheld]);
    assert_eq!(host.turns, 1, "no repair turn is asked for what the person must decide");

    // The person cleared the folder and goes on: checked and judged again, and this time it passes.
    run(&mut host, &mut record, Start::Check);
    assert_eq!((record.state, record.pause_reason.as_deref()), (LoopState::Passed, None));
    assert_eq!(host.judged, 2);
}

#[test]
fn a_judgement_missing_on_the_persons_side_still_passes_said() {
    let mut host = Host { turns: 0, verdicts: VecDeque::from([Verdict::Unavailable]), judged: 0 };
    let mut record = record();
    run(&mut host, &mut record, Start::Goal("g".into()));
    assert_eq!(record.state, LoopState::Passed);
    assert_eq!(record.judgements.iter().map(|j| j.verdict).collect::<Vec<_>>(), [Verdict::Unavailable]);
}

#[test]
fn the_verdict_is_written_as_the_pages_read_it() {
    assert_eq!(serde_json::to_value(Verdict::Withheld).unwrap(), "withheld");
    assert_eq!(serde_json::from_str::<Verdict>("\"withheld\"").unwrap(), Verdict::Withheld);
}
