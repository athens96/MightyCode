//! A request must have the same milestones, states and count on every surface.
use mighty_companion::progress::CompanionProgress;
use mighty_core::graph::{FlowStep, MightyGraphRun};
use mighty_core::locale::Locale;
use mighty_core::model::{AgentActivity, LogEntry};
use mighty_core::time::DateTimeOffset;
use mighty_graph::flow::copy;
use mighty_graph::view::mobile;

fn stamp(n: usize) -> String {
    format!("2026-12-12T00:{:02}:{:02}Z", n / 60, n % 60)
}

fn step(id: &str, text: &str, start: usize, status: &str) -> FlowStep {
    FlowStep {
        key: Some(id.into()),
        content: Some(text.into()),
        active_form: None,
        status: Some(status.into()),
        started_at: Some(stamp(start)),
        ended_at: matches!(status, "completed" | "failed").then(|| stamp(start + 1)),
    }
}

fn said(id: &str, text: &str, at: usize) -> LogEntry {
    LogEntry::new(id.into(), "assistant", text.into(), stamp(at), None)
}

fn tool(id: &str, kind: &str, name: &str, summary: &str, at: usize) -> LogEntry {
    let mut entry = LogEntry::new(id.into(), "activity", String::new(), stamp(at), None);
    entry.activity = Some(AgentActivity {
        id: id.into(),
        provider: "claude".into(),
        kind: kind.into(),
        state: "running".into(),
        summary: summary.into(),
        tool_name: Some(name.into()),
        output: None,
        duration_ms: None,
    });
    entry
}

fn request(id: &str, status: &str, input: &str, entries: Vec<LogEntry>, steps: Vec<FlowStep>) -> MightyGraphRun {
    MightyGraphRun {
        id: Some(id.into()),
        status: Some(status.into()),
        input: Some(input.into()),
        root_entries: Some(entries),
        steps: Some(steps),
        ..Default::default()
    }
}

fn texts(page: &copy::ProgressCopy) -> Vec<&str> {
    page.rows.iter().map(|r| r.text.as_str()).collect()
}

fn compare(run: &MightyGraphRun) -> copy::ProgressCopy {
    compare_in(run, "ko")
}

fn compare_in(run: &MightyGraphRun, language: &str) -> copy::ProgressCopy {
    let locale = Locale::new(language);
    let runs = std::slice::from_ref(run);
    let page = copy::progress_of(runs, &locale).swap_remove(run.id()).unwrap();
    let pet = CompanionProgress::newest(runs, 0, DateTimeOffset::now(), &locale).unwrap();
    let phone = mobile::progress(0, runs, 1, &locale).unwrap();
    assert_eq!(page.count, pet.count);
    assert_eq!(page.count, phone.count);
    assert_eq!(page.rows.len(), pet.rows.len());
    assert_eq!(page.rows.len(), phone.rows.len());
    for ((row, line), mobile) in page.rows.iter().zip(&pet.rows).zip(&phone.rows) {
        assert_eq!(row.text, line.text);
        assert_eq!(row.text, mobile.text);
        assert_eq!(row.state, line.state.name());
        assert_eq!(row.state, mobile.state);
    }
    page
}

#[test]
fn named_goals_unify_different_tools_and_a_late_real_plan_replaces_them() {
    let mut run = MightyGraphRun {
        id: Some("sample".into()),
        status: Some("running".into()),
        input: Some("재로그인 카드를 정리해주세요".into()),
        root_entries: Some(vec![
            LogEntry::new("a".into(), "assistant", "**중복 안내 제거** 화면을 확인합니다.".into(), stamp(0), None),
            LogEntry::new("b".into(), "assistant", "**좁은 창에서 버튼 배치 검증**".into(), stamp(4), None),
        ]),
        steps: Some(vec![
            step("id:activity:codex:1", "명령 · rg login", 1, "completed"),
            step("id:activity:codex:2", "명령 · apply_patch", 2, "completed"),
            step("id:activity:codex:3", "명령 · npm test", 5, "in_progress"),
        ]),
        ..Default::default()
    };
    let page = compare(&run);
    assert_eq!(page.count.as_deref(), Some("1/2"));
    assert_eq!(page.rows[0].text, "중복 안내 제거");
    assert_eq!(page.rows[0].members.len(), 2);
    assert_eq!(page.rows[1].text, "좁은 창에서 버튼 배치 검증");
    assert_eq!(page.rows[1].state, "current");
    run.status = Some("error".into());
    assert_eq!(compare(&run).rows[1].state, "failed");
    run.steps = Some(vec![step("text:plan", "로그인 경로 확인", 1, "completed")]);
    let planned = compare(&run);
    assert_eq!(planned.count.as_deref(), Some("1/1"));
    assert!(planned.rows[0].members.is_empty());
    assert!(planned.rows[0].text.contains("로그인 경로 확인"));
}

#[test]
fn repeated_checks_keep_their_original_graph_links_under_one_goal() {
    let run = MightyGraphRun {
        id: Some("another".into()),
        input: Some("재로그인 카드를 수정해줘".into()),
        status: Some("completed".into()),
        steps: Some(vec![
            step("id:activity:agy:1", "명령 · cd app; npm test", 0, "completed"),
            step("id:activity:agy:2", "명령 · apply_patch", 2, "completed"),
            step("id:activity:agy:3", "명령 · npm test", 4, "completed"),
        ]),
        ..Default::default()
    };
    let page = compare(&run);
    assert_eq!(page.count.as_deref(), Some("2/2"));
    let tests = &page.rows[0];
    assert_eq!(tests.text, "재로그인 카드 테스트로 동작 검증");
    assert_eq!(tests.members[1].index, 2);
    assert_ne!(tests.members[0].node_id, tests.members[1].node_id);
    assert_eq!(tests.started_at, tests.members[0].started_at);
    assert_eq!(tests.ended_at, tests.members[1].ended_at);
}

/// MC-336: a step's words are in the language the app had when the call was recorded; drawn in another, the steps keep their kinds.
#[test]
fn steps_recorded_in_one_language_keep_their_kinds_in_another() {
    let run = request(
        "s1",
        "completed",
        "fix the login",
        vec![],
        vec![
            step("id:activity:codex:1", "명령 · rg login", 1, "completed"),
            step("id:activity:codex:2", "파일 수정 · login.rs", 3, "completed"),
            step("id:activity:codex:3", "명령 · cargo test", 5, "completed"),
            step("id:activity:codex:4", "웹 검색 · rust 2024", 7, "completed"),
        ],
    );
    let ko = compare_in(&run, "ko");
    let en = compare_in(&run, "en");
    assert_eq!(texts(&ko), ["관련 코드와 의존 관계 파악", "구현 변경", "테스트로 동작 검증", "외부 자료 확인"]);
    assert_eq!(
        texts(&en),
        ["Trace related code and dependencies", "Update implementation", "Verify behavior with tests", "Check external references"]
    );
}

/// MC-336: a target the agent said names the calls after it, not every later step, and a file only names calls that touched it.
#[test]
fn a_step_is_not_named_for_a_file_its_calls_never_touched() {
    let run = request(
        "s4",
        "completed",
        "버그 좀 고쳐줘",
        vec![said("a", "먼저 `auth.rs`를 살펴보겠습니다.", 0), said("b", "이제 `billing.rs`를 고치고 테스트하겠습니다.", 4)],
        vec![
            step("id:activity:codex:1", "명령 · cat auth.rs", 1, "completed"),
            step("id:activity:codex:2", "파일 수정 · billing.rs", 5, "completed"),
            step("id:activity:codex:3", "명령 · cargo test -p billing", 7, "completed"),
        ],
    );
    let page = compare(&run);
    assert_eq!(texts(&page), ["auth.rs 관련 코드와 의존 관계 파악", "billing.rs 구현 변경", "billing.rs 테스트로 동작 검증"]);
}

/// MC-336: between a plan's steps, the live line names a sub-agent's task or another tool's call in its own words; only a shell
/// command is read for the kind of work.
#[test]
fn the_live_line_classifies_only_shell_commands() {
    for (kind, name, summary, expected) in [
        ("agent", "Agent", "make the button blue", "make the button blue"),
        ("tool", "mcp__slack__post_message", "cat pictures channel", "cat pictures channel"),
        ("agent", "Agent", "go through the docs and check links", "go through the docs and check links"),
        ("command", "Bash", "cargo test -p login", "테스트로 동작 검증"),
    ] {
        let mut plan = vec![step("text:plan", "버튼 색 바꾸기", 1, "completed"), step("text:plan2", "확인", 9, "pending")];
        plan[1].started_at = None;
        let run = request("s6", "running", "fix the button", vec![tool("t1", kind, name, summary, 5)], plan);
        let page = compare(&run);
        assert_eq!(page.now.map(|now| now.0).as_deref(), Some(expected), "{name}: {summary}");
    }
}

/// MC-336: the live line reads a bold heading as the step list does.
#[test]
fn the_live_line_reads_a_bold_heading_as_the_step_list_does() {
    let run = request(
        "s7",
        "running",
        "fix it",
        vec![said("a", "**세션 복구 구현** 코드를 고칩니다.", 3)],
        vec![step("id:activity:codex:1", "명령 · rg login", 1, "completed")],
    );
    assert_eq!(compare(&run).now.map(|now| now.0).as_deref(), Some("세션 복구 구현"));
}

/// MC-336: a push, a delete and an outside service's call are not folded into the test step before them; an echo is.
#[test]
fn a_call_of_no_known_kind_is_not_named_for_the_step_before_it() {
    let run = request(
        "s5",
        "completed",
        "`README.md`를 고쳐줘",
        vec![],
        vec![
            step("id:activity:codex:1", "명령 · npm test", 1, "completed"),
            step("id:activity:codex:2", "명령 · echo done", 3, "completed"),
            step("id:activity:codex:3", "명령 · git push origin main", 5, "completed"),
            step("id:activity:codex:4", "명령 · rm -rf node_modules", 7, "completed"),
            step("id:activity:codex:5", "MCP 도구 · slack · post_message", 9, "completed"),
        ],
    );
    let page = compare(&run);
    assert_eq!(texts(&page), ["README.md 테스트로 동작 검증", "개발 도구 실행"]);
    assert_eq!(page.rows[0].members.len(), 2, "the test and its echo");
    assert_eq!(page.rows[1].members.len(), 3);
}

/// MC-396: the panel, pet and phone count milestones, while the panel keeps individual attempts.
#[test]
fn only_a_finished_request_can_close_a_milestone_with_a_failed_call_on_every_surface() {
    let mut run = request(
        "s8",
        "completed",
        "fix the login",
        vec![],
        vec![
            step("id:activity:codex:1", "명령 · rg login", 1, "completed"),
            step("id:activity:codex:2", "명령 · cargo test", 3, "failed"),
            step("id:activity:agy:3", "명령 · git diff", 5, "completed"),
        ],
    );
    let page = compare(&run);
    assert_eq!(page.rows[1].state, "done");
    assert_eq!(page.rows[1].members[0].state, "failed");
    assert_eq!(page.count.as_deref(), Some("3/3"));
    assert_eq!(page.outcome.as_deref(), Some("테스트 명령 성공 0건 · 실패 1건"));
    for status in ["running", "waiting", "error", "failed", "cancelled", "stopped", "interrupted"] {
        run.status = Some(status.into());
        let page = compare(&run);
        assert_ne!(page.rows[1].state, "done", "{status}");
        assert_eq!(page.rows[1].members[0].state, "failed");
        if matches!(status, "error" | "failed") {
            assert_eq!(page.rows[1].state, "failed");
            assert_eq!(page.count.as_deref(), Some("2/3"));
        }
    }
}

#[test]
fn explicit_failures_and_unstarted_plan_steps_do_not_become_successes() {
    let run = request(
        "plan",
        "completed",
        "verify",
        vec![],
        vec![step("text:build", "build", 1, "completed"), step("text:test", "test", 2, "failed"), step("text:ship", "ship", 3, "pending")],
    );
    let page = compare(&run);
    assert_eq!(page.count.as_deref(), Some("1/3"));
    assert_eq!(page.rows[1].state, "failed");
    assert_eq!(page.rows[2].state, "stopped");
    assert_eq!(page.outcome.as_deref(), Some("미완료 2단계"));
}

#[test]
fn a_completed_parent_still_waits_for_its_background_task() {
    let mut run = request("waiting", "completed", "build", vec![], vec![step("id:activity:claude:1", "명령 · cargo build", 1, "failed")]);
    run.agents = Some(vec![mighty_core::graph::MightyGraphAgent {
        id: Some("b".into()),
        title: Some("Build".into()),
        kind: Some("task".into()),
        background: Some(true),
        status: Some("running".into()),
        ..Default::default()
    }]);
    let page = compare(&run);
    assert!(page.running);
    assert_eq!(page.count.as_deref(), Some("0/1"));
    assert_eq!(page.rows[0].members[0].state, "failed");
    assert!(page.outcome.is_none());
}

#[test]
fn a_stated_goal_groups_work_across_providers_without_markdown() {
    let run = request(
        "s8",
        "completed",
        "고쳐줘",
        vec![said("a", "목표: 입력 중인 메시지 보존", 0)],
        vec![
            step("id:activity:codex:1", "명령 · rg draft", 1, "completed"),
            step("id:activity:agy:2", "파일 수정 · draft.rs", 3, "completed"),
            step("id:activity:codex:3", "명령 · CI=true swift test", 5, "completed"),
        ],
    );
    let page = compare(&run);
    assert_eq!(texts(&page), ["입력 중인 메시지 보존"]);
    assert_eq!(page.outcome.as_deref(), Some("테스트 명령 성공 1건 · 실패 0건"));
}
