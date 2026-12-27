//! MC-544: what the pane's bar, the phone and a close may delete or merge, over the real host, git and folders.

use std::path::PathBuf;

use super::*;
use crate::test_host::{World, host_test, until, write};

/// A pane `id` working in a worktree of its own, made as the phone's new pane is, and that worktree.
async fn in_worktree(world: &World, workspace: &Workspace, id: &str) -> PathBuf {
    let (made, prepared) = create_in_worktree(world.host.clone(), workspace.id().into(), world.pane(workspace, id)).await.expect("a pane");
    prepared.await.expect("a prepared worktree");
    assert_eq!(made, id);
    let folder = PathBuf::from(record(world, id).worktree_path());
    assert!(folder.starts_with(world.root.join("home")) && folder.is_dir(), "{}", folder.display());
    folder
}

fn record(world: &World, id: &str) -> PaneWorktree {
    pane_record(&world.host, id).expect("the pane's worktree record")
}

fn words(world: &World, key: &str) -> String {
    world.host.locale.get(key)
}

async fn has_branch(world: &World, repo: &Path, id: &str) -> bool {
    !world.git(repo, &["for-each-ref", "--format=%(refname)", &format!("refs/heads/mighty/{id}")]).await.is_empty()
}

/// Everything a refusal must leave as it was: the refs of `repo`, its files' state, and the state of each worktree.
async fn state_of(world: &World, repo: &Path, worktrees: &[&Path]) -> Vec<String> {
    let mut all = vec![
        world.git(repo, &["for-each-ref", "--format=%(refname) %(objectname)"]).await,
        world.git(repo, &["status", "--porcelain=v2", "--branch"]).await,
        world.git(repo, &["worktree", "list", "--porcelain"]).await,
    ];
    for folder in worktrees {
        all.push(world.git(folder, &["status", "--porcelain=v2", "--branch"]).await);
    }
    all
}

/// The page's press of `action`, which must ask one question; `answer` given to it.
async fn asked(world: &Arc<World>, id: &str, action: &str, answer: Value) -> (Value, Value) {
    let before = world.page.dialogs();
    let pressed = {
        let (world, id, action) = (world.clone(), id.to_string(), action.to_string());
        tauri::async_runtime::spawn(async move { world.page.call("paneWorktreeAction", json!({ "id": id, "action": action })).await })
    };
    let (dialog, shown) = world.page.dialog(before).await;
    world.page.answer(dialog, answer).await;
    (shown, pressed.await.expect("the call").expect("its result"))
}

async fn press(world: &World, id: &str, action: &str) -> Value {
    world.page.call("paneWorktreeAction", json!({ "id": id, "action": action })).await.expect("its result")
}

host_test!(a_merged_pane_leaves_its_commits_in_the_base_and_takes_only_itself_away, |world| {
    let repo = world.repository("repo").await;
    let workspace = world.workspace(&repo);
    let (merged, other) = (in_worktree(&world, &workspace, "merged").await, in_worktree(&world, &workspace, "other").await);
    write(&merged.join("feature.txt"), "feature\n");
    let work = world.commit(&merged, "Feature").await;
    write(&other.join("half-done.txt"), "not yet\n");

    assert_eq!(press(&world, "merged", "merge").await, Value::Null, "nothing to say when it merged");
    assert_eq!(world.git(&repo, &["rev-parse", "main"]).await, work);
    assert_eq!(std::fs::read_to_string(repo.join("feature.txt")).expect("the merged file"), "feature\n");
    assert!(!merged.exists() && !has_branch(&world, &repo, "merged").await && world.session("merged").is_none());
    // The pane beside it is not touched.
    assert_eq!(std::fs::read_to_string(other.join("half-done.txt")).expect("its work"), "not yet\n");
    assert!(has_branch(&world, &repo, "other").await && world.session("other").is_some());
    assert_eq!(world.page.dialogs(), 0, "nothing was left to ask about");
});

host_test!(a_merge_leaves_uncommitted_work_alone_and_commits_it_only_when_asked, |world| {
    let repo = world.repository("repo").await;
    let workspace = world.workspace(&repo);
    let folder = in_worktree(&world, &workspace, "pane").await;
    write(&folder.join("done.txt"), "done\n");
    world.commit(&folder, "Done").await;
    write(&folder.join("new.txt"), "new\n");
    let before = state_of(&world, &repo, &[&folder]).await;

    let refused = words(&world, "paneWorktree.refused.uncommittedChanges");
    // 머지 전 점검 warns first; 취소 leaves it there, and going on is still refused.
    let (_, said) = asked(&world, "pane", "merge", json!(false)).await;
    assert_eq!((said, world.said("pane").contains(&refused)), (Value::Null, false));
    let (_, said) = asked(&world, "pane", "merge", json!(true)).await;
    assert_eq!((&said["said"], world.said("pane").contains(&refused)), (&json!(refused), true));
    assert_eq!(state_of(&world, &repo, &[&folder]).await, before);
    assert!(record(&world, "pane").merged_commit.is_none());

    // Committing them is what 커밋하고 병합 says, so it asks nothing.
    assert_eq!(press(&world, "pane", "commitMerge").await, Value::Null);
    assert_eq!(std::fs::read_to_string(repo.join("new.txt")).expect("the committed file"), "new\n");
    assert!(repo.join("done.txt").is_file() && !folder.exists() && world.session("pane").is_none());
});

host_test!(a_secret_looking_new_file_stops_the_commit_and_merge_with_nothing_lost, |world| {
    let repo = world.repository("repo").await;
    let workspace = world.workspace(&repo);
    let folder = in_worktree(&world, &workspace, "pane").await;
    write(&folder.join("code.txt"), "code\n");
    write(&folder.join(".env"), "TOKEN=1\n");
    let main = world.git(&repo, &["rev-parse", "main"]).await;

    // Pressed again the rest is committed already and only the secret is left: the merge still waits for the person.
    for _ in 0..2 {
        let said = press(&world, "pane", "commitMerge").await;
        assert!(said["said"].as_str().is_some_and(|said| said.contains(".env")), "{said}");
        assert_eq!(world.git(&repo, &["rev-parse", "main"]).await, main);
    }
    assert_eq!(world.git(&folder, &["rev-list", "--count", "main..HEAD"]).await, "1");
    assert_eq!(std::fs::read_to_string(folder.join(".env")).expect("still there"), "TOKEN=1\n");
    assert_eq!(world.git(&folder, &["ls-files", ".env"]).await, "", "never committed");
    assert!(world.session("pane").is_some());
});

host_test!(a_conflicting_merge_changes_nothing_and_offers_the_agent_to_resolve_it, |world| {
    let repo = world.repository("repo").await;
    let workspace = world.workspace(&repo);
    let folder = in_worktree(&world, &workspace, "pane").await;
    write(&folder.join("README.md"), "the pane's\n");
    world.commit(&folder, "Pane").await;
    write(&repo.join("README.md"), "the person's\n");
    world.commit(&repo, "Person").await;
    let before = state_of(&world, &repo, &[&folder]).await;

    let refused = world.host.locale.get_with("paneWorktree.refused.mergeConflict", &[("base", "main")]);
    assert_eq!(press(&world, "pane", "merge").await["said"], json!(refused));
    assert_eq!(state_of(&world, &repo, &[&folder]).await, before);
    assert_eq!(std::fs::read_to_string(repo.join("README.md")).expect("the person's file"), "the person's\n");
    assert!(!repo.join(".git").join("MERGE_HEAD").exists());
    let status = world.page.call("paneWorktreeStatus", json!({ "id": "pane" })).await.expect("a status");
    assert_eq!((&status["conflict"], &status["ahead"], &status["busy"]), (&json!(true), &json!(1), &json!(false)));
});

host_test!(a_merge_waits_for_the_persons_checkout_to_be_clean_and_on_the_base, |world| {
    let repo = world.repository("repo").await;
    let workspace = world.workspace(&repo);
    let folder = in_worktree(&world, &workspace, "pane").await;
    write(&folder.join("feature.txt"), "feature\n");
    world.commit(&folder, "Feature").await;

    // The person's own unsaved change.
    write(&repo.join("README.md"), "half a thought\n");
    let before = state_of(&world, &repo, &[&folder]).await;
    assert_eq!(press(&world, "pane", "merge").await["said"], json!(words(&world, "paneWorktree.refused.trackedChanges")));
    assert_eq!(state_of(&world, &repo, &[&folder]).await, before);
    assert_eq!(std::fs::read_to_string(repo.join("README.md")).expect("their file"), "half a thought\n");
    world.git(&repo, &["checkout", "-q", "--", "README.md"]).await;

    // The checkout on another branch, then on none.
    let elsewhere = world.host.locale.get_with("paneWorktree.refused.branchNotCheckedOut", &[("base", "main")]);
    for place in [["checkout", "-q", "-b", "spike"], ["checkout", "-q", "--detach", "main"]] {
        world.git(&repo, &place).await;
        let before = state_of(&world, &repo, &[&folder]).await;
        assert_eq!(press(&world, "pane", "merge").await["said"], json!(elsewhere));
        assert_eq!(state_of(&world, &repo, &[&folder]).await, before);
    }
    assert!(world.session("pane").is_some_and(|pane| pane.pane_worktree.is_some()));
});

host_test!(a_worktree_is_discarded_only_after_the_person_says_so, |world| {
    let repo = world.repository("repo").await;
    let workspace = world.workspace(&repo);
    let (folder, other) = (in_worktree(&world, &workspace, "pane").await, in_worktree(&world, &workspace, "other").await);
    write(&folder.join("kept.txt"), "committed\n");
    world.commit(&folder, "Work").await;
    write(&folder.join("loose.txt"), "loose\n");
    write(&other.join("loose.txt"), "the other's\n");
    let before = state_of(&world, &repo, &[&folder, &other]).await;

    // Any answer but the button's own keeps everything: 취소, and a sheet closed without an answer.
    for answer in [json!(false), Value::Null] {
        let (shown, _) = asked(&world, "pane", "discard", answer).await;
        assert_eq!((&shown["type"], &shown["title"]), (&json!("confirm"), &json!(words(&world, "paneWorktree.discard.title"))));
        assert_eq!(shown["defaultPrimary"], json!(false), "Enter does not discard");
        assert_eq!(state_of(&world, &repo, &[&folder, &other]).await, before);
        assert!(world.session("pane").is_some());
    }

    asked(&world, "pane", "discard", json!(true)).await;
    assert!(!folder.exists() && !has_branch(&world, &repo, "pane").await && world.session("pane").is_none());
    assert_eq!(std::fs::read_to_string(other.join("loose.txt")).expect("the other's work"), "the other's\n");
    assert!(has_branch(&world, &repo, "other").await);
    assert_eq!(world.git(&repo, &["status", "--porcelain"]).await, "");
});

host_test!(a_worktree_another_pane_works_in_is_never_discarded, |world| {
    let repo = world.repository("repo").await;
    let workspace = world.workspace(&repo);
    let folder = in_worktree(&world, &workspace, "pane").await;
    write(&folder.join("work.txt"), "work\n");
    let sharing = |id: &str| {
        let pane = world.session("pane").expect("the pane");
        RunSession { pane_worktree: pane.pane_worktree, working_folder: pane.working_folder, ..world.pane(&workspace, id) }
    };
    let blocked = world.host.locale.get_with("paneWorktree.refused.sharedWithPanes", &[("count", "1")]);

    // Asked, and before the answer another agent starts in the folder (MC-225): read again, it is kept.
    let before = world.page.dialogs();
    let pressed = {
        let world = world.clone();
        tauri::async_runtime::spawn(async move { press(&world, "pane", "discard").await })
    };
    let (dialog, _) = world.page.dialog(before).await;
    world.add_pane(sharing("late"));
    world.page.answer(dialog, json!(true)).await;
    pressed.await.expect("the call");
    assert!(world.said("pane").contains(&blocked), "{}", world.said("pane"));
    assert!(folder.join("work.txt").is_file() && world.session("pane").is_some());

    // Known beforehand, it is not even asked; the phone gets the same words.
    let dialogs = world.page.dialogs();
    press(&world, "pane", "discard").await;
    let phone = phone_action(&world.host, "pane", "discard", true).await.expect("an answer");
    assert_eq!((&phone["done"], &phone["message"]), (&json!(false), &json!(blocked)));
    assert_eq!(world.page.dialogs(), dialogs);
    // Closing the pane keeps the folder too: the other pane still works there.
    frame::close_session(&world.host, "pane").await.expect("closed");
    assert!(folder.join("work.txt").is_file() && has_branch(&world, &repo, "pane").await);
    // Also one with nothing in it yet, which would go with its last pane.
    let clean = in_worktree(&world, &workspace, "clean").await;
    let host = world.session("clean").expect("the pane");
    world.add_pane(RunSession {
        pane_worktree: host.pane_worktree,
        working_folder: host.working_folder,
        ..world.pane(&workspace, "guest")
    });
    frame::close_session(&world.host, "clean").await.expect("closed");
    assert!(clean.is_dir() && has_branch(&world, &repo, "clean").await);
});

// A record that names a folder which is not the pane's own place: the person's checkout, another pane's worktree, a folder of theirs.
// Nothing the bar, the phone, a close or the kept list does may write there.
host_test!(a_record_that_names_another_folder_deletes_nothing, |world| {
    let repo = world.repository("repo").await;
    let workspace = world.workspace(&repo);
    let own = in_worktree(&world, &workspace, "pane").await;
    let other = in_worktree(&world, &workspace, "other").await;
    write(&other.join("work.txt"), "work\n");
    let theirs = world.root.join("documents");
    write(&theirs.join("thesis.txt"), "years\n");
    let good = record(&world, "pane");
    let misplaced = words(&world, "delegation.card.error.worktreeMisplaced");
    let shared = world.host.locale.get_with("paneWorktree.refused.sharedWithPanes", &[("count", "1")]);
    let before = state_of(&world, &repo, &[&own, &other]).await;
    for wrong in [&repo, &other, &theirs] {
        let path = wrong.to_string_lossy().into_owned();
        let bad = PaneWorktree { worktree_path: Some(path.clone()), working_folder: Some(path), ..good.clone() };
        update_pane_worktree(&world.host, "pane", |record| *record = bad.clone());
        for action in ["commitMerge", "merge", "undo"] {
            world.host.view().error = None;
            press(&world, "pane", action).await;
            assert_eq!(world.banner(), Some(misplaced.clone()), "{action} at {}", wrong.display());
            let phone = phone_action(&world.host, "pane", action, true).await.expect("an answer");
            assert_eq!((&phone["done"], &phone["message"]), (&json!(false), &json!(misplaced)));
        }
        world.host.view().error = None;
        if wrong != &other {
            asked(&world, "pane", "discard", json!(true)).await;
            assert_eq!(world.banner(), Some(misplaced.clone()));
        }
        // A row is kept only under its own branch.
        let bad = PaneWorktree { branch: Some("mighty/gone".into()), ..bad };
        update_workspace(&world.host, workspace.id(), |w| {
            w.kept_pane_worktrees =
                Some(vec![KeptPaneWorktree { session_id: Some("gone".into()), worktree: Some(bad), ..KeptPaneWorktree::default() }]);
        });
        update_pane_worktree(&world.host, "pane", |record| *record = good.clone());
        let why = if wrong == &other { shared.clone() } else { misplaced.clone() };
        assert_eq!(delete_kept_worktree(&world.host, workspace.id(), "gone").await, Err(why));
        assert_eq!(state_of(&world, &repo, &[&own, &other]).await, before, "{}", wrong.display());
        assert_eq!(std::fs::read_to_string(theirs.join("thesis.txt")).expect("their file"), "years\n");
        assert_eq!(std::fs::read_to_string(other.join("work.txt")).expect("the other's file"), "work\n");
    }
    // Closed with such a record: what it names stays.
    let path = theirs.to_string_lossy().into_owned();
    update_pane_worktree(&world.host, "pane", |record| record.worktree_path = Some(path));
    frame::close_session(&world.host, "pane").await.expect("closed");
    assert!(theirs.join("thesis.txt").is_file() && repo.join("README.md").is_file() && other.join("work.txt").is_file());
});

host_test!(a_discard_that_fails_half_way_keeps_the_pane_and_goes_on_later, |world| {
    let repo = world.repository("repo").await;
    let workspace = world.workspace(&repo);
    let folder = in_worktree(&world, &workspace, "pane").await;
    write(&folder.join("work.txt"), "work\n");
    let work = world.commit(&folder, "Work").await;
    // The branch's ref held, as another git at work holds it: the worktree goes, then `branch -D` fails.
    let held = repo.join(".git").join("refs").join("heads").join("mighty").join("pane.lock");
    write(&held, "");

    asked(&world, "pane", "discard", json!(true)).await;
    let failed = words(&world, "paneWorktree.error.discardFailed");
    let failed = failed.split("{reason}").next().expect("its words");
    assert!(world.said("pane").contains(failed), "{}", world.said("pane"));
    // The pane still names its branch, whose commit is there: nothing is lost sight of.
    assert_eq!(record(&world, "pane").branch(), "mighty/pane");
    assert_eq!(world.git(&repo, &["rev-parse", "mighty/pane"]).await, work);
    assert!(!worktree_busy("pane"));

    std::fs::remove_file(&held).expect("the other git done");
    asked(&world, "pane", "discard", json!(true)).await;
    assert!(world.session("pane").is_none() && !has_branch(&world, &repo, "pane").await && !folder.exists());
});

host_test!(a_closed_pane_keeps_its_worktree_while_it_holds_work, |world| {
    let repo = world.repository("repo").await;
    let workspace = world.workspace(&repo);
    let kept = || {
        let workspace = world.host.view().snapshot.workspace(workspace.id()).cloned().expect("the workspace");
        workspace.kept_pane_worktrees.unwrap_or_default().iter().map(|k| k.session_id().to_string()).collect::<Vec<_>>()
    };
    let clean = in_worktree(&world, &workspace, "clean").await;
    let committed = in_worktree(&world, &workspace, "committed").await;
    let loose = in_worktree(&world, &workspace, "loose").await;
    let detached = in_worktree(&world, &workspace, "detached").await;
    write(&committed.join("work.txt"), "committed\n");
    world.commit(&committed, "Work").await;
    write(&loose.join("work.txt"), "loose\n");
    // A commit on no branch: only this worktree's HEAD names it.
    world.git(&detached, &["checkout", "-q", "--detach"]).await;
    write(&detached.join("work.txt"), "detached\n");
    world.commit(&detached, "On no branch").await;

    for id in ["clean", "committed", "loose", "detached"] {
        frame::close_session(&world.host, id).await.expect("closed");
        assert!(world.session(id).is_none());
    }
    assert!(!clean.exists() && !has_branch(&world, &repo, "clean").await);
    for (id, folder) in [("committed", &committed), ("loose", &loose), ("detached", &detached)] {
        assert!(folder.join("work.txt").is_file() && has_branch(&world, &repo, id).await, "{id}");
    }
    assert_eq!(kept(), ["committed", "loose", "detached"]);
    assert_eq!(world.page.dialogs(), 0);

    // From the list's 삭제 (the person chose it): that one alone; an id the list does not hold deletes nothing.
    assert!(delete_kept_worktree(&world.host, workspace.id(), "clean").await.is_err());
    delete_kept_worktree(&world.host, workspace.id(), "loose").await.expect("deleted");
    assert_eq!(kept(), ["committed", "detached"]);
    assert!(!loose.exists() && committed.is_dir() && detached.is_dir());
});

host_test!(the_phones_merge_never_takes_what_is_left_in_the_worktree, |world| {
    let repo = world.repository("repo").await;
    let workspace = world.workspace(&repo);
    let folder = in_worktree(&world, &workspace, "pane").await;
    write(&folder.join("feature.txt"), "feature\n");
    world.commit(&folder, "Feature").await;
    // The window's merge asks when files are left; answered no, they stay.
    let (host, record_before) = (world.host.clone(), record(&world, "pane"));
    let said = merge_pane(&host, "pane", &record_before, false).await;
    assert!(said.0, "{said:?}");
    write(&folder.join("late.txt"), "written after the merge\n");
    clean_up_after_merge(&host, "pane", false).await;
    assert!(folder.join("late.txt").is_file() && world.session("pane").is_some(), "the phone cannot be asked, so it stays");
    let tidying = {
        let host = host.clone();
        tauri::async_runtime::spawn(async move { clean_up_after_merge(&host, "pane", true).await })
    };
    let (dialog, shown) = world.page.dialog(0).await;
    assert!(shown["message"].as_str().is_some_and(|m| m.contains("late.txt")), "{shown}");
    world.page.answer(dialog, json!(false)).await;
    tidying.await.expect("the tidy-up");
    assert!(folder.join("late.txt").is_file() && world.session("pane").is_some());

    // 병합 되돌리기 puts the base back; the pane's work is still its own.
    let start = record(&world, "pane").pre_merge_commit.expect("where the base was");
    let undone = phone_action(&host, "pane", "undo", true).await.expect("an answer");
    assert_eq!(undone["done"], json!(true), "{undone}");
    assert_eq!(world.git(&repo, &["rev-parse", "main"]).await, start);
    assert!(!repo.join("feature.txt").exists() && folder.join("feature.txt").is_file() && folder.join("late.txt").is_file());
    until("no work left on the pane", || !worktree_busy("pane")).await;
});
