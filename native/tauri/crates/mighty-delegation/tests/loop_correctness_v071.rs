//! Correctness regression tests for v0.7.1:
//! 1. L5 criteria never falsely report `Level::L5` evidence or `reached_level() == Some(Level::L5)` before `Verdict::Met`.
//! 2. Multi-line `rustfmt`-wrapped attributes (`#[tokio::test(...)]`, `#[should_panic(...)]`) preserve Rust test names.
//! 3. Quoted `]` inside Rust `#[cfg(all(feature = "a]b", any()))]` does not truncate attribute scanning.

use std::collections::{BTreeMap, VecDeque};

use mighty_delegation::loops::{
    Changes, CheckResult, Control, Criterion, CriterionStatus, Guard, GuardBaseline, Judgement, Level, LoopHost, LoopRecord, LoopState,
    PromptWords, Start, TurnOutcome, Verdict, command_criterion, count_skips_for, criteria_hash, drive, extract_rust_test_names,
    mark_counted,
};
use mighty_delegation::verify::{CommandResult, RoundResult};

struct L5CheckHost {
    verdicts: VecDeque<Verdict>,
    turns: usize,
}

impl LoopHost for L5CheckHost {
    async fn turn(&mut self, _prompt: String) -> TurnOutcome {
        self.turns += 1;
        TurnOutcome::Done { run_id: Some(format!("r-{}", self.turns)), cost_usd: Some(0.05) }
    }

    async fn check(&mut self, criteria: &[Criterion]) -> Vec<CheckResult> {
        let passed = self.turns > 0;
        criteria
            .iter()
            .map(|c| CheckResult {
                id: c.id.clone(),
                passed: Some(passed),
                commands: vec![CommandResult {
                    name: c.id.clone(),
                    command: "cargo test".into(),
                    passed,
                    exit_code: Some(if passed { 0 } else { 1 }),
                    timed_out: false,
                    duration_ms: 50,
                    output: if passed {
                        "test result: ok. 1 passed; 0 failed".into()
                    } else {
                        "test result: FAILED. 0 passed; 1 failed".into()
                    },
                    error: None,
                }],
                browser: None,
                summary: if passed { "ok".into() } else { "failed".into() },
                duration_ms: 50,
            })
            .collect()
    }

    async fn guard(&mut self) -> Guard {
        Guard::default()
    }

    async fn changes(&mut self, _runs: &[String]) -> Changes {
        Changes { files: 1, added: 5, removed: 1 }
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
        "2026-12-05T07:00:00Z".into()
    }

    fn summarize(&mut self, _round: &RoundResult) -> String {
        "failed".into()
    }

    fn update(&mut self, _record: &LoopRecord) {}

    async fn judge(&mut self, _record: &LoopRecord) -> Option<Judgement> {
        let verdict = self.verdicts.pop_front().unwrap_or(Verdict::Unavailable);
        Some(Judgement {
            at: "2026-12-05T07:01:00Z".into(),
            verdict,
            reason: "judge outcome".into(),
            agent: Some("codex".into()),
            model: Some("gpt-5".into()),
            same_agent: false,
            cost_usd: 0.02,
        })
    }
}

fn l5_loop(judge: Option<&str>) -> LoopRecord {
    let mut c = command_criterion("Auth boundary verified", "cargo test");
    c.id = "c1".into();
    c.level = Level::L5;
    let mut r = LoopRecord::draft("loop-corr-l5".into(), "p1", "ws1", "Verify auth", vec![c]);
    r.criteria_hash = criteria_hash(&r.criteria);
    r.state = LoopState::Running;
    r.judge = judge.map(str::to_string);
    r
}

#[tokio::test]
async fn l5_criterion_does_not_claim_l5_evidence_when_judge_is_unavailable_withheld_or_missing() {
    for (judge, verdicts) in [(None, vec![]), (Some("auto"), vec![Verdict::Unavailable]), (Some("auto"), vec![Verdict::Withheld])] {
        let mut rec = l5_loop(judge);
        let mut host = L5CheckHost { verdicts: VecDeque::from(verdicts), turns: 0 };
        drive(&mut host, &mut rec, Start::Goal("Verify auth".into()), &PromptWords::default()).await;

        assert_eq!(rec.state, LoopState::Paused);
        assert!(!rec.l5_verified());
        // Command check alone reaches at most L4, never L5, when independent verification did not return Met.
        assert_eq!(rec.criteria[0].evidence.as_ref().map(|e| e.level), Some(Level::L4));
        assert_eq!(rec.reached_level(), Some(Level::L4));
    }

    // Even when evidence is absent on a passed L5 criterion without a Met judgement, reached_level caps at L4.
    let mut manual = l5_loop(Some("auto"));
    manual.criteria[0].status = CriterionStatus::Passed;
    manual.criteria[0].evidence = None;
    assert_eq!(manual.reached_level(), Some(Level::L4));
}

#[test]
fn multiline_rust_test_attributes_preserve_test_names_across_rustfmt_wrapping() {
    let single_line = r#"
#[cfg(test)]
mod tests {
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn handles_concurrent_requests() {}

    #[test]
    #[should_panic(expected = "overflow [x]")]
    fn panics_on_overflow() {}
}
"#;
    let wrapped = r#"
#[cfg(test)]
mod tests {
    #[tokio::test(
        flavor = "multi_thread",
        worker_threads = 2
    )]
    async fn handles_concurrent_requests() {}

    #[test]
    #[should_panic(
        expected = "overflow [x]"
    )]
    #[allow(
        clippy::unwrap_used,
        dead_code
    )]
    fn panics_on_overflow() {}
}
"#;
    assert_eq!(extract_rust_test_names(single_line), vec!["handles_concurrent_requests", "panics_on_overflow"],);
    assert_eq!(extract_rust_test_names(wrapped), vec!["handles_concurrent_requests", "panics_on_overflow"],);

    // Formatting single-line attributes into multi-line attributes must NEVER raise TestsRemoved.
    let mut baseline = GuardBaseline::default();
    baseline.files.insert("src/worker.rs".into(), mark_counted(single_line.as_bytes()));
    let mut now = BTreeMap::new();
    now.insert("src/worker.rs".into(), mark_counted(wrapped.as_bytes()));
    let guard = baseline.compare(&now);
    assert!(guard.flags.is_empty(), "rustfmt attribute wrapping must stay clean: {guard:?}");
}

#[test]
fn quoted_right_bracket_inside_rust_cfg_does_not_truncate_disabled_cfg_detection() {
    let disabled_with_bracket = format!("{attr}\nmod tests {{}}\n", attr = concat!("#", "[cfg(all(feature = \"a]b\", any()))]"),);
    let legit_with_bracket = "#[cfg(feature = \"a]b\")]\npub fn ok() {}\n";
    assert_eq!(count_skips_for("src/lib.rs", &disabled_with_bracket), 1);
    assert_eq!(count_skips_for("src/lib.rs", legit_with_bracket), 0);
}

/// A judge that always says `Met` while the files keep changing under it: each fingerprint differs from the one before, so the loop
/// refuses every `Met` (`Judged::Changed`) and finally pauses with `filesChanged`.
struct FilesChangeWhileJudgedHost {
    checks: L5CheckHost,
    prints: usize,
}

impl LoopHost for FilesChangeWhileJudgedHost {
    async fn turn(&mut self, prompt: String) -> TurnOutcome {
        self.checks.turn(prompt).await
    }

    async fn check(&mut self, criteria: &[Criterion]) -> Vec<CheckResult> {
        self.checks.check(criteria).await
    }

    async fn guard(&mut self) -> Guard {
        Guard::default()
    }

    async fn changes(&mut self, runs: &[String]) -> Changes {
        self.checks.changes(runs).await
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
        "2026-12-05T07:00:00Z".into()
    }

    fn summarize(&mut self, round: &RoundResult) -> String {
        self.checks.summarize(round)
    }

    fn update(&mut self, _record: &LoopRecord) {}

    async fn judge_fingerprint(&mut self) -> Option<String> {
        self.prints += 1;
        Some(format!("tree-{}", self.prints))
    }

    async fn judge(&mut self, record: &LoopRecord) -> Option<Judgement> {
        self.checks.judge(record).await
    }
}

#[tokio::test]
async fn met_refused_because_files_changed_while_judged_never_reports_l5() {
    for level in [Level::L5, Level::L4] {
        let mut rec = l5_loop(Some("auto"));
        rec.criteria[0].level = level;
        rec.criteria_hash = criteria_hash(&rec.criteria);
        let checks = L5CheckHost { verdicts: VecDeque::from(vec![Verdict::Met; 8]), turns: 0 };
        let mut host = FilesChangeWhileJudgedHost { checks, prints: 0 };
        drive(&mut host, &mut rec, Start::Goal("Verify auth".into()), &PromptWords::default()).await;

        assert_eq!((rec.state, rec.pause_reason.as_deref()), (LoopState::Paused, Some("filesChanged")), "{level:?}");
        assert_eq!(rec.judgements.last().map(|j| j.verdict), Some(Verdict::Met), "{level:?}");
        assert_eq!(rec.criteria[0].status, CriterionStatus::Passed, "{level:?}");
        assert!(!rec.l5_verified(), "a Met the loop refused is not independent verification ({level:?})");
        assert_eq!(rec.criteria[0].evidence.as_ref().map(|e| e.level), Some(Level::L4), "{level:?}");
        assert_eq!(rec.reached_level(), Some(Level::L4), "{level:?}");
    }
}
