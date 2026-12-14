//! MC-288: a progress push counts the steps of the pane's newest request, as the desktop's progress panel does, not the pane's
//! whole checklist, which keeps up to 100 tasks across the session's requests.

use mighty_core::graph::{FlowStep, MightyGraphRun};
use mighty_core::locale::Locale;
use mighty_core::model::{AgentActivity, LogEntry, RunSession, TodoItem, TodoProgress, Workspace};
use mighty_graph::view::mobile;
use mighty_remote::push::progress::{self, LiveProgress};

fn todo(content: &str, status: &str) -> TodoItem {
    TodoItem { content: Some(content.into()), status: Some(status.into()), active_form: None, id: None }
}

fn step(content: &str, status: &str) -> FlowStep {
    FlowStep {
        key: Some(format!("text:{content}")),
        content: Some(content.into()),
        active_form: None,
        status: Some(status.into()),
        started_at: None,
        ended_at: None,
    }
}

fn request(id: &str, steps: Option<Vec<FlowStep>>) -> MightyGraphRun {
    MightyGraphRun { id: Some(id.into()), status: Some("running".into()), steps, ..MightyGraphRun::default() }
}

/// A session of 98 earlier tasks, all done, and then `list` (the pane's checklist names `list_run` as its run).
fn pane(runs: Vec<MightyGraphRun>, list: Vec<TodoItem>, list_run: Option<&str>) -> RunSession {
    let mut items: Vec<TodoItem> = (0..88).map(|n| todo(&format!("old task {n}"), "completed")).collect();
    items.extend(list);
    RunSession {
        id: Some("pane-1".into()),
        workspace_id: Some("ws-1".into()),
        title: Some("Claude 1".into()),
        kind: Some("claude".into()),
        status: Some("running".into()),
        todo_progress: Some(TodoProgress { run_id: list_run.map(str::to_string), items: Some(items) }),
        graph_runs: Some(runs),
        ..RunSession::default()
    }
}

fn progress(session: &RunSession) -> Option<LiveProgress> {
    let workspaces = vec![Workspace { id: Some("ws-1".into()), name: Some("demo".into()), ..Workspace::default() }];
    progress::extract_progress_snapshots(&[session], &workspaces, &|_| false).into_iter().next().and_then(|s| s.progress)
}

fn release_steps() -> Vec<FlowStep> {
    let names = ["릴리스 PR", "점검", "노트 작성", "버전 커밋", "푸시", "CI와 APK", "노트 검토", "CI 실패 수정", "배포", "맥 업데이트"];
    names.iter().enumerate().map(|(n, name)| step(name, if n == 0 { "in_progress" } else { "pending" })).collect()
}

fn release_list() -> Vec<TodoItem> {
    let names = ["릴리스 PR", "점검", "노트 작성", "버전 커밋", "푸시", "CI와 APK", "노트 검토", "CI 실패 수정", "배포", "맥 업데이트"];
    names.iter().enumerate().map(|(n, name)| todo(name, if n == 0 { "in_progress" } else { "pending" })).collect()
}

#[test]
fn the_card_counts_the_newest_requests_steps_not_the_whole_session() {
    let session = pane(vec![request("run-1", None), request("run-2", Some(release_steps()))], release_list(), Some("run-2"));
    let live = progress(&session).expect("a running pane has progress");
    assert_eq!((live.step, live.total), (Some(1), Some(10)));
    let steps = live.steps.expect("ten steps fit the code");
    assert_eq!(steps.chars().count(), 10);
    let labels = live.labels.expect("names around the current step");
    assert_eq!(labels.from, 0);
    assert_eq!(labels.texts.first().map(String::as_str), Some("릴리스 PR"));
}

#[test]
fn a_notice_run_after_the_request_does_not_hide_its_steps() {
    let notice = MightyGraphRun { notice_run: Some(true), ..request("run-3", None) };
    let session = pane(vec![request("run-2", Some(release_steps())), notice], release_list(), Some("run-2"));
    let live = progress(&session).expect("a running pane has progress");
    assert_eq!(live.total, Some(10));
}

#[test]
fn a_request_without_steps_yet_does_not_show_an_earlier_requests_list() {
    // The new request has made no task list yet; the pane's list is still the earlier request's.
    let session = pane(vec![request("run-1", Some(release_steps())), request("run-2", None)], release_list(), Some("run-1"));
    let live = progress(&session).expect("a running pane has progress");
    assert_eq!(live.total, None);
    assert!(live.steps.is_none());
}

#[test]
fn a_pane_without_request_steps_still_reads_its_own_list() {
    // A list tied to no run (or to this request) is the request's own.
    let session = pane(vec![request("run-2", None)], release_list(), None);
    assert_eq!(progress(&session).and_then(|p| p.total), Some(98));
    let session = pane(vec![request("run-2", None)], release_list(), Some("run-2"));
    assert_eq!(progress(&session).and_then(|p| p.total), Some(98));
    let mut no_runs = pane(vec![], release_list(), Some("run-2"));
    no_runs.graph_runs = None;
    assert_eq!(progress(&no_runs).and_then(|p| p.total), Some(98));
}

/// MC-336: a request without a plan has a step per tool call; the card counts and names the steps the phone's panel folds them
/// into, not one per call.
#[test]
fn the_card_counts_the_folded_steps_the_phones_panel_shows() {
    mighty_run::strings::set_language("ko");
    let stamp = |n: usize| format!("2026-12-12T00:00:{n:02}Z");
    let call = |id: &str, text: &str, start: usize, status: &str| FlowStep {
        key: Some(format!("id:activity:codex:{id}")),
        content: Some(text.into()),
        active_form: None,
        status: Some(status.into()),
        started_at: Some(stamp(start)),
        ended_at: (status == "completed").then(|| stamp(start + 1)),
    };
    let run = MightyGraphRun {
        id: Some("sample".into()),
        status: Some("running".into()),
        input: Some("재로그인 카드를 정리해주세요".into()),
        root_entries: Some(vec![
            LogEntry::new("a".into(), "assistant", "**중복 안내 제거** 화면을 확인합니다.".into(), stamp(0), None),
            LogEntry::new("b".into(), "assistant", "**좁은 창에서 버튼 배치 검증**".into(), stamp(4), None),
        ]),
        steps: Some(vec![
            call("1", "명령 · rg login", 1, "completed"),
            call("2", "명령 · apply_patch", 2, "completed"),
            call("3", "명령 · npm test", 5, "in_progress"),
        ]),
        ..Default::default()
    };
    let panel = mobile::progress(0, std::slice::from_ref(&run), 1, &Locale::new("ko")).unwrap();
    let mut session = pane(vec![run], vec![], None);
    session.todo_progress = None;
    let live = progress(&session).unwrap();
    assert_eq!(panel.count.as_deref(), Some("1/2"));
    assert_eq!((live.step, live.total), (Some(2), Some(2)), "the panel's two steps, the second under way");
    assert_eq!(live.label.as_deref(), Some("좁은 창에서 버튼 배치 검증"), "named as the panel names it");
    assert_eq!(live.label.as_deref(), panel.rows.iter().find(|r| r.state == "current").map(|r| r.text.as_str()));
}

/// A final graph update can arrive just before the pane leaves running state.
#[test]
fn a_push_uses_the_milestone_state_instead_of_the_failed_attempt() {
    use mighty_remote::push::steps::{StepState, step_code, step_kind};
    let call = FlowStep { key: Some("id:activity:codex:1".into()), ..step("명령 · cargo test", "failed") };
    let mut run = request("r", Some(vec![call]));
    let mut log = LogEntry::new("1".into(), "activity", String::new(), "2026-12-14T00:00:01Z".into(), Some("codex".into()));
    log.activity = Some(AgentActivity {
        id: "1".into(),
        provider: "codex".into(),
        kind: "command".into(),
        state: "failed".into(),
        summary: "cargo test".into(),
        tool_name: None,
        output: None,
        duration_ms: None,
    });
    for (status, expected) in [("running", StepState::Current), ("completed", StepState::Done), ("error", StepState::Failed)] {
        run.status = Some(status.into());
        let panel = mobile::progress(0, std::slice::from_ref(&run), 1, &mighty_run::strings::locale()).unwrap();
        let mut session = pane(vec![run.clone()], vec![todo("cargo test", "failed")], Some("r"));
        if status == "completed" {
            assert!(progress(&session).unwrap().steps.is_none(), "a fresh turn must not inherit the previous completed list");
        }
        session.logs = Some(vec![log.clone()]);
        let live = progress(&session).unwrap();
        let code = step_code(step_kind(&panel.rows[0].text), expected);
        assert_eq!(live.steps, Some(code.to_string()), "{status}");
    }
}
