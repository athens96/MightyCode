//! A request must have the same milestones, states and count on every surface.
use mighty_companion::progress::CompanionProgress;
use mighty_core::graph::{FlowStep, MightyGraphRun};
use mighty_core::locale::Locale;
use mighty_core::model::LogEntry;
use mighty_core::time::DateTimeOffset;
use mighty_graph::flow::copy;
use mighty_graph::view::mobile;

fn stamp(n: usize) -> String {
    format!("2026-12-12T00:00:{n:02}Z")
}

fn step(id: &str, text: &str, start: usize, status: &str) -> FlowStep {
    FlowStep {
        key: Some(id.into()),
        content: Some(text.into()),
        active_form: None,
        status: Some(status.into()),
        started_at: Some(stamp(start)),
        ended_at: (status == "completed").then(|| stamp(start + 1)),
    }
}

fn compare(run: &MightyGraphRun) -> copy::ProgressCopy {
    let locale = Locale::new("ko");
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
