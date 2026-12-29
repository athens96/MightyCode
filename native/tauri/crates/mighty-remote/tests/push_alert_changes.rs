//! MC-284: the files a finished run changed, in its completed or failed alert (`changes { count, files }`): read from the
//! snapshots of the newest request, pending while its last snapshot is taken, only safe relative paths, shortened from the
//! front, and dropped first when the alert is too long.

use mighty_core::graph::{CheckpointFile, MightyGraphRun, RunCheckpoint};
use mighty_core::model::{RunSession, Workspace};
use mighty_remote::push::changes::{
    MAX_CHANGED_COUNT, MAX_CHANGED_FILES, MAX_CHANGED_PATH_SCALARS, PushChanges, RunChanges, run_changes, shorten,
};
use mighty_remote::push::message::{self, PushMessage};
use mighty_remote::push::planner::{self, Planner, PushPane};
use mighty_remote::push::seal;
use serde_json::{Value, json};

fn file(path: &str) -> CheckpointFile {
    CheckpointFile { path: path.into(), status: "M".into(), ..CheckpointFile::default() }
}

fn renamed(old: &str, path: &str) -> CheckpointFile {
    CheckpointFile { path: path.into(), old_path: Some(old.into()), status: "R".into(), ..CheckpointFile::default() }
}

fn checkpoint(kind: &str, files: Vec<CheckpointFile>) -> RunCheckpoint {
    RunCheckpoint {
        kind: kind.into(),
        at: Some("2026-12-09T00:00:00Z".into()),
        tree: format!("tree-{kind}-{}", files.len()),
        base: (kind != "start").then(|| "base".into()),
        files,
        ..RunCheckpoint::default()
    }
}

fn run(id: &str, status: &str, checkpoints: Vec<RunCheckpoint>) -> MightyGraphRun {
    MightyGraphRun {
        id: Some(id.into()),
        status: Some(status.into()),
        checkpoints: (!checkpoints.is_empty()).then_some(checkpoints),
        ..MightyGraphRun::default()
    }
}

fn pane(status: &str, runs: Vec<MightyGraphRun>) -> RunSession {
    RunSession {
        id: Some("pane-1".into()),
        workspace_id: Some("ws-1".into()),
        title: Some("Claude 1".into()),
        kind: Some("claude".into()),
        status: Some(status.into()),
        graph_runs: Some(runs),
        ..RunSession::default()
    }
}

fn known(changes: RunChanges) -> PushChanges {
    match changes {
        RunChanges::Known(changes) => changes,
        other => panic!("expected known changes, got {other:?}"),
    }
}

const NOT_ENDING: &dyn Fn(&str) -> bool = &|_| false;

#[test]
fn the_files_of_the_newest_request_are_gathered_in_the_order_they_first_changed() {
    let older = run("run-0", "completed", vec![checkpoint("start", vec![]), checkpoint("end", vec![file("old/elsewhere.rs")])]);
    let request = run(
        "run-1",
        "completed",
        vec![
            checkpoint("start", vec![]),
            checkpoint("step", vec![file("src/a.rs"), file("src/b.rs")]),
            checkpoint("step", vec![file("src/a.rs"), renamed("src/b.rs", "src/c.rs")]),
            checkpoint("end", vec![file("README.md")]),
        ],
    );
    let notice = run("run-1:notice:1", "completed", vec![checkpoint("turn", vec![file("docs/x.md"), file("src/a.rs")])]);
    let changes = known(run_changes(&pane("completed", vec![older, request, notice]), NOT_ENDING));
    // a, b→c (one file), README, docs/x: the older request's file is not this run's.
    assert_eq!(changes.count, 4);
    assert_eq!(changes.files, vec!["src/a.rs", "src/c.rs", "README.md"]);
    assert_eq!(MAX_CHANGED_FILES, 3);
}

#[test]
fn files_past_a_snapshots_list_are_counted_and_the_count_is_capped() {
    let mut many = checkpoint("end", vec![file("a"), file("b")]);
    many.more = Some(7);
    let changes = known(run_changes(&pane("error", vec![run("r", "error", vec![checkpoint("start", vec![]), many])]), NOT_ENDING));
    assert_eq!(changes.count, 9);
    let mut huge = checkpoint("end", vec![file("a")]);
    huge.more = Some(1_000_000);
    let changes = known(run_changes(&pane("completed", vec![run("r", "completed", vec![huge])]), NOT_ENDING));
    assert_eq!(changes.count, MAX_CHANGED_COUNT);
}

#[test]
fn the_same_files_past_the_list_in_two_snapshots_are_not_counted_twice() {
    let mut step = checkpoint("step", vec![file("a"), file("b")]);
    step.more = Some(50);
    let mut end = checkpoint("end", vec![file("a"), file("b")]);
    end.more = Some(50);
    let runs = vec![run("r", "completed", vec![checkpoint("start", vec![]), step, end])];
    assert_eq!(known(run_changes(&pane("completed", runs), NOT_ENDING)).count, 52);
    // More files named over the snapshots than any one snapshot holds: they are all counted.
    let runs = vec![run("r", "completed", vec![checkpoint("step", vec![file("a")]), checkpoint("end", vec![file("b"), file("c")])])];
    assert_eq!(known(run_changes(&pane("completed", runs), NOT_ENDING)).count, 3);
}

#[test]
fn changes_are_pending_until_the_last_snapshot_is_taken() {
    let runs = vec![run("run-1", "completed", vec![checkpoint("start", vec![]), checkpoint("step", vec![file("a.rs")])])];
    // The end's snapshot is being taken.
    assert_eq!(run_changes(&pane("completed", runs.clone()), &|id| id == "run-1"), RunChanges::Pending);
    // The diagram block has not ended yet: its end is not even asked for.
    let unended = vec![run("run-1", "running", vec![checkpoint("start", vec![]), checkpoint("step", vec![file("a.rs")])])];
    assert_eq!(run_changes(&pane("completed", unended), NOT_ENDING), RunChanges::Pending);
    // Taken (with nothing new since the last step): what the steps saw is all of it.
    assert_eq!(known(run_changes(&pane("completed", runs), NOT_ENDING)).files, vec!["a.rs"]);
    // The end is asked for before even the run's start snapshot reached the pane (the one worker was busy): still pending.
    let none_yet = vec![run("run-1", "completed", vec![])];
    assert_eq!(run_changes(&pane("completed", none_yet), &|id| id == "run-1"), RunChanges::Pending);
}

#[test]
fn changes_are_unknown_without_snapshots_while_running_or_when_nothing_changed() {
    let changed = vec![run("r", "completed", vec![checkpoint("end", vec![file("a")])])];
    assert_eq!(run_changes(&pane("running", changed.clone()), NOT_ENDING), RunChanges::Unknown, "not settled");
    assert_eq!(run_changes(&pane("stopped", changed), NOT_ENDING), RunChanges::Unknown, "a stopped run has no alert");
    // Not in a git repository: no snapshot at all, so once the end is taken nothing is pending.
    assert_eq!(run_changes(&pane("completed", vec![run("r", "completed", vec![])]), NOT_ENDING), RunChanges::Unknown);
    assert_eq!(run_changes(&pane("completed", vec![]), NOT_ENDING), RunChanges::Unknown);
    // Snapshots, but nothing changed.
    assert_eq!(
        run_changes(&pane("completed", vec![run("r", "completed", vec![checkpoint("start", vec![])])]), NOT_ENDING),
        RunChanges::Unknown
    );
}

#[test]
fn only_plain_relative_paths_are_named_redacted_and_shortened_from_the_front() {
    let secret = "AKIAabcdefGHIJKLmnopQRSTuvwx12345678";
    let files = vec![
        file("/Users/someone/project/a.rs"),
        file("C:\\Users\\someone\\a.rs"),
        file("~/notes.txt"),
        file("../outside.rs"),
        file("src/../../escape.rs"),
        file("bad\nname.rs"),
        file(&format!("keys/{secret}")),
        file("packages/mobile/src/features/authentication/screens/components/Login.tsx"),
        file("ok.rs"),
    ];
    let changes = known(run_changes(&pane("completed", vec![run("r", "completed", vec![checkpoint("end", files)])]), NOT_ENDING));
    assert_eq!(changes.count, 9, "every changed file is counted");
    assert_eq!(changes.files.len(), MAX_CHANGED_FILES);
    let text = changes.files.join("|");
    assert!(!text.contains("Users") && !text.contains("someone") && !text.contains("..") && !text.contains('~'), "{text}");
    assert!(!text.contains(secret), "a secret-looking name leaked: {text}");
    assert!(changes.files[0].starts_with("keys/"), "{text}");
    assert_eq!(changes.files[1], "…/src/features/authentication/screens/components/Login.tsx");
    assert_eq!(changes.files[2], "ok.rs");
    assert!(changes.files.iter().all(|f| f.chars().count() <= MAX_CHANGED_PATH_SCALARS));
}

#[test]
fn a_path_that_turns_unsafe_once_trimmed_or_draws_differently_is_not_named() {
    // Legal repo paths under a folder named " " or ".. ", and ones with a bidi override or a line separator.
    let files =
        [" /etc/passwd", " ~/.ssh/id_rsa", "src/.. /.. /escape.rs", " C:/x.dll", "src/\u{202e}gpj.exe", "src/a\u{2028}b.rs", "ok.rs"]
            .into_iter()
            .map(file)
            .collect();
    let changes = known(run_changes(&pane("completed", vec![run("r", "completed", vec![checkpoint("end", files)])]), NOT_ENDING));
    assert_eq!(changes.count, 7, "every changed file is still counted");
    assert_eq!(changes.files, vec!["ok.rs"]);
}

#[test]
fn a_long_path_keeps_its_end() {
    assert_eq!(shorten("src/Login.tsx"), "src/Login.tsx");
    let exact = "a".repeat(MAX_CHANGED_PATH_SCALARS);
    assert_eq!(shorten(&exact), exact);
    let deep = format!("{}/src/Login.tsx", "folder/".repeat(20));
    let short = shorten(&deep);
    assert!(short.starts_with("…/") && short.ends_with("/src/Login.tsx"), "{short}");
    assert!(short.chars().count() <= MAX_CHANGED_PATH_SCALARS);
    // A file name too long on its own keeps its end (the extension).
    let name = format!("dir/{}.tsx", "가".repeat(80));
    let short = shorten(&name);
    assert_eq!(short.chars().count(), MAX_CHANGED_PATH_SCALARS);
    assert!(short.starts_with('…') && short.ends_with("가.tsx"), "{short}");
}

fn completed(changes: Option<PushChanges>) -> PushMessage {
    PushMessage {
        v: 1,
        id: "run:pane-1:1:completed".into(),
        kind: message::COMPLETED.into(),
        host_id: "h".into(),
        host_name: "Mac".into(),
        workspace: "demo".into(),
        title: "Claude 1".into(),
        summary: "Done".into(),
        session_id: "pane-1".into(),
        permission: None,
        ask: None,
        changes,
        at: "t".into(),
    }
}

#[test]
fn changes_are_written_before_at_as_swift_escapes_them() {
    let changes = PushChanges { count: 12, files: vec!["src/Login.tsx".into(), "a\"b".into()] };
    let text = String::from_utf8(completed(Some(changes)).encode()).unwrap();
    assert!(text.ends_with(r#","sessionId":"pane-1","changes":{"count":12,"files":["src\/Login.tsx","a\"b"]},"at":"t"}"#), "{text}");
    let parsed: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(parsed["changes"], json!({"count": 12, "files": ["src/Login.tsx", "a\"b"]}));
    // None, a zero count or an impossible one: no key at all.
    for changes in [None, Some(PushChanges { count: 0, files: vec![] }), Some(PushChanges { count: 10_000, files: vec![] })] {
        assert!(serde_json::from_slice::<Value>(&completed(changes).encode()).unwrap().get("changes").is_none());
    }
    // More than three files are never written.
    let four = PushChanges { count: 4, files: vec!["a".into(), "b".into(), "c".into(), "d".into()] };
    let parsed: Value = serde_json::from_slice(&completed(Some(four)).encode()).unwrap();
    assert_eq!(parsed["changes"]["files"].as_array().map(Vec::len), Some(3));
}

#[test]
fn changes_go_first_when_the_alert_is_too_long() {
    let changes = PushChanges { count: 3, files: vec!["a".repeat(60), "b".repeat(60), "c".repeat(60)] };
    let with = completed(Some(changes.clone()));
    let without = completed(None);
    let room = seal::MAXIMUM_PLAINTEXT - without.encode().len();
    // Fits without the changes: they go, the summary stays.
    let title = "x".repeat(room - 10 + "Claude 1".len());
    let parsed: Value = serde_json::from_slice(&PushMessage { title: title.clone(), ..with.clone() }.encoded_for_push().unwrap()).unwrap();
    assert!(parsed.get("changes").is_none());
    assert_eq!(parsed["summary"], "Done");
    // With room for them, they stay.
    let parsed: Value = serde_json::from_slice(&with.encoded_for_push().unwrap()).unwrap();
    assert_eq!(parsed["changes"]["count"], 3);
    // Past what the changes free: the summary goes too.
    let title = "x".repeat(room + 1 + "Claude 1".len());
    let parsed: Value = serde_json::from_slice(&PushMessage { title, ..with }.encoded_for_push().unwrap()).unwrap();
    assert!(parsed.get("changes").is_none());
    assert_eq!(parsed["summary"], "");
}

#[test]
fn only_a_completed_or_failed_alert_carries_the_changes() {
    let workspaces = vec![Workspace { id: Some("ws-1".into()), name: Some("demo".into()), ..Workspace::default() }];
    let project = |session: &RunSession| -> Vec<PushPane> {
        planner::project(&[session], &workspaces, &|_| vec![], &|_, _| false, &|_| None, &|_| false, NOT_ENDING)
    };
    let runs = vec![run("run-1", "completed", vec![checkpoint("start", vec![]), checkpoint("end", vec![file("src/a.rs")])])];
    let mut planner = Planner::new();
    assert!(planner.observe(&project(&pane("running", vec![])), "h", "Mac", "t").is_empty());
    let projected = project(&pane("completed", runs.clone()));
    assert_eq!(projected[0].changes, RunChanges::Known(PushChanges { count: 1, files: vec!["src/a.rs".into()] }));
    let sent = planner.observe(&projected, "h", "Mac", "t");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].kind, message::COMPLETED);
    assert_eq!(sent[0].changes, Some(PushChanges { count: 1, files: vec!["src/a.rs".into()] }));

    let failed = planner.observe(&project(&pane("running", vec![])), "h", "Mac", "t");
    assert!(failed.is_empty());
    let sent = planner.observe(&project(&pane("error", runs)), "h", "Mac", "t");
    assert_eq!(sent[0].kind, message::FAILED);
    assert!(sent[0].changes.is_some());

    // A sign-in alert of a pane that knows its changes says nothing of them.
    let mut lost = project(&pane("completed", vec![run("r2", "completed", vec![checkpoint("end", vec![file("b")])])]));
    lost[0].sign_in_lost = true;
    let sent = planner.observe(&lost, "h", "Mac", "t");
    assert!(sent.iter().all(|m| m.kind == message::SIGNIN && m.changes.is_none()), "{sent:?}");
}
