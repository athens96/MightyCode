//! MC-275: the steps code of the live card (one character per plan step, kind and state), how a step's kind is read from its
//! text in four languages, and how the code travels in a progress push.

use mighty_core::model::{AgentActivity, RunSession, TodoItem, TodoProgress, Workspace};
use mighty_remote::push::progress::{
    self, LiveProgress, LiveProgressMessage, LiveProgressPlanner, LiveProgressSnapshot, PHASE_ANALYZING, PHASE_FINISHING, PHASE_VERIFYING,
    PHASE_WORKING, PROGRESS,
};
use mighty_remote::push::seal;
use mighty_remote::push::steps::{MAX_STEPS, StepKind, StepState, is_step_code, step_code, step_kind};
use serde_json::Value;

fn todo(content: &str, status: &str) -> TodoItem {
    TodoItem { content: Some(content.into()), status: Some(status.into()), active_form: None, id: None }
}

fn session_with(items: Vec<TodoItem>) -> RunSession {
    RunSession {
        id: Some("pane-1".into()),
        workspace_id: Some("ws-1".into()),
        title: Some("Claude 1".into()),
        kind: Some("claude".into()),
        status: Some("running".into()),
        todo_progress: Some(TodoProgress { run_id: Some("run-1".into()), items: Some(items) }),
        ..RunSession::default()
    }
}

fn progress_of(items: Vec<TodoItem>) -> LiveProgress {
    progress_of_session(session_with(items))
}

fn progress_of_session(session: RunSession) -> LiveProgress {
    let workspaces = vec![Workspace { id: Some("ws-1".into()), name: Some("demo".into()), ..Workspace::default() }];
    let snapshots = progress::extract_progress_snapshots(&[&session], &workspaces, &|_| false);
    snapshots.into_iter().next().and_then(|s| s.progress).expect("a running session has progress")
}

fn activity(kind: &str, tool: Option<&str>, summary: &str) -> AgentActivity {
    AgentActivity {
        id: "a1".into(),
        provider: "claude".into(),
        kind: kind.into(),
        state: "running".into(),
        summary: summary.into(),
        tool_name: tool.map(str::to_string),
        output: None,
        duration_ms: None,
    }
}

fn message(progress: LiveProgress) -> LiveProgressMessage {
    LiveProgressMessage {
        v: 1,
        id: "progress:pane-1:1:1".into(),
        kind: PROGRESS.into(),
        host_id: "host-1".into(),
        host_name: "Mac".into(),
        workspace: "demo".into(),
        title: "Claude 1".into(),
        summary: "summary".into(),
        session_id: "pane-1".into(),
        progress,
        seq: 1,
        at: "2026-12-08T00:00:00Z".into(),
    }
}

fn live(step: u32, total: u32, steps: Option<&str>) -> LiveProgress {
    LiveProgress {
        percent: 40,
        phase: PHASE_WORKING.into(),
        step: Some(step),
        total: Some(total),
        label: Some("label".into()),
        started_at_ms: None,
        indeterminate: false,
        steps: steps.map(str::to_string),
        labels: None,
    }
}

#[test]
fn the_code_carries_kind_and_state_in_one_character() {
    let kinds = [StepKind::Analyze, StepKind::Work, StepKind::Verify, StepKind::Finish];
    let done: String = kinds.iter().map(|k| step_code(*k, StepState::Done)).collect();
    let current: String = kinds.iter().map(|k| step_code(*k, StepState::Current)).collect();
    let pending: String = kinds.iter().map(|k| step_code(*k, StepState::Pending)).collect();
    assert_eq!(done, "awvf");
    assert_eq!(current, "AWVF");
    assert_eq!(pending, "1234");
    assert!("awvfAWVF1234".chars().all(is_step_code));
    assert!(!"xX09 .".chars().any(is_step_code));
    assert_eq!(kinds.iter().map(|k| step_code(*k, StepState::Failed)).collect::<String>(), "5678");
    assert!("5678".chars().all(is_step_code));
}

#[test]
fn a_step_kind_is_read_in_korean_english_japanese_and_chinese() {
    let cases = [
        // Korean (the verb comes last).
        ("코드베이스 조사", StepKind::Analyze),
        ("MC 일감 만들고 코드 확인", StepKind::Analyze),
        ("알림 렌더러 구현", StepKind::Work),
        ("코드 확인 후 수정", StepKind::Work),
        ("단위 테스트 실행", StepKind::Verify),
        ("변경 검증", StepKind::Verify),
        ("main에 병합", StepKind::Finish),
        ("일감 갱신", StepKind::Finish),
        ("구현", StepKind::Work),
        ("리뷰", StepKind::Verify),
        ("코드 검토", StepKind::Verify),
        ("로그 살펴보고", StepKind::Analyze),
        ("테스트 돌려보고", StepKind::Verify),
        ("빌드 확인", StepKind::Verify),
        ("테스트 확인", StepKind::Verify),
        ("동작 확인", StepKind::Verify),
        ("결과 보고", StepKind::Finish),
        ("작업 보고", StepKind::Finish),
        ("코드 정리", StepKind::Finish),
        ("요구사항 정리", StepKind::Work),
        // English (the verb comes first).
        ("Investigate the failing build", StepKind::Analyze),
        ("Read notification.ts", StepKind::Analyze),
        ("Implement the step window", StepKind::Work),
        ("Fix the release build", StepKind::Work),
        ("Add a new field", StepKind::Work),
        ("Run cargo test", StepKind::Verify),
        ("Review the diff", StepKind::Verify),
        ("Commit the change", StepKind::Finish),
        ("Update the task", StepKind::Finish),
        // Japanese.
        ("既存コードを調査", StepKind::Analyze),
        ("通知を実装する", StepKind::Work),
        ("テストを実行", StepKind::Verify),
        ("変更をコミット", StepKind::Finish),
        // Chinese.
        ("分析现有代码", StepKind::Analyze),
        ("修复登录错误", StepKind::Work),
        ("运行测试", StepKind::Verify),
        ("提交更改", StepKind::Finish),
        // Nothing to go on: work.
        ("MC-275", StepKind::Work),
        ("", StepKind::Work),
    ];
    for (text, kind) in cases {
        assert_eq!(step_kind(text), kind, "{text}");
    }
}

#[test]
fn a_compound_step_takes_its_latest_kind() {
    // Checks, a commit and the Mac build install: a finishing step.
    assert_eq!(step_kind("검사·커밋·맥 빌드 설치 대기"), StepKind::Finish);
    assert_eq!(step_kind("Run checks, commit, and wait for the Mac build"), StepKind::Finish);
    assert_eq!(step_kind("Read the code and implement the window"), StepKind::Work);
    assert_eq!(step_kind("Fix the bug, then run the tests"), StepKind::Verify);
    assert_eq!(step_kind("Edit src/lib/push/steps.ts"), StepKind::Work, "a path is one kind however many parts it has");
    // Words that only look like a keyword.
    assert_eq!(step_kind("Add push notifications"), StepKind::Work);
    assert_eq!(step_kind("Show the latest result"), StepKind::Work);
}

#[test]
fn a_korean_todo_label_picks_the_phase_the_english_words_miss() {
    let phase = |content: &str| progress_of(vec![todo("앞 단계", "completed"), todo(content, "in_progress")]).phase;
    assert_eq!(phase("코드베이스 조사"), PHASE_ANALYZING);
    assert_eq!(phase("변경 검증"), PHASE_VERIFYING);
    assert_eq!(phase("검사·커밋·맥 빌드 설치 대기"), PHASE_FINISHING);
    assert_eq!(phase("알림 렌더러 구현"), PHASE_WORKING);
    // English words in the activity still pick the phase first.
    let session = RunSession {
        current_activity: Some(activity("tool", Some("Read"), "notification.ts")),
        ..session_with(vec![todo("검사·커밋·맥 빌드 설치 대기", "in_progress")])
    };
    assert_eq!(progress_of_session(session).phase, PHASE_ANALYZING);
}

#[test]
fn an_activity_or_summary_alone_never_picks_a_phase_by_step_kind() {
    // No todos: what the agent says or runs leaves the phase as on main, so a run never sticks at "finishing".
    assert_eq!(progress::infer_phase(None, "Claude is finishing the response", false), PHASE_WORKING);
    assert_eq!(progress::infer_phase(None, "응답 마무리 중", false), PHASE_WORKING);
    assert_eq!(progress::infer_phase(None, "cat release/notes.md", false), PHASE_WORKING);
    let workspaces = vec![Workspace { id: Some("ws-1".into()), name: Some("demo".into()), ..Workspace::default() }];
    for (kind, tool, summary) in [
        ("message", None, "Claude is finishing the response"),
        ("message", None, "응답 마무리 중"),
        ("command_execution", Some("command_execution"), "cat release/notes.md"),
    ] {
        let session = RunSession {
            id: Some("pane-1".into()),
            workspace_id: Some("ws-1".into()),
            title: Some("Claude 1".into()),
            kind: Some("claude".into()),
            status: Some("running".into()),
            current_activity: Some(activity(kind, tool, summary)),
            ..RunSession::default()
        };
        let snapshots = progress::extract_progress_snapshots(&[&session], &workspaces, &|_| false);
        let p = snapshots[0].progress.as_ref().expect("running");
        assert_eq!(p.phase, PHASE_WORKING, "{summary}");
        assert_eq!(p.steps, None);
    }
}

#[test]
fn the_kind_of_the_step_in_progress_is_read_from_its_active_form_as_the_panel_shows_it() {
    let item = TodoItem {
        content: Some("Notes".into()),
        status: Some("in_progress".into()),
        active_form: Some("Running the tests".into()),
        id: None,
    };
    let done = TodoItem { status: Some("completed".into()), ..item.clone() };
    assert_eq!(progress_of(vec![done, item]).steps.as_deref(), Some("wV"));
}

#[test]
fn todo_items_become_a_steps_code_and_their_text_stays_on_the_host() {
    let progress = progress_of(vec![
        todo("코드베이스 조사", "completed"),
        todo("Secret: implement the window", "completed"),
        todo("cargo test", "in_progress"),
        todo("검사·커밋·맥 빌드 설치 대기", "pending"),
    ]);
    assert_eq!(progress.steps.as_deref(), Some("awV4"));
    assert_eq!((progress.step, progress.total), (Some(3), Some(4)));

    // The step names travel only in `label` and `labels` (MC-284), redacted: the code itself carries none.
    let encoded = message(LiveProgress { label: None, labels: None, ..progress }).encoded_for_push().expect("fits");
    let parsed: Value = serde_json::from_slice(&encoded).unwrap();
    assert_eq!(parsed["progress"]["steps"], "awV4");
    let text = String::from_utf8(encoded).unwrap();
    assert!(!text.contains("Secret") && !text.contains("조사") && !text.contains("커밋"));
}

#[test]
fn a_plan_longer_than_the_cap_sends_no_code() {
    let at_cap = progress_of((0..MAX_STEPS).map(|i| todo(&format!("step {i}"), if i == 0 { "in_progress" } else { "pending" })).collect());
    assert_eq!(at_cap.steps.as_ref().map(String::len), Some(MAX_STEPS));
    let over = progress_of((0..=MAX_STEPS).map(|i| todo(&format!("step {i}"), "pending")).collect());
    assert_eq!(over.steps, None);
    assert_eq!(over.total, Some(MAX_STEPS as u32 + 1));
}

#[test]
fn only_a_well_formed_code_is_encoded() {
    let parse = |p: LiveProgress| -> Value { serde_json::from_slice(&message(p).encode()).unwrap() };
    assert_eq!(parse(live(2, 3, Some("aW2")))["progress"]["steps"], "aW2");
    assert!(parse(live(2, 3, Some("aW")))["progress"].get("steps").is_none(), "the length must be total");
    assert!(parse(live(2, 3, Some("aWx")))["progress"].get("steps").is_none(), "only code characters");
    assert!(parse(live(2, 3, Some("aW\"")))["progress"].get("steps").is_none());
    assert!(parse(live(2, 3, None))["progress"].get("steps").is_none());
    let without_total = LiveProgress { step: None, total: None, ..live(2, 3, Some("aW2")) };
    assert!(parse(without_total)["progress"].get("steps").is_none(), "no code without step and total");
}

#[test]
fn the_code_is_dropped_last_when_the_message_is_too_long() {
    let steps = "a".repeat(30) + "W" + &"2".repeat(29);
    let base = message(live(31, 60, Some(&steps)));
    // A title that fits only without the code: summary and label go first, then the code.
    let bare = LiveProgressMessage {
        summary: String::new(),
        title: String::new(),
        progress: LiveProgress { label: None, steps: None, ..base.progress.clone() },
        ..base.clone()
    };
    let room = seal::MAXIMUM_PLAINTEXT - bare.encode().len();
    let fits_without_steps = LiveProgressMessage { title: "x".repeat(room - 10), ..base.clone() };
    let encoded = fits_without_steps.encoded_for_push().expect("fits without the code");
    assert!(encoded.len() <= seal::MAXIMUM_PLAINTEXT);
    let parsed: Value = serde_json::from_slice(&encoded).unwrap();
    assert!(parsed["progress"].get("steps").is_none());
    assert!(parsed["progress"].get("label").is_none());
    assert_eq!(parsed["summary"], "");
    assert_eq!(parsed["progress"]["total"], 60);

    // With room for the code, it stays and the label goes.
    let fits_with_steps = LiveProgressMessage { title: "x".repeat(room - 100), ..base };
    let parsed: Value = serde_json::from_slice(&fits_with_steps.encoded_for_push().unwrap()).unwrap();
    assert_eq!(parsed["progress"]["steps"], steps.as_str());
}

fn snap(steps: &str, step: u32) -> LiveProgressSnapshot {
    LiveProgressSnapshot {
        session_id: "pane-1".into(),
        workspace: "demo".into(),
        title: "Claude 1".into(),
        status: "running".into(),
        summary: String::new(),
        asking: false,
        progress: Some(LiveProgress { label: None, ..live(step, steps.len() as u32, Some(steps)) }),
    }
}

#[test]
fn a_step_that_changes_out_of_order_counts_as_a_step_change() {
    let mut planner = LiveProgressPlanner::new();
    assert!(planner.observe(&[], "h", "Mac", 0, "t").is_empty());
    let first = planner.observe(&[snap("aW22", 2)], "h", "Mac", 1_000, "t");
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].progress.steps.as_deref(), Some("aW22"));
    // The fourth step finished while the second still runs: `step` stays 2, the code moved, and it goes out after the interval.
    let later = 1_000 + progress::PROGRESS_MIN_INTERVAL_MS;
    let moved = planner.observe(&[snap("aW2f", 2)], "h", "Mac", later, "t");
    assert_eq!(moved.len(), 1);
    assert_eq!(moved[0].progress.steps.as_deref(), Some("aW2f"));
    // Nothing moved: nothing goes out before the cooldown.
    assert!(planner.observe(&[snap("aW2f", 2)], "h", "Mac", later + progress::PROGRESS_MIN_INTERVAL_MS, "t").is_empty());
}

#[test]
fn a_failed_test_stays_failed_in_the_encoded_push() {
    let progress = progress_of(vec![todo("cargo test", "failed"), todo("구현", "in_progress")]);
    let encoded = message(progress).encoded_for_push().expect("fits");
    let parsed: Value = serde_json::from_slice(&encoded).unwrap();
    assert_eq!(parsed["progress"]["steps"], "7W");
}
