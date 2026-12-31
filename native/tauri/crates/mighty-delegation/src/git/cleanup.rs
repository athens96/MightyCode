//! Cleanup and discard (C# Core/DelegationCleanup.cs:1-289 on `fix/csharp-from-tauri-review`; M/DelegationCleanup.swift): close
//! cleanup of a merged child never forces (`worktree remove`, then `branch -d`); the human's discard ([`remove_own_worktree`], also a
//! pane worktree's) unlinks directory links first, forces nested worktrees deepest first, clears read-only leftovers and `branch -D`.
//! Never `worktree prune`, `reset --hard`, push or fetch. A directory link is unlinked by itself, never followed and never left to a
//! recursive removal. Owner: W7-B.

use std::collections::HashSet;
use std::path::Path;

use mighty_core::locale::Locale;

use super::merge::{checked_out_head, has_tracked_changes, head};
use super::paths::{DelegationPaths, is_inside, is_link, same};
use super::worktree::is_safe_session_id;
use super::{ChildGit, Git, branch_name, exists, is_folder, is_object_name, line, message, run, usable_folder};
use crate::host::DelegationPaneActivity;
use crate::machine::Machine;
use crate::model::{ChildState, MergeRecord};
use crate::request::{DelegationReasonCode, delegation_names};

/// `ChildCleanup.GitTimeout`: the longest one git step may take. A human waits on these, not a tool call.
pub const GIT_TIMEOUT: f64 = 120.0;
/// C#'s default for a step that names no timeout.
const STEP_TIMEOUT: f64 = 10.0;

/// `ChildCleanupHold`: why closing a merged child's pane kept its worktree and branch. Nothing on disk changed: only the pane closed,
/// and a human may still discard the child from its card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChildCleanupHold {
    /// The child is not merged, or the merge record is another child's.
    NotMerged,
    /// A run is going in the child's pane.
    ChildBusy,
    /// The child's worktree is gone, or is no worktree of the parent's repository.
    WorktreeMissing,
    /// The worktree is not on the child's branch at the head that was merged.
    HeadMoved,
    /// Tracked files in the worktree differ from its head, staged or not.
    TrackedChanges,
    /// The worktree holds files that are neither tracked nor ignored.
    UntrackedFiles,
    /// Another registered worktree lies inside the child's.
    NestedWorktree,
    /// The parent's checkout does not have the recorded parent branch checked out.
    BranchNotCheckedOut,
    /// The recorded parent branch no longer holds the child's head, so `git branch -d` would refuse.
    NotInParent,
    /// A directory junction or directory symbolic link lies inside the worktree, an ignored `node_modules` among others. A git that
    /// descends one while removing the worktree empties the folder it points to, and one that skips it leaves the worktree behind.
    Link,
}

delegation_names!(serde ChildCleanupHold {
    NotMerged => "not_merged",
    ChildBusy => "child_busy",
    WorktreeMissing => "worktree_missing",
    HeadMoved => "head_moved",
    TrackedChanges => "tracked_changes",
    UntrackedFiles => "untracked_files",
    NestedWorktree => "nested_worktree",
    BranchNotCheckedOut => "branch_not_checked_out",
    NotInParent => "not_in_parent",
    Link => "link",
});

/// `ChildCleanupOutcome`: the answer to a human closing a delegated child's pane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChildCleanupOutcome {
    /// The worktree went by plain `git worktree remove` and the branch by `git branch -d`.
    Cleaned,
    /// A condition did not hold, so only the pane closed: nothing on disk changed.
    Kept(ChildCleanupHold),
    /// The copies could not be saved, or git was missing or failed. Git refuses before it deletes anything, and the branch goes last,
    /// so the child's work stays on disk or on its branch.
    Failed(String),
}

/// `ChildDiscardOutcome`: the answer to a human's discard of a delegated child from its card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChildDiscardOutcome {
    /// The child's worktree, every worktree nested in it, a leftover folder at its place and its branch are gone, whichever existed.
    Discarded,
    /// Nothing after this step was removed; a later discard goes on from here. In the app's language, with git's and the OS's own
    /// output kept as it is.
    Failed(String),
}

/// `ChildCleanup.CleanUp`: the cleanup of a merged child whose pane a human closed, after its copies are stored. `record` is the
/// child's merge, `parent_checkout` the parent's side and `child_activity` the child pane's (None once it is closed, which counts as
/// idle). The first rule that applies keeps everything, and every rule is checked before anything is removed:
/// 1. `not_merged`; 2. `child_busy`; 3. `worktree_missing` (gone, or not listed by the parent's repository); 4. `branch_not_checked_out`;
/// 5. `head_moved`; 6. `tracked_changes`; 7. `untracked_files` (ignored files, TASK.md and REPORT.md among them, go with the worktree);
/// 8. `nested_worktree`; 9. `link` (Windows: a directory link inside); 10. `not_in_parent`.
///
/// Otherwise the worktree goes by plain `git worktree remove`, which checks for changes again itself, and then the branch by `git
/// branch -d` from the parent's side. Never `--force`.
pub async fn clean_up(
    git: &Git,
    paths: &DelegationPaths,
    child: &ChildGit<'_>,
    record: &MergeRecord,
    parent_checkout: &str,
    child_activity: Option<DelegationPaneActivity>,
) -> ChildCleanupOutcome {
    use ChildCleanupOutcome::{Failed, Kept};
    let merged_head = record.child_head.to_lowercase();
    if child.state != ChildState::Merged || record.child_id != child.id || !is_object_name(&merged_head) {
        return Kept(ChildCleanupHold::NotMerged);
    }
    if child_activity == Some(DelegationPaneActivity::Running) {
        return Kept(ChildCleanupHold::ChildBusy);
    }
    let worktree = child.worktree_path;
    let done = async {
        contained(git, paths, child, &record.parent_branch, Some(&merged_head), parent_checkout, true).await?;
        // Looked for again right before git: a link made since the first look keeps everything too.
        if let Some(late) = link_hold(worktree).await {
            return Err(late);
        }
        remove_contained(git, child, parent_checkout).await
    };
    match done.await {
        Ok(()) => ChildCleanupOutcome::Cleaned,
        Err(CleanupStop::Held(hold)) => Kept(hold),
        Err(CleanupStop::Unread(text) | CleanupStop::Failed(text) | CleanupStop::BranchKept(text)) => Failed(text),
    }
}

/// Why a cleanup that never forces stopped ([`clean_up`], [`check_finished`], [`remove_finished`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CleanupStop {
    /// A rule holds the child's worktree and branch: nothing on disk changed.
    Held(ChildCleanupHold),
    /// Git, or the OS, did not answer a check, so nothing was removed.
    Unread(String),
    /// Git would not remove the worktree: it and the branch stay.
    Failed(String),
    /// The worktree is gone, but git kept the branch (it holds a commit the parent's branch does not).
    BranchKept(String),
}

/// MC-590: whether everything the child has is in `parent_branch`, checked out in `parent_checkout`, so that removing the child loses
/// nothing: its worktree is on its own branch, its head (whatever it is now) is in that branch, nothing in it is uncommitted, tracked or
/// not, and no other worktree lies inside. The rules of [`clean_up`] but the first two and the directory links, which hold no work: a
/// link that is not ignored counts as an untracked file, and one that is goes by itself, never followed.
pub async fn check_finished(
    git: &Git,
    paths: &DelegationPaths,
    child: &ChildGit<'_>,
    parent_branch: &str,
    parent_checkout: &str,
) -> Result<(), CleanupStop> {
    contained(git, paths, child, parent_branch, None, parent_checkout, false).await
}

/// MC-590: removes the worktree and branch of a child [`check_finished`] just passed, never by force: git looks for uncommitted files
/// again itself before it removes the worktree, and `git branch -d` keeps a branch with a commit the parent's side does not have. What
/// the child did since the check is therefore kept.
pub async fn remove_finished(git: &Git, child: &ChildGit<'_>, parent_checkout: &str) -> Result<(), CleanupStop> {
    // Windows' git may descend a junction, so each goes by itself first; elsewhere git unlinks a link and never follows it.
    if mighty_run::os::windows() {
        let folder = child.worktree_path.to_string();
        match blocking(move || clear_links(&folder)).await {
            Ok(false) => {}
            Ok(true) => return Err(CleanupStop::Held(ChildCleanupHold::Link)),
            Err(error) => return Err(CleanupStop::Failed(error.to_string())),
        }
    }
    remove_contained(git, child, parent_checkout).await
}

/// The rules of [`clean_up`] from the third on, each checked before anything is removed. `expected` is the head the child must be at,
/// None for whichever it is at; `hold_links` keeps a worktree with a directory link inside.
async fn contained(
    git: &Git,
    paths: &DelegationPaths,
    child: &ChildGit<'_>,
    parent_branch: &str,
    expected: Option<&str>,
    parent_checkout: &str,
    hold_links: bool,
) -> Result<(), CleanupStop> {
    use CleanupStop::{Held, Unread};
    if !is_folder(child.worktree_path) {
        return Err(Held(ChildCleanupHold::WorktreeMissing));
    }
    // The worktree folder itself replaced by a link or junction (beyond C#): no git is ever pointed through it.
    if is_link(child.worktree_path) {
        return Err(Held(ChildCleanupHold::Link));
    }
    if !git.available() {
        return Err(Unread("Git is missing.".into()));
    }
    let Some(parent_head) = checked_out_head(git, parent_branch, parent_checkout).await else {
        return Err(Held(ChildCleanupHold::BranchNotCheckedOut));
    };
    let Some(listed) = worktrees(git, paths, parent_checkout).await else {
        return Err(Unread("Git could not list the worktrees.".into()));
    };
    let own = paths.canonical_place(child.worktree_path);
    if !listed.iter().any(|path| same(path, &own)) {
        return Err(Held(ChildCleanupHold::WorktreeMissing));
    }

    let worktree = child.worktree_path;
    let Some(branch) = run(git, &["symbolic-ref", "-q", "HEAD"], worktree, STEP_TIMEOUT).await else {
        return Err(Unread("Git did not finish.".into()));
    };
    if branch.exit_code != 0 || line(&branch.stdout) != format!("refs/heads/{}", child.branch) {
        return Err(Held(ChildCleanupHold::HeadMoved));
    }
    let Some(own_head) = head(git, worktree).await.filter(|head| expected.is_none_or(|expected| head == expected)) else {
        return Err(Held(ChildCleanupHold::HeadMoved));
    };
    match has_tracked_changes(git, worktree).await {
        None => return Err(Unread("Git could not read the child's changes.".into())),
        Some(true) => return Err(Held(ChildCleanupHold::TrackedChanges)),
        Some(false) => {}
    }
    // What plain `git worktree remove` checks itself: with tracked files clean, anything listed is a file no ignore rule covers.
    let Some(status) = run(git, &["status", "--porcelain", "--ignore-submodules=none", "--untracked-files=normal"], worktree, STEP_TIMEOUT)
        .await
        .filter(|status| status.exit_code == 0)
    else {
        return Err(Unread("Git could not read the child's files.".into()));
    };
    if !status.stdout.is_empty() {
        return Err(Held(ChildCleanupHold::UntrackedFiles));
    }
    if listed.iter().any(|path| is_inside(path, &own)) {
        return Err(Held(ChildCleanupHold::NestedWorktree));
    }
    if hold_links && let Some(held) = link_hold(worktree).await {
        return Err(held);
    }
    let Some(merged) = run(git, &["merge-base", "--is-ancestor", &own_head, &parent_head], parent_checkout, STEP_TIMEOUT).await else {
        return Err(Unread("Git did not finish.".into()));
    };
    if merged.exit_code == 1 {
        return Err(Held(ChildCleanupHold::NotInParent));
    }
    if merged.exit_code != 0 {
        return Err(Unread(message(&merged)));
    }

    Ok(())
}

/// The removal of [`clean_up`]: plain `git worktree remove`, which looks for changes and untracked files again itself (whatever the
/// person's own settings hide), then `git branch -d`.
async fn remove_contained(git: &Git, child: &ChildGit<'_>, parent_checkout: &str) -> Result<(), CleanupStop> {
    let worktree = child.worktree_path;
    let Some(removed) =
        run(git, &["-c", "status.showUntrackedFiles=normal", "worktree", "remove", worktree], parent_checkout, GIT_TIMEOUT).await
    else {
        return Err(CleanupStop::Failed("Git did not finish.".into()));
    };
    if removed.exit_code != 0 {
        return Err(CleanupStop::Failed(message(&removed)));
    }
    // Git may leave the folder and still exit 0 (one it would not descend, a file held open): then the branch stays as well.
    if exists(worktree) {
        return Err(CleanupStop::Failed("Git left the child's worktree folder in place, so the branch stays.".into()));
    }
    let Some(deleted) = run(git, &["branch", "-d", child.branch], parent_checkout, STEP_TIMEOUT).await else {
        return Err(CleanupStop::BranchKept("Git did not finish; the branch stays.".into()));
    };
    if deleted.exit_code != 0 {
        return Err(CleanupStop::BranchKept(message(&deleted)));
    }
    Ok(())
}

/// `LinkHold`: `link` when a directory link lies inside `worktree`, looked for off the caller's thread up to the first one; None when
/// none does.
async fn link_hold(worktree: &str) -> Option<CleanupStop> {
    let folder = worktree.to_string();
    match blocking(move || Ok(is_link(&folder) || has_links(&folder)?)).await {
        Ok(true) => Some(CleanupStop::Held(ChildCleanupHold::Link)),
        Ok(false) => None,
        Err(error) => Some(CleanupStop::Unread(error.to_string())),
    }
}

/// Runs file-system work on tokio's blocking pool.
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> std::io::Result<T> + Send + 'static) -> std::io::Result<T> {
    tokio::task::spawn_blocking(work).await.unwrap_or_else(|error| Err(std::io::Error::other(error.to_string())))
}

/// `ChildCleanup.NestedWorktrees`: the registered worktrees inside the child's worktree, deepest first, for the discard confirmation to
/// name; None when git failed.
pub async fn nested_worktrees(git: &Git, paths: &DelegationPaths, worktree_path: &str, parent_checkout: &str) -> Option<Vec<String>> {
    let listed = worktrees(git, paths, parent_checkout).await?;
    Some(nested(&listed, &paths.canonical_place(worktree_path)))
}

/// `Nested`: those of `listed` inside `own`, longest first.
fn nested(listed: &[String], own: &str) -> Vec<String> {
    let mut inside: Vec<String> = listed.iter().filter(|path| is_inside(path, own)).cloned().collect();
    inside.sort_by_key(|path| std::cmp::Reverse(path.chars().count()));
    inside
}

/// MC-80: what is left uncommitted in a merged child's worktree (changed tracked files and untracked files no ignore rule covers,
/// TASK.md and REPORT.md being ignored); empty when nothing is, None when git could not tell.
pub async fn changed_paths(git: &Git, worktree: &str) -> Option<Vec<String>> {
    let status =
        run(git, &["status", "--porcelain", "--untracked-files=normal"], worktree, STEP_TIMEOUT).await.filter(|s| s.exit_code == 0)?;
    Some(porcelain_paths(&status.stdout))
}

/// MC-80: the files `git status --porcelain` lists in `output` (tracked changes and untracked files no ignore rule covers), as paths.
pub fn porcelain_paths(output: &str) -> Vec<String> {
    output.lines().filter(|l| l.len() > 3).map(|l| l[3..].trim().trim_matches('"').to_string()).filter(|p| !p.is_empty()).collect()
}

/// `ChildCleanup.Discard`: a human's discard from the child's card, once its run is stopped and its report copy kept: the steps of
/// [`remove_own_worktree`] for the child's id, worktree and branch.
pub async fn discard(
    git: &Git,
    paths: &DelegationPaths,
    child: &ChildGit<'_>,
    parent_checkout: &str,
    worktree_root: &str,
    locale: &Locale,
) -> ChildDiscardOutcome {
    remove_own_worktree(git, paths, child.id, child.worktree_path, child.branch, parent_checkout, worktree_root, locale).await
}

/// `ChildCleanup.RemoveOwnWorktree`: the discard of any worktree the app made under `worktree_root` for the session `id` (a delegated
/// child's, or a pane's own). A worktree that is not its place `<root>\<id>`, or a branch that is not `mighty/<id>`, is refused before
/// anything is removed. Otherwise, in this order, each whichever exists:
/// 1. every directory link inside, unlinked by itself (one made meanwhile stops the discard before git);
/// 2. every registered worktree nested in it, deepest first, then its own, each by `git worktree remove --force --force` (twice, so a
///    worktree a killed start left locked goes too; one whose folder is already gone loses its registration);
/// 3. a folder git does not know at its place, as a failed start may leave it (read-only files made writable);
/// 4. its branch, by `git branch -D`: it may hold unmerged work.
///
/// The parent's branch and checkout, and the branches of nested worktrees, are never touched. When the OS refuses a step (a file held
/// open), the step fails with what git or the OS said, nothing after it is removed, and a later discard goes on with what is left.
#[allow(clippy::too_many_arguments)]
pub async fn remove_own_worktree(
    git: &Git,
    paths: &DelegationPaths,
    id: &str,
    worktree_path: &str,
    branch: &str,
    parent_checkout: &str,
    worktree_root: &str,
    locale: &Locale,
) -> ChildDiscardOutcome {
    let here = crate::machine::Local::new(git.clone(), paths.clone(), None);
    remove_own_worktree_on(&here, id, worktree_path, branch, parent_checkout, worktree_root, locale).await
}

/// [`remove_own_worktree`] on the machine the worktree is on (MC-47: an SSH workspace's pane worktree over there), every step the
/// same; a question the machine could not answer stops the discard.
#[allow(clippy::too_many_arguments)]
pub async fn remove_own_worktree_on(
    machine: &dyn Machine,
    id: &str,
    worktree_path: &str,
    branch: &str,
    parent_checkout: &str,
    worktree_root: &str,
    locale: &Locale,
) -> ChildDiscardOutcome {
    let failed = |text: String| ChildDiscardOutcome::Failed(text);
    // Only the child's own place is ever forced away, never a folder a record names elsewhere. Its last name is compared as written
    // (beyond C#): a place that is now a link to another folder is still this place, not the folder it points to.
    let own = machine.canonical_place(worktree_path);
    if !is_safe_session_id(id) || !machine.same(&own, &machine.combine(&machine.canonical(worktree_root), id)) {
        return failed(locale.get("delegation.card.error.worktreeMisplaced"));
    }
    // Only the child's own branch is ever deleted by force.
    if branch != branch_name(id) && !mighty_core::model::is_pane_branch(branch, id) {
        return failed(locale.get("delegation.card.error.branchMisplaced"));
    }
    if !machine.git_available() {
        return failed(locale.get("delegation.card.error.gitMissing"));
    }
    if !machine.usable_folder(parent_checkout).await {
        return failed(locale.get("delegation.card.error.parentCheckoutUnreachable"));
    }
    // The place itself replaced by a link or junction (beyond C#): only the link goes, by itself, before git is asked anything, so no
    // git step ever reaches through it to the folder it points to (another worktree among them).
    match machine.is_link(worktree_path).await {
        Ok(true) => {
            if let Err(error) = machine.unlink(worktree_path).await {
                return failed(error);
            }
        }
        Ok(false) => {}
        Err(error) => return failed(error),
    }
    let Some(listed) = worktrees_on(machine, parent_checkout).await else {
        return failed(locale.get("delegation.card.error.parentCheckoutUnreachable"));
    };
    // A directory link inside goes first, by itself: git's forced remove must never reach what it points to. Looked for again right
    // before git, a link made meanwhile (the place itself among them) stops the discard with nothing removed by git.
    match machine.clear_links(worktree_path).await {
        Ok(false) => {}
        Ok(true) => return failed(locale.get("delegation.card.error.linkAppeared")),
        Err(error) => return failed(error),
    }
    let mut order = nested_on(machine, &listed, &own);
    order.extend(listed.iter().filter(|path| machine.same(path, &own)).cloned());
    for path in &order {
        let Some(removed) = run(machine, &["worktree", "remove", "--force", "--force", path], parent_checkout, GIT_TIMEOUT).await else {
            return failed(locale.get("delegation.card.error.gitUnfinished"));
        };
        if removed.exit_code != 0 {
            return failed(message(&removed));
        }
    }
    if let Err(error) = machine.remove(worktree_path).await {
        return failed(error);
    }
    // The OS may only have marked the folder for removal while another program still holds it open: it is not gone yet.
    match machine.exists(worktree_path).await {
        Ok(false) => {}
        Ok(true) => return failed(os_message(303)),
        Err(error) => return failed(error),
    }
    let reference = format!("refs/heads/{branch}");
    let Some(found) = run(machine, &["rev-parse", "-q", "--verify", &reference], parent_checkout, STEP_TIMEOUT)
        .await
        .filter(|found| matches!(found.exit_code, 0 | 1))
    else {
        return failed(locale.get("delegation.card.error.childBranchUnread"));
    };
    if found.exit_code == 0 {
        let Some(deleted) = run(machine, &["branch", "-D", branch], parent_checkout, STEP_TIMEOUT).await else {
            return failed(locale.get("delegation.card.error.gitUnfinished"));
        };
        if deleted.exit_code != 0 {
            return failed(message(&deleted));
        }
    }
    ChildDiscardOutcome::Discarded
}

/// [`worktrees`] on any machine.
async fn worktrees_on(machine: &dyn Machine, folder: &str) -> Option<Vec<String>> {
    if !machine.usable_folder(folder).await {
        return None;
    }
    let list = run(machine, &["worktree", "list", "--porcelain", "-z"], folder, STEP_TIMEOUT).await.filter(|list| list.exit_code == 0)?;
    Some(list.stdout.split('\0').filter_map(|entry| entry.strip_prefix("worktree ")).map(|path| machine.canonical_place(path)).collect())
}

/// [`nested`] with the machine's path rules.
fn nested_on(machine: &dyn Machine, listed: &[String], own: &str) -> Vec<String> {
    let mut inside: Vec<String> = listed.iter().filter(|path| machine.is_inside(path, own)).cloned().collect();
    inside.sort_by_key(|path| std::cmp::Reverse(path.chars().count()));
    inside
}

/// The local machine's `clear_links` (`crate::machine::Local`): the directory links inside `folder` unlinked, then whether the place is
/// a link or one is still inside (`remove_own_worktree`'s walk, unchanged).
pub(crate) fn clear_links(folder: &str) -> std::io::Result<bool> {
    // A place that became a link again is never walked: the walk would be the folder it points to.
    if is_link(folder) {
        return Ok(true);
    }
    for link in links(folder)? {
        unlink(&link)?;
    }
    Ok(is_link(folder) || has_links(folder)?)
}

/// The local machine's `unlink`.
pub(crate) fn unlink_path(path: &str) -> std::io::Result<()> {
    unlink(path)
}

/// The local machine's `remove`.
pub(crate) fn remove_path(path: &str) -> std::io::Result<()> {
    remove(path)
}

/// `new Win32Exception(code).Message`: the OS's words for an error number, without the number std adds.
fn os_message(code: i32) -> String {
    let text = std::io::Error::from_raw_os_error(code).to_string();
    match text.rfind(" (os error ") {
        Some(at) => text[..at].to_string(),
        None => text,
    }
}

/// `ChildCleanup.Links`: the directory junctions and directory symbolic links inside `folder`, deepest first, found without following
/// any of them; none when the folder is not there. A file link, a cloud placeholder or a deduplicated file is a reparse point git never
/// descends, so it is not one. Fails with what the OS said when a folder in it cannot be read.
pub fn links(folder: &str) -> std::io::Result<Vec<String>> {
    let mut found = vec![];
    directory_links(Path::new(folder), &mut found, false)?;
    let mut found: Vec<String> = found.into_iter().map(|path| path.to_string_lossy().into_owned()).collect();
    found.sort_by_key(|path| std::cmp::Reverse(path.chars().count()));
    Ok(found)
}

/// `ChildCleanup.HasLinks`: whether a directory link lies inside `folder`; the walk stops at the first.
pub fn has_links(folder: &str) -> std::io::Result<bool> {
    let mut found = vec![];
    directory_links(Path::new(folder), &mut found, true)?;
    Ok(!found.is_empty())
}

/// Walks `folder` (hidden and system entries too, never past a directory link), collecting its directory links; `first` stops at one.
fn directory_links(folder: &Path, found: &mut Vec<std::path::PathBuf>, first: bool) -> std::io::Result<()> {
    if !folder.is_dir() {
        return Ok(());
    }
    let mut pending = vec![folder.to_path_buf()];
    while let Some(next) = pending.pop() {
        for entry in std::fs::read_dir(&next)? {
            let path = entry?.path();
            let meta = std::fs::symlink_metadata(&path)?;
            if is_directory_link(&path, &meta) {
                found.push(path);
                if first {
                    return Ok(());
                }
            } else if meta.is_dir() {
                pending.push(path);
            }
        }
    }
    Ok(())
}

/// A folder that is a junction or a symbolic link: Windows names a target for those two kinds of reparse point only.
fn is_directory_link(path: &Path, meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::FileTypeExt as _;
        meta.file_type().is_symlink_dir() && std::fs::read_link(path).is_ok()
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink() && std::fs::metadata(path).is_ok_and(|target| target.is_dir())
    }
}

/// `FileAttributes.ReparsePoint` of what `symlink_metadata` read (a link elsewhere).
fn reparse_point(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt as _;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

/// `Unlink`: removes the junction or link at `path` itself, never what it points to.
fn unlink(path: &str) -> std::io::Result<()> {
    let meta = std::fs::symlink_metadata(path)?;
    let remove_link = |meta: &std::fs::Metadata| {
        if is_directory_link(Path::new(path), meta) {
            // A junction (Windows) goes as a folder; a symbolic link to a folder elsewhere is refused by rmdir (ENOTDIR) and goes as a file.
            std::fs::remove_dir(path).or_else(|_| std::fs::remove_file(path))
        } else {
            // A link whose target is gone or is no folder: a folder link as a folder, a file link as a file.
            std::fs::remove_file(path).or_else(|_| std::fs::remove_dir(path))
        }
    };
    if meta.file_type().is_symlink() || reparse_point(&meta) {
        return remove_link(&meta);
    }
    if meta.permissions().readonly() {
        let mut permissions = meta.permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        std::fs::set_permissions(path, permissions)?;
    }
    remove_link(&meta)
}

/// `Remove`: the file or folder at `path` with everything in it, if it is there. A read-only file is made writable first (Windows
/// refuses one as it is); a link or junction inside is removed itself, never followed.
fn remove(path: &str) -> std::io::Result<()> {
    let Ok(meta) = std::fs::symlink_metadata(path) else { return Ok(()) };
    remove_entry(Path::new(path), &meta)
}

fn remove_entry(path: &Path, meta: &std::fs::Metadata) -> std::io::Result<()> {
    if meta.file_type().is_symlink() || reparse_point(meta) {
        // A link, or any other reparse point (a cloud placeholder), is removed itself and never descended, as .NET's recursive
        // delete does: a folder one as a folder, a file one as a file.
        return std::fs::remove_dir(path).or_else(|_| std::fs::remove_file(path));
    }
    if meta.permissions().readonly() {
        let mut permissions = meta.permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        std::fs::set_permissions(path, permissions)?;
    }
    if !meta.is_dir() {
        return std::fs::remove_file(path);
    }
    for entry in std::fs::read_dir(path)? {
        let entry = entry?.path();
        let inner = std::fs::symlink_metadata(&entry)?;
        remove_entry(&entry, &inner)?;
    }
    std::fs::remove_dir(path)
}

/// `ChildCleanup.Worktrees`: the paths of the worktrees registered in `folder`'s repository (`worktree list --porcelain -z`), each
/// with its parent canonical and its own last name as git wrote it ([`DelegationPaths::canonical_place`]: a worktree folder replaced
/// by a link is listed as itself, never as what the link points to); None when git failed.
pub async fn worktrees(git: &Git, paths: &DelegationPaths, folder: &str) -> Option<Vec<String>> {
    if !usable_folder(folder) {
        return None;
    }
    let list = run(git, &["worktree", "list", "--porcelain", "-z"], folder, STEP_TIMEOUT).await.filter(|list| list.exit_code == 0)?;
    Some(list.stdout.split('\0').filter_map(|entry| entry.strip_prefix("worktree ")).map(|path| paths.canonical_place(path)).collect())
}

/// `DelegationWorkspaceRemoval.Refusal`: `workspace_has_children` when the workspace at `folder`, with the panes `pane_ids`, still has
/// a child that is open or whose worktree is still on disk (a closed child kept, or what a failed start left); None when it may go. A
/// child is the workspace's when its pane or its parent's is one of `pane_ids`, or its parent's checkout is `folder` or inside it. A
/// discarded child's worktree is gone, so it never counts. `worktree_exists` is the disk's say ([`exists`] in the app).
pub fn workspace_removal_refusal<'a>(
    children: impl IntoIterator<Item = ChildGit<'a>>,
    pane_ids: &HashSet<String>,
    folder: &str,
    paths: &DelegationPaths,
    worktree_exists: &dyn Fn(&str) -> bool,
) -> Option<DelegationReasonCode> {
    let root = paths.canonical(folder);
    for child in children.into_iter().filter(|child| child.state != ChildState::Discarded) {
        let checkout = child.parent_checkout.map(|recorded| paths.canonical(recorded));
        let ours = pane_ids.contains(child.id)
            || pane_ids.contains(child.parent_session_id)
            || checkout.is_some_and(|checkout| same(&checkout, &root) || is_inside(&checkout, &root));
        let open = !matches!(child.state, ChildState::Failed | ChildState::Closed | ChildState::Discarded);
        if ours && (open || worktree_exists(child.worktree_path)) {
            return Some(DelegationReasonCode::WorkspaceHasChildren);
        }
    }
    None
}

/// The app's `worktreeExists` for [`workspace_removal_refusal`]: `Directory.Exists(path) || File.Exists(path)`.
pub fn worktree_exists(path: &str) -> bool {
    exists(path)
}

// The module's one check is Unix's (a symlink's target permissions); on Windows it would hold nothing but an unused import.
#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// P1-SEC-2: `unlink` and `remove_entry` must not call `set_permissions` on symlinks (which follows symlinks on Unix and alters
    /// the target's permissions).
    #[cfg(unix)]
    #[test]
    fn unlink_and_remove_entry_do_not_chmod_symlink_targets() {
        use std::os::unix::fs::PermissionsExt as _;

        let base = std::env::temp_dir().join(format!("mighty-cleanup-sec2-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&base).unwrap();

        let target1 = base.join("readonly_target1.txt");
        let target2 = base.join("readonly_target2.txt");
        std::fs::write(&target1, "keep1").unwrap();
        std::fs::write(&target2, "keep2").unwrap();
        std::fs::set_permissions(&target1, std::fs::Permissions::from_mode(0o444)).unwrap();
        std::fs::set_permissions(&target2, std::fs::Permissions::from_mode(0o444)).unwrap();

        let link1 = base.join("link1");
        let link2 = base.join("link2");
        std::os::unix::fs::symlink(&target1, &link1).unwrap();
        std::os::unix::fs::symlink(&target2, &link2).unwrap();

        unlink(&link1.to_string_lossy()).unwrap();
        assert!(!link1.exists() && std::fs::symlink_metadata(&link1).is_err(), "link1 unlinked");
        assert_eq!(
            std::fs::metadata(&target1).unwrap().permissions().mode() & 0o777,
            0o444,
            "unlink must not change symlink target permissions"
        );

        let meta2 = std::fs::symlink_metadata(&link2).unwrap();
        remove_entry(&link2, &meta2).unwrap();
        assert!(!link2.exists() && std::fs::symlink_metadata(&link2).is_err(), "link2 removed");
        assert_eq!(
            std::fs::metadata(&target2).unwrap().permissions().mode() & 0o777,
            0o444,
            "remove_entry must not change symlink target permissions"
        );

        // Clean up read-only targets.
        let _ = std::fs::set_permissions(&target1, std::fs::Permissions::from_mode(0o644));
        let _ = std::fs::set_permissions(&target2, std::fs::Permissions::from_mode(0o644));
        let _ = std::fs::remove_dir_all(&base);
    }
}
