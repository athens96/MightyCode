//! Cleanup and discard (C# Core/DelegationCleanup.cs:1-289 on `fix/csharp-from-tauri-review`; M/DelegationCleanup.swift): close
//! cleanup of a merged child never forces (`worktree remove`, then its branch, only at the commit found in the parent's); the human's discard ([`remove_own_worktree`], also a
//! pane worktree's) unlinks directory links first, forces nested worktrees deepest first, clears read-only leftovers and `branch -D`.
//! Never `worktree prune`, `reset --hard`, push or fetch. A directory link is unlinked by itself, never followed and never left to a
//! recursive removal. Owner: W7-B.

mod cache;
mod cargo;

use std::collections::HashSet;
use std::path::Path;
use std::time::{Duration, Instant};

use mighty_core::locale::Locale;

use super::merge::{checked_out_head, head};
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

/// MC-635: how many entries the ignored folders of a worktree may hold together, those a tool is known to have made too. Past it a
/// folder is not looked into, and the person is asked. A count, because it bounds what the merges wait for ([`check_again`]) and gives
/// one folder one answer on every computer. This repository built whole has about 190,000, and 310,000 with every `node_modules`.
const MOST_IGNORED: usize = 600_000;
/// The longest the look into those folders may take, which no merge waits for. A time too, because a count does not tell how much there
/// is to read: a build takes seconds, so only a folder shaped to be slow, or a disk that is, gets here.
const INSPECTION: Duration = Duration::from_secs(120);
/// The longest [`check_again`] may take for the same entries while the merges wait, well inside the merge tool's 45 seconds.
const SECOND_LOOK: Duration = Duration::from_secs(15);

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
    /// The worktree holds untracked work, including ignored files.
    UntrackedFiles,
    /// Another registered worktree lies inside the child's.
    NestedWorktree,
    /// The parent's checkout does not have the recorded parent branch checked out.
    BranchNotCheckedOut,
    /// The recorded parent branch no longer holds the child's head.
    NotInParent,
    /// Another worktree has the child's branch checked out.
    BranchElsewhere,
    /// An earlier removal, or someone, left files in the worktree's folder that git no longer knows as a worktree, and they are not
    /// known to be what a removal left.
    FolderLeft,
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
    BranchElsewhere => "branch_elsewhere",
    FolderLeft => "folder_left",
    Link => "link",
});

/// `ChildCleanupOutcome`: the answer to a human closing a delegated child's pane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChildCleanupOutcome {
    /// The worktree went by plain `git worktree remove` and the branch with it.
    Cleaned,
    /// A condition did not hold, so only the pane closed: nothing on disk changed.
    Kept(ChildCleanupHold),
    /// The copies could not be saved, or git was missing or failed. Git refuses before it deletes anything, and the branch goes last,
    /// so the child's work stays on disk or on its branch.
    Failed(String),
    /// Every rule held and the removal began, but some of it stays.
    Partly(CleanupLeft),
}

/// MC-607: what a removal that was let through could not take. The branch stays whenever the folder does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanupLeft {
    /// The worktree's folder, when some of it is still there.
    pub folder: Option<String>,
    pub branch: String,
    /// What git or the OS said.
    pub reason: String,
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
/// 5. `head_moved`; 6. `branch_elsewhere`; 7. `nested_worktree`; 8. `link` (a directory link inside);
/// 9. `tracked_changes`; 10. `untracked_files` (including ignored work); 11. `not_in_parent`.
///
/// Otherwise the worktree goes by plain `git worktree remove`, which checks for changes again itself, and then the branch
/// ([`remove_branch`]). Never `--force`.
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
        let (head, _) = contained(git, paths, child, &record.parent_branch, parent_checkout, Look::Merged(&merged_head)).await?;
        // Looked for again right before git: a link made since the first look keeps everything too.
        if let Some(late) = link_hold(worktree).await {
            return Err(late);
        }
        remove_contained(git, paths, child, parent_checkout).await?;
        remove_branch(git, child, &head, &record.parent_branch, parent_checkout).await
    };
    match done.await {
        Ok(()) => ChildCleanupOutcome::Cleaned,
        Err(CleanupStop::Held(hold)) => Kept(hold),
        Err(CleanupStop::Unread(text) | CleanupStop::Failed(text)) => Failed(text),
        Err(CleanupStop::Changed) => Failed(CHANGING.into()),
        Err(CleanupStop::Partly { left, .. }) => ChildCleanupOutcome::Partly(left),
    }
}

/// What a caller says once it has given up on [`CleanupStop::Changed`].
pub const CHANGING: &str = "The child's files kept changing while they were checked.";

/// Why a cleanup that never forces stopped ([`clean_up`], [`check_finished`], [`check_again`], [`remove_cleared`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CleanupStop {
    /// A rule holds the child's worktree and branch: nothing on disk changed.
    Held(ChildCleanupHold),
    /// Git, or the OS, did not answer a check, so nothing was removed.
    Unread(String),
    /// An ignored file is not as [`check_finished`] saw it, so nothing was removed: only another check can tell of it.
    Changed,
    /// Git would not remove the worktree: it and the branch stay.
    Failed(String),
    /// The removal began and something stays: `files` are what is left in the folder ([`files_in`]), so that a later call can go on
    /// with exactly those ([`remove_rest`]).
    Partly { left: CleanupLeft, files: HashSet<u64> },
}

/// MC-590: whether everything the child has is in `parent_branch`, checked out in `parent_checkout`, so that removing the child loses
/// nothing: its worktree is on its own branch, its head (whatever it is now) is in that branch, nothing in it is uncommitted, tracked or
/// not, and no other worktree lies inside. Shared dependency links go by themselves, never followed.
///
/// It reads every ignored file it must know, which takes long in a big build (MC-635), so the merges do not wait for it:
/// [`check_again`] does the rest in their turn, with the answer.
pub async fn check_finished(
    git: &Git,
    paths: &DelegationPaths,
    child: &ChildGit<'_>,
    parent_branch: &str,
    parent_checkout: &str,
) -> Result<Stamp, CleanupStop> {
    contained(git, paths, child, parent_branch, parent_checkout, Look::Finished).await.map(|(_, stamp)| stamp)
}

/// A child whose every rule just held ([`check_again`], [`check_rest`]): what [`remove_cleared`] and [`remove_cleared_branch`] take.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cleared {
    head: String,
    /// Git knows the folder as the child's worktree; else it is what an earlier removal left.
    worktree: bool,
}

/// MC-607: every rule of [`check_finished`] again right before the removal, so that what the child did since keeps it whole. MC-635: the
/// ignored files are not read again. They are as the check saw them (`seen`), or the answer is [`CleanupStop::Changed`].
pub async fn check_again(
    git: &Git,
    paths: &DelegationPaths,
    child: &ChildGit<'_>,
    parent_branch: &str,
    parent_checkout: &str,
    seen: &Stamp,
) -> Result<Cleared, CleanupStop> {
    let (head, _) = contained(git, paths, child, parent_branch, parent_checkout, Look::Again(seen)).await?;
    Ok(Cleared { head, worktree: true })
}

/// MC-607: whether a removal that took the worktree's registration but not all of the rest may go on. Held for `worktree_missing` when
/// that is not what happened (the worktree is still registered, or its branch is gone too). The branch must be in `parent_branch` still,
/// and each file in the folder one of `known`, those the removal left ([`CleanupStop::Partly`]): anything else there may be someone's.
pub async fn check_rest(
    git: &Git,
    paths: &DelegationPaths,
    child: &ChildGit<'_>,
    parent_branch: &str,
    parent_checkout: &str,
    known: Option<&HashSet<u64>>,
) -> Result<Cleared, CleanupStop> {
    use CleanupStop::{Held, Unread};
    let worktree = child.worktree_path;
    if is_link(worktree) {
        return Err(Held(ChildCleanupHold::Link));
    }
    let Some(parent_head) = checked_out_head(git, parent_branch, parent_checkout).await else {
        return Err(Held(ChildCleanupHold::BranchNotCheckedOut));
    };
    let Some(listed) = listed(git, paths, parent_checkout).await else {
        return Err(Unread("Git could not list the worktrees.".into()));
    };
    let own = paths.canonical_place(worktree);
    if listed.iter().any(|(path, _)| same(path, &own)) {
        return Err(Held(ChildCleanupHold::WorktreeMissing));
    }
    let reference = format!("refs/heads/{}", child.branch);
    let Some(found) = run(git, &["rev-parse", "-q", "--verify", &format!("{reference}^{{commit}}")], parent_checkout, STEP_TIMEOUT)
        .await
        .filter(|found| matches!(found.exit_code, 0 | 1))
    else {
        return Err(Unread("Git could not read the child's branch.".into()));
    };
    let head = line(&found.stdout).to_string();
    if found.exit_code != 0 || !is_object_name(&head) {
        return Err(Held(ChildCleanupHold::WorktreeMissing));
    }
    if listed.iter().any(|(_, branch)| branch.as_deref() == Some(reference.as_str())) {
        return Err(Held(ChildCleanupHold::BranchElsewhere));
    }
    in_parent(git, &head, &parent_head, parent_checkout).await?;
    if exists(worktree) {
        if listed.iter().any(|(path, _)| is_inside(path, &own)) {
            return Err(Held(ChildCleanupHold::NestedWorktree));
        }
        let folder = worktree.to_string();
        let files = blocking(move || files_in(&folder)).await.map_err(|error| Unread(error.to_string()))?;
        if !known.is_some_and(|known| files.is_subset(known)) {
            return Err(Held(ChildCleanupHold::FolderLeft));
        }
    }
    Ok(Cleared { head, worktree: false })
}

/// MC-590: removes the folder of a child that was just cleared, never by force: git looks for uncommitted files once more itself. A big
/// folder takes long to remove too (MC-635), and nothing here touches the parent's checkout or any branch, so the merges do not wait.
pub async fn remove_cleared(
    git: &Git,
    paths: &DelegationPaths,
    child: &ChildGit<'_>,
    cleared: &Cleared,
    parent_checkout: &str,
) -> Result<(), CleanupStop> {
    if !cleared.worktree {
        return if exists(child.worktree_path) { remove_folder(child, "").await } else { Ok(()) };
    }
    // Windows' git may descend a junction, so each goes by itself first; elsewhere git unlinks a link and never follows it.
    if mighty_run::os::windows() {
        let folder = child.worktree_path.to_string();
        match blocking(move || clear_links(&folder)).await {
            Ok(false) => {}
            Ok(true) => return Err(CleanupStop::Held(ChildCleanupHold::Link)),
            Err(error) => return Err(CleanupStop::Failed(error.to_string())),
        }
    }
    remove_contained(git, paths, child, parent_checkout).await
}

/// The branch of a child whose folder [`remove_cleared`] took, as [`remove_branch`] does: a merge undone meanwhile keeps it.
pub async fn remove_cleared_branch(
    git: &Git,
    child: &ChildGit<'_>,
    cleared: &Cleared,
    parent_branch: &str,
    parent_checkout: &str,
) -> Result<(), CleanupStop> {
    remove_branch(git, child, &cleared.head, parent_branch, parent_checkout).await
}

/// What [`contained`] goes by.
#[derive(Clone, Copy)]
enum Look<'a> {
    /// The child was merged at this head and must be there still; a directory link inside keeps it.
    Merged(&'a str),
    /// The child is at whichever head.
    Finished,
    /// The same, with its ignored files as they were.
    Again(&'a Stamp),
}

/// The rules of [`clean_up`] from the third on, each checked before anything is removed; the child's head, which `parent_branch` holds,
/// and how its ignored files were right before they were looked into.
async fn contained(
    git: &Git,
    paths: &DelegationPaths,
    child: &ChildGit<'_>,
    parent_branch: &str,
    parent_checkout: &str,
    look: Look<'_>,
) -> Result<(String, Stamp), CleanupStop> {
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
    let Some(listed) = listed(git, paths, parent_checkout).await else {
        return Err(Unread("Git could not list the worktrees.".into()));
    };
    let own = paths.canonical_place(child.worktree_path);
    if !listed.iter().any(|(path, _)| same(path, &own)) {
        return Err(Held(ChildCleanupHold::WorktreeMissing));
    }

    let worktree = child.worktree_path;
    let Some(branch) = run(git, &["symbolic-ref", "-q", "HEAD"], worktree, STEP_TIMEOUT).await else {
        return Err(Unread("Git did not finish.".into()));
    };
    let reference = format!("refs/heads/{}", child.branch);
    if branch.exit_code != 0 || line(&branch.stdout) != reference {
        return Err(Held(ChildCleanupHold::HeadMoved));
    }
    let expected = if let Look::Merged(head) = look { Some(head) } else { None };
    let Some(own_head) = head(git, worktree).await.filter(|head| expected.is_none_or(|expected| head == expected)) else {
        return Err(Held(ChildCleanupHold::HeadMoved));
    };
    if listed.iter().any(|(path, branch)| !same(path, &own) && branch.as_deref() == Some(reference.as_str())) {
        return Err(Held(ChildCleanupHold::BranchElsewhere));
    }
    if listed.iter().any(|(path, _)| is_inside(path, &own)) {
        return Err(Held(ChildCleanupHold::NestedWorktree));
    }
    if expected.is_some()
        && let Some(held) = link_hold(worktree).await
    {
        return Err(held);
    }
    let unread = || Unread("Git could not read the child's files.".into());
    let files = uncommitted(git, worktree).await.ok_or_else(unread)?;
    if files.tracked {
        return Err(Held(ChildCleanupHold::TrackedChanges));
    }
    if !files.changed.is_empty() {
        return Err(Held(ChildCleanupHold::UntrackedFiles));
    }
    let stamp = match look {
        Look::Again(seen) => {
            let now = stamp_ignored(worktree, files.ignored).await?;
            if now != *seen {
                return Err(CleanupStop::Changed);
            }
            now
        }
        _ => {
            let (stamp, left) = inspect_ignored(worktree, files.ignored, true).await.ok_or_else(unread)?;
            if !left.is_empty() {
                return Err(Held(ChildCleanupHold::UntrackedFiles));
            }
            stamp
        }
    };
    in_parent(git, &own_head, &parent_head, parent_checkout).await?;
    Ok((own_head, stamp))
}

/// Whether `parent` holds the commit `head`: held for `not_in_parent` when it does not.
async fn in_parent(git: &Git, head: &str, parent: &str, parent_checkout: &str) -> Result<(), CleanupStop> {
    match run(git, &["merge-base", "--is-ancestor", head, parent], parent_checkout, STEP_TIMEOUT).await {
        None => Err(CleanupStop::Unread("Git did not finish.".into())),
        Some(merged) if merged.exit_code == 0 => Ok(()),
        Some(merged) if merged.exit_code == 1 => Err(CleanupStop::Held(ChildCleanupHold::NotInParent)),
        Some(merged) => Err(CleanupStop::Unread(message(&merged))),
    }
}

/// The removal of [`clean_up`] and [`remove_cleared`], once every rule held: plain `git worktree remove`, which looks for changes and
/// untracked files again itself (whatever the person's own settings hide). The branch goes after it ([`remove_branch`]).
async fn remove_contained(git: &Git, paths: &DelegationPaths, child: &ChildGit<'_>, parent_checkout: &str) -> Result<(), CleanupStop> {
    let worktree = child.worktree_path;
    let removed = run(git, &["-c", "status.showUntrackedFiles=normal", "worktree", "remove", worktree], parent_checkout, GIT_TIMEOUT).await;
    let Some(removed) = removed else {
        return Err(partly(child, "Git did not finish.".into()).await);
    };
    if removed.exit_code != 0 {
        // Git refuses before it changes anything. Once it began it takes the registration too, whatever it could not delete (Go's
        // read-only module cache, MC-607): then the folder is no worktree any more, and only the rest of it is left to remove.
        let own = paths.canonical_place(worktree);
        let listed = worktrees(git, paths, parent_checkout).await;
        if listed.is_none_or(|listed| listed.iter().any(|path| same(path, &own))) {
            return Err(CleanupStop::Failed(message(&removed)));
        }
    }
    // Git may also leave the folder and exit 0 (one it would not descend, a file held open).
    if exists(worktree) {
        remove_folder(child, &if removed.exit_code == 0 { String::new() } else { message(&removed) }).await?;
    }
    Ok(())
}

/// What is left of the worktree's folder, which git no longer knows as a worktree, removed: folders made writable, links never followed.
async fn remove_folder(child: &ChildGit<'_>, said: &str) -> Result<(), CleanupStop> {
    let folder = child.worktree_path.to_string();
    let failed = match blocking(move || remove(&folder)).await {
        Err(error) => error.to_string(),
        // The OS may only have marked it for removal while another program still holds it open.
        Ok(()) if exists(child.worktree_path) => os_message(303),
        Ok(()) => return Ok(()),
    };
    Err(partly(child, if said.is_empty() { failed } else { format!("{said} ({failed})") }).await)
}

/// The stop of a removal that began: what it left of the folder, and the branch.
async fn partly(child: &ChildGit<'_>, reason: String) -> CleanupStop {
    let folder = child.worktree_path.to_string();
    // A folder that cannot be read is known by nothing, so only a human's discard goes on with it.
    let files = blocking(move || files_in(&folder)).await.unwrap_or_default();
    let folder = exists(child.worktree_path).then(|| child.worktree_path.to_string());
    CleanupStop::Partly { left: CleanupLeft { folder, branch: child.branch.to_string(), reason }, files }
}

/// MC-607: deletes the child's branch, its worktree gone, only while it is still at `head` and `parent_branch` still holds that commit.
/// `git branch -d` would compare a branch that was pushed with its upstream instead of the parent's branch. Its settings go too; no
/// remote is touched.
async fn remove_branch(git: &Git, child: &ChildGit<'_>, head: &str, parent_branch: &str, parent_checkout: &str) -> Result<(), CleanupStop> {
    if let Err(stop) = in_parent(git, head, &format!("refs/heads/{parent_branch}"), parent_checkout).await {
        let reason = match stop {
            CleanupStop::Unread(text) => text,
            _ => format!("{parent_branch} no longer holds its commit."),
        };
        return Err(partly(child, reason).await);
    }
    let reference = format!("refs/heads/{}", child.branch);
    match run(git, &["update-ref", "--no-deref", "-d", &reference, head], parent_checkout, STEP_TIMEOUT).await {
        None => return Err(partly(child, "Git did not finish.".into()).await),
        Some(deleted) if deleted.exit_code != 0 => return Err(partly(child, message(&deleted)).await),
        Some(_) => {}
    }
    // Fails when it has none, as a branch that was never pushed.
    run(git, &["config", "--local", "--remove-section", &format!("branch.{}", child.branch)], parent_checkout, STEP_TIMEOUT).await;
    Ok(())
}

/// The files and links in `folder`, identified by path, kind, executable bit, size and time: what a removal left, told apart from what
/// came or changed since. No link is followed.
pub fn files_in(folder: &str) -> std::io::Result<HashSet<u64>> {
    use std::hash::{Hash as _, Hasher as _};
    let root = Path::new(folder);
    let mut found = HashSet::new();
    if !exists(folder) {
        return Ok(found);
    }
    let mut pending = vec![root.to_path_buf()];
    while let Some(next) = pending.pop() {
        for entry in std::fs::read_dir(&next)? {
            let path = entry?.path();
            let meta = std::fs::symlink_metadata(&path)?;
            if meta.is_dir() && !reparse_point(&meta) {
                pending.push(path);
                continue;
            }
            let mut hasher = std::hash::DefaultHasher::new();
            (path.strip_prefix(root).unwrap_or(&path), meta.file_type(), executable(&meta), meta.len(), meta.modified()?).hash(&mut hasher);
            found.insert(hasher.finish());
        }
    }
    Ok(found)
}

/// The longest a list of a big repository's files may take, and be.
const LIST_TIMEOUT: f64 = 60.0;
const LIST_BYTES: usize = 256 << 20;
/// How many files one `git hash-object` reads: its answer stays far under the runner's 1 MiB.
const HASHED_AT_ONCE: usize = 4_000;

/// MC-607: the tracked files `git status` was told not to look at (`skip-worktree`, `assume-unchanged`) that are on disk and not as the
/// index has them: edits it does not list. A missing skip-worktree file is normal for sparse checkout. Only the marked files are
/// read, through the checkout's own line endings and filters. None when git could not tell.
async fn hidden_changes(git: &Git, worktree: &str) -> Option<Vec<String>> {
    let listed = git.run_long(&["ls-files", "-v", "-s", "-z"], Path::new(worktree), LIST_TIMEOUT, LIST_BYTES).await.ok()?;
    if listed.exit_code != 0 || !listed.stderr.is_empty() {
        return None;
    }
    let mut changed = vec![];
    let mut to_hash: Vec<(&str, &str)> = vec![];
    for entry in records(&listed.stdout)? {
        let (facts, path) = entry.split_once('\t')?;
        let mut facts = facts.split(' ');
        let (tag, mode, object, stage) = (facts.next()?, facts.next()?, facts.next()?, facts.next()?);
        if path.is_empty() || facts.next().is_some() || !is_object_name(object) || !matches!(tag, "H" | "S" | "s" | "h" | "M" | "m") {
            return None;
        }
        if stage != "0" || mode == "160000" && tag != "H" {
            changed.push(path.to_string());
            continue;
        }
        if tag == "H" {
            continue;
        }
        let place = checked_path(Path::new(worktree), path)?;
        let meta = match std::fs::symlink_metadata(&place) {
            Ok(meta) => meta,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                if !matches!(tag, "S" | "s") {
                    changed.push(path.to_string());
                }
                continue;
            }
            Err(_) => return None,
        };
        if meta.file_type().is_symlink() && mode == "120000" {
            let target = std::fs::read_link(&place).ok()?;
            let hashed =
                git.run_detailed(&["hash-object", "--stdin"], Path::new(worktree), STEP_TIMEOUT, Some(target.to_str()?)).await.ok()?;
            if hashed.exit_code != 0 || line(&hashed.stdout) != object {
                changed.push(path.to_string());
            }
        } else if !meta.is_file()
            || reparse_point(&meta)
            || !matches!(mode, "100644" | "100755")
            || (cfg!(unix) && executable(&meta) != (mode == "100755"))
            || path.contains(['\n', '\r'])
            || path.starts_with('"')
        {
            // `--stdin-paths` takes a name a line, and reads one in quotes as escaped.
            changed.push(path.to_string());
        } else {
            to_hash.push((path, object));
        }
    }
    for some in to_hash.chunks(HASHED_AT_ONCE) {
        let names: String = some.iter().flat_map(|(path, _)| [*path, "\n"]).collect();
        let hashed = git.run_detailed(&["hash-object", "--stdin-paths"], Path::new(worktree), GIT_TIMEOUT, Some(&names)).await.ok()?;
        let objects: Vec<&str> = hashed.stdout.lines().collect();
        if hashed.exit_code != 0 || objects.len() != some.len() {
            return None;
        }
        changed.extend(some.iter().zip(objects).filter(|((_, object), now)| object != now).map(|((path, _), _)| path.to_string()));
    }
    Some(changed)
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

fn executable(meta: &std::fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        meta.permissions().mode() & 0o100 != 0
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        false
    }
}

fn records(output: &str) -> Option<impl Iterator<Item = &str>> {
    (output.is_empty() || output.ends_with('\0')).then(|| output.split_terminator('\0'))
}

// Git names files relative to the root. Never hash or inspect a path through a replaced directory.
fn checked_path(root: &Path, path: &str) -> Option<std::path::PathBuf> {
    let relative = Path::new(path);
    if path.is_empty() || path.contains('\u{fffd}') || !relative.components().all(|c| matches!(c, std::path::Component::Normal(_))) {
        return None;
    }
    let mut place = root.to_owned();
    let mut parts = relative.components().peekable();
    while let Some(part) = parts.next() {
        place.push(part);
        if parts.peek().is_some() {
            match std::fs::symlink_metadata(&place) {
                Ok(meta) if meta.is_dir() && !reparse_point(&meta) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Some(root.join(relative)),
                _ => return None,
            }
        }
    }
    Some(place)
}

fn build_object(name: &str) -> bool {
    name.starts_with("build/") && name.ends_with(".o")
}

fn generated_file(name: &str, path: &Path, meta: &std::fs::Metadata, notes: bool) -> Option<bool> {
    if !meta.is_file() {
        return Some(false);
    }
    Some(match name {
        ".mighty-delegation/TASK.md" | ".mighty-delegation/REPORT.md" => notes,
        ".mighty-delegation/.gitignore" => notes && meta.len() == 2 && std::fs::read(path).ok()? == b"*\n",
        _ => build_object(name) || cache::go_download(name),
    })
}

/// How far one look into a worktree's ignored folders may go (MC-635).
struct Limit {
    entries: usize,
    until: Instant,
}

/// MC-635: the ignored entries of a worktree as the OS has them, however deep, none of them read. Equal stamps are of the same files,
/// with nothing written, added or taken away between the two.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stamp {
    entries: usize,
    sum: u64,
}

impl Stamp {
    /// Adds the ignored entry `name` of the worktree `root` with everything in it, links as themselves. False when the limit ends first,
    /// which leaves nothing for a later one: the limit is for all of them together.
    fn add(&mut self, root: &Path, name: &str, limit: &mut Limit) -> std::io::Result<bool> {
        let whole = self.add_within(root, name, limit)?;
        if !whole {
            limit.entries = 0;
        }
        Ok(whole)
    }

    fn add_within(&mut self, root: &Path, name: &str, limit: &mut Limit) -> std::io::Result<bool> {
        use std::hash::{Hash as _, Hasher as _};
        let mut pending = vec![root.join(name)];
        while let Some(path) = pending.pop() {
            // What waits counts too, so that one endless folder does not fill the queue.
            if limit.entries <= pending.len() || Instant::now() >= limit.until {
                return Ok(false);
            }
            limit.entries -= 1;
            let meta = std::fs::symlink_metadata(&path)?;
            let mut hasher = std::hash::DefaultHasher::new();
            path.as_os_str().hash(&mut hasher);
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt as _;
                // The time of the last change, which no program can set back as it can the time of the last write.
                (meta.ino(), meta.mode(), meta.len(), meta.ctime(), meta.ctime_nsec()).hash(&mut hasher);
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt as _;
                (meta.file_attributes(), meta.creation_time(), meta.last_write_time(), meta.len()).hash(&mut hasher);
            }
            self.entries += 1;
            self.sum = self.sum.wrapping_add(hasher.finish());
            if meta.is_dir() && !reparse_point(&meta) {
                for entry in std::fs::read_dir(&path)? {
                    pending.push(entry?.path());
                    if pending.len() > limit.entries {
                        return Ok(false);
                    }
                }
            }
        }
        Ok(true)
    }
}

/// The stamp of the ignored entries `names` of `worktree` while the merges wait. One that cannot be read was there when Git listed it.
async fn stamp_ignored(worktree: &str, names: Vec<String>) -> Result<Stamp, CleanupStop> {
    let root = Path::new(worktree).to_owned();
    let work = move || {
        let mut limit = Limit { entries: MOST_IGNORED, until: Instant::now() + SECOND_LOOK };
        let mut stamp = Stamp::default();
        for name in &names {
            match stamp.add(&root, name, &mut limit) {
                Ok(true) => {}
                Ok(false) => return Err(CleanupStop::Unread("The child's files could not be looked at in time.".into())),
                Err(_) => return Err(CleanupStop::Changed),
            }
        }
        Ok(stamp)
    };
    tokio::task::spawn_blocking(work).await.unwrap_or_else(|error| Err(CleanupStop::Unread(error.to_string())))
}

/// The stamp of the ignored entries `names` of `worktree`, and those in them that no tool is known to have made.
async fn inspect_ignored(worktree: &str, names: Vec<String>, notes: bool) -> Option<(Stamp, Vec<String>)> {
    let root = Path::new(worktree).to_owned();
    let limit = Limit { entries: MOST_IGNORED, until: Instant::now() + INSPECTION };
    tokio::task::spawn_blocking(move || look_into(&root, &names, notes, limit)).await.ok()?
}

/// [`inspect_ignored`] up to `limit`. An entry it does not reach the end of is listed as Git named it, and the person is asked.
fn look_into(root: &Path, names: &[String], notes: bool, mut limit: Limit) -> Option<(Stamp, Vec<String>)> {
    let (mut stamp, mut changed, mut whole) = (Stamp::default(), vec![], vec![]);
    // Stamped before any is read, so that what is written while they are shows in the next stamp.
    for name in names {
        if stamp.add(root, name, &mut limit).ok()? {
            whole.push(name);
        } else {
            changed.push(name.clone());
        }
    }
    for name in whole {
        inspect(root, name, notes, limit.until, &mut changed)?;
    }
    Some((stamp, changed))
}

/// MC-615: Git can collapse an entire ignored directory into one record. Inspect its children without following
/// links. Inspect individual files even in a read-only Go module directory.
fn inspect(root: &Path, name: &str, notes: bool, until: Instant, changed: &mut Vec<String>) -> Option<()> {
    let name = name.strip_suffix('/').unwrap_or(name);
    let mut pending = vec![(name.to_owned(), checked_path(root, name)?, false)];
    let mut cache = cache::Cache::Unknown;
    // For large unknown trees a directory in the question is enough. Bound both the walk and its queue: what a tool is known to
    // have made does not count here (MC-629) but in [`MOST_IGNORED`], so a whole build of a big workspace is still inspected.
    let mut remaining = 4096;
    let directory = name;
    while let Some((name, path, known)) = pending.pop() {
        let meta = std::fs::symlink_metadata(&path).ok()?;
        if reparse_point(&meta) {
            if !matches!(name.as_str(), "modules" | "node_modules") || !is_directory_link(&path, &meta) {
                changed.push(name);
            }
        } else if meta.is_dir() {
            let module = if meta.permissions().readonly() { cache::go_module(root, &name, &path) } else { None };
            if module == Some(cache::Go::Verified) {
                continue;
            }
            if name == directory {
                cache = cache::Cache::at(root, &path);
            }
            for entry in std::fs::read_dir(&path).ok()? {
                if Instant::now() >= until {
                    changed.push(format!("{directory}/"));
                    return Some(());
                }
                let entry = entry.ok()?;
                let child = format!("{name}/{}", entry.file_name().to_str()?);
                // Object files are often numerous. Count only entries still needing inspection.
                let kind = entry.file_type().ok()?;
                if module == Some(cache::Go::Local) && cache::local_go_entry(&entry.path(), kind) || build_object(&child) && kind.is_file()
                {
                    continue;
                }
                let seen = cache.entry(&child[directory.len() + 1..], &entry.path(), kind, known);
                if seen == cache::Entry::Generated {
                    continue;
                }
                if seen == cache::Entry::Unknown {
                    if remaining == 0 {
                        changed.push(format!("{directory}/"));
                        return Some(());
                    }
                    remaining -= 1;
                }
                pending.push((child, entry.path(), seen == cache::Entry::Folder));
            }
        } else if !generated_file(&name, &path, &meta, notes)? {
            changed.push(name);
        }
    }
    Some(())
}

/// [`inspect`] with time enough, for the tests of what it knows.
#[cfg(test)]
fn ignored_paths(root: &Path, name: &str, notes: bool, changed: &mut Vec<String>) -> Option<()> {
    inspect(root, name, notes, Instant::now() + INSPECTION, changed)
}

/// What Git lists in a worktree: the paths that are not committed, whether a tracked file is among them, and the ignored entries,
/// which Git does not look into.
struct Listed {
    tracked: bool,
    changed: Vec<String>,
    ignored: Vec<String>,
}

/// The list and both automatic removals use the same inspection. A warning (e.g. a directory Git could
/// not open) or an incomplete record leaves the result unknown. No quoting, trimming or rename pairs.
async fn uncommitted(git: &Git, worktree: &str) -> Option<Listed> {
    let root = Path::new(worktree);
    if reparse_point(&std::fs::symlink_metadata(root).ok()?) {
        return None;
    }
    let (top, admin, _) = crate::pane_worktree::resolve_worktree_git_dirs(root)?;
    if top != root {
        return None;
    }
    for marker in
        ["index.lock", "MERGE_HEAD", "CHERRY_PICK_HEAD", "REVERT_HEAD", "rebase-merge", "rebase-apply", "sequencer", "BISECT_START"]
    {
        if admin.join(marker).try_exists().ok()? {
            return None;
        }
    }
    let mut changed = hidden_changes(git, worktree).await?;
    let mut tracked = !changed.is_empty();
    // Check Unix modes and link types even if the repository was initialized without support for either.
    let args = [
        #[cfg(unix)]
        "-c",
        #[cfg(unix)]
        "core.fileMode=true",
        #[cfg(unix)]
        "-c",
        #[cfg(unix)]
        "core.symlinks=true",
        "status",
        "--porcelain",
        "-z",
        "--no-renames",
        "--ignore-submodules=none",
        "--untracked-files=normal",
        "--ignored=matching",
    ];
    let status = git.run_long(&args, root, LIST_TIMEOUT, LIST_BYTES).await.ok()?;
    if status.exit_code != 0 || !status.stderr.is_empty() {
        return None;
    }
    let mut ignored = vec![];
    for entry in records(&status.stdout)? {
        let (code, path) = entry.split_at_checked(3)?;
        if path.is_empty() || path.contains('\u{fffd}') || !code.ends_with(' ') {
            return None;
        }
        if code == "!! " {
            ignored.push(path.to_string());
        } else {
            tracked |= code != "?? ";
            changed.push(path.to_string());
        }
    }
    Some(Listed { tracked, changed, ignored })
}

/// Every path [`uncommitted`] and [`inspect_ignored`] find, in order.
async fn changes(git: &Git, worktree: &str, notes: bool) -> Option<Vec<String>> {
    let Listed { mut changed, ignored, .. } = uncommitted(git, worktree).await?;
    changed.extend(inspect_ignored(worktree, ignored, notes).await?.1);
    changed.sort_unstable();
    changed.dedup();
    Some(changed)
}

/// What an automatic cleanup would lose, including ignored results and edits hidden from git status.
pub async fn changed_paths(git: &Git, worktree: &str) -> Option<Vec<String>> {
    changes(git, worktree, true).await
}

pub(crate) async fn pane_changes(git: &Git, worktree: &str) -> Option<Vec<String>> {
    changes(git, worktree, false).await
}

/// MC-80: the paths from Git's line-oriented porcelain output.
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
/// A branch checked out in a worktree outside it is refused before anything goes, as git would not delete it (MC-607). The parent's
/// branch and checkout, and the branches of nested worktrees, are never touched. When the OS refuses a step (a file held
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
    let Some(listed) = listed_on(machine, parent_checkout).await else {
        return failed(locale.get("delegation.card.error.parentCheckoutUnreachable"));
    };
    let reference = format!("refs/heads/{branch}");
    let elsewhere = listed.iter().find(|(path, checked_out)| {
        checked_out.as_deref() == Some(reference.as_str()) && !machine.same(path, &own) && !machine.is_inside(path, &own)
    });
    if let Some((path, _)) = elsewhere {
        return failed(locale.get_with("delegation.card.error.branchElsewhere", &[("folder", path)]));
    }
    let listed: Vec<String> = listed.into_iter().map(|(path, _)| path).collect();
    // The place itself replaced by a link or junction (beyond C#): only the link goes, by itself, before git is asked to remove
    // anything (the list above only reads the repository's own notes), so no git step ever reaches through it to the folder it points to (another worktree among them).
    match machine.is_link(worktree_path).await {
        Ok(true) => {
            if let Err(error) = machine.unlink(worktree_path).await {
                return failed(error);
            }
        }
        Ok(false) => {}
        Err(error) => return failed(error),
    }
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
        // Git takes the registration even when it cannot empty the folder (read-only folders in it, MC-607): what is left goes below.
        if removed.exit_code != 0
            && listed_on(machine, parent_checkout).await.is_none_or(|now| now.iter().any(|(listed, _)| machine.same(listed, path)))
        {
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

/// [`listed`] on any machine.
async fn listed_on(machine: &dyn Machine, folder: &str) -> Option<Vec<(String, Option<String>)>> {
    if !machine.usable_folder(folder).await {
        return None;
    }
    let list = run(machine, &["worktree", "list", "--porcelain", "-z"], folder, STEP_TIMEOUT).await.filter(|list| list.exit_code == 0)?;
    Some(read_list(&list.stdout, |path| machine.canonical_place(path)))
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
/// refuses one as it is), and a folder its owner may not write in (elsewhere the folder decides, MC-607); a link or junction inside is removed itself, never followed.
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
    #[cfg(unix)]
    if meta.is_dir() {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = meta.permissions().mode();
        if mode & 0o700 != 0o700 {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode | 0o700))?;
        }
    }
    #[cfg(not(unix))]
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
    Some(listed(git, paths, folder).await?.into_iter().map(|(path, _)| path).collect())
}

/// [`worktrees`], each with the full name of the branch it has checked out (None when it has none).
async fn listed(git: &Git, paths: &DelegationPaths, folder: &str) -> Option<Vec<(String, Option<String>)>> {
    if !usable_folder(folder) {
        return None;
    }
    let list = run(git, &["worktree", "list", "--porcelain", "-z"], folder, STEP_TIMEOUT).await.filter(|list| list.exit_code == 0)?;
    Some(read_list(&list.stdout, |path| paths.canonical_place(path)))
}

/// `git worktree list --porcelain -z`: a `worktree <path>` for each, followed by what git says of it.
fn read_list(output: &str, place: impl Fn(&str) -> String) -> Vec<(String, Option<String>)> {
    let mut listed: Vec<(String, Option<String>)> = vec![];
    for entry in output.split('\0') {
        if let Some(path) = entry.strip_prefix("worktree ") {
            listed.push((place(path), None));
        } else if let (Some(branch), Some(last)) = (entry.strip_prefix("branch "), listed.last_mut()) {
            last.1 = Some(branch.to_string());
        }
    }
    listed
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

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn cargo_session_keeps_unrecognized_files() {
        use std::fs;
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let unit = root.join("target/debug/incremental/tiny-1gyr4fcx5u1ew");
        let session = unit.join("s-hpm5fa9uvz-197jrml-5efwlyr3v4eccjp57tdhylrfs");
        fs::create_dir_all(&session).unwrap();
        fs::write(root.join("Cargo.toml"), "[package]\nname='tiny'\nversion='0.1.0'\n").unwrap();
        fs::write(
            root.join("target/CACHEDIR.TAG"),
            "Signature: 8a477f597d28d172789f06886806bc55\n# This file is a cache directory tag created by cargo.\n",
        )
        .unwrap();
        fs::write(unit.join("s-hpm5fa9uvz-197jrml.lock"), "").unwrap();
        fs::write(session.join("dep-graph.bin"), b"RSIC\0\0\x1e1.100.0 (0e").unwrap();
        for name in ["query-cache.bin", "budget.csv"] {
            fs::write(session.join(name), "retain").unwrap();
        }
        std::os::unix::fs::symlink("dep-graph.bin", session.join("work-products.bin")).unwrap();
        let mut files = Vec::new();
        ignored_paths(root, "target", false, &mut files).unwrap();
        files.sort();
        assert_eq!(
            files.iter().map(|f| f.rsplit('/').next().unwrap()).collect::<Vec<_>>(),
            ["budget.csv", "query-cache.bin", "work-products.bin"]
        );
    }

    #[test]
    fn readonly_go_patch_is_kept_until_original_hash_matches() {
        use std::fs;
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let modules = tmp.path().join(".go/pkg/mod");
        let dir = modules.join("example.org/dep@v1.0.0");
        let sub = dir.join("nested");
        let file = sub.join("main.go");
        let stamp = modules.join("cache/download/example.org/dep/@v/v1.0.0.ziphash");
        fs::create_dir_all(&sub).unwrap();
        fs::create_dir_all(stamp.parent().unwrap()).unwrap();
        fs::write(dir.join("go.mod"), "module example.org/dep\n\ngo 1.21\n").unwrap();
        fs::write(dir.join("dep.go"), "package dep\n").unwrap();
        for p in [dir.join("go.mod"), dir.join("dep.go")] {
            fs::set_permissions(p, fs::Permissions::from_mode(0o444)).unwrap();
        }
        let check = |value, clean: bool| {
            fs::write(&file, format!("package nested\n\nfunc Value() int {{ return {value} }}\n")).unwrap();
            fs::set_permissions(&file, fs::Permissions::from_mode(0o444)).unwrap();
            for p in [&sub, &dir] {
                fs::set_permissions(p, fs::Permissions::from_mode(0o555)).unwrap();
            }
            let mut files = Vec::new();
            ignored_paths(tmp.path(), ".go", false, &mut files).unwrap();
            for p in [&dir, &sub] {
                fs::set_permissions(p, fs::Permissions::from_mode(0o755)).unwrap();
            }
            fs::remove_file(&file).unwrap();
            assert_eq!(files.is_empty(), clean, "{files:?}");
            assert_eq!(files.iter().any(|s| s.ends_with("/nested/main.go")), !clean);
        };
        check(1, false);
        let hash = "h1:B0BaJ07gB2gaBV5f7sdMEd2K4xsC4L0V+mfFKwq/Ya8=";
        fs::write(&stamp, hash).unwrap();
        check(1, true);
        check(2, false);
        check(1, true);
        fs::remove_file(&stamp).unwrap();
        fs::write(tmp.path().join("outside"), hash).unwrap();
        std::os::unix::fs::symlink(tmp.path().join("outside"), &stamp).unwrap();
        check(1, false);
    }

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
