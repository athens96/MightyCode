//! MC-336: a request without a plan, from Codex's frames to the progress panel. The frames go through the tracker (mighty-run
//! `TodoProgressTracker`), each checklist change through the recorder the app runs for a `todos` event (`flow_steps::record`), and
//! the panel reads the request with `copy::progress_of`.
use mighty_core::graph::MightyGraphRun;
use mighty_core::locale::Locale;
use mighty_core::model::{LogEntry, TodoProgress};
use mighty_graph::flow::copy;
use mighty_run::flow_steps;
use mighty_run::plan_mode::{self, TodoProgressTracker};
use serde_json::Value;

fn stamp(n: usize) -> String {
    format!("2026-12-12T00:{:02}:{:02}.000Z", n / 60, n % 60)
}

/// One running request of a Codex pane, with a clock that moves a second for every line.
struct Desk {
    tracker: TodoProgressTracker,
    runs: Vec<MightyGraphRun>,
    clock: usize,
}

impl Desk {
    fn new() -> Desk {
        mighty_run::strings::set_language("ko");
        let run = MightyGraphRun {
            id: Some("r1".into()),
            status: Some("running".into()),
            input: Some("fix the login".into()),
            root_entries: Some(vec![]),
            ..Default::default()
        };
        Desk { tracker: TodoProgressTracker::new(None), runs: vec![run], clock: 0 }
    }

    /// The agent says `text` in public.
    fn say(&mut self, text: &str) {
        self.clock += 1;
        let entry = LogEntry::new(format!("say-{}", self.clock), "assistant", text.into(), stamp(self.clock), Some("codex".into()));
        self.runs[0].root_entries.as_mut().unwrap().push(entry);
    }

    /// A frame reaches the tracker; a checklist change is recorded on the request as the app does.
    fn frame(&mut self, line: &str) {
        self.clock += 1;
        let frame: Value = serde_json::from_str(line).unwrap();
        if let Some(progress) = self.tracker.consume(&frame) {
            let progress = plan_mode::normalized_todos(Some(&TodoProgress { run_id: Some("r1".into()), ..progress })).unwrap();
            let now = mighty_core::time::parse(Some(&stamp(self.clock))).unwrap();
            flow_steps::record(&progress, &mut self.runs, None, now);
        }
    }

    /// A whole command: started, then completed (exit 0) or failed (exit 1).
    fn command(&mut self, id: usize, command: &str, status: &str) {
        let exit = if status == "failed" { 1 } else { 0 };
        self.frame(&format!(
            r#"{{"type":"item.started","item":{{"id":"item_{id}","type":"command_execution","command":"/bin/zsh -lc '{command}'","status":"in_progress"}}}}"#
        ));
        self.frame(&format!(
            r#"{{"type":"item.completed","item":{{"id":"item_{id}","type":"command_execution","command":"/bin/zsh -lc '{command}'","exit_code":{exit},"status":"{status}"}}}}"#
        ));
    }

    fn panel(&self) -> copy::ProgressCopy {
        copy::progress_of(&self.runs, &Locale::new("ko")).swap_remove("r1").unwrap()
    }
}

fn names(page: &copy::ProgressCopy) -> Vec<&str> {
    page.rows.iter().map(|r| r.text.as_str()).collect()
}

/// The checklist keeps a request's newest 100 tool calls; the steps the request finished before them stay in the panel.
#[test]
fn a_request_of_more_than_a_hundred_calls_keeps_the_steps_it_finished() {
    let mut desk = Desk::new();
    desk.say("**로그인 흐름 파악** 관련 코드를 읽습니다.");
    for n in 0..30 {
        desk.command(n, &format!("rg login src/file{n}.rs"), "completed");
    }
    desk.say("**세션 복구 구현** 코드를 고칩니다.");
    for n in 30..90 {
        desk.command(n, &format!("sed -i s/a/b/ src/file{n}.rs"), "completed");
    }
    assert_eq!(names(&desk.panel()), ["로그인 흐름 파악", "세션 복구 구현"]);
    desk.say("**재로그인 테스트 검증** 테스트를 돌립니다.");
    for n in 90..135 {
        desk.command(n, "cargo test -p login", "completed");
    }
    let page = desk.panel();
    assert_eq!(names(&page), ["로그인 흐름 파악", "세션 복구 구현", "재로그인 테스트 검증"], "a step that finished stays");
    assert_eq!(page.rows[0].members.len(), 30, "with all its calls");
}

/// Past 100 calls, a step keeps its place and its card (the page's key for it, so an open step stays open) as calls arrive.
#[test]
fn a_steps_place_stays_while_calls_arrive_past_a_hundred() {
    let mut desk = Desk::new();
    desk.say("**로그인 흐름 파악** 관련 코드를 읽습니다.");
    for n in 0..98 {
        desk.command(n, &format!("rg login src/file{n}.rs"), "completed");
    }
    desk.say("**재로그인 테스트 검증** 테스트를 돌립니다.");
    let mut seen = vec![];
    for n in 98..104 {
        desk.command(n, "cargo test -p login", "completed");
        let page = desk.panel();
        let row = page.rows.iter().find(|r| r.text == "재로그인 테스트 검증").unwrap();
        seen.push((row.index, row.node_id.clone()));
    }
    assert!(seen.windows(2).all(|pair| pair[0] == pair[1]), "the step's index and card stay: {seen:?}");
}

/// A request that actually failed must keep its failed step and partial count.
#[test]
fn an_unsuccessful_request_keeps_its_failed_step() {
    let mut desk = Desk::new();
    desk.command(0, "rg login", "completed");
    desk.command(1, "cargo test -p login", "failed");
    desk.runs[0].status = Some("error".into());
    let page = desk.panel();
    let test = page.rows.iter().find(|r| r.text == "테스트로 동작 검증").expect("the test step");
    assert_eq!(test.state, "failed");
    assert_eq!(test.members[0].state, "failed");
    assert_eq!(page.count.as_deref(), Some("1/2"));
}

/// MC-396: a lookup miss is one attempt. A different path can finish the request.
#[test]
fn a_lookup_miss_is_current_between_calls_and_retained_in_details_after_completion() {
    let mut desk = Desk::new();
    desk.command(0, "rg old_name src", "failed");
    let live = desk.panel();
    assert_eq!((live.rows[0].state.as_str(), live.count.as_deref()), ("current", Some("0/1")));
    assert_eq!(live.rows[0].members[0].state, "failed");
    let first = live.rows[0].members[0].clone();
    assert!(first.node_id.is_some() && first.started_at.is_some() && first.ended_at.is_some());
    desk.command(1, "cat src/login.rs", "completed");
    desk.say("**로그인 흐름 검증** 테스트를 돌립니다.");
    desk.command(2, "cargo test -p login", "completed");
    desk.runs[0].status = Some("completed".into());
    let page = desk.panel();
    assert_eq!((page.status.as_str(), page.count.as_deref()), ("completed", Some("2/2")));
    assert!(page.rows.iter().all(|row| row.state == "done"));
    assert_eq!(page.rows[0].members[0], first);
    assert_eq!(page.rows[0].members[1].state, "done");
    assert_eq!(page.outcome.as_deref(), Some("테스트 명령 성공 1건 · 실패 0건"));
}

#[test]
fn only_notice_turns_of_this_request_can_hold_back_its_completion() {
    let mut desk = Desk::new();
    desk.command(0, "rg old_name", "failed");
    desk.runs[0].status = Some("completed".into());
    desk.runs[0].source_run_id = Some("r1".into());
    desk.runs.push(MightyGraphRun {
        id: Some("r1:notice:1".into()),
        source_run_id: Some("r1:notice:1".into()),
        notice_run: Some(true),
        ..Default::default()
    });
    for (status, count) in [("running", "0/1"), ("error", "0/1"), ("stopped", "0/1"), ("completed", "1/1")] {
        desk.runs[1].status = Some(status.into());
        let page = desk.panel();
        assert_eq!(page.count.as_deref(), Some(count), "{status}");
        assert_eq!(page.rows[0].members[0].state, "failed");
    }
    desk.runs[1].source_run_id = Some("r2:notice:1".into());
    desk.runs[1].status = Some("error".into());
    assert_eq!(desk.panel().count.as_deref(), Some("1/1"));
}

/// A failed command tried again with success in the same step leaves the step done.
#[test]
fn a_failed_command_run_again_leaves_its_step_done() {
    let mut desk = Desk::new();
    desk.command(0, "cargo test -p login", "failed");
    desk.command(1, "sed -i s/a/b/ login.rs", "completed");
    desk.command(2, "cargo test -p login", "completed");
    desk.runs[0].status = Some("completed".into());
    let page = desk.panel();
    let test = page.rows.iter().find(|r| r.text == "테스트로 동작 검증").expect("the test step");
    assert_eq!(page.outcome.as_deref(), Some("테스트 명령 성공 1건 · 실패 0건"));
    assert_eq!((test.state.as_str(), test.members[0].state.as_str()), ("done", "failed"), "the step is done, the first call failed");
}

/// A plan replaces the tool calls; when it is cleared, they come back with the times they ran at, under the steps they were in.
#[test]
fn calls_given_back_by_a_cleared_plan_keep_their_times() {
    let mut desk = Desk::new();
    desk.say("**로그인 흐름 파악** 관련 코드를 읽습니다.");
    desk.command(0, "rg login", "completed");
    desk.command(1, "cat login.rs", "completed");
    let live = desk.panel();
    let (start, end) = (live.rows[0].members[0].started_at, live.rows[0].members[0].ended_at);
    desk.frame(r#"{"type":"item.updated","item":{"id":"plan","type":"todo_list","items":[{"text":"상태 확인","completed":true},{"text":"고치기","completed":false}]}}"#);
    assert_eq!(names(&desk.panel()), ["1. 상태 확인", "2. 고치기"], "the plan replaces them");
    desk.clock += 50;
    desk.say("**세션 복구 구현** 코드를 고칩니다.");
    desk.command(2, "sed -i s/a/b/ login.rs", "completed");
    desk.frame(r#"{"type":"item.updated","item":{"id":"plan","type":"todo_list","items":[]}}"#);
    let page = desk.panel();
    assert_eq!(names(&page), ["로그인 흐름 파악", "세션 복구 구현"]);
    assert_eq!(page.rows[0].members.len(), 2, "both earlier calls under the step they were in");
    let first = &page.rows[0].members[0];
    assert!(first.text.contains("rg login"));
    assert_eq!((first.started_at, first.ended_at), (start, end), "the call's own times");
}

/// Codex sends a file change as one completed frame: it belongs to the heading said before it, not to the previous step.
#[test]
fn a_call_seen_only_as_completed_belongs_to_the_heading_before_it() {
    let mut desk = Desk::new();
    desk.say("**로그인 흐름 파악** 관련 코드를 읽습니다.");
    desk.command(0, "rg login", "completed");
    desk.say("**세션 복구 구현** 코드를 고칩니다.");
    desk.frame(r#"{"type":"item.completed","item":{"id":"item_1","type":"file_change","changes":[{"path":"/w/src/session.rs","kind":"update"}],"status":"completed"}}"#);
    assert_eq!(names(&desk.panel()), ["로그인 흐름 파악", "세션 복구 구현"]);
}

#[test]
fn completing_a_goal_does_not_report_a_failed_test_as_passing() {
    let mut desk = Desk::new();
    desk.say("목표: 로그인 복구");
    desk.command(0, "cargo test -p login", "failed");
    desk.command(1, "git status", "completed");
    desk.runs[0].status = Some("completed".into());
    let page = desk.panel();
    assert_eq!(page.rows.len(), 1);
    assert_eq!(page.rows[0].state, "done");
    assert_eq!(page.count.as_deref(), Some("1/1"));
    assert_eq!(page.rows[0].members[0].state, "failed");
    assert_eq!(page.rows[0].members[1].state, "done");
    assert_eq!(page.outcome.as_deref(), Some("테스트 명령 성공 0건 · 실패 1건"));
    desk.runs[0].status = Some("failed".into());
    assert_eq!(desk.panel().rows[0].state, "failed", "a git status cannot recover a failed request");
}

/// `cargo nextest` and a test run in a subshell, `(cd web && npx vitest run)`, are tests like `cargo test`.
#[test]
fn nextest_and_a_subshell_test_run_make_the_test_step() {
    for command in ["cargo nextest run -p login", "(cd web && npx vitest run)"] {
        let mut desk = Desk::new();
        desk.command(0, "rg login", "completed");
        desk.command(1, command, "failed");
        desk.runs[0].status = Some("completed".into());
        let page = desk.panel();
        let test = page.rows.iter().find(|r| r.text == "테스트로 동작 검증");
        let test = test.unwrap_or_else(|| panic!("{command}: {:?}", names(&page)));
        assert_eq!((test.state.as_str(), test.members[0].state.as_str()), ("done", "failed"));
        assert_eq!(page.outcome.as_deref(), Some("테스트 명령 성공 0건 · 실패 1건"));
    }
}
