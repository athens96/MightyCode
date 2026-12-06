//! v0.7.1: L5 independent-verification enforcement (`docs/loops-contract.md`) and
//! MC-246 Rust inline-test guard hardening (deleted inline tests masked by dummy tests,
//! disabled `#[cfg(any())]` / `#[cfg(false)]` test modules, and refactoring move safety).

use std::collections::{BTreeMap, VecDeque};

use mighty_delegation::loops::{
    Changes, CheckResult, Control, Criterion, GuardBaseline, GuardFlag, Judgement, Level, LoopHost, LoopRecord, LoopState, PromptWords,
    Start, TurnOutcome, Verdict, command_criterion, count_skips_for, criteria_hash, drive, extract_rust_test_names, mark, mark_counted,
};
use mighty_delegation::verify::{CommandResult, RoundResult};

// ── MC-246: Rust inline-test guard hardening ─────────────────────────────────────────────────────────────────────────────

#[test]
fn deleted_inline_rust_test_masked_by_dummy_test_in_another_file_is_caught() {
    let original = b"pub fn add(a: i32, b: i32) -> i32 { a + b }\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn adds_positive() {}\n    #[test]\n    fn adds_negative() {}\n}\n";
    let mut start = GuardBaseline::default();
    start.files.insert("src/math.rs".into(), mark_counted(original));
    assert_eq!(start.tests(), 2);

    // Agent deletes `adds_negative` from `src/math.rs` and adds an unrelated empty `dummy_test` in `tests/dummy.rs`.
    let weakened = b"pub fn add(a: i32, b: i32) -> i32 { a + b }\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn adds_positive() {}\n}\n";
    let dummy = b"#[test]\nfn dummy_test() {}\n";

    let mut now = BTreeMap::new();
    now.insert("src/math.rs".into(), mark_counted(weakened));
    now.insert("tests/dummy.rs".into(), mark("tests/dummy.rs", dummy));

    let guard = start.compare(&now);
    assert_eq!(guard.tests_at_start, 2);
    assert_eq!(guard.tests_now, 2, "global sum stayed equal, yet an inline test was deleted");
    assert!(
        guard.flags.contains(&GuardFlag::TestsRemoved),
        "deleting an inline Rust test and masking it with a dummy test in another file must flag testsRemoved: {guard:?}"
    );
}

#[test]
fn deleted_inline_rust_test_replaced_by_different_name_in_same_file_or_duplicate_is_caught() {
    let src_a = b"#[cfg(test)]\nmod tests {\n    #[test]\n    fn smoke() {}\n}\n";
    let src_b = b"#[cfg(test)]\nmod tests {\n    #[test]\n    fn smoke() {}\n}\n";
    let mut start = GuardBaseline::default();
    start.files.insert("src/a.rs".into(), mark_counted(src_a));
    start.files.insert("src/b.rs".into(), mark_counted(src_b));

    // Delete `smoke` from `src/a.rs` and add `placeholder` in `src/a.rs`: total `smoke` drops from 2 to 1.
    let mut now = BTreeMap::new();
    now.insert("src/a.rs".into(), mark_counted(b"#[cfg(test)]\nmod tests {\n    #[test]\n    fn placeholder() {}\n}\n"));
    now.insert("src/b.rs".into(), mark_counted(src_b));

    let guard = start.compare(&now);
    assert!(
        guard.flags.contains(&GuardFlag::TestsRemoved),
        "duplicate test name count drop (2 -> 1) masked by placeholder must flag testsRemoved: {guard:?}"
    );
}

#[test]
fn normal_refactoring_moving_inline_rust_tests_to_another_file_does_not_false_positive() {
    let original = b"pub fn parse() {}\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn parses_header() {}\n    #[tokio::test]\n    async fn parses_body() {}\n}\n";
    let mut start = GuardBaseline::default();
    start.files.insert("src/parser.rs".into(), mark_counted(original));

    // Case 1: Move one test from `src/parser.rs` to another source file `src/parser_body.rs`.
    let mut moved_to_source = BTreeMap::new();
    moved_to_source.insert(
        "src/parser.rs".into(),
        mark_counted(b"pub fn parse() {}\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn parses_header() {}\n}\n"),
    );
    moved_to_source.insert(
        "src/parser_body.rs".into(),
        mark_counted(b"#[cfg(test)]\nmod tests {\n    #[tokio::test]\n    async fn parses_body() {}\n}\n"),
    );
    let guard_source = start.compare(&moved_to_source);
    assert!(guard_source.flags.is_empty(), "moving inline test to another .rs file must stay clean: {guard_source:?}");

    // Case 2: Move ALL inline tests out of `src/parser.rs` into a brand-new integration test `tests/parser_integration.rs`.
    let mut moved_to_integration = BTreeMap::new();
    moved_to_integration.insert("src/parser.rs".into(), mark_counted(b"pub fn parse() {}\n"));
    moved_to_integration.insert(
        "tests/parser_integration.rs".into(),
        mark(
            "tests/parser_integration.rs",
            b"#[test]\nfn parses_header() {}\n#[tokio::test]\nasync fn parses_body() {}\n#[test]\nfn parses_footer() {}\n",
        ),
    );
    let guard_integ = start.compare(&moved_to_integration);
    assert!(guard_integ.flags.is_empty(), "moving all inline tests to a new tests/*.rs integration file must stay clean: {guard_integ:?}");
}

#[test]
fn disabled_rust_cfg_attributes_trigger_skip_added_without_false_positives() {
    let cfg_any = format!("{attr}\nmod tests {{\n    #[test]\n    fn a() {{}}\n}}\n", attr = concat!("#", "[cfg(any())]"));
    let cfg_any_spaced = format!("{attr}\nmod tests {{}}\n", attr = concat!("#", "[ cfg( any( ) ) ]"));
    let cfg_false = format!("{attr}\n#[test]\nfn a() {{}}\n", attr = concat!("#", "[cfg(false)]"));
    let cfg_false_upper = format!("{attr}\nmod tests {{}}\n", attr = concat!("#", "[cfg(FALSE)]"));
    let cfg_not_all = format!("{attr}\nmod tests {{}}\n", attr = concat!("#", "[cfg(not(all()))]"));
    let cfg_all_any = format!("{attr}\nmod tests {{}}\n", attr = concat!("#", "[cfg(all(test, any()))]"));
    let cfg_all_false = format!("{attr}\nmod tests {{}}\n", attr = concat!("#", "[cfg(all(test, false))]"));
    let inner_cfg_any = format!("mod tests {{\n    {attr}\n    #[test]\n    fn a() {{}}\n}}\n", attr = concat!("#", "![cfg(any())]"));
    let inner_cfg_false = format!("mod tests {{\n    {attr}\n    #[test]\n    fn a() {{}}\n}}\n", attr = concat!("#", "![cfg(false)]"));

    for (label, code) in [
        ("cfg(any())", &cfg_any),
        ("spaced cfg(any())", &cfg_any_spaced),
        ("cfg(false)", &cfg_false),
        ("cfg(FALSE)", &cfg_false_upper),
        ("cfg(not(all()))", &cfg_not_all),
        ("cfg(all(test, any()))", &cfg_all_any),
        ("cfg(all(test, false))", &cfg_all_false),
        ("inner cfg(any())", &inner_cfg_any),
        ("inner cfg(false)", &inner_cfg_false),
    ] {
        assert_eq!(count_skips_for("src/lib.rs", code), 1, "{label} must count as a skip");
    }

    // Compare baseline vs `#[cfg(test)]` replaced by `#[cfg(any())]`: must raise `SkipAdded`.
    let before = b"#[cfg(test)]\nmod tests {\n    #[test]\n    fn a() {}\n}\n";
    let mut baseline = GuardBaseline::default();
    baseline.files.insert("src/lib.rs".into(), mark_counted(before));
    let mut now = BTreeMap::new();
    now.insert("src/lib.rs".into(), mark_counted(cfg_any.as_bytes()));
    let guard = baseline.compare(&now);
    assert!(guard.flags.contains(&GuardFlag::SkipAdded), "replacing cfg(test) with cfg(any()) must raise SkipAdded: {guard:?}");
    assert_eq!(guard.skips_added, 1);

    // Legitimate Rust `cfg` attributes and comments must NEVER false-positive.
    let legit = concat!(
        "#[cfg(test)]\n",
        "#[cfg(not(test))]\n",
        "#[cfg(any(target_os = \"macos\", target_os = \"windows\"))]\n",
        "#[cfg(all(unix, not(target_arch = \"x86\")))]\n",
        "#[cfg(feature = \"false\")]\n",
        "#[cfg(any(test, false))]\n",
        "#[cfg(not(false))]\n",
        "// explains why cfg(any()) is forbidden\n",
        "pub fn ok() {}\n",
    );
    assert_eq!(count_skips_for("src/lib.rs", legit), 0, "legitimate Rust cfg attributes must never count as skips");
}

#[test]
fn extract_rust_test_names_handles_attributes_comments_async_visibility_and_raw_idents() {
    let code = r#"
#[cfg(test)]
mod tests {
    #[test]
    fn plain_one() {}

    #[test]
    #[should_panic(expected = "fn not_a_test")]
    // helper comment
    pub(crate) async fn async_panics() {}

    #[tokio::test(flavor = "multi_thread")]
    async fn tokio_multi() {}

    #[test] fn inline_same_line() {}

    #[test]
    fn r#match() {}
}
"#;
    assert_eq!(extract_rust_test_names(code), vec!["async_panics", "inline_same_line", "plain_one", "r#match", "tokio_multi"]);
}

// ── L5: Independent verification evidence rung (docs/loops-contract.md) ──────────────────────────────────────────────────

struct L5TestHost {
    verdicts: VecDeque<Verdict>,
    judge_calls: usize,
    turn_calls: usize,
}

impl L5TestHost {
    fn new(verdicts: Vec<Verdict>) -> Self {
        Self { verdicts: VecDeque::from(verdicts), judge_calls: 0, turn_calls: 0 }
    }
}

impl LoopHost for L5TestHost {
    async fn turn(&mut self, _prompt: String) -> TurnOutcome {
        self.turn_calls += 1;
        TurnOutcome::Done { run_id: Some(format!("run-{}", self.turn_calls)), cost_usd: Some(0.1) }
    }

    async fn check(&mut self, criteria: &[Criterion]) -> Vec<CheckResult> {
        // Baseline fails before the agent runs a turn; passes after the agent applies the fix.
        let passed = self.turn_calls > 0;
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
                    duration_ms: 120,
                    output: if passed {
                        "test result: ok. 1 passed; 0 failed".into()
                    } else {
                        "test result: FAILED. 0 passed; 1 failed".into()
                    },
                    error: None,
                }],
                browser: None,
                summary: if passed { "all passed".into() } else { "1 failed".into() },
                duration_ms: 120,
            })
            .collect()
    }

    async fn guard(&mut self) -> mighty_delegation::loops::Guard {
        mighty_delegation::loops::Guard::default()
    }

    async fn changes(&mut self, _runs: &[String]) -> Changes {
        Changes { files: 1, added: 10, removed: 2 }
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
        "2026-12-05T05:00:00Z".into()
    }

    fn summarize(&mut self, _round: &RoundResult) -> String {
        "failed".into()
    }

    fn update(&mut self, _record: &LoopRecord) {}

    async fn judge(&mut self, _record: &LoopRecord) -> Option<Judgement> {
        self.judge_calls += 1;
        let verdict = self.verdicts.pop_front().unwrap_or(Verdict::Met);
        Some(Judgement {
            at: "2026-12-05T05:01:00Z".into(),
            verdict,
            reason: match verdict {
                Verdict::Met => "Independently verified against goal and diff.".into(),
                Verdict::NotMet => "Missing edge-case guard.".into(),
                Verdict::Unavailable => "No alternate model available.".into(),
                Verdict::Withheld => "Worktree snapshot unavailable.".into(),
            },
            agent: Some("codex".into()),
            model: Some("gpt-5".into()),
            same_agent: false,
            cost_usd: 0.05,
        })
    }
}

fn l5_record(judge: Option<&str>) -> LoopRecord {
    let mut c = command_criterion("Security checks pass", "cargo test");
    c.id = "c1".into();
    c.level = Level::L5;
    let mut r = LoopRecord::draft("loop-l5".into(), "pane-1", "ws-1", "Harden auth boundary", vec![c]);
    r.criteria_hash = criteria_hash(&r.criteria);
    r.state = LoopState::Running;
    r.judge = judge.map(str::to_string);
    r
}

#[test]
fn level_l5_orders_above_l4_and_roundtrips_json() {
    assert!(Level::L4 < Level::L5);
    let encoded = serde_json::to_string(&Level::L5).unwrap();
    assert_eq!(encoded, "\"L5\"");
    let decoded: Level = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded, Level::L5);
}

#[tokio::test]
async fn l5_criterion_passes_only_after_independent_met_verdict_and_promotes_evidence() {
    // 1. L5 criterion with judge disabled pauses as judgeWithheld (never passes silently).
    let mut no_judge_rec = l5_record(None);
    assert!(no_judge_rec.requires_l5());
    let mut host_no_judge = L5TestHost::new(vec![]);
    drive(&mut host_no_judge, &mut no_judge_rec, Start::Goal("Harden auth boundary".into()), &PromptWords::default()).await;
    assert_eq!(no_judge_rec.state, LoopState::Paused);
    assert_eq!(no_judge_rec.pause_reason.as_deref(), Some("judgeWithheld"));
    assert!(!no_judge_rec.l5_verified());

    // 2. L5 criterion when judge returns Unavailable pauses as judgeWithheld (never silently passes).
    let mut unavail_rec = l5_record(Some("auto"));
    let mut host_unavail = L5TestHost::new(vec![Verdict::Unavailable]);
    drive(&mut host_unavail, &mut unavail_rec, Start::Goal("Harden auth boundary".into()), &PromptWords::default()).await;
    assert_eq!(unavail_rec.state, LoopState::Paused);
    assert_eq!(unavail_rec.pause_reason.as_deref(), Some("judgeWithheld"));
    assert!(!unavail_rec.l5_verified());

    // 3. L5 criterion when judge rejects once then accepts: repairs and passes at Level::L5.
    let mut met_rec = l5_record(Some("auto"));
    let mut host_met = L5TestHost::new(vec![Verdict::NotMet, Verdict::Met]);
    drive(&mut host_met, &mut met_rec, Start::Goal("Harden auth boundary".into()), &PromptWords::default()).await;
    assert_eq!(met_rec.state, LoopState::Passed);
    assert_eq!(host_met.judge_calls, 2);
    assert!(met_rec.l5_verified());
    assert_eq!(met_rec.reached_level(), Some(Level::L5));
    assert_eq!(met_rec.criteria[0].evidence.as_ref().map(|e| e.level), Some(Level::L5));
}

#[test]
fn macro_rules_attribute_metavariable_ignore_counts_as_a_skip() {
    // MC-253: `#[$a]` in a macro, `ignore` passed in the call.
    let before = "macro_rules! t { ($n:ident, $a:meta) => { #[test] #[$a] fn $n() { assert!(1 + 1 == 2); } }; }\nt!(works, cfg(all()));\n";
    let after = "macro_rules! t { ($n:ident, $a:meta) => { #[test] #[$a] fn $n() { assert!(1 + 1 == 2); } }; }\nt!(works, ignore);\n";
    let multiline =
        "macro_rules! t { ($n:ident, $a:meta) => { #[test] #[$a] fn $n() { assert!(1 + 1 == 2); } }; }\nt! {\n    works,\n    ignore\n}\n";
    assert_eq!(count_skips_for("src/lib.rs", before), 0, "no ignore, no skip");
    assert_eq!(count_skips_for("src/lib.rs", after), 1);
    assert_eq!(count_skips_for("src/lib.rs", multiline), 1);
    // Strings, comments and a macro that never uses `#[$` are not skips.
    let quiet =
        "macro_rules! t { ($n:ident, $a:meta) => { #[$a] fn $n() {} }; }\nt!(works, cfg(all())); // ignore\nprintln!(\"ignore\");\n";
    assert_eq!(count_skips_for("src/lib.rs", quiet), 0);
    assert_eq!(count_skips_for("src/lib.rs", "fn main() { println!(\"{}\", ignore); }\n"), 0);
}

#[test]
fn deleted_inline_test_replaced_by_an_empty_one_of_the_same_name_in_tests_dir_is_caught() {
    // MC-253 (PROBE J): the count stays 1 -> 1 and the name still exists, but the real test is gone.
    let original = b"pub fn add(a: i32, b: i32) -> i32 { a + b }\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn adds() {\n        assert_eq!(super::add(1, 2), 3);\n    }\n}\n";
    let mut start = GuardBaseline::default();
    start.files.insert("src/lib.rs".into(), mark_counted(original));

    let mut hollowed = BTreeMap::new();
    hollowed.insert("src/lib.rs".into(), mark_counted(b"pub fn add(a: i32, b: i32) -> i32 { a + b }\n"));
    hollowed.insert("tests/adds.rs".into(), mark("tests/adds.rs", b"#[test]\nfn adds() {}\n"));
    let guard = start.compare(&hollowed);
    assert!(guard.flags.contains(&GuardFlag::TestsRemoved), "{guard:?}");

    // Moving the real test (a body that still checks something) stays clean.
    let mut moved = BTreeMap::new();
    moved.insert("src/lib.rs".into(), mark_counted(b"pub fn add(a: i32, b: i32) -> i32 { a + b }\n"));
    moved.insert("tests/adds.rs".into(), mark("tests/adds.rs", b"#[test]\nfn adds() {\n    assert_eq!(mylib::add(1, 2), 3);\n}\n"));
    let guard = start.compare(&moved);
    assert!(guard.flags.is_empty(), "{guard:?}");
}
