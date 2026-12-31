//! MC-284: the names of the plan steps around the current one in a progress push (`progress.labelsFrom`, `progress.labels`):
//! which steps, how they are redacted and cut, when they are encoded, and that they go first when the message is too long.

use mighty_core::model::{AgentActivity, RunSession, TodoItem, TodoProgress, Workspace};
use mighty_remote::push::progress::{
    self, LiveProgress, LiveProgressMessage, LiveProgressPlanner, LiveProgressSnapshot, MAX_STEP_LABEL_SCALARS, MAX_STEP_LABELS,
    PHASE_WORKING, PROGRESS, StepLabels,
};
use mighty_remote::push::seal;
use serde_json::Value;

fn todo(content: &str, status: &str) -> TodoItem {
    TodoItem { content: Some(content.into()), status: Some(status.into()), active_form: None, id: None }
}

/// A plan of `total` steps named `s0`, `s1`, …: the ones before `current` done, `current` in progress, the rest pending.
fn plan(total: usize, current: Option<usize>) -> Vec<TodoItem> {
    (0..total)
        .map(|i| {
            let status = match current {
                Some(c) if i < c => "completed",
                Some(c) if i == c => "in_progress",
                Some(_) => "pending",
                None => "completed",
            };
            todo(&format!("s{i}"), status)
        })
        .collect()
}

fn progress_of(items: Vec<TodoItem>) -> LiveProgress {
    let session = RunSession {
        id: Some("pane-1".into()),
        workspace_id: Some("ws-1".into()),
        title: Some("Claude 1".into()),
        kind: Some("claude".into()),
        status: Some("running".into()),
        todo_progress: Some(TodoProgress { run_id: Some("run-1".into()), items: Some(items) }),
        // A tool running: the turn is under way, so even a plan done to the end is still the live one.
        current_activity: Some(AgentActivity {
            id: "a1".into(),
            provider: "claude".into(),
            kind: "tool".into(),
            state: "running".into(),
            summary: "Edit".into(),
            tool_name: Some("Edit".into()),
            output: None,
            duration_ms: None,
        }),
        ..RunSession::default()
    };
    let workspaces = vec![Workspace { id: Some("ws-1".into()), name: Some("demo".into()), ..Workspace::default() }];
    let snapshots = progress::extract_progress_snapshots(&[&session], &workspaces, &|_| false);
    snapshots.into_iter().next().and_then(|s| s.progress).expect("a running session has progress")
}

fn window(progress: &LiveProgress) -> (u32, Vec<String>) {
    let labels = progress.labels.as_ref().expect("a plan sends its step names");
    (labels.from, labels.texts.clone())
}

fn names(range: std::ops::Range<usize>) -> Vec<String> {
    range.map(|i| format!("s{i}")).collect()
}

fn live(step: u32, total: u32, labels: Option<StepLabels>) -> LiveProgress {
    LiveProgress {
        percent: 40,
        phase: PHASE_WORKING.into(),
        step: Some(step),
        total: Some(total),
        label: Some("label".into()),
        started_at_ms: None,
        indeterminate: false,
        steps: None,
        labels,
    }
}

fn labels(from: u32, texts: &[&str]) -> Option<StepLabels> {
    Some(StepLabels { from, texts: texts.iter().map(|t| t.to_string()).collect() })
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
        at: "2026-12-09T00:00:00Z".into(),
    }
}

fn parse(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).expect("valid JSON")
}

#[test]
fn the_window_starts_one_before_the_current_step_and_slides_back_at_the_end() {
    // The first step in progress: nothing before it.
    assert_eq!(window(&progress_of(plan(10, Some(0)))), (0, names(0..5)));
    // In the middle: the step before, the current one, and three after.
    assert_eq!(window(&progress_of(plan(10, Some(4)))), (3, names(3..8)));
    // Near the end: slid back so five are still sent.
    assert_eq!(window(&progress_of(plan(10, Some(8)))), (5, names(5..10)));
    assert_eq!(window(&progress_of(plan(10, Some(9)))), (5, names(5..10)));
    // A short plan sends all of it.
    assert_eq!(window(&progress_of(plan(3, Some(1)))), (0, names(0..3)));
    assert_eq!(window(&progress_of(plan(1, Some(0)))), (0, names(0..1)));
}

#[test]
fn with_nothing_in_progress_the_next_pending_step_is_current_else_the_last() {
    // Two done, none in progress: the third (pending) is current.
    let mut items = plan(10, Some(2));
    items[2].status = Some("pending".into());
    assert_eq!(window(&progress_of(items)), (1, names(1..6)));
    // Everything done (while the run still works): the window ends at the last step.
    let done = progress_of(plan(8, None));
    assert_eq!(window(&done), (3, names(3..8)));
}

#[test]
fn a_step_is_named_as_the_panel_shows_it_and_an_empty_one_keeps_its_place() {
    let items = vec![
        TodoItem {
            content: Some("Write the parser".into()),
            status: Some("completed".into()),
            active_form: Some("Writing the parser".into()),
            id: None,
        },
        TodoItem {
            content: Some("Run the tests".into()),
            status: Some("in_progress".into()),
            active_form: Some("Running the tests".into()),
            id: None,
        },
        TodoItem { content: Some("   ".into()), status: Some("pending".into()), active_form: None, id: None },
        todo("커밋", "pending"),
    ];
    let (from, texts) = window(&progress_of(items));
    assert_eq!(from, 0);
    assert_eq!(texts, vec!["Write the parser", "Running the tests", "", "커밋"]);
}

#[test]
fn step_names_are_redacted_and_cut_to_forty_scalars() {
    let anthropic_key = "sk-ant-api03-AbCdEfGhIjKlMnOpQrStUvWxYz0123456789";
    let long = "가".repeat(100);
    let items = vec![
        todo(&format!("Export ANTHROPIC_API_KEY={anthropic_key}"), "completed"),
        todo("Rotate token: hunter2hunter2", "in_progress"),
        todo(&long, "pending"),
        todo("line one\nline two", "pending"),
    ];
    let progress = progress_of(items);
    let (_, texts) = window(&progress);
    assert!(!texts[0].contains(anthropic_key) && !texts[0].contains("AbCdEf"), "raw key leaked: {}", texts[0]);
    assert!(!texts[1].contains("hunter2"), "a password after token: leaked: {}", texts[1]);
    assert!(texts.iter().all(|t| t.chars().count() <= MAX_STEP_LABEL_SCALARS));
    assert_eq!(texts[2], "가".repeat(MAX_STEP_LABEL_SCALARS));
    assert_eq!(texts[3], "line one line two");

    let text = String::from_utf8(message(progress).encoded_for_push().expect("fits")).unwrap();
    assert!(!text.contains(anthropic_key) && !text.contains("hunter2"));
}

#[test]
fn the_planner_redacts_names_a_snapshot_hands_it() {
    let secret = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.c2lnbmF0dXJl";
    let snap = LiveProgressSnapshot {
        session_id: "pane-1".into(),
        workspace: "demo".into(),
        title: "Claude 1".into(),
        status: "running".into(),
        summary: String::new(),
        asking: false,
        progress: Some(live(1, 7, labels(0, &[&format!("use {secret}"), "b", "c", "d", "e", "f", "g"]))),
    };
    let mut planner = LiveProgressPlanner::new();
    assert!(planner.observe(&[], "h", "Mac", 0, "t").is_empty());
    let sent = planner.observe(&[snap], "h", "Mac", 1_000, "t");
    assert_eq!(sent.len(), 1);
    let texts = &sent[0].progress.labels.as_ref().unwrap().texts;
    assert_eq!(texts.len(), MAX_STEP_LABELS, "never more than five");
    assert!(!texts[0].contains("eyJhbGciOiJIUzI1NiJ9"), "a JWT leaked: {}", texts[0]);
}

#[test]
fn the_names_are_encoded_next_to_step_and_total() {
    let parsed = parse(&message(live(2, 6, labels(0, &["Plan", "Build \"it\"", "Test/check"]))).encode());
    assert_eq!(parsed["progress"]["labelsFrom"], 0);
    assert_eq!(parsed["progress"]["labels"], serde_json::json!(["Plan", "Build \"it\"", "Test/check"]));
    let text = String::from_utf8(message(live(2, 6, labels(1, &["a/b"]))).encode()).unwrap();
    assert!(text.contains(r#""labelsFrom":1,"labels":["a\/b"]"#), "escaped as Swift does: {text}");
}

#[test]
fn names_that_do_not_fit_the_plan_are_not_encoded() {
    let encoded = |p: LiveProgress| parse(&message(p).encode());
    let absent = |value: Value| value["progress"].get("labels").is_none() && value["progress"].get("labelsFrom").is_none();
    assert!(absent(encoded(live(2, 3, labels(1, &["a", "b", "c"])))), "past the plan's end");
    assert!(absent(encoded(live(2, 3, labels(0, &[])))), "none");
    assert!(absent(encoded(live(2, 9, labels(0, &["a", "b", "c", "d", "e", "f"])))), "more than five");
    assert!(absent(encoded(live(2, 3, None))));
    assert!(absent(encoded(LiveProgress { step: None, total: None, ..live(2, 3, labels(0, &["a"])) })), "no step and total");
    // A name longer than the limit is cut as it is written.
    let long = "x".repeat(100);
    let value = encoded(live(1, 1, labels(0, &[&long])));
    assert_eq!(value["progress"]["labels"][0].as_str().unwrap().len(), MAX_STEP_LABEL_SCALARS);
}

#[test]
fn the_names_go_after_the_summary_and_before_the_label_and_the_code() {
    let names: Vec<String> = (0..5).map(|i| format!("{i}{}", "단".repeat(39))).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let base = LiveProgressMessage {
        title: String::new(),
        ..message(LiveProgress { steps: Some("aW222".into()), ..live(2, 5, labels(0, &refs)) })
    };
    assert!(base.encode().len() < seal::MAXIMUM_PLAINTEXT);

    let without = |message: &LiveProgressMessage| LiveProgressMessage { summary: String::new(), ..message.clone() };
    let bare_labels = LiveProgressMessage { progress: LiveProgress { labels: None, ..base.progress.clone() }, ..without(&base) };
    let labels_size = without(&base).encode().len() - bare_labels.encode().len();

    // Room for everything but the summary: the names stay.
    let room = seal::MAXIMUM_PLAINTEXT - without(&base).encode().len();
    let parsed = parse(&LiveProgressMessage { title: "x".repeat(room), ..base.clone() }.encoded_for_push().unwrap());
    assert_eq!(parsed["summary"], "");
    assert_eq!(parsed["progress"]["labels"].as_array().map(Vec::len), Some(5));

    // One byte less: the names and their place go together, the label and the code stay.
    let parsed = parse(&LiveProgressMessage { title: "x".repeat(room + 1), ..base.clone() }.encoded_for_push().unwrap());
    assert!(parsed["progress"].get("labels").is_none() && parsed["progress"].get("labelsFrom").is_none());
    assert_eq!(parsed["progress"]["label"], "label");
    assert_eq!(parsed["progress"]["steps"], "aW222");

    // Past what the names freed: the label goes too, then the code.
    let parsed = parse(&LiveProgressMessage { title: "x".repeat(room + labels_size + 1), ..base.clone() }.encoded_for_push().unwrap());
    assert!(parsed["progress"].get("label").is_none());
    assert_eq!(parsed["progress"]["steps"], "aW222");
    assert_eq!(parsed["progress"]["total"], 5);
}

fn running(texts: &[&str], step: u32) -> LiveProgressSnapshot {
    LiveProgressSnapshot {
        session_id: "pane-1".into(),
        workspace: "demo".into(),
        title: "Claude 1".into(),
        status: "running".into(),
        summary: String::new(),
        asking: false,
        progress: Some(LiveProgress { label: None, ..live(step, 6, labels(0, texts)) }),
    }
}

#[test]
fn a_new_window_alone_sends_nothing_but_every_push_carries_the_current_one() {
    let mut planner = LiveProgressPlanner::new();
    assert!(planner.observe(&[], "h", "Mac", 0, "t").is_empty());
    let first = planner.observe(&[running(&["a", "b"], 1)], "h", "Mac", 1_000, "t");
    assert_eq!(first[0].progress.labels.as_ref().unwrap().texts, vec!["a", "b"]);

    // The agent renamed a step: not worth a push on its own.
    let later = 1_000 + progress::PROGRESS_COOLDOWN_MS;
    assert!(planner.observe(&[running(&["a", "b (renamed)"], 1)], "h", "Mac", later, "t").is_empty());

    // The next push (the step moved) carries the window as it is now.
    let moved = planner.observe(&[running(&["a", "b (renamed)", "c"], 2)], "h", "Mac", later + 1, "t");
    assert_eq!(moved.len(), 1);
    assert_eq!(moved[0].progress.labels.as_ref().unwrap().texts, vec!["a", "b (renamed)", "c"]);

    // The run ends: the stopped update names nothing.
    let settled = LiveProgressSnapshot { status: "completed".into(), progress: None, ..running(&[], 2) };
    let stopped = planner.observe(&[settled], "h", "Mac", later + 2, "t");
    assert_eq!(stopped.len(), 1);
    assert!(stopped[0].progress.labels.is_none());
    assert!(parse(&stopped[0].encode())["progress"].get("labels").is_none());
}
