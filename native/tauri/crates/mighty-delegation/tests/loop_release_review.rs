//! The 0.8.6 release review of the loops (MC-459, MC-462, MC-464, MC-465): each case ran the wrong way before its fix.

use std::collections::VecDeque;

use mighty_delegation::loops::{
    Baseline, Changes, CheckResult, Control, Criterion, Guard, Judgement, LoopHost, LoopPhase, LoopRecord, LoopState, PromptWords, Start,
    TurnOutcome, Verdict, command_criterion, criteria_hash, drive, normalize_criteria, unanswered_rejection,
};
use mighty_delegation::verify::{CommandResult, RoundResult};

struct Host {
    clock: u32,
    prompts: Vec<String>,
    outcomes: VecDeque<TurnOutcome>,
    /// None: the judge was cut off (what the app's judge returns once the quit began).
    verdicts: VecDeque<Option<Verdict>>,
    judged: usize,
    checks: usize,
    /// The app is quitting: the judge it cuts off returns None.
    closing: bool,
}

fn host() -> Host {
    Host { clock: 0, prompts: vec![], outcomes: VecDeque::new(), verdicts: VecDeque::new(), judged: 0, checks: 0, closing: false }
}

impl Host {
    fn tick(&mut self) -> String {
        self.clock += 1;
        // The app's `time::now_o()` form.
        format!("2026-12-18T00:{:02}:{:02}.0000000+00:00", self.clock / 60, self.clock % 60)
    }
}

impl LoopHost for Host {
    async fn turn(&mut self, prompt: String) -> TurnOutcome {
        self.prompts.push(prompt);
        self.outcomes.pop_front().unwrap_or(TurnOutcome::Done { run_id: Some(format!("r{}", self.prompts.len())), cost_usd: Some(0.1) })
    }
    async fn check(&mut self, criteria: &[Criterion]) -> Vec<CheckResult> {
        self.checks += 1;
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
    async fn changes(&mut self, _runs: &[String]) -> Changes {
        Changes { files: 1, added: 1, removed: 0 }
    }
    fn control(&mut self) -> Control {
        Control::Go
    }
    fn elapsed_minutes(&mut self) -> f64 {
        0.0
    }
    fn now(&mut self) -> String {
        self.tick()
    }
    fn summarize(&mut self, _round: &RoundResult) -> String {
        String::new()
    }
    fn update(&mut self, _record: &LoopRecord) {}
    fn closing(&mut self) -> bool {
        self.closing
    }
    async fn judge(&mut self, _record: &LoopRecord) -> Option<Judgement> {
        self.judged += 1;
        let verdict = self.verdicts.pop_front().unwrap_or(Some(Verdict::Met))?;
        Some(Judgement {
            at: self.tick(),
            verdict,
            reason: format!("reason {}", self.judged),
            agent: Some("codex".into()),
            model: None,
            same_agent: false,
            cost_usd: 0.0,
            open: None,
        })
    }
}

fn record() -> LoopRecord {
    let mut criterion = command_criterion("c1", "npm test");
    criterion.id = "c1".into();
    let mut record = LoopRecord::draft("l".into(), "p", "w", "goal", vec![criterion]);
    record.criteria_hash = criteria_hash(&record.criteria);
    record.state = LoopState::Running;
    record.baseline = Some(Baseline::default());
    record.judge = Some("auto".into());
    record
}

fn run(host: &mut Host, record: &mut LoopRecord, start: Start) {
    let words = PromptWords { rules: "Rules.".into(), judge_rejected: "judge {n}/{max}: {reason}".into(), ..PromptWords::default() };
    tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(drive(host, record, start, &words));
}

/// MC-459: a judge that keeps refusing on the loop's last round ends it at its limit; it is not paused for 계속 to send a turn past it.
#[test]
fn three_refusals_on_the_last_round_end_the_loop_at_its_limit() {
    let mut h = host();
    h.verdicts = VecDeque::from([Some(Verdict::NotMet); 4]);
    let mut record = record();
    record.limits.max_iterations = 3;
    run(&mut h, &mut record, Start::Goal("g".into()));
    assert_eq!(
        (record.state, record.stop_reason, record.iterations.len()),
        (LoopState::Failed, Some(mighty_delegation::loops::LoopStop::MaxIterations), 3)
    );
    assert!(
        record.iterations.len() as u32 <= record.limits.max_iterations,
        "a loop ran {} rounds with maxIterations {}",
        record.iterations.len(),
        record.limits.max_iterations
    );
}

/// MC-462: the quit while the judge is asked (the app's judge returns None once the quit began) is a quit between turns: the loop goes
/// on by itself when the app is back.
#[test]
fn a_quit_while_judging_goes_on_after_the_restart() {
    let mut h = host();
    h.verdicts = VecDeque::from([None]);
    h.closing = true;
    let mut record = record();
    run(&mut h, &mut record, Start::Goal("g".into()));
    assert_eq!((record.state, record.phase), (LoopState::Paused, LoopPhase::Judge));
    let back = record.clone().after_restart();
    assert!(back.quit_between_turns(), "a loop the quit caught while judging goes on when the app is back (MC-462)");
}

/// MC-465: the usage limit cut off the turn that answered the judge's "no": going on checks what it did first, not the same repair again.
#[test]
fn a_repair_the_usage_limit_cut_off_is_checked_before_it_is_asked_again() {
    let mut h = host();
    h.verdicts = VecDeque::from([Some(Verdict::NotMet), Some(Verdict::Met)]);
    h.outcomes = VecDeque::from([
        TurnOutcome::Done { run_id: Some("r1".into()), cost_usd: Some(0.1) },
        TurnOutcome::UsageLimit { run_id: Some("r2".into()), cost_usd: Some(0.1), resets_at: None, resets_at_epoch: None },
    ]);
    let mut record = record();
    run(&mut h, &mut record, Start::Goal("g".into()));
    assert!(unanswered_rejection(&record).is_none(), "the cut-off turn answered it");
    assert_eq!((record.state, record.pause_reason.as_deref()), (LoopState::Paused, Some("usageLimit")));
    record.state = LoopState::Running;
    let sent = h.prompts.len();
    run(&mut h, &mut record, Start::Check);
    assert_eq!(record.state, LoopState::Passed);
    assert!(h.prompts.len() == sent, "the turn r2 already answered the judge's no; the folder is checked (and judged) first");
}

/// MC-464: a criterion a caller named `area1` gets an id of its own, so the criteria the person approved stay whole.
#[test]
fn a_criterion_the_caller_named_area1_keeps_the_criteria_whole() {
    let mut named = command_criterion("tests", "npm test");
    named.id = "area1".into();
    let criteria = normalize_criteria(vec![named]).expect("the start accepts it");
    assert_eq!(criteria[0].id, "c1");
    let mut record = LoopRecord::draft("l".into(), "p", "w", "goal", criteria);
    // As `loops::start` does.
    record.criteria_hash = criteria_hash(&record.criteria);
    assert!(record.criteria_intact(), "nothing changed the criteria");
}
