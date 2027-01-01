//! MC-590: a finished child goes without a human's confirmation only when it loses nothing — by the parent's discard tool, and after a
//! merge that left nothing in its worktree. Each case that keeps the child has its check here: unmerged work is never removed.

mod support;

use std::path::Path;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use mighty_delegation::app::{DelegationWindow, MergedCleanup};
use mighty_delegation::app_host;
use mighty_delegation::cards::{FinishedDiscardHold, FinishedDiscardOutcome};
use mighty_delegation::coordinator::{Coordinator, not_your_child_message};
use mighty_delegation::git::cleanup::{self, ChildCleanupHold, ChildDiscardOutcome, CleanupStop};
use mighty_delegation::git::worktree::report_file_in;
use mighty_delegation::host::{DelegationChildPane, DelegationPaneActivity, DelegationPaneState};
use mighty_delegation::model::{ChildRecord, ChildState, DeliveryLane, DeliveryReceipt, DeliveryRoute, FollowUp};
use mighty_delegation::request::{DelegationCaller, DelegationDiscarded, DelegationReasonCode as Code, DelegationResponse};
use mighty_delegation::store::{DelegationFile, DelegationFileStore};
use support::host::{self, Gate, TestHost, caller, record, record_of, request};
use support::lane;
use support::launch::{DelegationLaunch, PARENT, awaited};
use support::place::{DelegationPlace, remove_folder};

struct Fixture {
    place: DelegationPlace,
    host: Arc<TestHost>,
    coordinator: Coordinator,
}

fn pane(id: &str, folder: &str, activity: DelegationPaneActivity) -> DelegationPaneState {
    DelegationPaneState {
        session_id: id.into(),
        permission_mode: "auto".into(),
        folder: folder.into(),
        kind: "claude".into(),
        provider: "claude".into(),
        parent_session_id: (id != "parent").then(|| "parent".to_string()),
        run_id: Some(format!("run-{id}")),
        activity,
    }
}

/// A coordinator over `children`, each with an idle pane, and the running pane "parent" in the repository.
fn over(place: DelegationPlace, children: Vec<ChildRecord>, follow_ups: Vec<FollowUp>) -> Fixture {
    let host = TestHost::new(Some(place.profile().into()), "run");
    host.set(pane("parent", &place.repo(), DelegationPaneActivity::Running));
    for child in &children {
        host.set(pane(&child.id, &child.worktree_path, DelegationPaneActivity::Idle));
    }
    let store = || DelegationFileStore::with_attempts(place.profile(), 2);
    store().save(&DelegationFile::of(children, vec![], follow_ups, vec![], vec![])).unwrap();
    let coordinator = host::coordinator(store(), host.clone(), host::maker(&place, 50_000_000_000), || true).unwrap();
    Fixture { place, host, coordinator }
}

impl Fixture {
    async fn call_as(&self, who: DelegationCaller, tool: &str, arguments: &[(&str, &str)]) -> DelegationResponse {
        self.coordinator.handle_call(request(tool, arguments), who).await
    }

    async fn discard(&self, id: &str) -> DelegationResponse {
        self.call_as(caller("parent", "claude", "claude", true), "discard", &[("child", id)]).await
    }

    fn state(&self, id: &str) -> ChildState {
        self.coordinator.file().child(id).unwrap().state
    }

    /// The discard is refused with `code` and changes nothing: not a ref, a worktree, a file or a record.
    async fn refuses(&self, id: &str, code: Code) {
        let told = || self.host.calls().iter().filter(|call| **call == format!("toolDiscarded {id}")).count();
        let (disk, file, before) = (self.place.disk().await, self.coordinator.file(), told());
        assert_eq!(self.discard(id).await.refused, Some(code), "{id}");
        assert!(self.place.disk().await == disk && self.coordinator.file() == file, "{id}: nothing changed");
        assert!(self.host.stops().is_empty(), "{id}: no run was stopped");
        assert!(told() == before, "{id}: its pane stays");
    }
}

/// A child that committed nothing and reported: a look into something.
async fn research(place: &DelegationPlace, id: &str) -> ChildRecord {
    let child = place.child(id, Some(&place.repo())).await;
    std::fs::write(report_file_in(&child.worktree_path), format!("# Report of {id}\nFound it.\n")).unwrap();
    record_of(&child.reported(&child.base_commit))
}

async fn place() -> DelegationPlace {
    let place = DelegationPlace::new();
    place.repository_default().await;
    place
}

#[tokio::test]
async fn a_child_with_nothing_to_lose_is_discarded_and_its_report_stays_readable() {
    let _lane = lane::enter().await;
    let place = place().await;
    let look = research(&place, "look").await;
    let (built, head) = place.reported_child("built", &[], Some(&place.repo())).await;
    // A shared dependency directory goes by its link only, what it points to stays.
    let outside = place.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(Path::new(&outside).join("keep.txt"), "keep").unwrap();
    std::fs::write(Path::new(&place.repo()).join(".git").join("info").join("exclude"), ".mighty-delegation/\nmodules\n").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, Path::new(&look.worktree_path).join("modules")).unwrap();
    let f = over(place, vec![look.clone(), record_of(&built)], vec![]);

    let gone = |id: &str| DelegationResponse {
        discarded: Some(DelegationDiscarded { child: id.into(), parent_branch: "main".into() }),
        ..DelegationResponse::default()
    };
    assert_eq!(f.discard("look").await, gone("look"));
    assert!(!Path::new(&look.worktree_path).exists() && f.state("look") == ChildState::Discarded);
    assert!(Path::new(&outside).join("keep.txt").exists(), "what a link points to is never removed");
    assert_eq!(f.place.mighty_branches().await, "refs/heads/mighty/built", "only its own branch went");
    assert!(f.host.calls().contains(&"toolDiscarded look".to_string()), "the app closes its pane");

    // Merged by the human's own git: the child is reported still, and its head is in the parent's branch.
    f.refuses("built", Code::DiscardHumanOnly).await;
    f.place.fixture_git(&["merge", "-q", "--no-ff", "-m", "by hand", &head]).await;
    assert_eq!(f.discard("built").await, gone("built"));
    assert!(f.place.only_the_repository_is_listed().await && f.place.mighty_branches().await.is_empty());

    for (id, words) in [("look", "Found it."), ("built", "Done.")] {
        let status = f.call_as(caller("parent", "claude", "claude", true), "child_status", &[("child", id)]).await.status.unwrap();
        assert!(status.state == ChildState::Discarded && status.report.is_some_and(|report| report.contains(words)), "{id}");
    }
    f.refuses("look", Code::ChildClosed).await;
}

#[tokio::test]
async fn a_child_with_work_its_parent_does_not_have_is_kept() {
    let _lane = lane::enter().await;
    let place = place().await;
    let repo = place.repo();
    let unmerged = record_of(&place.reported_child("unmerged", &[], Some(&repo)).await.0);
    let edited = research(&place, "edited").await;
    std::fs::write(Path::new(&edited.worktree_path).join("file-0.txt"), "edited\n").unwrap();
    let staged = research(&place, "staged").await;
    std::fs::write(Path::new(&staged.worktree_path).join("new.txt"), "new\n").unwrap();
    place.git_in(&staged.worktree_path, &["add", "new.txt"]).await;
    let untracked = research(&place, "untracked").await;
    std::fs::write(Path::new(&untracked.worktree_path).join("notes.txt"), "notes\n").unwrap();
    let nested = research(&place, "nested").await;
    // Ignored, so only the worktree list tells of it.
    std::fs::write(Path::new(&repo).join(".git").join("info").join("exclude"), ".mighty-delegation/\ninner\n").unwrap();
    let inner = Path::new(&nested.worktree_path).join("inner").to_string_lossy().into_owned();
    place.fixture_git(&["worktree", "add", "-q", "-b", "side", &inner, "main"]).await;
    let elsewhere = research(&place, "elsewhere").await;
    place.git_in(&elsewhere.worktree_path, &["checkout", "-q", "-b", "other"]).await;
    let detached = research(&place, "detached").await;
    place.git_in(&detached.worktree_path, &["checkout", "-q", "--detach"]).await;
    place.commit(&detached.worktree_path, "loose.txt", "loose\n").await;
    // Merged, and one more commit since.
    let (went_on, head) = place.reported_child("went-on", &[], Some(&repo)).await;
    place.fixture_git(&["merge", "-q", "--ff-only", &head]).await;
    place.commit(&went_on.worktree_path, "more.txt", "more\n").await;
    let went_on = ChildRecord { state: ChildState::Merged, ..record_of(&went_on) };
    let f = over(place, vec![unmerged, edited, staged, untracked, nested, elsewhere, detached, went_on], vec![]);
    for (id, code) in [
        ("unmerged", Code::DiscardHumanOnly),
        ("edited", Code::TrackedChanges),
        ("staged", Code::TrackedChanges),
        ("untracked", Code::DiscardHumanOnly),
        ("nested", Code::DiscardHumanOnly),
        ("elsewhere", Code::HeadMoved),
        ("detached", Code::HeadMoved),
        ("went-on", Code::DiscardHumanOnly),
    ] {
        f.refuses(id, code).await;
    }
}

#[tokio::test]
async fn a_child_that_is_not_finished_is_kept() {
    let _lane = lane::enter().await;
    let place = place().await;
    let mut children = vec![];
    for (id, state) in [
        ("creating", ChildState::Creating),
        ("running", ChildState::Running),
        ("waiting", ChildState::Waiting),
        ("ended", ChildState::Ended),
        ("interrupted", ChildState::Interrupted),
        ("failed", ChildState::Failed),
        ("closed", ChildState::Closed),
        ("busy", ChildState::Reported),
        ("ending", ChildState::Reported),
        ("held", ChildState::Reported),
        ("handed", ChildState::Reported),
    ] {
        children.push(ChildRecord { state, ..research(&place, id).await });
    }
    let handed = FollowUp::new("f2", "handed", "Go on.", DeliveryLane::Delivered).with_receipt(DeliveryReceipt::new(
        "2026-12-31T00:00:00Z",
        DeliveryRoute::Queue,
        "",
    ));
    let f = over(place, children, vec![FollowUp::new("f1", "held", "Go on.", DeliveryLane::Held), handed]);
    f.host.set(pane("busy", &f.coordinator.file().child("busy").unwrap().worktree_path, DelegationPaneActivity::Running));
    f.coordinator.ending_runs().begin("ending");
    for id in ["creating", "running", "waiting", "ended", "interrupted", "busy", "ending", "held", "handed"] {
        f.refuses(id, Code::NotReported).await;
    }
    for id in ["failed", "closed"] {
        f.refuses(id, Code::ChildClosed).await;
    }
}

#[tokio::test]
async fn only_the_childs_own_parent_with_the_merge_tools_permission_discards_it() {
    let _lane = lane::enter().await;
    let place = place().await;
    let mine = research(&place, "mine").await;
    let human = ChildRecord { started_by_human: Some(true), ..research(&place, "human").await };
    let f = over(place, vec![mine, human, record("theirs", ChildState::Reported, "other")], vec![]);
    f.refuses("human", Code::HumanStarted).await;
    let disk = f.place.disk().await;
    for id in ["theirs", "nobody"] {
        assert_eq!(f.discard(id).await, DelegationResponse::failure(not_your_child_message(id)));
    }
    let codex = |mode: &str| DelegationCaller { permission_mode: mode.into(), ..caller("parent", "claude", "codex", true) };
    assert_eq!(f.call_as(codex("acceptEdits"), "discard", &[("child", "mine")]).await.refused, Some(Code::MergeHumanOnly));
    assert_eq!(
        f.call_as(caller("parent", "claude", "claude", true), "discard", &[("child", "mine"), ("force", "true")]).await.error.as_deref(),
        Some("discard takes exactly these string arguments: child.")
    );
    assert!(f.place.disk().await == disk && f.state("mine") == ChildState::Reported, "nothing changed");
    assert!(f.call_as(codex("fullAccess"), "discard", &[("child", "mine")]).await.discarded.is_some(), "as the merge tool allows it");
}

#[tokio::test]
async fn a_discard_git_cannot_answer_for_is_refused() {
    let _lane = lane::enter().await;
    let place = place().await;
    let repo = place.repo();
    let gone = research(&place, "gone").await;
    remove_folder(Path::new(&gone.worktree_path));
    let broken = research(&place, "broken").await;
    std::fs::write(Path::new(&repo).join(".git").join("worktrees").join("broken").join("index"), "no index").unwrap();
    let fine = research(&place, "fine").await;
    let f = over(place, vec![gone, broken, fine], vec![]);
    f.refuses("gone", Code::WorktreeMissing).await;
    f.refuses("broken", Code::GitTimedOut).await;
    let lock = Path::new(&repo).join(".git/worktrees/fine/index.lock");
    std::fs::write(&lock, "").unwrap();
    assert_eq!(f.coordinator.worktree_leftovers("fine").await, None);
    f.refuses("fine", Code::GitTimedOut).await;
    std::fs::remove_file(lock).unwrap();
    // Another line of work is checked out on the parent's side.
    f.place.fixture_git(&["checkout", "-q", "--orphan", "unrelated"]).await;
    f.place.fixture_git(&["commit", "-q", "--allow-empty", "-m", "unrelated"]).await;
    f.refuses("fine", Code::BranchNotCheckedOut).await;
    f.place.fixture_git(&["checkout", "-q", "main"]).await;

    // Without the report's copy on disk, nothing is removed.
    let path = DelegationFileStore::new(f.place.profile()).file_path();
    let aside = path.with_extension("aside");
    std::fs::rename(&path, &aside).unwrap();
    std::fs::create_dir(&path).unwrap();
    let disk = f.place.disk().await;
    assert!(
        f.discard("fine").await.error.is_some_and(|error| error.starts_with("The child is not discarded; its worktree and branch stay"))
    );
    assert!(f.place.disk().await == disk && f.state("fine") == ChildState::Reported);
    std::fs::remove_dir(&path).unwrap();
    std::fs::rename(&aside, &path).unwrap();
    assert!(f.discard("fine").await.discarded.is_some());
}

/// Between the first look and the removal the child starts a run, or gets a follow-up: the last look keeps it.
#[tokio::test]
async fn a_child_that_goes_on_while_it_is_checked_is_kept() {
    let _lane = lane::enter().await;
    let place = place().await;
    let (starts, told) = (research(&place, "starts").await, research(&place, "told").await);
    let f = over(place, vec![starts, told], vec![]);
    for id in ["starts", "told"] {
        let looks = Arc::new(AtomicUsize::new(0));
        let (coordinator, seen) = (f.coordinator.clone(), looks.clone());
        f.host.set_state_gate(Some(move |asked: String| -> mighty_platform::BoxFuture<'static, ()> {
            let (coordinator, seen) = (coordinator.clone(), seen.clone());
            Box::pin(async move {
                // The second look at the child itself is the last before git removes anything.
                if asked == id && seen.fetch_add(1, Ordering::SeqCst) == 1 {
                    if id == "starts" {
                        coordinator.child_run_started(id, "r2").await;
                    } else {
                        let follow_up = request("follow_up", &[("child", id), ("text", "One more thing.")]);
                        coordinator.handle_call(follow_up, caller("parent", "claude", "claude", true)).await;
                    }
                }
            })
        }));
        let disk = f.place.disk().await;
        assert_eq!(f.discard(id).await.refused, Some(Code::NotReported), "{id}");
        assert!(looks.load(Ordering::SeqCst) >= 2 && f.place.disk().await == disk, "{id}: nothing was removed");
    }
    assert_eq!(f.state("starts"), ChildState::Running);
}

/// Even after the first look what is new is kept: the last one looks at every rule again, and the removal never forces.
#[tokio::test]
async fn the_removal_itself_keeps_what_is_not_merged() {
    let _lane = lane::enter().await;
    let place = place().await;
    let (git, paths, repo) = (place.git(), place.paths(), place.repo());
    // A person's setting that hides untracked files hides none from it.
    place.fixture_git(&["config", "status.showUntrackedFiles", "no"]).await;
    let (noted, committed) = (research(&place, "noted").await, research(&place, "committed").await);
    let mut seen = vec![];
    for child in [&noted, &committed] {
        seen.push(cleanup::check_finished(&git, &paths, &child.git(), "main", &repo).await.unwrap());
    }
    let held = |hold| Err(CleanupStop::Held(hold));
    std::fs::write(Path::new(&noted.worktree_path).join("notes.txt"), "notes\n").unwrap();
    let head = place.commit(&committed.worktree_path, "late.txt", "late\n").await;
    let disk = place.disk().await;
    let again = async |child: &ChildRecord, seen| cleanup::check_again(&git, &paths, &child.git(), "main", &repo, seen).await;
    assert_eq!(again(&noted, &seen[0]).await, held(ChildCleanupHold::UntrackedFiles));
    assert_eq!(again(&committed, &seen[1]).await, held(ChildCleanupHold::NotInParent));
    assert!(place.disk().await == disk, "refused with nothing changed, the worktree too (MC-607)");
    assert_eq!(place.fixture_git(&["rev-parse", "refs/heads/mighty/committed"]).await, head, "the commit stays on its branch");
}

#[tokio::test]
async fn the_merge_tool_tells_the_app_only_of_a_saved_merge() {
    let _lane = lane::enter().await;
    let place = place().await;
    let (one, one_head) = place.reported_child("one", &[], Some(&place.repo())).await;
    let f = over(place, vec![record_of(&one)], vec![]);
    let merge = |head: String| {
        let f = &f;
        async move { f.call_as(caller("parent", "claude", "claude", true), "merge", &[("child", "one"), ("expected_head", &head)]).await }
    };
    let told = || f.host.calls().iter().filter(|call| *call == "toolMerged one").count();
    assert!(merge("a".repeat(40)).await.refused.is_some() && told() == 0, "a refused merge cleans nothing up");
    assert!(merge(one_head).await.merged.is_some() && told() == 1, "a saved merge is told once");
    assert!(f.state("one") == ChildState::Merged && Path::new(&one.worktree_path).exists(), "the tool itself removes nothing");

    let place = self::place().await;
    let (one, one_head) = place.reported_child("one", &[], Some(&place.repo())).await;
    let f = over(place, vec![record_of(&one)], vec![]);
    let path = DelegationFileStore::new(f.place.profile()).file_path();
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    let answer = f.call_as(caller("parent", "claude", "claude", true), "merge", &[("child", "one"), ("expected_head", &one_head)]).await;
    assert!(answer.error.is_some_and(|error| error.starts_with("The child is merged")) && f.state("one") == ChildState::Merged);
    assert!(!f.host.calls().contains(&"toolMerged one".to_string()), "a merge that is not on disk discards nothing");
}

/// The window's part that hears what the tools did.
#[derive(Default)]
struct Heard(Mutex<Vec<String>>);

impl DelegationWindow for Heard {
    fn queued_merge_done(&self, child_id: &str) {
        self.0.lock().unwrap().push(format!("merged {child_id}"));
    }
    fn tool_discarded(&self, child_id: &str) {
        self.0.lock().unwrap().push(format!("discarded {child_id}"));
    }
}

/// The app's half: a tool's merge takes the way a card's queued merge takes, the cleanup closes the pane, and a child that went on since
/// its merge is left alone.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_app_cleans_up_after_the_tools_and_leaves_a_child_that_went_on() {
    Box::pin(async {
        let _lane = lane::enter().await;
        let place = place().await;
        let repo = place.repo();
        let look = research(&place, "look").await;
        let (first, first_head) = place.reported_child("first", &[], Some(&repo)).await;
        place.fixture_git(&["merge", "-q", "--ff-only", &first_head]).await;
        let (second, second_head) = place.reported_child("second", &[], Some(&repo)).await;
        place.fixture_git(&["reset", "-q", "--hard", "HEAD~1"]).await;
        let children = vec![look, record_of(&first), record_of(&second)];
        let folders: Vec<(String, String)> = children.iter().map(|child| (child.id.clone(), child.worktree_path.clone())).collect();
        DelegationFileStore::new(place.profile()).save(&DelegationFile::of(children, vec![], vec![], vec![], vec![])).unwrap();
        let heard = Arc::new(Heard::default());
        let s = DelegationLaunch::start_with(
            Path::new(&place.profile()),
            &Path::new(&place.base()).join("fake"),
            &repo,
            &place.root(),
            place.git(),
            "auto",
            true,
            Duration::from_millis(100),
            heard.clone(),
        )
        .await;
        let panes: Vec<_> = folders
            .iter()
            .map(|(id, folder)| {
                let child = DelegationChildPane {
                    session_id: id.clone(),
                    parent_session_id: PARENT.into(),
                    mode: "auto".into(),
                    folder: folder.clone(),
                    started_by_human: false,
                    provider: "claude".into(),
                };
                Arc::new(app_host::child_session(&child, s.workspace.id(), "Child", None, None))
            })
            .collect();
        s.service
            .update(|state| {
                let mut next = state.clone();
                next.sessions_mut().extend(panes.clone());
                next
            })
            .unwrap();
        let call = |tool: &'static str, arguments: Vec<(&'static str, String)>| {
            let coordinator = s.coordinator();
            async move {
                let arguments: Vec<(&str, &str)> = arguments.iter().map(|(name, value)| (*name, value.as_str())).collect();
                coordinator.handle_call(request(tool, &arguments), caller(PARENT, "claude", "claude", true)).await
            }
        };
        let said = |what: &str| heard.0.lock().unwrap().iter().any(|said| said == what);

        assert!(call("discard", vec![("child", "look".into())]).await.discarded.is_some());
        awaited("the discarded child's pane closed", || said("discarded look").then_some(())).await;
        assert!(s.snapshot().session("look").is_none(), "its pane is closed");

        assert!(call("merge", vec![("child", "first".into()), ("expected_head", first_head)]).await.merged.is_some());
        awaited("the window told of the merge", || said("merged first").then_some(())).await;
        assert!(s.app.merge_holds_all("first").await);
        std::fs::write(Path::new(&repo).join(".git/info/exclude"), "*.csv\n").unwrap();
        let csv = Path::new(&first.worktree_path).join("my-report.csv");
        std::fs::write(&csv, "result\n").unwrap();
        assert_eq!(s.app.child_leftovers("first").await, Some(vec!["my-report.csv".into()]));
        assert_eq!(s.app.clean_up_merged("first").await, MergedCleanup::Kept);
        assert_eq!(std::fs::read_to_string(&csv).unwrap(), "result\n");
        std::fs::remove_file(csv).unwrap();
        assert_eq!(s.app.clean_up_merged("first").await, MergedCleanup::Discarded);
        assert!(s.snapshot().session("first").is_none() && !Path::new(&first.worktree_path).exists());

        assert!(call("merge", vec![("child", "second".into()), ("expected_head", second_head)]).await.merged.is_some());
        let more = place.commit(&second.worktree_path, "more.txt", "more\n").await;
        assert!(!s.app.merge_holds_all("second").await, "no question says its work is merged");
        assert_eq!(s.app.clean_up_merged("second").await, MergedCleanup::Kept);
        assert_eq!(
            s.coordinator().discard_finished("second").await,
            FinishedDiscardOutcome::Kept(FinishedDiscardHold::Rule(ChildCleanupHold::NotInParent))
        );
        assert!(
            s.snapshot().session("second").is_some() && place.fixture_git(&["rev-parse", "refs/heads/mighty/second"]).await == more,
            "its pane, worktree and new commit stay"
        );
        s.dispose().await;
    })
    .await;
}

/// MC-607: a branch pushed once with a commit since is behind nothing but its upstream, which `git branch -d` would compare it with.
/// Merged into its parent it goes whole, its settings too, and what the remote has stays.
#[tokio::test]
async fn a_merged_branch_with_an_upstream_that_is_behind_goes_whole() {
    let _lane = lane::enter().await;
    let place = place().await;
    let remote = place.join("remote.git");
    place.fixture_git(&["init", "-q", "--bare", &remote]).await;
    place.fixture_git(&["remote", "add", "origin", &remote]).await;
    let child = place.child("pushed", Some(&place.repo())).await;
    let pushed = place.commit(&child.worktree_path, "one.txt", "one\n").await;
    place.git_in(&child.worktree_path, &["push", "-q", "-u", "origin", "HEAD"]).await;
    let head = place.commit(&child.worktree_path, "two.txt", "two\n").await;
    std::fs::write(report_file_in(&child.worktree_path), "# Report\nDone.\n").unwrap();
    let child = record_of(&child.reported(&head));
    let f = over(place, vec![child.clone()], vec![]);

    f.refuses("pushed", Code::DiscardHumanOnly).await;
    f.place.fixture_git(&["merge", "-q", "--ff-only", &head]).await;
    assert!(f.discard("pushed").await.discarded.is_some());
    assert!(!Path::new(&child.worktree_path).exists() && f.place.mighty_branches().await.is_empty());
    assert_eq!(f.state("pushed"), ChildState::Discarded);
    assert_eq!(f.place.try_git_in(&f.place.repo(), &["config", "--get-regexp", r"^branch\.mighty/"]).await.0, 1, "its settings went");
    assert_eq!(f.place.git_in(&remote, &["rev-parse", "refs/heads/mighty/pushed"]).await, pushed, "the remote's branch stays");
}

/// MC-607: Go's module cache is a read-only folder: git unregisters the worktree and then cannot empty it.
#[cfg(unix)]
#[tokio::test]
async fn a_read_only_ignored_folder_goes_with_its_worktree() {
    use std::os::unix::fs::PermissionsExt as _;
    let _lane = lane::enter().await;
    let place = place().await;
    std::fs::write(Path::new(&place.repo()).join(".git/info/exclude"), ".mighty-delegation/\n.go/\nmodules\n").unwrap();
    let child = research(&place, "gocache").await;
    let outside = place.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(Path::new(&outside).join("keep.txt"), "keep").unwrap();
    std::fs::set_permissions(&outside, std::fs::Permissions::from_mode(0o555)).unwrap();
    std::os::unix::fs::symlink(&outside, Path::new(&child.worktree_path).join("modules")).unwrap();
    let modules = Path::new(&child.worktree_path).join(".go/pkg/mod");
    let module = modules.join("example.org/dep@v1.0.0");
    let stamps = modules.join("cache/download/example.org/dep/@v");
    for (path, text) in [
        (module.join("go.mod"), "module example.org/dep\n\ngo 1.21\n"),
        (module.join("dep.go"), "package dep\n"),
        (module.join("nested/main.go"), "package nested\n\nfunc Value() int { return 1 }\n"),
        (stamps.join("v1.0.0.ziphash"), "h1:B0BaJ07gB2gaBV5f7sdMEd2K4xsC4L0V+mfFKwq/Ya8="),
    ] {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o444)).unwrap();
    }
    let set_mode = |mode| {
        for folder in [module.join("nested"), module.clone()] {
            std::fs::set_permissions(folder, std::fs::Permissions::from_mode(mode)).unwrap();
        }
    };
    set_mode(0o555);
    let f = over(place, vec![child.clone()], vec![]);
    let answer = f.discard("gocache").await;
    if module.exists() {
        set_mode(0o755);
    }
    assert!(answer.discarded.is_some(), "{answer:?}");
    assert!(!Path::new(&child.worktree_path).exists() && f.place.mighty_branches().await.is_empty());
    let mode = std::fs::metadata(&outside).unwrap().permissions().mode() & 0o777;
    assert!(mode == 0o555 && Path::new(&outside).join("keep.txt").exists(), "what a link points to is not touched: {mode:o}");
}

#[tokio::test]
async fn ignored_results_among_managed_files_and_build_output_need_confirmation() {
    let _lane = lane::enter().await;
    let place = place().await;
    let child = research(&place, "results").await;
    let root = Path::new(&child.worktree_path);
    std::fs::write(Path::new(&place.repo()).join(".git/info/exclude"), ".mighty-delegation/\nbuild/\n*.csv\n").unwrap();
    std::fs::create_dir(root.join("build")).unwrap();
    std::fs::write(root.join("build/out.o"), "object").unwrap();
    let f = over(place, vec![child.clone()], vec![]);
    assert_eq!(f.coordinator.worktree_leftovers("results").await, Some(vec![]));
    // In an ordinary pane the same files belong to the user.
    let local = mighty_delegation::machine::Local::new(f.place.git(), f.place.paths(), None);
    let files = mighty_delegation::pane_worktree::changed_paths(&local, &child.worktree_path).await.unwrap();
    assert!(files.iter().any(|name| name == ".mighty-delegation/REPORT.md"));
    for name in [".mighty-delegation/.private", "build/summary.csv", " 요약.csv"] {
        let path = root.join(name);
        std::fs::write(&path, "keep").unwrap();
        assert_eq!(f.coordinator.worktree_leftovers("results").await, Some(vec![name.into()]));
        f.refuses("results", Code::DiscardHumanOnly).await;
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "keep");
        std::fs::remove_file(path).unwrap();
    }
    assert!(f.discard("results").await.discarded.is_some());
}

#[cfg(unix)]
#[tokio::test]
async fn mode_changes_survive_even_when_the_repo_ignores_them() {
    use std::os::unix::fs::PermissionsExt as _;
    let _lane = lane::enter().await;
    let place = place().await;
    let child = research(&place, "permissions").await;
    place.fixture_git(&["config", "--local", "core.fileMode", "false"]).await;
    let file = Path::new(&child.worktree_path).join("file-0.txt");
    let mode = file.metadata().unwrap().permissions().mode();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(mode ^ 0o100)).unwrap();
    let f = over(place, vec![child], vec![]);
    assert_eq!(f.coordinator.worktree_leftovers("permissions").await, Some(vec!["file-0.txt".into()]));
    f.refuses("permissions", Code::TrackedChanges).await;
    assert_eq!(file.metadata().unwrap().permissions().mode(), mode ^ 0o100);
    assert_eq!(f.place.fixture_git(&["config", "core.fileMode"]).await, "false");
}

/// What an install leaves: the packages, and npm's own list of them written last. What comes after is later on every file system.
fn npm_installs(modules: &Path, files: &[(&str, &str)], lock: &serde_json::Value) {
    for (name, text) in files {
        std::fs::create_dir_all(modules.join(name).parent().unwrap()).unwrap();
        std::fs::write(modules.join(name), text).unwrap();
    }
    let _ = std::fs::remove_file(modules.join(".package-lock.json"));
    std::fs::write(modules.join(".package-lock.json"), lock.to_string()).unwrap();
    std::thread::sleep(Duration::from_millis(50));
}

#[tokio::test]
async fn generated_caches_do_not_hide_their_neighbors() {
    let _lane = lane::enter().await;
    let place = place().await;
    let repo = place.repo();
    std::fs::write(Path::new(&repo).join(".git/info/exclude"), "target/\nnode_modules/\nsrc-tauri/gen/\n.go/\n").unwrap();
    for (name, text) in
        [("lib/Cargo.toml", "[workspace]\n"), ("app/package.json", r#"{"name":"app"}"#), ("src-tauri/tauri.conf.json", "{}")]
    {
        std::fs::create_dir_all(Path::new(&repo).join(name).parent().unwrap()).unwrap();
        place.commit(&repo, name, text).await;
    }
    let child = research(&place, "caches").await;
    let root = Path::new(&child.worktree_path);
    let put = |name: &str, text: &str| {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    put("lib/target/CACHEDIR.TAG", "Signature: 8a477f597d28d172789f06886806bc55\n# This file is a cache directory tag created by cargo.\n");
    put("lib/target/debug/deps/libexample-0123456789abcdef.rlib", "compiled");
    let modules = root.join("app/node_modules");
    let lock = serde_json::json!({"name":"app","lockfileVersion":3,"packages":{"node_modules/pkg":{"version":"1.0.0"}}});
    let installed = [("pkg/package.json", r#"{"name":"pkg","version":"1.0.0"}"#), ("pkg/index.js", "dependency")];
    npm_installs(&modules, &installed, &lock);
    put("src-tauri/gen/schemas/macOS-schema.json", "{}");
    put(".go/pkg/mod/cache/download/example.org/dep/@v/v1.0.0.zip", "zip");
    let f = over(place, vec![child.clone()], vec![]);
    assert_eq!(f.coordinator.worktree_leftovers("caches").await, Some(vec![]));
    let keep = [
        ".go/pkg/mod/cache/download/example.org/dep/@v/report.csv",
        ".go/pkg/mod/project@v1-notes/report.csv",
        ".go/pkg/mod/project@v1.2.3/customer.csv",
        ".go/pkg/mod/project@v1/main.go",
        "app/node_modules/personal/notes.csv",
        "lib/target/debug/deps/report.csv",
        "lib/target/final.csv",
        "src-tauri/gen/schemas/own.json",
    ];
    for name in keep {
        put(name, if name.ends_with(".go") { "package main\n\n// written by hand\nfunc main() {}\n" } else { "result" });
    }
    #[cfg(unix)]
    let set_mode = |mode| {
        for folder in ["project@v1-notes", "project@v1.2.3", "project@v1"] {
            std::fs::set_permissions(root.join(".go/pkg/mod").join(folder), std::os::unix::fs::PermissionsExt::from_mode(mode)).unwrap();
        }
    };
    #[cfg(unix)]
    set_mode(0o555);
    let files = f.coordinator.worktree_leftovers("caches").await.unwrap();
    f.refuses("caches", Code::DiscardHumanOnly).await;
    #[cfg(unix)]
    set_mode(0o755);
    assert_eq!(files, keep);
    for name in keep {
        std::fs::remove_file(root.join(name)).unwrap();
    }
    put("app/node_modules/pkg/package.json", r#"{"name":"pkg","version":"2.0.0"}"#);
    assert!(f.coordinator.worktree_leftovers("caches").await.unwrap().iter().any(|p| p == "app/node_modules/pkg/index.js"));
    std::fs::remove_dir_all(&modules).unwrap();
    npm_installs(&modules, &installed, &lock);
    assert!(f.discard("caches").await.discarded.is_some());
}

/// MC-629: what this machine's own Cargo leaves of a workspace with no package at its root goes without a question; what a person put
/// in the same folders does not.
#[tokio::test]
async fn a_real_workspace_build_goes_but_not_what_a_person_put_in_it() {
    let _lane = lane::enter().await;
    let place = place().await;
    let repo = place.repo();
    std::fs::write(Path::new(&repo).join(".git/info/exclude"), ".mighty-delegation/\ntarget/\n").unwrap();
    for (name, text) in [
        ("app/Cargo.toml", "[workspace]\nmembers = ['crates/*']\nresolver = '3'\n"),
        ("app/words/hello world.txt", "hello"),
        ("app/crates/alpha-lib/Cargo.toml", "[package]\nname = 'alpha-lib'\nedition = '2024'\n[lib]\nname = 'renamed'\n"),
        ("app/crates/alpha-lib/build.rs", "fn main() { println!(\"cargo:rerun-if-changed=../../words\") }\n"),
        ("app/crates/alpha-lib/src/lib.rs", "pub const WORDS: &str = include_str!(\"../../../words/hello world.txt\");\n"),
        ("app/crates/alpha-lib/tests/it_says.rs", "#[test]\nfn hello() {\n    assert_eq!(renamed::WORDS, \"hello\");\n}\n"),
        ("app/crates/alpha-lib/examples/show.rs", "fn main() { println!(\"{}\", renamed::WORDS) }\n"),
        (
            "app/crates/beta/Cargo.toml",
            "[package]\nname = 'beta'\nedition = '2024'\n[[bin]]\nname = 'Beta-Tool'\npath = 'main.rs'\n[dependencies]\nalpha-lib = { path = '../alpha-lib' }\n",
        ),
        ("app/crates/beta/main.rs", "fn main() { println!(\"{}\", renamed::WORDS) }\n"),
    ] {
        place.commit(&repo, name, text).await;
    }
    let child = research(&place, "built").await;
    let root = Path::new(&child.worktree_path);
    #[allow(clippy::disallowed_methods, reason = "a check builds its workspace")]
    let build = std::process::Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .args(["build", "--workspace", "--all-targets", "--offline"])
        .current_dir(root.join("app"))
        .envs([("CARGO_INCREMENTAL", "1"), ("CARGO_TARGET_DIR", "target")])
        .env_remove("CARGO_BUILD_TARGET")
        .env_remove("RUSTFLAGS")
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .output();
    let build = match build {
        Ok(build) => build,
        Err(error) => return mighty_test_skip::skipped!("cargo did not start: {error}"),
    };
    assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
    std::fs::remove_file(root.join("app/Cargo.lock")).unwrap();
    let units: Vec<_> = std::fs::read_dir(root.join("app/target/debug/incremental")).unwrap().map(|unit| unit.unwrap().path()).collect();
    for name in ["renamed-", "it_says-", "show-", "build_script_build-", "Beta_Tool-"] {
        let made = units.iter().any(|unit| unit.file_name().unwrap().to_str().unwrap().starts_with(name));
        assert!(made, "{name}: {units:?}");
    }
    let f = over(place, vec![child.clone()], vec![]);
    assert_eq!(f.coordinator.worktree_leftovers("built").await, Some(vec![]));

    let session = std::fs::read_dir(&units[0]).unwrap().map(|entry| entry.unwrap().path()).find(|path| path.is_dir()).unwrap();
    let mut keep: Vec<_> = [session, units[0].clone()].iter().map(|dir| dir.join("budget.csv")).collect();
    keep.extend(
        ["debug/incremental/budget.csv", "debug/notes.txt", "debug/build/budget.csv"].map(|name| root.join("app/target").join(name)),
    );
    for path in &keep {
        std::fs::write(path, "month,total\n").unwrap();
    }
    let mut names: Vec<_> = keep.iter().map(|path| path.strip_prefix(root).unwrap().to_str().unwrap().replace('\\', "/")).collect();
    names.sort();
    assert_eq!(f.coordinator.worktree_leftovers("built").await, Some(names));
    f.refuses("built", Code::DiscardHumanOnly).await;
    for path in &keep {
        assert_eq!(std::fs::read_to_string(path).unwrap(), "month,total\n");
        std::fs::remove_file(path).unwrap();
    }
    assert!(f.discard("built").await.discarded.is_some());
}

#[tokio::test]
async fn a_lockfile_only_install_keeps_unknown_files_and_mismatched_commands() {
    let _lane = lane::enter().await;
    let place = place().await;
    let repo = place.repo();
    std::fs::write(Path::new(&repo).join(".git/info/exclude"), "node_modules/\ndist/\n").unwrap();
    let mut lock = serde_json::json!({"name":"web","version":"1","lockfileVersion":3,"packages":{
        "":{"name":"web","version":"1"}, "node_modules/@org/pkg":{"version":"2","bin":{"parse":"cli.js"}}
    }});
    place.commit(&repo, "package-lock.json", &lock.to_string()).await;
    lock["packages"].as_object_mut().unwrap().remove("");
    let child = research(&place, "web").await;
    let root = Path::new(&child.worktree_path);
    let modules = root.join("node_modules");
    npm_installs(&modules, &[("@org/pkg/package.json", r#"{"name":"@org/pkg","version":"2"}"#), ("@org/pkg/cli.js", "command")], &lock);
    let f = over(place, vec![child.clone()], vec![]);
    assert_eq!(f.coordinator.worktree_leftovers("web").await, Some(vec![]));
    #[cfg(unix)]
    {
        std::fs::create_dir(modules.join(".bin")).unwrap();
        let link = modules.join(".bin/parse");
        for target in ["../@org/pkg/cli.js", "../@org/pkg/other.js", "../@org/pkg/../pkg/cli.js"] {
            std::os::unix::fs::symlink(target, &link).unwrap();
            let files = f.coordinator.worktree_leftovers("web").await.unwrap();
            if target == "../@org/pkg/cli.js" {
                assert!(files.is_empty());
            } else {
                assert_eq!(files, ["node_modules/.bin/parse"]);
                f.refuses("web", Code::DiscardHumanOnly).await;
            }
            std::fs::remove_file(&link).unwrap();
        }
    }
    std::fs::create_dir(root.join("dist")).unwrap();
    std::fs::write(root.join("dist/index.js"), "output").unwrap();
    std::fs::write(modules.join("mine.csv"), "user").unwrap();
    assert_eq!(f.coordinator.worktree_leftovers("web").await.unwrap(), ["dist/index.js", "node_modules/mine.csv"]);
    lock["version"] = "3".into();
    std::fs::write(modules.join(".package-lock.json"), lock.to_string()).unwrap();
    assert!(f.coordinator.worktree_leftovers("web").await.unwrap().iter().any(|p| p == "node_modules/@org/pkg/cli.js"));
}

/// A child whose project is `package.json`, `node_modules` ignored.
async fn npm_project(id: &str, manifest: &str, tracked: &[(&str, &str)]) -> (Fixture, std::path::PathBuf) {
    let place = place().await;
    let repo = place.repo();
    std::fs::write(Path::new(&repo).join(".git/info/exclude"), ".mighty-delegation/\nnode_modules\n").unwrap();
    place.commit(&repo, "package.json", manifest).await;
    for (name, text) in tracked {
        place.commit(&repo, name, text).await;
    }
    let child = research(&place, id).await;
    let root = Path::new(&child.worktree_path).to_owned();
    (over(place, vec![child], vec![]), root)
}

/// MC-634: what changed in an installed package since npm wrote its list is a person's: an edit in place, a new file or folder, in a
/// nested package too. Another install, which writes the list again, does not make it npm's.
#[tokio::test]
async fn an_edit_in_an_installed_package_keeps_the_child() {
    let _lane = lane::enter().await;
    let (f, root) = npm_project("npm", r#"{"name":"app"}"#, &[]).await;
    let modules = root.join("node_modules");
    let mut lock = serde_json::json!({"name":"app","lockfileVersion":3,"packages":{
        "node_modules/pkg":{"version":"1.0.0"}, "node_modules/pkg/node_modules/inner":{"version":"2.0.0"}, "node_modules/@org/whole":{"version":"1.0.0"}
    }});
    let installed = [
        ("pkg/package.json", r#"{"name":"pkg","version":"1.0.0"}"#),
        ("pkg/index.js", "dependency\n"),
        ("pkg/lib/deep.js", "dependency\n"),
        ("pkg/node_modules/inner/package.json", r#"{"name":"inner","version":"2.0.0"}"#),
        ("pkg/node_modules/inner/main.js", "dependency\n"),
        ("@org/whole/package.json", r#"{"name":"@org/whole","version":"1.0.0"}"#),
        ("@org/whole/index.js", "dependency\n"),
    ];
    npm_installs(&modules, &installed, &lock);
    assert_eq!(f.coordinator.worktree_leftovers("npm").await, Some(vec![]));

    let edits = [
        ("pkg/budget.csv", "month,total\n"),
        ("pkg/index.js", "dependency\n// the agent's fix\n"),
        ("pkg/lib/notes/plan.md", "plan\n"),
        ("pkg/node_modules/inner/main.js", "fixed\n"),
        ("pkg/node_modules/notes.txt", "notes\n"),
        ("pkg/package.json", r#"{"name":"pkg","version":"1.0.0","main":"own.js"}"#),
    ];
    for (name, text) in edits {
        std::fs::create_dir_all(modules.join(name).parent().unwrap()).unwrap();
        std::fs::write(modules.join(name), text).unwrap();
    }
    let names = || Some(edits.map(|(name, _)| format!("node_modules/{name}")).to_vec());
    assert_eq!(f.coordinator.worktree_leftovers("npm").await, names());
    f.refuses("npm", Code::DiscardHumanOnly).await;

    // `npm install more` leaves the packages it has and writes over its list.
    std::thread::sleep(Duration::from_millis(50));
    for (name, text) in [("more/package.json", r#"{"name":"more","version":"1.0.0"}"#), ("more/index.js", "dependency\n")] {
        std::fs::create_dir_all(modules.join("more")).unwrap();
        std::fs::write(modules.join(name), text).unwrap();
    }
    lock["packages"]["node_modules/more"] = serde_json::json!({"version":"1.0.0"});
    std::fs::write(modules.join(".package-lock.json"), lock.to_string()).unwrap();
    if std::fs::metadata(modules.join(".package-lock.json")).unwrap().created().is_err() {
        return mighty_test_skip::skipped!("this file system keeps no time a file was made at");
    }
    assert_eq!(f.coordinator.worktree_leftovers("npm").await, names());
    f.refuses("npm", Code::DiscardHumanOnly).await;
    for (name, text) in edits {
        assert_eq!(std::fs::read_to_string(modules.join(name)).unwrap(), text);
    }
}

/// MC-634: a file or folder moved into a package keeps its old times, and a copy or an edit can be given them.
#[tokio::test]
async fn what_was_moved_into_a_package_keeps_the_child() {
    let _lane = lane::enter().await;
    let (f, root) = npm_project("moved", r#"{"name":"app"}"#, &[]).await;
    let modules = root.join("node_modules");
    let (notes, file) = (f.place.join("notes"), f.place.join("old.csv"));
    std::fs::create_dir(&notes).unwrap();
    std::fs::write(Path::new(&notes).join("plan.md"), "plan\n").unwrap();
    std::fs::write(&file, "month,total\n").unwrap();
    let lock = serde_json::json!({"name":"app","lockfileVersion":3,"packages":{"node_modules/pkg":{"version":"1.0.0"}}});
    let installed = [
        ("pkg/package.json", r#"{"name":"pkg","version":"1.0.0"}"#),
        ("pkg/lib/index.js", "dependency\n"),
        ("pkg/lib/gone.js", "dependency\n"),
        ("pkg/dist/index.js", "dependency\n"),
    ];
    npm_installs(&modules, &installed, &lock);
    assert_eq!(f.coordinator.worktree_leftovers("moved").await, Some(vec![]));

    std::fs::rename(&notes, modules.join("pkg/lib/notes")).unwrap();
    std::fs::rename(&file, modules.join("pkg/dist/old.csv")).unwrap();
    let files = f.coordinator.worktree_leftovers("moved").await.unwrap();
    // Windows tells only that something came to the two folders, so all that is in them is listed.
    let moved = ["node_modules/pkg/dist/old.csv", "node_modules/pkg/lib/notes/plan.md"];
    assert!(moved.iter().all(|name| files.iter().any(|file| file == name)), "{files:?}");
    f.refuses("moved", Code::DiscardHumanOnly).await;
    #[cfg(unix)]
    {
        assert_eq!(files, moved);
        // An edit with the time set back.
        let edited = modules.join("pkg/dist/index.js");
        let before = std::fs::metadata(&edited).unwrap().modified().unwrap();
        std::fs::write(&edited, "fixed\n").unwrap();
        std::fs::File::options().write(true).open(&edited).unwrap().set_modified(before).unwrap();
        // An empty folder made in the moved one does not hide the rest of it.
        std::fs::create_dir(modules.join("pkg/lib/notes/empty")).unwrap();
        let both = ["node_modules/pkg/dist/index.js", "node_modules/pkg/dist/old.csv", "node_modules/pkg/lib/notes/plan.md"];
        let files = f.coordinator.worktree_leftovers("moved").await.unwrap();
        assert!(both.iter().all(|name| files.iter().any(|file| file == name)), "{files:?}");
        std::fs::remove_dir_all(modules.join("pkg/lib/notes")).unwrap();
        std::fs::remove_file(modules.join("pkg/dist/old.csv")).unwrap();
        // Nothing of a person's is in a folder that only lost a file.
        std::fs::remove_file(modules.join("pkg/lib/gone.js")).unwrap();
        assert_eq!(f.coordinator.worktree_leftovers("moved").await.unwrap(), ["node_modules/pkg/dist/index.js"]);
        // A whole package put in the place of npm's.
        let own = f.place.join("own");
        std::fs::rename(modules.join("pkg"), &own).unwrap();
        npm_installs(&modules, &[], &lock);
        std::fs::rename(&own, modules.join("pkg")).unwrap();
        assert_eq!(
            f.coordinator.worktree_leftovers("moved").await.unwrap(),
            ["node_modules/pkg/dist/index.js", "node_modules/pkg/lib/index.js", "node_modules/pkg/package.json"]
        );
    }
}

/// MC-634: a folder npm named otherwise than its package (`"a": "npm:b@1"`, as glob's `string-width-cjs`) is told by the name in the
/// list; so are the packages and the commands in it. In a project without a name, npm takes one from elsewhere.
#[tokio::test]
async fn an_aliased_package_goes_and_one_under_a_wrong_name_stays() {
    let _lane = lane::enter().await;
    let (f, root) = npm_project("alias", r#"{"private":true}"#, &[]).await;
    let modules = root.join("node_modules");
    let lock = serde_json::json!({"name":"another-folder","lockfileVersion":3,"packages":{
        "node_modules/width-cjs":{"name":"width","version":"4.2.3"},
        "node_modules/width-cjs/node_modules/regex":{"version":"5.0.1","bin":{"regex":"cli.js"}},
        "node_modules/@my/fork":{"name":"@their/thing","version":"1.0.0"},
        "node_modules/other":{"name":"named","version":"1.0.0"}
    }});
    let mut installed = [
        ("width-cjs/package.json", r#"{"name":"width","version":"4.2.3"}"#),
        ("width-cjs/index.js", "dependency\n"),
        ("width-cjs/node_modules/regex/package.json", r#"{"name":"regex","version":"5.0.1"}"#),
        ("width-cjs/node_modules/regex/cli.js", "command\n"),
        ("@my/fork/package.json", r#"{"name":"@their/thing","version":"1.0.0"}"#),
        ("@my/fork/index.js", "dependency\n"),
        ("other/package.json", r#"{"name":"other","version":"1.0.0"}"#),
    ];
    std::fs::create_dir_all(modules.join("width-cjs/node_modules/.bin")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("../regex/cli.js", modules.join("width-cjs/node_modules/.bin/regex")).unwrap();
    npm_installs(&modules, &installed, &lock);
    assert_eq!(f.coordinator.worktree_leftovers("alias").await.unwrap(), ["node_modules/other/package.json"]);
    std::fs::remove_dir_all(&modules).unwrap();
    installed[6].1 = r#"{"name":"named","version":"1.0.0"}"#;
    npm_installs(&modules, &installed, &lock);
    assert!(f.discard("alias").await.discarded.is_some());
}

/// MC-634: on Windows npm writes three files for a command instead of a link. Here as npm's cmd-shim 8 writes them, shortened.
#[tokio::test]
async fn npms_command_files_go_and_a_persons_stay() {
    let _lane = lane::enter().await;
    let (f, root) = npm_project("shims", r#"{"name":"app"}"#, &[]).await;
    let modules = root.join("node_modules");
    let lock = serde_json::json!({"name":"app","lockfileVersion":3,"packages":{
        "node_modules/@org/pkg":{"version":"1.0.0","bin":{"parse":"bin/cli.js","other":"bin/other.js"}}
    }});
    let installed = [
        ("@org/pkg/package.json", r#"{"name":"@org/pkg","version":"1.0.0"}"#),
        ("@org/pkg/bin/cli.js", "command\n"),
        (".bin/parse", "#!/bin/sh\nexec node  \"$basedir/../@org/pkg/bin/cli.js\" \"$@\"\n"),
        (".bin/parse.cmd", "@ECHO off\r\n\"%_prog%\"  \"%dp0%\\..\\@org\\pkg\\bin\\cli.js\" %*\r\n"),
        (".bin/parse.ps1", "#!/usr/bin/env pwsh\n& \"node$exe\"  \"$basedir/../@org/pkg/bin/cli.js\" $args\n"),
    ];
    npm_installs(&modules, &installed, &lock);
    assert_eq!(f.coordinator.worktree_leftovers("shims").await, Some(vec![]));
    // One of a person's, one that starts another file than the lock has for it, one changed since the install.
    std::fs::write(modules.join(".bin/mine.cmd"), installed[3].1).unwrap();
    std::fs::write(modules.join(".bin/other.cmd"), installed[3].1).unwrap();
    npm_installs(&modules, &[], &lock);
    std::fs::write(modules.join(".bin/parse.ps1"), format!("{}echo mine\n", installed[4].1)).unwrap();
    assert_eq!(
        f.coordinator.worktree_leftovers("shims").await.unwrap(),
        ["node_modules/.bin/mine.cmd", "node_modules/.bin/other.cmd", "node_modules/.bin/parse.ps1"]
    );
}

/// A folder link as npm makes one: relative, or on Windows a junction, which needs no right to make links.
#[allow(clippy::disallowed_methods, reason = "the check's own mklink, no child of the app")]
fn npm_links(at: &Path, text: &str) {
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(text, at).unwrap();
    #[cfg(windows)]
    {
        let mut target = at.parent().unwrap().to_owned();
        for part in text.split('/') {
            if part == ".." {
                target.pop();
            } else {
                target.push(part);
            }
        }
        // `mklink` reads what follows a `/` in a path as a switch.
        let at: std::path::PathBuf = at.components().collect();
        let made = std::process::Command::new("cmd").args(["/d", "/c", "mklink", "/J"]).arg(at).arg(target).output().unwrap();
        assert!(made.status.success(), "{made:?}");
    }
}

/// MC-634: npm links a workspace's members into `node_modules`, and keeps what only one of them uses in the member's own folder.
#[tokio::test]
async fn a_workspaces_links_go_only_where_the_lock_says() {
    let _lane = lane::enter().await;
    let tracked = [
        ("packages/one/package.json", r#"{"name":"one","version":"1.0.0"}"#),
        ("packages/one/cli.js", "command\n"),
        ("packages/two/a.js", ""),
    ];
    let (f, root) = npm_project("members", r#"{"name":"app","workspaces":["packages/*"]}"#, &tracked).await;
    let modules = root.join("node_modules");
    let outside = f.place.join("outside");
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(Path::new(&outside).join("keep.txt"), "keep").unwrap();
    let mut lock = serde_json::json!({"name":"app","lockfileVersion":3,"packages":{
        "node_modules/one":{"resolved":"packages/one","link":true},
        "node_modules/@my/two":{"resolved":"packages/two","link":true},
        "packages/one":{"version":"1.0.0","bin":{"one-cli":"cli.js"}},
        "packages/one/node_modules/dep":{"version":"6.0.0"},
        "packages/two":{"name":"@my/two","version":"1.0.0"}
    }});
    npm_links(&modules.join("one"), "../packages/one");
    npm_links(&modules.join("@my/two"), "../../packages/two");
    #[cfg(unix)]
    npm_links(&modules.join(".bin/one-cli"), "../one/cli.js");
    let dep = root.join("packages/one/node_modules/dep");
    std::fs::create_dir_all(&dep).unwrap();
    std::fs::write(dep.join("package.json"), r#"{"name":"dep","version":"6.0.0"}"#).unwrap();
    std::fs::write(dep.join("index.js"), "dependency\n").unwrap();
    npm_installs(&modules, &[], &lock);
    assert_eq!(f.coordinator.worktree_leftovers("members").await, Some(vec![]));

    std::fs::write(dep.join("index.js"), "fixed\n").unwrap();
    std::fs::write(root.join("packages/one/node_modules/notes.txt"), "notes\n").unwrap();
    // One that leads elsewhere, one out of the worktree that the lock names, one it does not name.
    npm_links(&modules.join("astray"), "../packages/two");
    npm_links(&modules.join("out"), &format!("../../{}", relative_outside(&root, &outside)));
    npm_links(&modules.join("own"), "../packages/one");
    lock["packages"]["node_modules/astray"] = serde_json::json!({"resolved":"packages/one","link":true});
    lock["packages"]["node_modules/out"] = serde_json::json!({"resolved":format!("../{}", relative_outside(&root, &outside)),"link":true});
    std::fs::write(modules.join(".package-lock.json"), lock.to_string()).unwrap();
    let left = ["node_modules/astray", "node_modules/out", "node_modules/own"];
    let in_member = ["packages/one/node_modules/dep/index.js", "packages/one/node_modules/notes.txt"];
    assert!(Path::new(&modules.join("out")).join("keep.txt").exists(), "the link leads outside");
    assert_eq!(f.coordinator.worktree_leftovers("members").await.unwrap(), [&left[..], &in_member].concat());
    f.refuses("members", Code::DiscardHumanOnly).await;

    for name in left {
        std::fs::remove_dir(root.join(name)).or_else(|_| std::fs::remove_file(root.join(name))).unwrap();
    }
    for name in in_member {
        std::fs::remove_file(root.join(name)).unwrap();
    }
    npm_installs(&modules, &[], &lock);
    assert!(f.discard("members").await.discarded.is_some());
    assert!(!root.exists() && Path::new(&outside).join("keep.txt").exists());
}

/// `outside` seen from the folder `root` is in.
fn relative_outside(root: &Path, outside: &str) -> String {
    let outside = std::fs::canonicalize(outside).unwrap();
    let from = std::fs::canonicalize(root.parent().unwrap()).unwrap();
    let shared = from.ancestors().find(|folder| outside.starts_with(folder)).unwrap();
    let up = from.strip_prefix(shared).unwrap().components().map(|_| "..".to_string());
    let down = outside.strip_prefix(shared).unwrap().components().map(|part| part.as_os_str().to_str().unwrap().to_string());
    up.chain(down).collect::<Vec<_>>().join("/")
}

/// MC-634: the app's own copies of `node_modules` (for a loop, and by `.mighty.yaml`) keep npm's order, its list last.
#[tokio::test]
async fn the_apps_copies_of_an_install_are_no_ones_work() {
    let _lane = lane::enter().await;
    let (f, _) = npm_project("carried", r#"{"name":"app"}"#, &[("packages/one/package.json", r#"{"name":"one"}"#)]).await;
    let repo = f.place.repo();
    let lock = serde_json::json!({"name":"app","lockfileVersion":3,"packages":{
        "node_modules/pkg":{"version":"1.0.0"}, "packages/one":{}, "packages/one/node_modules/dep":{"version":"6.0.0"}
    }});
    let member = Path::new(&repo).join("packages/one/node_modules/dep");
    std::fs::create_dir_all(&member).unwrap();
    std::fs::write(member.join("package.json"), r#"{"name":"dep","version":"6.0.0"}"#).unwrap();
    let wanted = mighty_delegation::dependencies::wanted([Some("packages/one")]);
    let installed = [
        ("pkg/package.json", r#"{"name":"pkg","version":"1.0.0"}"#),
        ("pkg/index.js", "dependency\n"),
        ("pkg/lib/deep.js", "dependency\n"),
    ];
    npm_installs(&Path::new(&repo).join("node_modules"), &installed, &lock);
    let rule = || mighty_delegation::mighty_yaml::CopyRule::mapped("node_modules", "node_modules");
    for way in ["carry", "copy", "rules"] {
        let child = research(&f.place, way).await;
        let (source, target) = (repo.clone(), child.worktree_path.clone());
        let copied = match way {
            "carry" => {
                let missing = mighty_delegation::dependencies::missing(&wanted, Path::new(&source), Path::new(&target));
                assert_eq!(missing.len(), 2, "the project's and the member's: {missing:?}");
                mighty_delegation::dependencies::carry(&missing, Path::new(&source), Path::new(&target)).copied
            }
            "copy" => mighty_delegation::pane_worktree::copy(&["node_modules".into()], &source, &target, &f.place.paths()).copied,
            _ => mighty_delegation::pane_worktree::copy_mapped_rules(&[rule()], &source, &target, &f.place.paths()).copied,
        };
        assert_eq!(copied[0], "node_modules", "{way}");
        assert_eq!(cleanup::changed_paths(&f.place.git(), &target).await, Some(vec![]), "{way}");
        std::thread::sleep(Duration::from_millis(50));
        std::fs::write(Path::new(&target).join("node_modules/pkg/index.js"), "fixed\n").unwrap();
        assert_eq!(cleanup::changed_paths(&f.place.git(), &target).await.unwrap(), ["node_modules/pkg/index.js"], "{way}");
    }
}

#[cfg(unix)]
#[tokio::test]
async fn hidden_mode_and_kind_changes_keep_identical_blobs() {
    use std::os::unix::fs::{PermissionsExt as _, symlink};
    let _lane = lane::enter().await;
    let place = place().await;
    let repo = place.repo();
    symlink("file-0.txt", Path::new(&repo).join("link")).unwrap();
    place.fixture_git(&["add", "link"]).await;
    place.fixture_git(&["commit", "-qm", "link"]).await;
    let child = research(&place, "mode").await;
    let folder = &child.worktree_path;
    let root = Path::new(folder);
    place.git_in(folder, &["update-index", "--assume-unchanged", "file-0.txt"]).await;
    place.git_in(folder, &["update-index", "--skip-worktree", "link"]).await;
    let f = over(place, vec![child.clone()], vec![]);
    let file = root.join("file-0.txt");
    let mode = file.metadata().unwrap().permissions().mode();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(mode ^ 0o100)).unwrap();
    assert_eq!(f.coordinator.worktree_leftovers("mode").await, Some(vec!["file-0.txt".into()]));
    f.refuses("mode", Code::TrackedChanges).await;
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(mode)).unwrap();
    std::fs::remove_file(root.join("link")).unwrap();
    std::fs::write(root.join("link"), "file-0.txt").unwrap();
    assert_eq!(f.coordinator.worktree_leftovers("mode").await, Some(vec!["link".into()]));
    f.refuses("mode", Code::TrackedChanges).await;

    // Even an ordinary index entry can hide this conversion when symlinks are disabled.
    f.place.git_in(folder, &["update-index", "--no-skip-worktree", "link"]).await;
    f.place.fixture_git(&["config", "--local", "core.symlinks", "false"]).await;
    assert_eq!(f.coordinator.worktree_leftovers("mode").await, Some(vec!["link".into()]));
    f.refuses("mode", Code::TrackedChanges).await;
    assert_eq!(f.place.fixture_git(&["config", "core.symlinks"]).await, "false");
}

/// MC-607: an edit git was told not to look at is an uncommitted edit all the same.
#[tokio::test]
async fn an_edit_hidden_from_git_status_keeps_the_child() {
    let _lane = lane::enter().await;
    let place = place().await;
    let mut children = vec![];
    for (id, flag) in [("skipped", "--skip-worktree"), ("assumed", "--assume-unchanged")] {
        let child = research(&place, id).await;
        place.git_in(&child.worktree_path, &["update-index", flag, "file-0.txt"]).await;
        std::fs::write(Path::new(&child.worktree_path).join("file-0.txt"), "an uncommitted edit\n").unwrap();
        children.push(child);
    }
    // Flagged but as committed, and not on disk at all, as a sparse checkout leaves a file: nothing to lose.
    let same = research(&place, "same").await;
    place.git_in(&same.worktree_path, &["update-index", "--assume-unchanged", "file-0.txt"]).await;
    let sparse = research(&place, "sparse").await;
    place.git_in(&sparse.worktree_path, &["update-index", "--skip-worktree", "file-0.txt"]).await;
    std::fs::remove_file(Path::new(&sparse.worktree_path).join("file-0.txt")).unwrap();
    children.extend([same, sparse]);
    let f = over(place, children, vec![]);
    for id in ["skipped", "assumed"] {
        f.refuses(id, Code::TrackedChanges).await;
        assert_eq!(f.coordinator.worktree_leftovers(id).await, Some(vec!["file-0.txt".to_string()]), "{id}: the question names it");
    }
    for id in ["same", "sparse"] {
        assert_eq!(f.coordinator.worktree_leftovers(id).await, Some(vec![]), "{id}");
        assert!(f.discard(id).await.discarded.is_some(), "{id}");
    }
}

/// MC-607: another worktree has the child's branch checked out, so git would not delete it: refused before anything goes, by the tool and
/// by a human's discard alike.
#[tokio::test]
async fn a_branch_checked_out_elsewhere_keeps_the_child_whole() {
    let _lane = lane::enter().await;
    let place = place().await;
    let child = research(&place, "twice").await;
    let other = place.join("other");
    place.fixture_git(&["worktree", "add", "-q", "--force", &other, "mighty/twice"]).await;
    let f = over(place, vec![child.clone()], vec![]);
    f.refuses("twice", Code::DiscardHumanOnly).await;
    let disk = f.place.disk().await;
    let ChildDiscardOutcome::Failed(why) = f.coordinator.discard_child("twice").await else { panic!("discarded") };
    assert!(why.contains(&other) && f.place.disk().await == disk, "{why}");
    f.place.git_in(&other, &["checkout", "-q", "--detach"]).await;
    assert!(f.discard("twice").await.discarded.is_some());
}

/// MC-607: what a removal could not take is told to the person, and the next call goes on with it, but never with a file that came since.
#[tokio::test]
async fn a_removal_that_stops_partway_says_what_stays_and_goes_on_later() {
    let _lane = lane::enter().await;
    let place = place().await;
    let child = research(&place, "partly").await;
    let f = over(place, vec![child.clone()], vec![]);
    let told = |what: &str| f.host.calls().iter().filter(|call| **call == format!("cleanupLeft partly {what}")).count();
    // A lock another git holds on the branch.
    let lock = Path::new(&f.place.repo()).join(".git/refs/heads/mighty/partly.lock");
    std::fs::write(&lock, "").unwrap();
    let answer = f.discard("partly").await;
    assert!(answer.error.is_some_and(|error| error.contains("its worktree is gone, but its branch mighty/partly stays")));
    assert!(!Path::new(&child.worktree_path).exists() && told("branch") == 1 && f.state("partly") == ChildState::Reported);
    // Files in the folder's place that no removal is known to have left are somebody's.
    std::fs::create_dir_all(&child.worktree_path).unwrap();
    std::fs::write(Path::new(&child.worktree_path).join("mine.txt"), "mine\n").unwrap();
    std::fs::remove_file(&lock).unwrap();
    f.refuses("partly", Code::DiscardHumanOnly).await;
    remove_folder(Path::new(&child.worktree_path));
    assert!(f.discard("partly").await.discarded.is_some(), "the next call takes the rest");
    assert!(f.place.mighty_branches().await.is_empty() && f.state("partly") == ChildState::Discarded);
}

/// MC-607: a folder of the rest that still cannot go, and then can. Its files are known, one that came since is not.
#[tokio::test]
async fn the_rest_of_a_folder_goes_only_with_the_files_a_removal_left() {
    let _lane = lane::enter().await;
    let place = place().await;
    let child = research(&place, "rest").await;
    let (git, paths, repo) = (place.git(), place.paths(), place.repo());
    place.fixture_git(&["worktree", "remove", "--force", &child.worktree_path]).await;
    let file = |name: &str| Path::new(&child.worktree_path).join(name);
    std::fs::create_dir_all(file("cache")).unwrap();
    std::fs::write(file("cache/left.o"), "left\n").unwrap();
    let known = cleanup::files_in(&child.worktree_path).unwrap();
    std::fs::write(file("cache/new.txt"), "new\n").unwrap();
    let rest = async |known| {
        let cleared = cleanup::check_rest(&git, &paths, &child.git(), "main", &repo, known).await?;
        cleanup::remove_cleared(&git, &paths, &child.git(), &cleared, &repo).await?;
        cleanup::remove_cleared_branch(&git, &child.git(), &cleared, "main", &repo).await
    };
    for known in [None, Some(&known)] {
        assert_eq!(rest(known).await, Err(CleanupStop::Held(ChildCleanupHold::FolderLeft)));
        assert!(file("cache/left.o").exists() && file("cache/new.txt").exists());
    }
    std::fs::remove_file(file("cache/new.txt")).unwrap();
    assert_eq!(rest(Some(&known)).await, Ok(()));
    assert!(!Path::new(&child.worktree_path).exists() && place.mighty_branches().await.is_empty());
}

/// MC-607: a human's discard of unmerged work takes a read-only folder as well.
#[cfg(unix)]
#[tokio::test]
async fn a_human_discards_a_worktree_with_a_read_only_folder() {
    use std::os::unix::fs::PermissionsExt as _;
    let _lane = lane::enter().await;
    let place = place().await;
    let child = record_of(&place.reported_child("cached", &[], Some(&place.repo())).await.0);
    let cache = Path::new(&child.worktree_path).join("cache");
    std::fs::create_dir_all(&cache).unwrap();
    std::fs::write(cache.join("dep.go"), "package dep\n").unwrap();
    std::fs::set_permissions(&cache, std::fs::Permissions::from_mode(0o555)).unwrap();
    let f = over(place, vec![child.clone()], vec![]);
    assert_eq!(f.coordinator.discard_child("cached").await, ChildDiscardOutcome::Discarded);
    assert!(!Path::new(&child.worktree_path).exists() && f.place.mighty_branches().await.is_empty());
}

/// Far longer than any step of these checks takes: only one that waits for what the check itself holds is cut off.
const STUCK: Duration = Duration::from_secs(60);

/// A repository whose children have a `target` folder, and in it a program Cargo made; `node_modules` is ignored too.
async fn place_with_builds() -> DelegationPlace {
    let place = place().await;
    std::fs::write(Path::new(&place.repo()).join(".git/info/exclude"), ".mighty-delegation/\ntarget/\nnode_modules/\n").unwrap();
    place.commit(&place.repo(), "Cargo.toml", "[workspace]\n").await;
    place
}

fn build(child: &ChildRecord) -> std::path::PathBuf {
    let target = Path::new(&child.worktree_path).join("target");
    std::fs::create_dir_all(target.join("debug")).unwrap();
    std::fs::write(target.join("debug/app.exe"), b"MZ\x90\0 a program").unwrap();
    let tag = "Signature: 8a477f597d28d172789f06886806bc55\n# This file is a cache directory tag created by cargo.\n";
    std::fs::write(target.join("CACHEDIR.TAG"), tag).unwrap();
    target
}

/// The merge of `other` stops with the merges' turn taken, where it asks for its parent's pane once it is made, until the check lets
/// it go on. `at_look` is called at each look at the pane of the child `of`, with which look it is.
struct HeldMerge {
    /// The merge has the turn.
    has_turn: Gate,
    let_go: Gate,
}

impl HeldMerge {
    fn on(f: &Fixture, of: &'static str, at_look: impl Fn(usize) + Send + Sync + 'static) -> HeldMerge {
        let held = HeldMerge { has_turn: Gate::new(), let_go: Gate::new() };
        let (has_turn, let_go, coordinator) = (held.has_turn.clone(), held.let_go.clone(), f.coordinator.clone());
        let (looks, stopped) = (AtomicUsize::new(0), AtomicUsize::new(0));
        f.host.set_state_gate(Some(move |asked: String| -> mighty_platform::BoxFuture<'static, ()> {
            if asked == of {
                at_look(looks.fetch_add(1, Ordering::SeqCst) + 1);
            }
            let merged = coordinator.file().child("other").is_some_and(|other| other.state == ChildState::Merged);
            if asked != "parent" || !merged || stopped.fetch_add(1, Ordering::SeqCst) > 0 {
                return Box::pin(async {});
            }
            let (has_turn, let_go) = (has_turn.clone(), let_go.clone());
            Box::pin(async move {
                has_turn.open();
                let_go.wait().await;
            })
        }));
        held
    }
}

fn merge_other(coordinator: &Coordinator, head: &str) -> tokio::task::JoinHandle<DelegationResponse> {
    let (coordinator, head) = (coordinator.clone(), head.to_string());
    tokio::spawn(async move {
        let merge = request("merge", &[("child", "other"), ("expected_head", &head)]);
        coordinator.handle_call(merge, caller("parent", "claude", "claude", true)).await
    })
}

/// MC-635: a child is looked into without the merges' turn, so no merge waits for it: here one has the turn all the while, and the
/// answer still tells of a file only the whole walk finds.
#[tokio::test]
async fn a_child_is_checked_while_a_merge_has_the_turn() {
    let _lane = lane::enter().await;
    let place = place_with_builds().await;
    let child = research(&place, "slow").await;
    let (other, other_head) = place.reported_child("other", &[], Some(&place.repo())).await;
    let notes = build(&child).join("debug/notes.txt");
    std::fs::write(&notes, "notes\n").unwrap();
    let f = over(place, vec![child, record_of(&other)], vec![]);
    let held = HeldMerge::on(&f, "slow", |_| {});
    let merge = merge_other(&f.coordinator, &other_head);
    tokio::time::timeout(STUCK, held.has_turn.wait()).await.unwrap();
    let answer = tokio::time::timeout(STUCK, f.coordinator.discard_finished("slow")).await.expect("the check waits for the merge");
    assert_eq!(answer, FinishedDiscardOutcome::Kept(FinishedDiscardHold::Rule(ChildCleanupHold::UntrackedFiles)));
    assert!(!merge.is_finished());
    held.let_go.open();
    assert!(merge.await.unwrap().merged.is_some());
    std::fs::remove_file(notes).unwrap();
    assert!(f.discard("slow").await.discarded.is_some());
}

/// MC-635: a big folder takes long to remove too, so it goes without the turn; its branch, which is what undoes a wrong step, only in
/// it. Meanwhile no run starts in the pane that is losing its folder.
#[tokio::test]
async fn a_folder_goes_while_a_merge_has_the_turn_and_its_branch_after_it() {
    let _lane = lane::enter().await;
    let place = place_with_builds().await;
    let child = research(&place, "slow").await;
    let (other, other_head) = place.reported_child("other", &[], Some(&place.repo())).await;
    build(&child);
    let f = over(place, vec![child.clone(), record_of(&other)], vec![]);
    let merge = Arc::new(Mutex::new(None));
    let (coordinator, started) = (f.coordinator.clone(), merge.clone());
    // From the second look on the discard has the turn: the merge gets it next.
    let held = HeldMerge::on(&f, "slow", move |look| {
        if look == 2 {
            *started.lock().unwrap() = Some(merge_other(&coordinator, &other_head));
        }
    });
    let coordinator = f.coordinator.clone();
    let discard = tokio::spawn(async move { coordinator.discard_finished("slow").await });
    tokio::time::timeout(STUCK, held.has_turn.wait()).await.unwrap();
    assert!(host::eventually(60_000, || !Path::new(&child.worktree_path).exists()).await);
    assert_eq!(f.place.mighty_branches().await, "refs/heads/mighty/other\nrefs/heads/mighty/slow");
    assert!(f.state("slow") == ChildState::Reported && !discard.is_finished() && f.coordinator.pending_work() > 0);
    f.call_as(caller("parent", "claude", "claude", true), "follow_up", &[("child", "slow"), ("text", "One more thing.")]).await;
    held.let_go.open();
    assert_eq!(discard.await.unwrap(), FinishedDiscardOutcome::Discarded { parent_branch: "main".into() });
    let merge = merge.lock().unwrap().take().unwrap();
    assert!(merge.await.unwrap().merged.is_some());
    assert_eq!(f.place.mighty_branches().await, "refs/heads/mighty/other");
    assert!(f.host.all_handed().iter().all(|handed| handed.session_id != "slow"), "no run started in its pane");
    assert_eq!(f.coordinator.pending_work(), 0);
}

/// MC-635: in the turn the ignored files are not read again, so whatever came or changed since they were is told from their stamps.
#[tokio::test]
async fn what_changes_after_the_check_keeps_the_child() {
    let _lane = lane::enter().await;
    for change in ["new", "rewritten", "replaced", "in a package"] {
        let place = place_with_builds().await;
        place.commit(&place.repo(), "package.json", r#"{"name":"app"}"#).await;
        let child = research(&place, "slow").await;
        let debug = build(&child).join("debug");
        // MC-634: every file of an installed package is in the stamp too.
        let modules = Path::new(&child.worktree_path).join("node_modules");
        let lock = serde_json::json!({"name":"app","lockfileVersion":3,"packages":{"node_modules/pkg":{"version":"1.0.0"}}});
        npm_installs(
            &modules,
            &[("pkg/package.json", r#"{"name":"pkg","version":"1.0.0"}"#), ("pkg/lib/index.js", "dependency text")],
            &lock,
        );
        let f = over(place, vec![child.clone()], vec![]);
        let changed = match change {
            "new" => debug.join("notes.txt"),
            "in a package" => modules.join("pkg/lib/index.js"),
            _ => debug.join("app.exe"),
        };
        let (looks, path, coordinator) = (Arc::new(AtomicUsize::new(0)), changed.clone(), f.coordinator.clone());
        f.host.set_state_gate(Some(move |asked: String| -> mighty_platform::BoxFuture<'static, ()> {
            if asked == "slow" {
                let look = looks.fetch_add(1, Ordering::SeqCst) + 1;
                assert!(look > 1 || coordinator.pending_work() == 1, "an update of the app waits for the check too");
                // The same length as the program that was there, and with its times.
                let was = std::fs::metadata(debug.join("app.exe")).unwrap().modified().unwrap();
                match change {
                    _ if look != 2 => {}
                    "replaced" => {
                        std::fs::write(debug.join("mine"), "a person's text").unwrap();
                        std::fs::rename(debug.join("mine"), &path).unwrap();
                    }
                    _ => std::fs::write(&path, "a person's text").unwrap(),
                }
                // Windows tells std of no time but this one.
                if cfg!(unix) && look == 2 {
                    std::fs::File::options().write(true).open(&path).unwrap().set_modified(was).unwrap();
                }
            }
            Box::pin(async {})
        }));
        let kept = FinishedDiscardOutcome::Kept(FinishedDiscardHold::Rule(ChildCleanupHold::UntrackedFiles));
        assert_eq!(f.coordinator.discard_finished("slow").await, kept, "{change}");
        assert_eq!(std::fs::read_to_string(&changed).unwrap(), "a person's text", "{change}");
    }
}

/// MC-635: a build that goes on in the child's folder is not chased for ever.
#[tokio::test]
async fn files_that_go_on_changing_keep_the_child() {
    let _lane = lane::enter().await;
    let place = place_with_builds().await;
    let child = research(&place, "slow").await;
    let debug = build(&child).join("debug");
    let f = over(place, vec![child.clone()], vec![]);
    let looks = Arc::new(AtomicUsize::new(0));
    let looked = looks.clone();
    f.host.set_state_gate(Some(move |asked: String| -> mighty_platform::BoxFuture<'static, ()> {
        if asked == "slow" {
            let look = looks.fetch_add(1, Ordering::SeqCst);
            std::fs::write(debug.join(format!("app{look}.exe")), b"MZ\x90\0").unwrap();
        }
        Box::pin(async {})
    }));
    let answer = f.coordinator.discard_finished("slow").await;
    assert!(matches!(&answer, FinishedDiscardOutcome::Unread(why) if why.contains("changing")), "{answer:?}");
    assert!(Path::new(&child.worktree_path).join("target/debug/app.exe").exists() && f.state("slow") == ChildState::Reported);
    assert!(looked.load(Ordering::SeqCst) > 3, "it was looked at again");
    f.host.set_state_gate(None::<fn(String) -> mighty_platform::BoxFuture<'static, ()>>);
    assert!(f.discard("slow").await.discarded.is_some());
}

/// MC-635: what this machine's own Cargo leaves in a `target` folder that was there before it, which it does not tag, goes too.
#[tokio::test]
async fn a_real_build_in_a_folder_made_before_cargo_goes() {
    let _lane = lane::enter().await;
    let place = place().await;
    let repo = place.repo();
    std::fs::write(Path::new(&repo).join(".git/info/exclude"), ".mighty-delegation/\ntarget/\nCargo.lock\n").unwrap();
    place.commit(&repo, "Cargo.toml", "[package]\nname = 'tiny'\nedition = '2024'\n[[bin]]\nname = 'tiny'\npath = 'main.rs'\n").await;
    place.commit(&repo, "main.rs", "fn main() {}\n").await;
    let child = research(&place, "built").await;
    let root = Path::new(&child.worktree_path);
    let report = root.join("target/nextest/default");
    std::fs::create_dir_all(&report).unwrap();
    std::fs::write(report.join("junit.xml"), "<testsuites/>\n").unwrap();
    #[allow(clippy::disallowed_methods, reason = "a check builds its package")]
    let build = std::process::Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .args(["build", "--offline"])
        .current_dir(root)
        .envs([("CARGO_INCREMENTAL", "1"), ("CARGO_TARGET_DIR", "target")])
        .env_remove("CARGO_BUILD_TARGET")
        .env_remove("RUSTFLAGS")
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .output();
    let build = match build {
        Ok(build) => build,
        Err(error) => return mighty_test_skip::skipped!("cargo did not start: {error}"),
    };
    assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
    std::fs::remove_file(root.join("Cargo.lock")).unwrap();
    let tagged = root.join("target/CACHEDIR.TAG").exists();
    let f = over(place, vec![child.clone()], vec![]);
    assert_eq!(f.coordinator.worktree_leftovers("built").await, Some(vec![]), "tagged: {tagged}");
    let notes = root.join("target/debug/notes.txt");
    std::fs::write(&notes, "notes\n").unwrap();
    assert_eq!(f.coordinator.worktree_leftovers("built").await, Some(vec!["target/debug/notes.txt".into()]));
    std::fs::remove_file(notes).unwrap();
    assert!(f.discard("built").await.discarded.is_some());
}
