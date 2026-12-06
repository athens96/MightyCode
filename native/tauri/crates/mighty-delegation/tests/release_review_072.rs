mod support;

use std::sync::Arc;

use mighty_core::shell::ChildState;
use mighty_delegation::host::{DelegationPaneActivity, DelegationPaneState};
use mighty_delegation::loops::{count_skips_for, empty_rust_tests, extract_rust_test_names};
use mighty_delegation::model::NoticeKind;
use mighty_delegation::reports::ChildRunEnd;
use mighty_delegation::store::{DelegationFile, DelegationFileStore};
use support::host::{self, TestHost, caller, eventually, request};
use support::place::DelegationPlace;

#[test]
fn loop_guard_catches_whitespace_and_comment_empty_test_bypasses_without_false_positives() {
    let code = r#"
#[test]
fn  extra_spaces() {}

#[test]
fn semi_comment() /* ; */ {}

#[test]
fn brace_in_comment() {
    // handles } cleanly
    assert_eq!(1 + 1, 2);
}

/// fn documented_real_test() {}
#[test]
fn documented_real_test() {
    let x = 40 + 2;
    assert_eq!(x, 42);
}
"#;
    let names = extract_rust_test_names(code);
    let empty = empty_rust_tests(code, &names);
    assert_eq!(empty, vec!["extra_spaces", "semi_comment"], "{empty:?}");
}

#[test]
fn loop_guard_macro_ignores_handles_whitespace_macro_rules_and_nested_calls() {
    let kw = "macro_rules";
    let meta = "$a:meta";
    let attr = "$a";
    let spaced = format!("{kw} ! t {{ ($n:ident, #[ {meta} ]) => {{ #[test] #[{attr}] fn $n() {{}} }}; }}\nt!(one, ignore);\n");
    assert_eq!(count_skips_for("src/lib.rs", &spaced), 1);

    let nested = format!(
        "{kw}! t {{ ($n:ident, #[{meta}]) => {{ #[test] #[{attr}] fn $n() {{}} }}; }}\n{kw}! wrap {{ ($x:tt) => {{ $x }}; }}\nwrap!(t!(one, ignore));\n"
    );
    assert_eq!(count_skips_for("src/lib.rs", &nested), 1);

    let inside_string_literal = format!("fn helper() {{ let _s = {nested:?}; }}\n");
    assert_eq!(count_skips_for("tests/fixture.rs", &inside_string_literal), 0);
    assert_eq!(count_skips_for("tests/release_review_072.rs", include_str!("release_review_072.rs")), 0);
}

#[tokio::test]
async fn antigravity_fast_permission_wait_before_await_and_closed_child_status() {
    let place = DelegationPlace::new();
    std::fs::create_dir_all(place.repo()).unwrap();
    place.repository(1, "", "false").await;
    let store = DelegationFileStore::new(place.profile());
    store.save(&DelegationFile::default()).unwrap();
    let host = TestHost::new(Some(place.profile().into()), "run");
    host.set_first_run(Some(|id: &str| format!("first-{id}")));
    host.set_makes_panes(true);
    let coord = host::coordinator(store, host.clone(), host::maker(&place, 50_000_000_000), || true).unwrap();
    host.set(DelegationPaneState {
        session_id: "parent".into(),
        permission_mode: "auto".into(),
        folder: place.repo(),
        kind: "claude".into(),
        provider: "claude".into(),
        parent_session_id: None,
        run_id: Some("p-run".into()),
        activity: DelegationPaneActivity::Running,
    });

    let created = coord
        .handle_call(request("delegate", &[("task", "Do check"), ("mode", "acceptEdits")]), caller("parent", "claude", "claude", true))
        .await;
    let child_id = created.child.expect("delegated child").id;
    assert!(
        eventually(60_000, || coord.file().child(&child_id).map(|c| c.state) == Some(ChildState::Running) && !coord.is_starting(&child_id))
            .await,
        "child should reach running"
    );

    coord.child_run_ended(&child_id, &format!("first-{child_id}"), ChildRunEnd::Finished).await;

    // Simulate child ending on a refused Antigravity action BEFORE `await_run` registers `run-fast`.
    coord.child_run_started(&child_id, "run-fast").await;
    host.set_permission_wait(&child_id, Some(&["Run shell"]));
    coord.child_run_ended(&child_id, "run-fast", ChildRunEnd::Finished).await;
    let notice = coord.await_run("run-fast", &child_id).await;
    assert_eq!(notice.as_ref().map(|n| n.kind), Some(NoticeKind::WaitingForPermission));

    // Once the child is closed, `child_status` must not tell the parent to send a `follow_up`.
    coord.close_child(&child_id, false).await;
    let status = coord
        .handle_call(request("child_status", &[("child", &child_id)]), caller("parent", "claude", "claude", true))
        .await
        .status
        .unwrap();
    assert_eq!(status.state, ChildState::Closed);
    assert!(status.permission.is_none(), "closed child must clear permission wait: {:?}", status.permission);

    let _ = Arc::strong_count(&host);
}
