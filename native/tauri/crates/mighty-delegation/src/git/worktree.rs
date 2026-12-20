//! The worktree maker (C# Core/DelegationWorktree.cs:1-172; M/DelegationWorktree.swift): a delegated child's own checkout, the flat
//! branch `mighty/<session id>` at its parent's head, in a git worktree under the worktree root, outside the workspace checkout.
//! TASK.md and REPORT.md sit in [`NOTES_FOLDER`] inside it; that folder ignores itself, so neither file is ever committed or counts as a
//! change, whatever line endings git is set to write. The check (inside a work tree, on a branch, born, 10,000,000,000 bytes free
//! through mighty-platform's `DiskSpace`) comes first and makes nothing. Owner: W7-B.

use std::collections::HashMap;
use std::io::Write;
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex, Weak};

use mighty_core::normalize::fully_qualified;
use mighty_platform::DiskSpace;
use mighty_run::os;
use tokio::sync::Mutex as AsyncMutex;

use super::paths::standardized;
use super::{Git, GitFailure, GitResult, GitRunner, branch_name, is_object_name, line, message, run};
use crate::request::DelegationReasonCode;

/// `ChildWorktree.NotesFolder`.
pub const NOTES_FOLDER: &str = ".mighty-delegation";

/// `ChildWorktreeMaker.MinimumFreeBytes`.
pub const MINIMUM_FREE_BYTES: u64 = 10_000_000_000;

/// `ChildWorktree.TaskFileIn`: `<worktree>\.mighty-delegation\TASK.md`.
pub fn task_file_in(worktree_path: &str) -> String {
    os::combine(&os::combine(worktree_path, NOTES_FOLDER), "TASK.md")
}

/// `ChildWorktree.ReportFileIn`: `<worktree>\.mighty-delegation\REPORT.md`.
pub fn report_file_in(worktree_path: &str) -> String {
    os::combine(&os::combine(worktree_path, NOTES_FOLDER), "REPORT.md")
}

/// `ChildWorktreeMaker.DefaultRoot`: `%USERPROFILE%\.mightycode\worktrees`, given the user's profile folder (the host reads it from
/// its `Paths` port; a check never names the real one).
pub fn default_root(user_profile: &str) -> String {
    os::combine(&os::combine(user_profile, ".mightycode"), "worktrees")
}

/// `ChildWorktree`: where the child works (`working_folder`: the worktree, or the same subfolder of it when the workspace is a
/// subfolder of its repository), its branch, and the parent's branch with its head (`base_commit`) when the child was made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChildWorktree {
    pub session_id: String,
    pub worktree_path: String,
    pub working_folder: String,
    pub branch: String,
    pub parent_branch: String,
    pub base_commit: String,
}

impl ChildWorktree {
    pub fn task_file(&self) -> String {
        task_file_in(&self.worktree_path)
    }

    pub fn report_file(&self) -> String {
        report_file_in(&self.worktree_path)
    }
}

/// `ChildWorktreeBase`: the parent side of a child about to be made, read from the workspace. `repository`: the top folder of the
/// workspace's checkout; `prefix`: the workspace's folder inside it, as git names it (`""` or `"sub/folder/"`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChildWorktreeBase {
    pub repository: String,
    pub prefix: String,
    pub parent_branch: String,
    pub base_commit: String,
}

/// `ChildWorktreeCheck`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChildWorktreeCheck {
    Ready(ChildWorktreeBase),
    /// Refused before anything was made.
    Refused(DelegationReasonCode),
}

impl ChildWorktreeCheck {
    /// `CanHostWorktree`: a repository with a branch checked out that has a commit. Free disk changes from minute to minute, so a low
    /// disk still counts as one; the child's own check refuses it then. So does a git that did not answer in time (MC-494): a slow
    /// moment says nothing about the folder.
    pub fn can_host_worktree(&self) -> bool {
        matches!(
            self,
            ChildWorktreeCheck::Ready(_) | ChildWorktreeCheck::Refused(DelegationReasonCode::LowDisk | DelegationReasonCode::GitTimedOut)
        )
    }
}

/// `ChildWorktreeOutcome`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChildWorktreeOutcome {
    Created(ChildWorktree),
    /// Refused before anything was made.
    Refused(DelegationReasonCode),
    /// Git or the file system failed partway. Whatever was left (a branch, a folder) stays until a human discards the child; the app
    /// never removes it on its own.
    Failed(String),
}

// MC-391. Git scans other worktrees during add. Two adds can see a partially written
// worktrees/<id>/commondir, leaving a branch but no checkout. Share the guard across
// child and pane creation, including starts from different checkouts of one repository.
fn additions_for(common: &str) -> Arc<AsyncMutex<()>> {
    type Additions = HashMap<String, Weak<AsyncMutex<()>>>;
    static ADDITIONS: LazyLock<Mutex<Additions>> = LazyLock::new(Mutex::default);
    let mut additions = ADDITIONS.lock().unwrap_or_else(|e| e.into_inner());
    additions.retain(|_, lock| lock.strong_count() > 0);
    if let Some(lock) = additions.get(common).and_then(Weak::upgrade) {
        return lock;
    }
    let lock = Arc::new(AsyncMutex::new(()));
    additions.insert(common.to_string(), Arc::downgrade(&lock));
    lock
}

pub(crate) async fn add_worktree<G: GitRunner + ?Sized>(
    git: &G,
    start: &ChildWorktreeBase,
    branch: &str,
    worktree: &str,
    timeout: f64,
) -> Result<(), String> {
    let repository = &start.repository;
    let common = run(git, &["rev-parse", "--path-format=absolute", "--git-common-dir"], repository, timeout.min(10.0)).await;
    let key = common.as_ref().filter(|r| r.exit_code == 0).map(|r| line(&r.stdout)).filter(|s| !s.is_empty()).unwrap_or(repository);
    let _adding = additions_for(key).lock_owned().await;
    let Some(added) = run(git, &["worktree", "add", "-b", branch, worktree, &start.base_commit], repository, timeout).await else {
        return Err("Git did not finish.".into());
    };
    if added.exit_code != 0 {
        return Err(message(&added));
    }
    Ok(())
}

/// `ChildWorktreeMaker`: makes child worktrees under one root (`%USERPROFILE%\.mightycode\worktrees` in the app, a temp folder in
/// tests). A workspace that is not in a git checkout, whose branch has no commit yet, whose HEAD is detached, or whose root volume has
/// under 10 GB free is refused before anything is made.
#[derive(Clone)]
pub struct Maker {
    root: String,
    git: Git,
    disk: Arc<dyn DiskSpace>,
}

impl Maker {
    /// `disk` reads the free space of the volume holding the root; an error (unknown) counts as too little.
    pub fn new(root: &str, git: Git, disk: Arc<dyn DiskSpace>) -> Maker {
        Maker { root: standardized(root), git, disk }
    }

    /// The root, standardized.
    pub fn root(&self) -> &str {
        &self.root
    }

    pub fn git(&self) -> &Git {
        &self.git
    }

    /// `WorktreePath`: `<root>\<session id>`.
    pub fn worktree_path(&self, session_id: &str) -> String {
        os::combine(&self.root, session_id)
    }

    /// `Check`: the workspace and the free space, making nothing. Quick, so a delegate call can answer with its refusal.
    pub async fn check(&self, workspace: &str) -> ChildWorktreeCheck {
        let enough = || async { self.disk.available_bytes(Path::new(&self.root)).is_ok_and(|free| free >= MINIMUM_FREE_BYTES) };
        check_with(&self.git, workspace, &fully_qualified, &standardized, enough).await
    }

    /// MC-29 (비교 실행): `start` with its base moved to `commit`, an earlier commit of the parent's branch (the head itself or one of its
    /// ancestors), so every child of one compare run starts from the same commit. None when git cannot name it or it is not on the
    /// branch: a child from a commit off the branch would bring that history into the merge.
    pub async fn at_commit(&self, start: &ChildWorktreeBase, commit: &str) -> Option<ChildWorktreeBase> {
        let commit = commit.trim();
        if commit.is_empty() || commit.starts_with('-') || commit.len() > 64 || !commit.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let verified = run(&self.git, &["rev-parse", "-q", "--verify", &format!("{commit}^{{commit}}")], &start.repository, 10.0).await?;
        let sha = line(&verified.stdout).to_string();
        if verified.exit_code != 0 || !is_object_name(&sha) {
            return None;
        }
        if sha != start.base_commit {
            let ancestor = run(&self.git, &["merge-base", "--is-ancestor", &sha, &start.base_commit], &start.repository, 10.0).await?;
            if ancestor.exit_code != 0 {
                return None;
            }
        }
        Some(ChildWorktreeBase { base_commit: sha, ..start.clone() })
    }

    /// `Make`: the branch `mighty/<session id>` at the recorded base commit and its worktree (`worktree add -b`), then TASK.md with
    /// `task` and an empty REPORT.md. Never replaces an existing branch, folder or file. `timeout` in seconds (C#'s default is 300).
    pub async fn make(&self, session_id: &str, start: &ChildWorktreeBase, task: &str, timeout: f64) -> ChildWorktreeOutcome {
        use ChildWorktreeOutcome::Failed;
        if !is_safe_session_id(session_id) {
            return Failed("The session id cannot name a branch and a folder.".into());
        }
        let worktree = self.worktree_path(session_id);
        let branch = branch_name(session_id);
        if let Err(error) = std::fs::create_dir_all(&self.root) {
            return Failed(error.to_string());
        }
        if let Err(error) = add_worktree(&self.git, start, &branch, &worktree, timeout).await {
            return Failed(error);
        }
        if let Err(error) = write_notes(&worktree, task) {
            return Failed(error.to_string());
        }
        let folder = if start.prefix.is_empty() { worktree.clone() } else { standardized(&os::combine(&worktree, &start.prefix)) };
        ChildWorktreeOutcome::Created(ChildWorktree {
            session_id: session_id.to_string(),
            worktree_path: worktree,
            working_folder: folder,
            branch,
            parent_branch: start.parent_branch.clone(),
            base_commit: start.base_commit.clone(),
        })
    }

    /// `Create`: [`Maker::check`] and then [`Maker::make`] with C#'s 300 s.
    pub async fn create(&self, session_id: &str, workspace: &str, task: &str) -> ChildWorktreeOutcome {
        match self.check(workspace).await {
            ChildWorktreeCheck::Ready(start) => self.make(session_id, &start, task, 300.0).await,
            ChildWorktreeCheck::Refused(reason) => ChildWorktreeOutcome::Refused(reason),
        }
    }
}

/// [`Maker::check`] on any machine (MC-47: a pane worktree of an SSH workspace too): `qualified` and `standardize` are its path rules,
/// `enough` says whether the worktree root's volume has [`MINIMUM_FREE_BYTES`] free (asked last, only once git said yes).
pub(crate) async fn check_with<G, F, Fut>(
    git: &G,
    workspace: &str,
    qualified: &(dyn Fn(&str) -> bool + Sync),
    standardize: &(dyn Fn(&str) -> String + Sync),
    enough: F,
) -> ChildWorktreeCheck
where
    G: GitRunner + ?Sized,
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    use ChildWorktreeCheck::Refused;
    if !qualified(workspace) || workspace.contains('\0') {
        return Refused(DelegationReasonCode::NotGit);
    }
    let place = match asked(git, &["rev-parse", "--is-inside-work-tree", "--show-toplevel", "--show-prefix"], workspace).await {
        Ok(place) if place.exit_code == 0 => place,
        Ok(_) => return Refused(DelegationReasonCode::NotGit),
        Err(reason) => return Refused(reason),
    };
    let lines: Vec<&str> = place.stdout.split('\n').map(|line| line.trim_end_matches('\r')).collect();
    if lines.len() < 2 || lines[0] != "true" || !qualified(lines[1]) {
        return Refused(DelegationReasonCode::NotGit);
    }
    let head = match asked(git, &["symbolic-ref", "-q", "HEAD"], workspace).await {
        Ok(head) => head,
        Err(reason) => return Refused(reason),
    };
    let reference = line(&head.stdout);
    if head.exit_code != 0 || !reference.starts_with("refs/heads/") || reference.len() <= 11 {
        return Refused(if matches!(head.exit_code, 0 | 1) { DelegationReasonCode::DetachedHead } else { DelegationReasonCode::NotGit });
    }
    let commit = match asked(git, &["rev-parse", "-q", "--verify", "HEAD^{commit}"], workspace).await {
        Ok(commit) => commit,
        Err(reason) => return Refused(reason),
    };
    let sha = line(&commit.stdout);
    if commit.exit_code != 0 || !is_object_name(sha) {
        return Refused(DelegationReasonCode::UnbornBranch);
    }
    if !enough().await {
        return Refused(DelegationReasonCode::LowDisk);
    }
    // Git names the folder with forward slashes; the rest of the app reads it the Windows way.
    ChildWorktreeCheck::Ready(ChildWorktreeBase {
        repository: standardize(lines[1]),
        prefix: lines.get(2).copied().unwrap_or("").to_string(),
        parent_branch: reference[11..].to_string(),
        base_commit: sha.to_string(),
    })
}

/// One git question of [`check_with`] (C#'s 10 s): its answer, or the refusal when git gave none. MC-494: a git that did not answer in
/// time is git_timed_out, not a folder that is no repository; any other failure (git missing or not started, its output unreadable) is
/// not_git, as before.
async fn asked<G: GitRunner + ?Sized>(git: &G, arguments: &[&str], workspace: &str) -> Result<GitResult, DelegationReasonCode> {
    let answer = git.git_run(arguments, workspace, 10.0, None).await;
    if answer.failure == GitFailure::TimedOut {
        return Err(DelegationReasonCode::GitTimedOut);
    }
    answer.ok().ok_or(DelegationReasonCode::NotGit)
}

/// The notes folder with its `.gitignore` (`*\n`), TASK.md (`task` as UTF-8, no BOM) and an empty REPORT.md, each created new.
/// Written byte for byte, never through git: the notes ignore themselves, so no line-ending setting touches them.
fn write_notes(worktree: &str, task: &str) -> std::io::Result<()> {
    let notes = os::combine(worktree, NOTES_FOLDER);
    if Path::new(&notes).exists() {
        return Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, notes));
    }
    std::fs::create_dir_all(&notes)?;
    for (path, bytes) in [
        (os::combine(&notes, ".gitignore"), b"*\n".as_slice()),
        (task_file_in(worktree), task.as_bytes()),
        (report_file_in(worktree), b"".as_slice()),
    ] {
        std::fs::OpenOptions::new().write(true).create_new(true).open(&path)?.write_all(bytes)?;
    }
    Ok(())
}

/// `IsSafeSessionId`: letters, digits, `-`, `_` and inner dots, at most 128: one folder name and a valid branch name part. On Windows a
/// device name (`nul`, `con`, `com1`…) is no folder name either, with or without an extension.
pub fn is_safe_session_id(id: &str) -> bool {
    let shaped = (1..=128).contains(&id.len())
        && !id.starts_with(['.', '-'])
        && !id.ends_with('.')
        && !id.contains("..")
        && !id.ends_with(".lock")
        && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'));
    shaped && !(os::windows() && is_device_name(id.split('.').next().unwrap_or("")))
}

/// `^(con|prn|aux|nul|com[1-9]|lpt[1-9])$`, ignoring case.
fn is_device_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    matches!(name.as_str(), "con" | "prn" | "aux" | "nul")
        || (name.len() == 4 && (name.starts_with("com") || name.starts_with("lpt")) && matches!(name.as_bytes()[3], b'1'..=b'9'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn concurrent_adds_wait_for_a_sibling_checkout_but_not_another_repository() {
        use crate::git::{BoxFuture, GitFailure, GitResult, GitRun};
        struct Fixture(tokio::sync::Notify);
        impl GitRunner for Fixture {
            fn git_available(&self) -> bool {
                true
            }
            fn git_run<'a>(&'a self, args: &'a [&'a str], dir: &'a str, _: f64, _: Option<&'a str>) -> BoxFuture<'a, GitRun> {
                Box::pin(async move {
                    let mut result = GitResult { exit_code: 0, stdout: String::new(), stderr: String::new() };
                    match args {
                        ["rev-parse", "--path-format=absolute", "--git-common-dir"] => {
                            result.stdout = if dir == "/other" { "/other/.git\n" } else { "/shared/.git\n" }.into();
                        }
                        ["worktree", "add", "-b", "first", ..] => {
                            self.0.notified().await;
                            result.exit_code = 1;
                            result.stderr = "could not add".into();
                        }
                        ["worktree", "add", ..] => {}
                        _ => panic!("unexpected git arguments {args:?}"),
                    }
                    GitRun { result: Some(result), failure: GitFailure::None }
                })
            }
        }
        let git = Fixture(tokio::sync::Notify::new());
        let start = |repository: &str| ChildWorktreeBase {
            repository: repository.to_string(),
            prefix: String::new(),
            parent_branch: "main".into(),
            base_commit: "a".repeat(40),
        };
        let (root, linked, other) = (start("/shared"), start("/linked"), start("/other"));
        let first = add_worktree(&git, &root, "first", "a", 10.0);
        let second = add_worktree(&git, &linked, "second", "b", 10.0);
        tokio::pin!(first, second);
        // The fixture only suspends inside the first add. Poll each future once in order without relying on a sleep.
        tokio::select! {
            biased;
            _ = &mut first => panic!("first add did not block"),
            _ = &mut second => panic!("second add raced the first"),
            result = add_worktree(&git, &other, "independent", "c", 10.0) => result.unwrap(),
            _ = std::future::ready(()) => panic!("unrelated repository was blocked"),
        }
        git.0.notify_one();
        assert_eq!(first.await.unwrap_err(), "could not add");
        second.await.unwrap();
    }

    /// MC-494: a git question of the check that timed out refuses with git_timed_out, at whichever of the three it happens; git that
    /// could not be started is still not_git, and a folder git answers for is ready.
    #[tokio::test]
    async fn a_git_that_did_not_answer_in_time_is_git_timed_out_not_not_git() {
        use crate::git::{BoxFuture, GitRun};
        struct Fixture {
            fails_at: Option<(usize, GitFailure)>,
            asked: std::sync::atomic::AtomicUsize,
        }
        impl GitRunner for Fixture {
            fn git_available(&self) -> bool {
                true
            }
            fn git_run<'a>(&'a self, args: &'a [&'a str], _: &'a str, timeout: f64, _: Option<&'a str>) -> BoxFuture<'a, GitRun> {
                assert_eq!(timeout, 10.0);
                let at = self.asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Box::pin(async move {
                    if let Some((step, failure)) = self.fails_at
                        && step == at
                    {
                        return GitRun::failed(failure);
                    }
                    let stdout = match args {
                        ["rev-parse", "--is-inside-work-tree", ..] => "true\n/repo\n\n".to_string(),
                        ["symbolic-ref", ..] => "refs/heads/main\n".to_string(),
                        ["rev-parse", "-q", "--verify", _] => format!("{}\n", "a".repeat(40)),
                        _ => panic!("unexpected git arguments {args:?}"),
                    };
                    GitRun { result: Some(GitResult { exit_code: 0, stdout, stderr: String::new() }), failure: GitFailure::None }
                })
            }
        }
        let check = |fails_at| async move {
            let git = Fixture { fails_at, asked: Default::default() };
            check_with(&git, "/repo", &|path: &str| path.starts_with('/'), &|path: &str| path.to_string(), || async { true }).await
        };
        for step in 0..3 {
            let timed_out = check(Some((step, GitFailure::TimedOut))).await;
            assert_eq!(timed_out, ChildWorktreeCheck::Refused(DelegationReasonCode::GitTimedOut), "step {step}");
            assert!(timed_out.can_host_worktree(), "a slow git says nothing about the folder");
            let not_started = check(Some((step, GitFailure::NotStarted))).await;
            assert_eq!(not_started, ChildWorktreeCheck::Refused(DelegationReasonCode::NotGit), "step {step}");
            assert!(!not_started.can_host_worktree());
        }
        assert!(matches!(check(None).await, ChildWorktreeCheck::Ready(base) if base.parent_branch == "main" && base.repository == "/repo"));
    }

    #[test]
    fn a_session_id_is_one_folder_and_one_branch_part() {
        let mut unsafe_ids =
            vec!["", "../escape", "a/b", r"a\b", ".hidden", "-flag", "x.lock", "a..b", "sp ace", "\u{D55C}\u{AE00}", "a:b", "trailing."];
        if os::windows() {
            unsafe_ids.extend(["nul", "CON", "com1.txt", "LPT9"]);
        }
        for id in unsafe_ids {
            assert!(!is_safe_session_id(id), "{id}");
        }
        let long = "a".repeat(129);
        assert!(!is_safe_session_id(&long) && is_safe_session_id(&long[..128]));
        for id in [
            mighty_core::wire::new_id(),
            uuid::Uuid::new_v4().to_string().to_uppercase(),
            "console".into(),
            "a.b_c-d".into(),
            "com0".into(),
        ] {
            assert!(is_safe_session_id(&id), "{id}");
        }
    }

    /// The app's root is under the user's profile folder, and the notes sit in the worktree's own `.mighty-delegation`.
    #[test]
    fn the_root_and_the_notes_are_where_the_app_keeps_them() {
        let sep = if os::windows() { '\\' } else { '/' };
        let home = if os::windows() { r"C:\Users\someone" } else { "/Users/someone" };
        assert_eq!(default_root(home), format!("{home}{sep}.mightycode{sep}worktrees"));
        assert_eq!(task_file_in("W"), format!("W{sep}.mighty-delegation{sep}TASK.md"));
        assert_eq!(report_file_in("W"), format!("W{sep}.mighty-delegation{sep}REPORT.md"));
    }
}
