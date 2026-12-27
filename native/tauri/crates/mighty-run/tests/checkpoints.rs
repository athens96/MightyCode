//! The snapshots of a run's folder against a real repository: the files a step changed (an edit, a new file, a deletion, a rename),
//! ignored files left out, a file's change read back, and nothing written into the repository's own objects or index.

#![cfg(any(windows, target_os = "macos"))]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use mighty_platform::ProcessHost;
use mighty_run::checkpoints::{Checkpoints, Job, Snapshots};
use mighty_run::git::Git;
use mighty_run::model::RunEvent;

fn processes() -> Arc<dyn ProcessHost> {
    #[cfg(windows)]
    {
        Arc::new(mighty_platform_windows::WindowsProcessHost::new())
    }
    #[cfg(target_os = "macos")]
    {
        mighty_platform_macos::process_host()
    }
}

/// A fixture git, through the app's own runner.
async fn git(base: &Path, folder: &Path, arguments: &[&str]) -> String {
    let mut args = vec!["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"];
    args.extend_from_slice(arguments);
    let run = Git::new(processes(), hooks(base)).run_detailed(&args, folder, 30.0, None).await;
    let result = run.result.expect("git runs");
    assert_eq!(result.exit_code, 0, "git {arguments:?}: {}", result.stderr);
    result.stdout
}

/// A repository with one commit: `a.txt`, `old.txt` and `.gitignore` (which leaves out `*.log`).
async fn repository(name: &str) -> (PathBuf, PathBuf) {
    let base = std::env::temp_dir().join(format!("mc-checkpoints-{name}-{}", mighty_core::wire::new_id()));
    let folder = base.join("repo");
    std::fs::create_dir_all(&folder).unwrap();
    git(&base, &folder, &["init", "-q"]).await;
    // The repository's own setting, not only the fixture's commands': a restore writes files as that git checks them out.
    git(&base, &folder, &["config", "core.autocrlf", "false"]).await;
    std::fs::write(folder.join("a.txt"), "one\ntwo\n").unwrap();
    std::fs::write(folder.join("old.txt"), "a file that moves\nwith some lines\nso the rename is seen\n").unwrap();
    std::fs::write(folder.join(".gitignore"), "*.log\n").unwrap();
    git(&base, &folder, &["add", "-A"]).await;
    git(&base, &folder, &["commit", "-q", "-m", "first"]).await;
    (base, folder)
}

fn hooks(base: &Path) -> PathBuf {
    if cfg!(windows) { base.join("git-no-hooks") } else { PathBuf::from("/dev/null") }
}

fn objects(folder: &Path) -> usize {
    walk(&folder.join(".git").join("objects"))
}

fn walk(folder: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(folder) else { return 0 };
    entries.flatten().map(|e| if e.path().is_dir() { walk(&e.path()) } else { 1 }).sum()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_step_lists_the_files_it_changed_and_the_repository_is_untouched() {
    let (base, folder) = repository("files").await;
    let snapshots = Snapshots::new(base.join("snapshots"), Git::new(processes(), hooks(&base)));
    let index_before = std::fs::read(folder.join(".git").join("index")).unwrap();
    let objects_before = objects(&folder);

    let (repository, start) = snapshots.snapshot(&folder).await.expect("a snapshot of a repository");
    std::fs::write(folder.join("a.txt"), "one\nTWO\nthree\n").unwrap();
    std::fs::write(folder.join("b.md"), "# new\n").unwrap();
    std::fs::rename(folder.join("old.txt"), folder.join("new.txt")).unwrap();
    std::fs::write(folder.join("build.log"), "ignored\n").unwrap();
    let (_, step) = snapshots.snapshot(&folder).await.expect("a second snapshot");
    assert_ne!(start, step);

    let (files, more) = snapshots.changes(&repository, &start, &step).await.expect("the changes");
    assert_eq!(more, 0);
    let mut seen: Vec<String> =
        files.iter().map(|f| format!("{} {} {:?} {:?} {:?}", f.status, f.path, f.old_path, f.added, f.removed)).collect();
    seen.sort();
    assert_eq!(seen, vec!["A b.md None Some(1) Some(0)", "M a.txt None Some(2) Some(1)", "R new.txt Some(\"old.txt\") Some(0) Some(0)",]);

    let diff = snapshots.file_diff(&folder, &start, &step, "a.txt", None).await.expect("the file's change");
    assert!(diff.contains("-two") && diff.contains("+TWO") && diff.contains("+three"), "{diff}");

    // The repository's index and objects are as they were: the snapshots' own went to the store.
    assert_eq!(std::fs::read(folder.join(".git").join("index")).unwrap(), index_before);
    assert_eq!(objects(&folder), objects_before);
    assert!(walk(&repository.store.join("objects")) > 0);
    let _ = std::fs::remove_dir_all(&base);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_worker_sends_each_runs_checkpoints_and_skips_a_step_that_changed_nothing() {
    let (base, folder) = repository("worker").await;
    let snapshots = Snapshots::new(base.join("snapshots"), Git::new(processes(), hooks(&base)));
    let sent: Arc<Mutex<Vec<RunEvent>>> = Arc::default();
    let into = sent.clone();
    let checkpoints = Checkpoints::start(snapshots, Arc::new(move |event| into.lock().unwrap().push(event)));
    let job = |run: &str, kind: &str, key: Option<&str>| Job {
        session_id: "pane".into(),
        run_id: run.into(),
        folder: folder.clone(),
        kind: kind.into(),
        label: key.map(|k| format!("step {k}")),
        step_key: key.map(str::to_string),
        base: None,
    };
    checkpoints.ask(job("run", "start", None));
    // Waits for each snapshot before changing the folder, as a run's steps come one after another.
    let wait = |count: usize| {
        let sent = sent.clone();
        async move {
            for _ in 0..200 {
                if sent.lock().unwrap().len() >= count {
                    return;
                }
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
            panic!("no checkpoint");
        }
    };
    wait(1).await;
    std::fs::write(folder.join("a.txt"), "changed\n").unwrap();
    checkpoints.ask(job("run", "step", Some("id:1")));
    wait(2).await;
    // Nothing changed: no checkpoint.
    checkpoints.ask(job("run", "step", Some("id:2")));
    tokio::time::sleep(std::time::Duration::from_millis(800)).await;
    assert_eq!(sent.lock().unwrap().len(), 2);
    std::fs::write(folder.join("c.txt"), "from the background task\n").unwrap();
    checkpoints.ask(job("run:notice:1", "turn", None));
    wait(3).await;
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;

    let sent = sent.lock().unwrap();
    assert_eq!(sent.len(), 3, "{sent:?}");
    assert!(sent.iter().all(|e| e.kind == "checkpoint" && e.session_id == "pane"));
    let step = sent[1].graph_run.as_ref().unwrap();
    assert_eq!(step.id(), "run");
    let kept = step.checkpoints();
    assert_eq!(kept.iter().map(|c| c.kind.as_str()).collect::<Vec<_>>(), vec!["start", "step"]);
    assert_eq!(kept[1].base.as_deref(), Some(kept[0].tree.as_str()));
    assert_eq!(kept[1].files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), vec!["a.txt"]);
    // The notice turn is measured from the request's last tree, the step's.
    let turn = sent[2].graph_run.as_ref().unwrap();
    assert_eq!(turn.id(), "run:notice:1");
    let turn = &turn.checkpoints()[0];
    assert_eq!(turn.base.as_deref(), Some(kept[1].tree.as_str()));
    assert_eq!(turn.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), vec!["c.txt"]);
    drop(sent);
    let _ = std::fs::remove_dir_all(&base);
}

/// MC-284: a run's last snapshot (its end, a notice run's turn) is `ending` from the ask until it is taken, also when it saw
/// nothing new and leaves no checkpoint; one that saw changes is delivered before the run stops ending.
#[tokio::test(flavor = "multi_thread")]
async fn a_runs_last_snapshot_is_ending_until_it_is_taken_even_with_nothing_new() {
    let (base, folder) = repository("ending").await;
    let snapshots = Snapshots::new(base.join("snapshots"), Git::new(processes(), hooks(&base)));
    let sent: Arc<Mutex<Vec<RunEvent>>> = Arc::default();
    let into = sent.clone();
    let checkpoints = Checkpoints::start(snapshots, Arc::new(move |event| into.lock().unwrap().push(event)));
    let job = |run: &str, kind: &str| Job {
        session_id: "pane".into(),
        run_id: run.into(),
        folder: folder.clone(),
        kind: kind.into(),
        label: None,
        step_key: None,
        base: None,
    };
    let taken = |run: &'static str| {
        let checkpoints = checkpoints.clone();
        async move {
            for _ in 0..200 {
                if !checkpoints.ending(run) {
                    return;
                }
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            }
            panic!("the last snapshot of {run} was never taken");
        }
    };
    checkpoints.ask(job("run", "start"));
    assert!(!checkpoints.ending("run"), "a start is not a run's last snapshot");
    for _ in 0..200 {
        if !sent.lock().unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    std::fs::write(folder.join("a.txt"), "changed\n").unwrap();
    checkpoints.ask(job("run", "end"));
    assert!(checkpoints.ending("run"));
    taken("run").await;
    {
        let sent = sent.lock().unwrap();
        let last = sent.last().and_then(|e| e.graph_run.as_ref()).expect("the end's checkpoint");
        assert_eq!(last.checkpoints().last().map(|c| c.kind.as_str()), Some("end"), "delivered before the run stops ending");
    }
    // A notice turn that changed nothing: no checkpoint, and still taken.
    let count = sent.lock().unwrap().len();
    checkpoints.ask(job("run:notice:1", "turn"));
    assert!(checkpoints.ending("run:notice:1"));
    taken("run:notice:1").await;
    assert_eq!(sent.lock().unwrap().len(), count, "nothing new, no checkpoint");
    let _ = std::fs::remove_dir_all(&base);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_outside_a_repository_has_no_snapshot() {
    let base = std::env::temp_dir().join(format!("mc-checkpoints-none-{}", mighty_core::wire::new_id()));
    std::fs::create_dir_all(base.join("plain")).unwrap();
    // Keeps git from finding a repository around the temporary folder.
    let snapshots = Snapshots::new(base.join("snapshots"), Git::new(processes(), hooks(&base)));
    let found = snapshots.repository(&base.join("plain")).await;
    if let Some(found) = found {
        // A temporary folder inside a repository (a checkout's own temp): nothing to check here.
        assert!(!found.top.starts_with(&base));
    }
    let _ = std::fs::remove_dir_all(&base);
}

/// A checkpoint event lands on its run, once however often it is sent again, and the tracker's next record of the run keeps it.
#[test]
fn a_checkpoint_lands_on_its_run_and_the_trackers_next_record_keeps_it() {
    use mighty_core::graph::{CheckpointFile, MightyGraphRun, RunCheckpoint};
    use mighty_core::model::{AppSnapshot, RunSession};
    use mighty_core::time::DateTimeOffset;
    let run = MightyGraphRun { id: Some("r1".into()), status: Some("running".into()), ..MightyGraphRun::default() };
    let pane = RunSession {
        id: Some("s1".into()),
        kind: Some("claude".into()),
        provider: Some("codex".into()),
        graph_runs: Some(vec![run.clone()]),
        ..RunSession::default()
    };
    let state = AppSnapshot { sessions: Some(vec![Arc::new(pane)]), ..AppSnapshot::default() };
    let tree = |c: char| c.to_string().repeat(40);
    let checkpoint = RunCheckpoint {
        kind: "step".into(),
        label: Some("write the parser".into()),
        step_key: Some("id:1".into()),
        tree: tree('b'),
        base: Some(tree('a')),
        files: vec![CheckpointFile {
            path: "src/parser.rs".into(),
            status: "M".into(),
            added: Some(3),
            removed: Some(1),
            ..CheckpointFile::default()
        }],
        ..RunCheckpoint::default()
    };
    let event = RunEvent {
        graph_run: Some(MightyGraphRun { id: Some("r1".into()), checkpoints: Some(vec![checkpoint.clone()]), ..MightyGraphRun::default() }),
        ..RunEvent::new("s1", "checkpoint")
    };
    assert!(event.valid());
    let now = DateTimeOffset::now();
    let once = mighty_run::apply::apply(&state, &event, now);
    let twice = mighty_run::apply::apply(&once, &event, now);
    assert_eq!(twice.sessions()[0].graph_runs()[0].checkpoints(), std::slice::from_ref(&checkpoint));
    // The tracker's next record of the run has no checkpoints of its own.
    let tracked =
        RunEvent { graph_run: Some(MightyGraphRun { status: Some("completed".into()), ..run }), ..RunEvent::new("s1", "graph_run") };
    let after = mighty_run::apply::apply(&twice, &tracked, now);
    let kept = &after.sessions()[0].graph_runs()[0];
    assert_eq!(kept.status(), "completed");
    assert_eq!(kept.checkpoints(), std::slice::from_ref(&checkpoint));
    // Written and read back whole.
    use mighty_core::json::Wire;
    let json = kept.to_json();
    let read = MightyGraphRun::read(&serde_json::from_str(&json).unwrap()).unwrap();
    assert_eq!(read.checkpoints(), std::slice::from_ref(&checkpoint));
}

/// Every agent the diagram follows, not Claude alone: a step of its checklist done and its run's end are due for a snapshot, and an
/// activity step (a tool call) is not.
#[test]
fn every_agents_steps_and_end_are_due_for_a_snapshot() {
    use mighty_core::graph::MightyGraphRun;
    use mighty_core::model::{AppSnapshot, RunSession, TodoProgress};
    use mighty_core::time::DateTimeOffset;
    use mighty_run::checkpoints::due;
    use mighty_run::plan_mode;
    for provider in ["codex", "gemini", "opencode", "hermes", "pi"] {
        let run = MightyGraphRun {
            id: Some("r".into()),
            status: Some("running".into()),
            source_run_id: Some("r".into()),
            provider: Some(provider.into()),
            ..MightyGraphRun::default()
        };
        let pane = RunSession {
            id: Some("s".into()),
            kind: Some("claude".into()),
            provider: Some(provider.into()),
            graph_runs: Some(vec![run.clone()]),
            ..RunSession::default()
        };
        let mut state = AppSnapshot { sessions: Some(vec![Arc::new(pane)]), ..AppSnapshot::default() };
        let now = DateTimeOffset::now();
        let todos = |status: &str| {
            let mut event = RunEvent::new("s", "todos");
            event.todos = Some(TodoProgress {
                items: Some(vec![
                    plan_mode::todo_item("Write the parser", status, None, Some("1")),
                    plan_mode::todo_item("Read src/a.rs", status, None, Some("activity:call-1")),
                ]),
                run_id: Some("r".into()),
            });
            event
        };
        let runs = |state: &AppSnapshot| state.sessions()[0].graph_runs().to_vec();
        state = mighty_run::apply::apply(&state, &todos("in_progress"), now);
        let before = runs(&state);
        state = mighty_run::apply::apply(&state, &todos("completed"), now);
        let steps = due(&before, &runs(&state));
        assert_eq!(steps.len(), 1, "{provider}: one step, not the activity: {steps:?}");
        assert_eq!((steps[0].1.as_str(), steps[0].2.as_deref()), ("step", Some("Write the parser")), "{provider}");
        let before = runs(&state);
        let ended =
            RunEvent { graph_run: Some(MightyGraphRun { status: Some("completed".into()), ..run }), ..RunEvent::new("s", "graph_run") };
        state = mighty_run::apply::apply(&state, &ended, now);
        let end = due(&before, &runs(&state));
        assert_eq!(end.iter().map(|d| d.1.as_str()).collect::<Vec<_>>(), vec!["end"], "{provider}");
    }
}

/// MC-149: where git checks text out with CRLF (Windows' usual setting), a restored file has it too, and an unchanged one is no change.
#[tokio::test]
async fn a_file_is_put_back_with_its_repositorys_line_endings() {
    let (base, folder) = repository("crlf").await;
    git(&base, &folder, &["config", "core.autocrlf", "true"]).await;
    std::fs::write(folder.join("a.txt"), "one\r\ntwo\r\n").unwrap();
    let snapshots = Snapshots::new(base.join("snapshots"), Git::new(processes(), hooks(&base)));
    let (repository, kept) = snapshots.snapshot(&folder).await.unwrap();
    let head = git(&base, &folder, &["rev-parse", "HEAD^{tree}"]).await;
    assert!(snapshots.changes(&repository, head.trim(), &kept).await.unwrap().0.is_empty(), "only the endings differ from the commit");
    std::fs::write(folder.join("a.txt"), "an improvement\r\n").unwrap();
    snapshots.restore(&folder, &kept).await.unwrap();
    assert_eq!(std::fs::read(folder.join("a.txt")).unwrap(), b"one\r\ntwo\r\n");
    let _ = std::fs::remove_dir_all(&base);
}

/// MC-137: a loop's improvement that did not hold is taken back: edits, new files, deletions and renames go, in the loop's own worktree
/// only; ignored files, the branch and the repository's other checkout stay, and the tree taken back can itself be put back.
#[tokio::test]
async fn a_worktree_is_put_back_as_a_snapshot_had_it() {
    let (base, main) = repository("restore").await;
    let work = base.join("work");
    git(&base, &main, &["worktree", "add", "-q", "-b", "loop", work.to_str().unwrap()]).await;
    let snapshots = Snapshots::new(base.join("snapshots"), Git::new(processes(), hooks(&base)));
    std::fs::write(work.join("a.txt"), "the goal's work\n").unwrap();
    std::fs::write(work.join("new.txt"), "made for the goal\n").unwrap();
    let (_, kept) = snapshots.snapshot(&work).await.unwrap();
    let head = git(&base, &work, &["rev-parse", "HEAD"]).await;

    std::fs::write(work.join("a.txt"), "an improvement\n").unwrap();
    std::fs::remove_file(work.join("new.txt")).unwrap();
    std::fs::rename(work.join("old.txt"), work.join("moved.txt")).unwrap();
    std::fs::create_dir_all(work.join("deep/er")).unwrap();
    std::fs::write(work.join("deep/er/b c.txt"), "new\n").unwrap();
    std::fs::write(work.join("build.log"), "ignored\n").unwrap();
    let (_, improved) = snapshots.snapshot(&work).await.unwrap();

    assert_eq!(snapshots.restore(&work, &kept).await.unwrap(), improved);
    assert_eq!(std::fs::read_to_string(work.join("a.txt")).unwrap(), "the goal's work\n");
    assert_eq!(std::fs::read_to_string(work.join("new.txt")).unwrap(), "made for the goal\n");
    assert!(work.join("old.txt").is_file() && !work.join("moved.txt").exists() && !work.join("deep").exists());
    assert!(work.join("build.log").is_file(), "ignored files are not the loop's");
    assert_eq!(git(&base, &work, &["rev-parse", "HEAD"]).await, head);
    assert_eq!(std::fs::read_to_string(main.join("a.txt")).unwrap(), "one\ntwo\n", "the person's checkout is untouched");
    assert_eq!(snapshots.restore(&work, &kept).await.unwrap(), kept, "nothing to do");

    let diff = snapshots.diff_from_commit(&work, head.trim(), &kept).await.unwrap();
    assert!(diff.contains("+the goal's work") && diff.contains("new.txt") && !diff.contains("moved.txt"), "{diff}");

    snapshots.restore(&work, &improved).await.unwrap();
    assert_eq!(std::fs::read_to_string(work.join("deep/er/b c.txt")).unwrap(), "new\n", "what was taken back can be had again");
    assert!(snapshots.restore(&work, "HEAD").await.is_err(), "only a snapshot's name");

    #[cfg(unix)]
    {
        // A folder swapped for a link out of the worktree: what is behind it is never removed or written.
        let outside = base.join("outside");
        std::fs::create_dir_all(outside.join("er")).unwrap();
        std::fs::write(outside.join("er/b c.txt"), "the person's\n").unwrap();
        std::fs::remove_dir_all(work.join("deep")).unwrap();
        std::os::unix::fs::symlink(&outside, work.join("deep")).unwrap();
        let _ = snapshots.restore(&work, &improved).await;
        assert_eq!(std::fs::read_to_string(outside.join("er/b c.txt")).unwrap(), "the person's\n");
    }
    let _ = std::fs::remove_dir_all(&base);
}

/// MC-139: commits made after a position are taken back with the branch, the files left as they are, and a folder that went to another
/// branch is refused; a snapshot written out elsewhere is whole and never over what is there.
#[tokio::test]
async fn commits_are_taken_back_and_a_snapshot_is_written_out() {
    let (base, main) = repository("rewind").await;
    let work = base.join("work");
    git(&base, &main, &["worktree", "add", "-q", "-b", "loop", work.to_str().unwrap()]).await;
    let snapshots = Snapshots::new(base.join("snapshots"), Git::new(processes(), hooks(&base)));
    let main_head = git(&base, &main, &["rev-parse", "HEAD"]).await;
    std::fs::write(work.join("a.txt"), "the goal's work\n").unwrap();
    std::fs::write(work.join("new.txt"), "made for the goal\n").unwrap();
    let (_, kept) = snapshots.snapshot(&work).await.unwrap();
    let (head, branch) = snapshots.position(&work).await.unwrap();
    assert_eq!(branch, "refs/heads/loop");

    std::fs::write(work.join("a.txt"), "an improvement\n").unwrap();
    git(&base, &work, &["add", "-A"]).await;
    git(&base, &work, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-m", "improve"]).await;
    assert_ne!(snapshots.position(&work).await.unwrap().0, head);
    snapshots.restore(&work, &kept).await.unwrap();
    snapshots.rewind(&work, &head, &branch).await.unwrap();
    assert_eq!(snapshots.position(&work).await, Some((head.clone(), branch.clone())));
    assert_eq!(std::fs::read_to_string(work.join("a.txt")).unwrap(), "the goal's work\n");
    assert_eq!(snapshots.snapshot(&work).await.unwrap().1, kept, "the files stay what passed");
    assert_eq!(git(&base, &main, &["rev-parse", "HEAD"]).await, main_head, "the person's branch is untouched");
    snapshots.rewind(&work, &head, &branch).await.unwrap();

    let copy = base.join("judge/copy");
    snapshots.export(&work, &kept, &copy).await.unwrap();
    assert_eq!(std::fs::read_to_string(copy.join("new.txt")).unwrap(), "made for the goal\n");
    assert!(copy.join("old.txt").is_file() && !copy.join(".git").exists());
    assert!(snapshots.export(&work, &kept, &copy).await.is_err(), "not over what is there");
    std::fs::write(copy.join("a.txt"), "written by a judge\n").unwrap();
    assert_eq!(std::fs::read_to_string(work.join("a.txt")).unwrap(), "the goal's work\n");

    // A merge left half-way goes too: what is put back is not taken for the merge's result.
    git(&base, &main, &["checkout", "-q", "-b", "other"]).await;
    std::fs::write(main.join("a.txt"), "theirs\n").unwrap();
    git(&base, &main, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-am", "theirs"]).await;
    git(&base, &work, &["-c", "user.name=t", "-c", "user.email=t@t", "stash", "-q", "-u"]).await;
    git(&base, &work, &["-c", "user.name=t", "-c", "user.email=t@t", "merge", "--no-commit", "--no-ff", "other"]).await;
    assert!(snapshots.in_progress(&work).await);
    snapshots.restore(&work, &kept).await.unwrap();
    snapshots.rewind(&work, &head, &branch).await.unwrap();
    assert!(!snapshots.in_progress(&work).await && snapshots.snapshot(&work).await.unwrap().1 == kept);

    git(&base, &work, &["checkout", "-q", "-b", "elsewhere"]).await;
    assert!(snapshots.rewind(&work, &head, &branch).await.is_err(), "another branch is not the loop's to move");
    git(&base, &work, &["checkout", "-q", "--detach"]).await;
    assert!(snapshots.position(&work).await.is_none() && snapshots.rewind(&work, &head, &branch).await.is_err());
    assert!(snapshots.rewind(&work, "HEAD", &branch).await.is_err());
    let _ = std::fs::remove_dir_all(&base);
}

/// MC-139: an improvement that changed the ignore rules: what the snapshot's rules ignore stays (a copied `.env`), what it only ignored
/// itself goes, and a lock a crash left is no obstacle.
#[tokio::test]
async fn a_changed_ignore_file_neither_removes_nor_leaves_what_it_should_not() {
    let (base, main) = repository("ignores").await;
    let work = base.join("work");
    git(&base, &main, &["worktree", "add", "-q", "-b", "loop", work.to_str().unwrap()]).await;
    let snapshots = Snapshots::new(base.join("snapshots"), Git::new(processes(), hooks(&base)));
    std::fs::write(work.join(".gitignore"), "*.log\n.env\n").unwrap();
    std::fs::write(work.join(".env"), "the person's\n").unwrap();
    let (repository, kept) = snapshots.snapshot(&work).await.unwrap();

    std::fs::write(work.join(".gitignore"), "*.log\nout/\n").unwrap();
    std::fs::create_dir_all(work.join("out")).unwrap();
    std::fs::write(work.join("out/x"), "made\n").unwrap();
    std::fs::create_dir_all(work.join("sub")).unwrap();
    std::fs::write(work.join("sub/.gitignore"), "*\n").unwrap();
    std::fs::write(work.join("sub/y"), "made\n").unwrap();
    std::fs::write(repository.store.join("restore-index.lock"), "").unwrap();
    snapshots.restore(&work, &kept).await.unwrap();
    assert_eq!(std::fs::read_to_string(work.join(".env")).unwrap(), "the person's\n");
    assert_eq!(std::fs::read_to_string(work.join(".gitignore")).unwrap(), "*.log\n.env\n");
    assert!(!work.join("out/x").exists());
    assert_eq!(snapshots.snapshot(&work).await.unwrap().1, kept);
    let _ = std::fs::remove_dir_all(&base);
}

/// MC-148: each worktree has its own index in the store: a committed file git ignores that the main folder deleted is still in the
/// other worktree's snapshots, put back there, and in what is written out for a judge.
#[tokio::test]
async fn one_worktrees_snapshot_does_not_lose_anothers_files() {
    let (base, main) = repository("shared").await;
    std::fs::write(main.join("kept.log"), "kept\n").unwrap();
    git(&base, &main, &["add", "-f", "kept.log"]).await;
    git(&base, &main, &["commit", "-q", "-m", "kept"]).await;
    let work = base.join("work");
    git(&base, &main, &["worktree", "add", "-q", "-b", "loop", work.to_str().unwrap()]).await;
    let snapshots = Snapshots::new(base.join("snapshots"), Git::new(processes(), hooks(&base)));
    std::fs::remove_file(main.join("kept.log")).unwrap();
    snapshots.snapshot(&main).await.unwrap();

    let (_, kept) = snapshots.snapshot(&work).await.unwrap();
    let head = git(&base, &work, &["rev-parse", "HEAD"]).await;
    let diff = snapshots.diff_from_commit(&work, head.trim(), &kept).await.unwrap();
    assert!(!diff.contains("kept.log"), "{diff}");
    std::fs::write(work.join("kept.log"), "an improvement\n").unwrap();
    assert_ne!(snapshots.snapshot(&work).await.unwrap().1, kept);
    snapshots.restore(&work, &kept).await.unwrap();
    assert_eq!(std::fs::read_to_string(work.join("kept.log")).unwrap(), "kept\n");
    let copy = base.join("copy");
    snapshots.export(&work, &kept, &copy).await.unwrap();
    assert!(copy.join("kept.log").is_file());
    let _ = std::fs::remove_dir_all(&base);
}

/// MC-544: the panes whose folder is snapshotted: a pane here, in its own folder or else its workspace's. A mirrored pane, another
/// computer's workspace and an SSH one have their files elsewhere, and a path that is not a full one names no folder.
#[test]
fn only_a_folder_on_this_computer_is_snapshotted() {
    use mighty_core::model::{AppSnapshot, MirrorReference, RemoteWorkspaceReference, RunSession, SshWorkspaceRef, Workspace};
    use mighty_run::checkpoints::folder_of;
    let here = std::env::temp_dir();
    let (shared, own) = (here.join("shared"), here.join("own"));
    let text = |path: &Path| Some(path.to_string_lossy().into_owned());
    let workspace = Workspace { id: Some("w".into()), path: text(&shared), ..Workspace::default() };
    let pane = RunSession { id: Some("s".into()), workspace_id: Some("w".into()), ..RunSession::default() };
    let folder = |workspace: &Workspace, pane: &RunSession| {
        let state = AppSnapshot {
            workspaces: Some(vec![workspace.clone()]),
            sessions: Some(vec![Arc::new(pane.clone())]),
            ..AppSnapshot::default()
        };
        folder_of(&state, "s")
    };
    assert_eq!(folder(&workspace, &pane), Some(shared.clone()));
    let in_worktree = RunSession { working_folder: text(&own), ..pane.clone() };
    assert_eq!(folder(&workspace, &in_worktree), Some(own), "its own folder first");
    assert_eq!(folder(&workspace, &RunSession { working_folder: Some(String::new()), ..pane.clone() }), Some(shared));

    let mirrored = RunSession {
        mirror: Some(MirrorReference {
            connection_id: "connection".into(),
            host_session_id: "there".into(),
            host_workspace_id: "workspace".into(),
            host_name: "other".into(),
        }),
        ..in_worktree.clone()
    };
    assert_eq!(folder(&workspace, &mirrored), None, "a mirrored pane");
    let remote = Workspace {
        remote: Some(RemoteWorkspaceReference {
            connection_id: Some("connection".into()),
            workspace_id: Some("workspace".into()),
            host_name: Some("other".into()),
            version: 2,
            mirror: false,
        }),
        ..workspace.clone()
    };
    assert_eq!(folder(&remote, &in_worktree), None, "another computer's workspace");
    let ssh = Workspace {
        ssh: Some(SshWorkspaceRef { machine: "0123456789abcdef0123456789abcdef".into(), dir: "/srv/app".into(), host: "devbox".into() }),
        ..workspace.clone()
    };
    assert_eq!(folder(&ssh, &in_worktree), None, "an SSH workspace");
    assert_eq!(folder(&workspace, &RunSession { working_folder: Some("relative".into()), ..pane.clone() }), None, "not a full path");
    assert_eq!(folder(&Workspace { path: None, ..workspace }, &pane), None, "no folder at all");
}

/// MC-544: what is asked with a name that is no snapshot's or no branch's touches nothing, and neither does a rewind on another branch.
#[tokio::test]
async fn a_name_that_is_no_snapshots_reads_and_moves_nothing() {
    let (base, folder) = repository("names").await;
    let snapshots = Snapshots::new(base.join("snapshots"), Git::new(processes(), hooks(&base)));
    let (_, kept) = snapshots.snapshot(&folder).await.unwrap();
    let (head, branch) = snapshots.position(&folder).await.unwrap();
    std::fs::write(folder.join("a.txt"), "the person's\n").unwrap();
    let (_, now) = snapshots.snapshot(&folder).await.unwrap();
    assert_eq!(snapshots.restore(&folder, "HEAD").await, Err("not a snapshot".into()));
    assert_eq!(std::fs::read_to_string(folder.join("a.txt")).unwrap(), "the person's\n", "the files stay as they are");
    assert_eq!(snapshots.file_diff(&folder, "HEAD", &now, "a.txt", None).await, None);
    assert_eq!(snapshots.file_diff(&folder, &kept, "HEAD", "a.txt", None).await, None);
    assert_eq!(snapshots.file_diff(&folder, &kept, &now, "", None).await, None, "no path is not every file");
    assert!(snapshots.export(&folder, "HEAD", &base.join("copy")).await.is_err() && !base.join("copy").exists());
    let theirs = base.join("theirs");
    std::fs::create_dir_all(&theirs).unwrap();
    assert!(snapshots.export(&folder, &kept, &theirs).await.is_err(), "a folder that is there is somebody's, though nothing clashes");
    assert_eq!(std::fs::read_dir(&theirs).unwrap().count(), 0);

    git(&base, &folder, &["checkout", "-q", "-b", "elsewhere"]).await;
    git(&base, &folder, &["commit", "-q", "-am", "the person's"]).await;
    let position = snapshots.position(&folder).await.unwrap();
    assert!(snapshots.rewind(&folder, &head, &branch).await.is_err());
    assert_eq!(snapshots.position(&folder).await, Some(position.clone()), "the other branch keeps its commit");
    assert_eq!(snapshots.rewind(&folder, "HEAD", &position.1).await, Err("not a position".into()));
    assert_eq!(snapshots.rewind(&folder, &head, "elsewhere").await, Err("not a position".into()), "a branch by its full name only");
    let _ = std::fs::remove_dir_all(&base);
}

/// MC-544: what a crash left in the store ends no snapshots for good: a lock on the index is no obstacle, and an index git cannot
/// read costs one snapshot, after which it is made anew.
#[tokio::test]
async fn a_store_a_crash_left_damaged_is_used_again() {
    let (base, folder) = repository("damaged").await;
    let snapshots = Snapshots::new(base.join("snapshots"), Git::new(processes(), hooks(&base)));
    let (repository, kept) = snapshots.snapshot(&folder).await.unwrap();
    std::fs::write(repository.own_index.with_extension("lock"), "").unwrap();
    assert_eq!(snapshots.snapshot(&folder).await.map(|(_, tree)| tree), Some(kept.clone()), "over a leftover lock");
    std::fs::write(&repository.own_index, "this is not an index that git can read\n").unwrap();
    assert_eq!(snapshots.snapshot(&folder).await, None, "git cannot read it");
    assert_eq!(snapshots.snapshot(&folder).await.map(|(_, tree)| tree), Some(kept), "made anew");
    let _ = std::fs::remove_dir_all(&base);
}

/// MC-544: a checkpoint names at most 200 files and counts the rest.
#[tokio::test]
async fn a_checkpoint_names_two_hundred_files_and_counts_the_rest() {
    use mighty_core::graph::MAXIMUM_CHECKPOINT_FILES;
    let (base, folder) = repository("many").await;
    let snapshots = Snapshots::new(base.join("snapshots"), Git::new(processes(), hooks(&base)));
    let (repository, start) = snapshots.snapshot(&folder).await.unwrap();
    for n in 0..MAXIMUM_CHECKPOINT_FILES + 3 {
        std::fs::write(folder.join(format!("made-{n:03}.txt")), format!("{n}\n")).unwrap();
    }
    let (_, end) = snapshots.snapshot(&folder).await.unwrap();
    let (files, more) = snapshots.changes(&repository, &start, &end).await.unwrap();
    assert_eq!((files.len(), more), (MAXIMUM_CHECKPOINT_FILES, 3));
    let _ = std::fs::remove_dir_all(&base);
}

/// MC-544: a request whose earlier snapshots an earlier launch took is measured from the tree its runs already hold, and the worker
/// keeps the checkpoints of the newest 32 runs only.
#[tokio::test(flavor = "multi_thread")]
async fn the_worker_starts_from_the_tree_a_run_holds_and_forgets_the_oldest_runs() {
    let (base, folder) = repository("held").await;
    let snapshots = Snapshots::new(base.join("snapshots"), Git::new(processes(), hooks(&base)));
    let (_, held) = snapshots.snapshot(&folder).await.unwrap();
    std::fs::write(folder.join("a.txt"), "changed while the app was closed\n").unwrap();
    let (events, mut sent) = tokio::sync::mpsc::unbounded_channel();
    let checkpoints = Checkpoints::start(snapshots, Arc::new(move |event| events.send(event).unwrap()));
    let job = |run: &str, kind: &str, base: Option<String>| Job {
        session_id: "pane".into(),
        run_id: run.into(),
        folder: folder.clone(),
        kind: kind.into(),
        label: None,
        step_key: None,
        base,
    };
    let mut next = async || {
        let event = tokio::time::timeout(std::time::Duration::from_secs(60), sent.recv()).await.expect("no checkpoint").unwrap();
        event.graph_run.unwrap()
    };
    checkpoints.ask(job("earlier", "end", Some(held.clone())));
    let earlier = next().await;
    assert_eq!(earlier.checkpoints()[0].base, Some(held), "measured from what the run held");
    assert_eq!(earlier.checkpoints()[0].files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["a.txt"]);

    // With the 33rd of these the first is forgotten (`earlier` went one before); the second is still held.
    for n in 0..33 {
        checkpoints.ask(job(&format!("run-{n}"), "start", None));
        assert_eq!(next().await.id(), format!("run-{n}"));
    }
    std::fs::write(folder.join("a.txt"), "a step\n").unwrap();
    let kinds = |run: &mighty_core::graph::MightyGraphRun| run.checkpoints().iter().map(|c| c.kind.clone()).collect::<Vec<_>>();
    checkpoints.ask(job("run-1", "step", None));
    assert_eq!(kinds(&next().await), ["start", "step"], "a held run's earlier checkpoints are sent again");
    checkpoints.ask(job("run-0", "step", None));
    assert_eq!(kinds(&next().await), ["step"], "a forgotten run's are not");
    let _ = std::fs::remove_dir_all(&base);
}

/// MC-544: once the worker is gone (its runtime ended) no run waits for a last snapshot that will never be taken.
#[test]
fn a_run_is_not_ending_when_nobody_takes_its_snapshot() {
    let base = std::env::temp_dir().join(format!("mc-checkpoints-gone-{}", mighty_core::wire::new_id()));
    let snapshots = Snapshots::new(base.join("snapshots"), Git::new(processes(), hooks(&base)));
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    let checkpoints = runtime.block_on(async { Checkpoints::start(snapshots, Arc::new(|_| {})) });
    drop(runtime);
    checkpoints.ask(Job {
        session_id: "pane".into(),
        run_id: "run".into(),
        folder: base,
        kind: "end".into(),
        label: None,
        step_key: None,
        base: None,
    });
    assert!(!checkpoints.ending("run"));
}
