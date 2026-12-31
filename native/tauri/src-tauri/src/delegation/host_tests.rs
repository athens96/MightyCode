//! MC-607: what a merge's cleanup asks, removes and says, over the real host, git and folders.

use mighty_delegation::model::ChildState;

use super::*;
use crate::test_host::{World, host_test, until, write};

async fn tool(tool: &str, arguments: &[(&str, &str)]) -> DelegationResponse {
    let coordinator = app().unwrap().coordinator().expect("delegation is on");
    let request = DelegationRequest {
        tool: tool.into(),
        arguments: arguments.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect(),
    };
    let caller = DelegationCaller {
        pane_id: "parent".into(),
        kind: "claude".into(),
        provider: "claude".into(),
        delegation: true,
        permission_mode: "acceptEdits".into(),
    };
    coordinator.handle_call(request, caller).await
}

fn state(id: &str) -> Option<ChildState> {
    app().unwrap().coordinator().unwrap().file().child(id).map(|child| child.state)
}

fn worktree(id: &str) -> String {
    app().unwrap().coordinator().unwrap().file().child(id).unwrap().worktree_path.clone()
}

/// A child of the pane "parent" that committed `<name>.txt`, reported, and left `extra` uncommitted.
async fn child(world: &World, name: &str, steps: serde_json::Value) -> String {
    let scripts = world.root.join("agent").join("child-scripts.json");
    write(&scripts, &json!([{ "phrase": "", "steps": steps }]).to_string());
    let answer = tool("delegate", &[("task", name), ("mode", "acceptEdits")]).await;
    let id = answer.child.as_ref().map(|child| serde_json::to_value(child).unwrap()["id"].as_str().unwrap_or_default().to_string());
    let id = id.unwrap_or_else(|| panic!("{answer:?}"));
    until("the child's report", || state(&id) == Some(ChildState::Reported)).await;
    until("its pane idle", || world.session(&id).is_some_and(|pane| pane.status() != "running")).await;
    id
}

fn commit(name: &str) -> Vec<serde_json::Value> {
    vec![
        json!({ "write": format!("{name}.txt"), "text": name }),
        json!({ "run": [["git", "add", format!("{name}.txt")], ["git", "commit", "-q", "-m", name]] }),
    ]
}

async fn merge(world: &World, id: &str) -> DelegationResponse {
    let head = world.git(Path::new(&worktree(id)), &["rev-parse", "HEAD"]).await;
    tool("merge", &[("child", id), ("expected_head", head.trim())]).await
}

/// A child's steps: `<name>.txt` committed, `left.txt` left uncommitted, its report written.
fn leaving(name: &str) -> Value {
    let mut steps = commit(name);
    steps.push(json!({ "write": "left.txt", "text": "not committed" }));
    steps.push(json!({ "write": ".mighty-delegation/REPORT.md", "text": "# Done\nAll of it.\n" }));
    json!(steps)
}

host_test!(two_merges_in_a_row_ask_about_both_children, |world| {
    let repo = world.repository("repo").await;
    let workspace = world.workspace(&repo);
    world.add_pane(world.pane(&workspace, "parent"));
    let one = child(&world, "one", leaving("one")).await;
    assert!(merge(&world, &one).await.merged.is_some());
    let (first, _) = world.page.dialog(0).await;
    // Each starts from the merged head, so it fast-forwards too, while the person has not answered the first yet.
    let two = child(&world, "two", leaving("two")).await;
    assert!(merge(&world, &two).await.merged.is_some());
    let three = child(&world, "three", leaving("three")).await;
    assert!(merge(&world, &three).await.merged.is_some());
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    assert_eq!(world.page.dialogs(), 1, "one question at a time");
    // The second is discarded by other means meanwhile: nothing to ask about it any more.
    let gone = app().unwrap().merged_discard_offer(&two).await.unwrap();
    app().unwrap().discard_child(&gone).await;
    assert_eq!(state(&two), Some(ChildState::Discarded));

    world.page.answer(first, json!(true)).await;
    until("one is gone", || state(&one) == Some(ChildState::Discarded)).await;
    let (last, shown) = world.page.dialog(1).await;
    assert!(shown["message"].as_str().unwrap().contains("left.txt"), "{shown}");
    world.page.answer(last, json!(false)).await;
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    assert_eq!(world.page.dialogs(), 2, "each merged child is asked about once");
    assert!(state(&three) == Some(ChildState::Merged) && Path::new(&worktree(&three)).join("left.txt").exists(), "kept, as answered");
});

host_test!(a_merged_child_that_pushed_is_cleaned_up, |world| {
    let repo = world.repository("repo").await;
    let remote = world.root.join("remote.git");
    world.git(&repo, &["init", "-q", "--bare", &remote.to_string_lossy()]).await;
    world.git(&repo, &["remote", "add", "origin", &remote.to_string_lossy()]).await;
    let workspace = world.workspace(&repo);
    world.add_pane(world.pane(&workspace, "parent"));
    let mut steps = commit("one");
    steps.push(json!({ "run": [["git", "push", "-q", "-u", "origin", "HEAD"]] }));
    steps.extend(commit("two"));
    steps.push(json!({ "write": ".mighty-delegation/REPORT.md", "text": "# Done\nAll of it.\n" }));
    let id = child(&world, "push", json!(steps)).await;
    let folder = worktree(&id);
    assert!(merge(&world, &id).await.merged.is_some());
    until("the child discarded", || state(&id) == Some(ChildState::Discarded)).await;
    until("its pane closed", || world.session(&id).is_none()).await;
    assert!(!Path::new(&folder).exists() && world.git(&repo, &["branch", "--list", "mighty/*"]).await.is_empty());
    assert!(world.page.dialogs() == 0 && world.banner().is_none());
});

// Another git holds the branch: the worktree is gone and the branch is not, which the person is told.
host_test!(a_cleanup_that_stops_partway_says_what_is_left, |world| {
    let repo = world.repository("repo").await;
    let workspace = world.workspace(&repo);
    world.add_pane(world.pane(&workspace, "parent"));
    let mut steps = commit("one");
    steps.push(json!({ "write": ".mighty-delegation/REPORT.md", "text": "# Done\nAll of it.\n" }));
    let id = child(&world, "held", json!(steps)).await;
    let lock = repo.join(format!(".git/refs/heads/mighty/{id}.lock"));
    write(&lock, "");
    assert!(merge(&world, &id).await.merged.is_some());
    until("the banner", || world.banner().is_some()).await;
    let told = world.banner().unwrap();
    assert!(told.contains(&format!("mighty/{id}")) && told.contains("its worktree is gone"), "{told}");
    assert!(!Path::new(&worktree(&id)).exists() && state(&id) == Some(ChildState::Merged) && world.session(&id).is_some());
    // The card's discard takes the rest.
    std::fs::remove_file(&lock).unwrap();
    let rest = app().unwrap().merged_discard_offer(&id).await.unwrap();
    app().unwrap().discard_child(&rest).await;
    assert!(state(&id) == Some(ChildState::Discarded) && world.git(&repo, &["branch", "--list", "mighty/*"]).await.is_empty());
});
