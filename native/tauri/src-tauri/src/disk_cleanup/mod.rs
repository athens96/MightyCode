//! GitHub #101: the disk cleanup window. A child's worktree needs 10 GB free on the worktree root's volume (`MINIMUM_FREE_BYTES`); when
//! a delegation is refused with low_disk, or the free space falls under it, the app says so (the window's banner, a notification and
//! the phone's push) and offers this window: the worktrees that may go (merged, closed or failed children, kept pane worktrees and
//! bots', leftovers nothing names), and the build caches in any worktree (ignored folders such as `target` and `node_modules`), each
//! with its size and when it was last used. A worktree with uncommitted files or commits no other branch holds, a pinned row and a
//! cache a run uses now are never chosen by default. Applying removes what was chosen through the paths the app already removes them
//! by (a child's card discard, the worktree list's 삭제, MC-80's leftover removal), says how much was freed, and offers to ask the panes
//! whose delegation was refused to try again. The page's methods and the phone's route share [`scan`], [`apply`], [`pin`] and
//! [`retry`].

pub mod measure;
pub mod plan;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime};

use mighty_core::model::RequestSourceKind;
use mighty_core::shell::ChildState;
use mighty_delegation::git::worktree::MINIMUM_FREE_BYTES;
use mighty_delegation::git::{Git, run};
use serde::Serialize;
use serde_json::{Value, json};

use crate::host::{Host, Registry, lock};
use crate::worktree_cleanup::Leftover;
use plan::{Candidate, Found, Owner};

/// The session id the notification and the phone's push carry: a click opens this window, not a pane.
pub const PUSH_SESSION: &str = "disk-cleanup";
/// How often the free space is read in the background.
const MONITOR_INTERVAL: Duration = Duration::from_secs(5 * 60);
/// The first read, a little after the app starts.
const MONITOR_DELAY: Duration = Duration::from_secs(90);
/// A notification at most this often; the banner stays meanwhile.
const NOTIFY_GAP: Duration = Duration::from_secs(30 * 60);
/// Free space comes back once it is this much over the minimum, so a volume hovering at 10 GB does not notify over and over.
const RECOVERED_MARGIN: u64 = 2_000_000_000;
const GIT_TIMEOUT: f64 = 30.0;
/// How many worktrees are measured at once.
const MEASURE_THREADS: usize = 4;

/// What one removal goes through.
#[derive(Debug, Clone)]
enum Removal {
    Child(String),
    Kept { workspace_id: String, session_id: String },
    Leftover(Leftover),
    Cache { worktree: String },
}

#[derive(Default)]
struct State {
    /// The panes whose delegation was refused with low_disk, oldest first (the ones to ask again after a cleanup).
    refused: Vec<String>,
    /// The free bytes when the space was last found low, while the banner stands.
    low: Option<u64>,
    dismissed: bool,
    notified: Option<Instant>,
    /// The last scan's rows and how each would be removed.
    rows: Vec<Candidate>,
    removals: HashMap<String, Removal>,
    /// The pinned rows (their ids), read from disk the first time.
    pins: Option<HashSet<String>>,
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(Mutex::default);
/// One scan or apply at a time.
static BUSY: LazyLock<tokio::sync::Mutex<()>> = LazyLock::new(|| tokio::sync::Mutex::new(()));

// ── what the window shows ─────────────────────────────────────────────────────────────────────────────────────────────────

/// The window's data.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Scan {
    pub available: bool,
    pub free: Option<u64>,
    pub minimum: u64,
    pub rows: Vec<Candidate>,
    /// How many delegations wait to be tried again.
    pub refused: usize,
}

/// What applying came to.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Applied {
    pub removed: Vec<String>,
    pub failed: Vec<Failure>,
    /// The bytes the removed rows took.
    pub freed: u64,
    pub free: Option<u64>,
    pub minimum: u64,
    /// The panes that may be asked to try their delegation again (open ones only).
    pub retry: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Failure {
    pub id: String,
    pub title: String,
    pub reason: String,
}

// ── the signals ─────────────────────────────────────────────────────────────────────────────────────────────────────────

/// A worktree was refused for low disk: `session_id` the pane whose delegation it was (None for a pane made from the phone or a bot).
/// The banner shows, and a notification and a push go unless one went in the last half hour.
pub fn low_disk_refused(host: &Arc<Host>, session_id: Option<&str>) {
    {
        let mut state = lock(&STATE);
        if let Some(id) = session_id {
            state.refused.retain(|r| r != id);
            state.refused.push(id.to_string());
        }
    }
    let host = host.clone();
    tauri::async_runtime::spawn(async move {
        // An unknown free space says nothing: a banner reading 0 GB would be wrong.
        if let Some(free) = free_now().await {
            found_low(&host, free, true, true);
        }
    });
}

/// The free space is under the minimum (`refused`: a worktree was just refused for it). `may_notify`: a notification and a push may
/// go (not when the person is looking at the cleanup window already).
fn found_low(host: &Arc<Host>, free: u64, refused: bool, may_notify: bool) {
    let notify = {
        let mut state = lock(&STATE);
        let was_low = state.low.is_some();
        state.low = Some(free);
        if refused || !was_low {
            state.dismissed = false;
        }
        let due = may_notify && state.notified.is_none_or(|at| at.elapsed() >= NOTIFY_GAP);
        if due {
            state.notified = Some(Instant::now());
        }
        due
    };
    host.schedule();
    if notify {
        let locale = host.locale;
        let title = locale.get("diskCleanup.notify.title");
        let body = locale.get_with("diskCleanup.notify.body", &[("free", &gigabytes(free))]);
        crate::notifications::notify_action(host, title.clone(), body.clone(), PUSH_SESSION);
        if let Some(push) = crate::mobile::push(host) {
            let _ = push.send_custom(mighty_remote::push::message::FAILED, &title, &body, PUSH_SESSION);
        }
    }
}

/// The free space is back over the minimum: the banner goes.
fn found_enough(host: &Arc<Host>) {
    let changed = {
        let mut state = lock(&STATE);
        let changed = state.low.is_some();
        state.low = None;
        state.dismissed = false;
        changed
    };
    if changed {
        host.schedule();
    }
}

/// The banner's words while the space is low and the person has not closed it.
pub fn banner(host: &Host) -> Option<String> {
    let state = lock(&STATE);
    let free = state.low.filter(|_| !state.dismissed)?;
    Some(host.locale.get_with("diskCleanup.banner", &[("free", &gigabytes(free)), ("minimum", &gigabytes(MINIMUM_FREE_BYTES))]))
}

/// The banner's button.
pub fn banner_action(host: &Host) -> Option<String> {
    banner(host).map(|_| host.locale.get("diskCleanup.bannerAction"))
}

/// The person closed the banner: it stays away until the space is found low anew or another worktree is refused.
pub fn dismiss(host: &Arc<Host>) {
    lock(&STATE).dismissed = true;
    host.schedule();
}

/// The background read of the free space (when the app may write and delegation acts).
pub fn start(host: &Arc<Host>) {
    if host.smoke.is_some() || !host.delegation_live() {
        return;
    }
    let host = host.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(MONITOR_DELAY).await;
        while !host.closing() {
            match free_now().await {
                Some(free) if free < MINIMUM_FREE_BYTES => found_low(&host, free, false, true),
                Some(free) if free >= MINIMUM_FREE_BYTES + RECOVERED_MARGIN => found_enough(&host),
                _ => {}
            }
            tokio::time::sleep(MONITOR_INTERVAL).await;
        }
    });
}

async fn free_now() -> Option<u64> {
    let places = crate::pane_worktree::places()?;
    places.local.machine.free_bytes(&places.root).await
}

/// `12.3 GB`: what the banner, notification and push say (the window formats its own).
pub fn gigabytes(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / 1_000_000_000.0)
}

// ── opening the window ──────────────────────────────────────────────────────────────────────────────────────────────────

/// Opens the window on the page (it loads its rows itself through `diskCleanupScan`); from the banner, the notification or a menu.
pub fn open(host: &Arc<Host>) {
    crate::server::bring_forward(host);
    let dialog = json!({ "type": "diskCleanup", "title": host.locale.get("diskCleanup.title") });
    let (_, answer) = crate::dialogs::of(host).open(dialog);
    tauri::async_runtime::spawn(async move {
        let _ = answer.await;
    });
}

// ── scan ────────────────────────────────────────────────────────────────────────────────────────────────────────────────

/// The candidates now: every folder under the worktree root measured, its owner named, git asked what would be lost.
pub async fn scan(host: &Arc<Host>) -> Scan {
    let _turn = BUSY.lock().await;
    let unavailable = || Scan { available: false, free: None, minimum: MINIMUM_FREE_BYTES, rows: vec![], refused: 0 };
    let Some(places) = crate::pane_worktree::places() else { return unavailable() };
    let (git, root) = (places.git.clone(), places.root.clone());
    let free = places.local.machine.free_bytes(&root).await;
    let owners = owners(host, &git, &root).await;
    let folders: Vec<(String, String, Owner, Option<Removal>)> = owners;
    let measured = {
        let paths: Vec<PathBuf> = folders.iter().map(|(_, path, _, _)| PathBuf::from(path)).collect();
        tauri::async_runtime::spawn_blocking(move || measure_all(&paths)).await.unwrap_or_default()
    };
    let mut found = Vec::new();
    let mut removals = HashMap::new();
    for ((name, path, owner, removal), measured) in folders.into_iter().zip(measured) {
        let has_git = Path::new(&path).join(".git").exists();
        let whole = !matches!(owner, Owner::InUse { .. });
        let (mut uncommitted, mut unmerged) = (false, false);
        if whole {
            if has_git {
                uncommitted = has_changes(&git, &path).await;
                unmerged = !held_elsewhere(&git, &path).await;
            } else {
                // No git to ask: what is in it is unknown, so it is never chosen by default.
                uncommitted = true;
            }
            if let Some(Removal::Leftover(leftover)) = &removal {
                uncommitted |= leftover.uncommitted;
                unmerged |= leftover.unmerged;
            }
        }
        let caches = if has_git { ignored(&git, &path, measured.caches).await } else { vec![] };
        for (cache, _) in &caches {
            removals.insert(plan::cache_id(&name, &path, cache), Removal::Cache { worktree: path.clone() });
        }
        if let Some(removal) = removal {
            removals.insert(plan::worktree_id(&name), removal);
        }
        found.push(Found { name, path, owner, total: measured.total, caches, uncommitted, unmerged });
    }
    let pins = pins(host);
    let rows = plan::candidates(&found, &pins, SystemTime::now());
    let refused = {
        let mut state = lock(&STATE);
        state.rows = rows.clone();
        state.removals = removals;
        state.refused.clone()
    };
    let refused = retry_targets(host, refused).len();
    match free {
        Some(free) if free < MINIMUM_FREE_BYTES => found_low(host, free, false, false),
        Some(free) if free >= MINIMUM_FREE_BYTES + RECOVERED_MARGIN => found_enough(host),
        _ => {}
    }
    Scan { available: true, free, minimum: MINIMUM_FREE_BYTES, rows, refused }
}

/// Each folder directly under the root (no link): its name, path, owner and how it would go as a whole.
async fn owners(host: &Arc<Host>, git: &Git, root: &str) -> Vec<(String, String, Owner, Option<Removal>)> {
    let leftovers: Vec<Leftover> =
        crate::worktree_cleanup::find(host, git, root).await.into_iter().filter(|l| l.folder.is_some()).collect();
    let root_owned = root.to_string();
    let entries: Vec<(String, String)> = tauri::async_runtime::spawn_blocking(move || {
        let root = std::fs::canonicalize(&root_owned).unwrap_or_else(|_| PathBuf::from(&root_owned));
        std::fs::read_dir(&root)
            .map(|entries| {
                entries
                    .flatten()
                    .filter(|e| e.file_type().is_ok_and(|t| t.is_dir() && !t.is_symlink()))
                    .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path().to_string_lossy().into_owned()))
                    .collect()
            })
            .unwrap_or_default()
    })
    .await
    .unwrap_or_default();
    let children = crate::delegation::app().map(|app| app.rows()).unwrap_or_default();
    let (sessions, kept, folders) = {
        let view = host.view();
        let sessions: HashMap<String, (String, bool)> =
            view.snapshot.sessions().iter().map(|s| (s.id().to_lowercase(), (s.title().to_string(), running(host, s.id())))).collect();
        let mut kept: HashMap<String, (String, String, String, String, bool)> = HashMap::new();
        for w in view.snapshot.workspaces() {
            if w.remote.is_some() || w.ssh.is_some() {
                continue;
            }
            for k in w.kept_pane_worktrees.iter().flatten() {
                kept.insert(
                    k.session_id().to_lowercase(),
                    (w.id().to_string(), k.session_id().to_string(), k.title().to_string(), w.name().to_string(), w.is_bot_home()),
                );
            }
        }
        let folders: Vec<(String, String, String, bool)> = view
            .snapshot
            .sessions()
            .iter()
            .filter_map(|s| {
                let folder = s.working_folder.as_deref().filter(|f| !f.trim().is_empty())?;
                Some((s.id().to_lowercase(), folder.to_string(), s.title().to_string(), running(host, s.id())))
            })
            .collect();
        (sessions, kept, folders)
    };
    // The worktrees an open pane works in, though another pane's id names them (MC-225: a continuation pane).
    let root_owned = root.to_string();
    // Each worktree's users: the panes whose folder is in it (their ids), a title, and whether a run goes in one.
    let shared: HashMap<String, (String, bool, HashSet<String>)> = tauri::async_runtime::spawn_blocking(move || {
        let mut shared: HashMap<String, (String, bool, HashSet<String>)> = HashMap::new();
        for (session, folder, title, busy) in folders {
            let one: HashSet<String> = [folder].into_iter().collect();
            let (_, ids) = crate::worktree_cleanup::shared_worktree_ids_under_root(&root_owned, one);
            for id in ids {
                let entry = shared.entry(id).or_insert_with(|| (title.clone(), false, HashSet::new()));
                entry.1 |= busy;
                entry.2.insert(session.clone());
            }
        }
        shared
    })
    .await
    .unwrap_or_default();
    let mut out = Vec::new();
    for (name, path) in entries {
        let key = name.to_lowercase();
        let users = shared.get(&key);
        let in_use = users.map(|(t, b, _)| (t.clone(), *b)).or_else(|| sessions.get(&key).cloned());
        // Only the pane of the worktree's own id works in it (none other: an MC-225 continuation pane would lose its folder).
        let only_own = users.is_none_or(|(_, _, ids)| ids.iter().all(|id| *id == key));
        let child = children.iter().find(|c| c.id.eq_ignore_ascii_case(&name));
        let (owner, removal) = if let Some(child) = child {
            let title = sessions
                .get(&key)
                .map(|(t, _)| t.clone())
                .filter(|t| !t.is_empty())
                .or_else(|| child.task.clone())
                .unwrap_or_else(|| short(&name));
            let state = match child.state {
                ChildState::Merged => Some("merged"),
                ChildState::Closed => Some("closed"),
                ChildState::Failed => Some("failed"),
                _ => None,
            };
            match (state, &in_use) {
                (Some(state), None | Some((_, false))) if only_own => {
                    (Owner::Child { id: child.id.clone(), title, state }, Some(Removal::Child(child.id.clone())))
                }
                (_, used) => {
                    let busy = used.as_ref().is_some_and(|(_, b)| *b);
                    (Owner::InUse { title, busy, open: used.is_some() }, None)
                }
            }
        } else if let (Some((workspace_id, session_id, title, workspace, bot)), None) = (kept.get(&key), &in_use) {
            let title = if title.is_empty() { short(&name) } else { title.clone() };
            (
                Owner::Kept {
                    workspace_id: workspace_id.clone(),
                    session_id: session_id.clone(),
                    title,
                    workspace: workspace.clone(),
                    bot: *bot,
                },
                Some(Removal::Kept { workspace_id: workspace_id.clone(), session_id: session_id.clone() }),
            )
        } else if let (Some(leftover), None) = (
            leftovers.iter().find(|l| l.id.eq_ignore_ascii_case(&name) && l.folder.as_deref().is_some_and(|f| same_path(f, &path))),
            &in_use,
        ) {
            let place = leftover
                .repo
                .as_deref()
                .and_then(|r| Path::new(r).file_name())
                .map(|n| format!(" ({})", n.to_string_lossy()))
                .unwrap_or_default();
            (Owner::Leftover { title: format!("{}{place}", short(&name)) }, Some(Removal::Leftover(leftover.clone())))
        } else {
            let open = in_use.is_some();
            let (title, busy) = in_use.unwrap_or_else(|| (short(&name), false));
            let title = if title.is_empty() { short(&name) } else { title };
            (Owner::InUse { title, busy, open }, None)
        };
        out.push((name, path, owner, removal));
    }
    out
}

fn running(host: &Host, id: &str) -> bool {
    host.runs().is_some_and(|r| r.service.is_session_running(id))
}

fn short(id: &str) -> String {
    id.chars().take(8).collect()
}

fn same_path(a: &str, b: &str) -> bool {
    let canonical = |p: &str| std::fs::canonicalize(p).unwrap_or_else(|_| PathBuf::from(p));
    canonical(a) == canonical(b)
}

/// Every folder measured, a few at a time.
fn measure_all(paths: &[PathBuf]) -> Vec<measure::Measured> {
    let mut out = vec![measure::Measured::default(); paths.len()];
    for (chunk_paths, chunk_out) in paths.chunks(MEASURE_THREADS).zip(out.chunks_mut(MEASURE_THREADS)) {
        std::thread::scope(|scope| {
            for (path, slot) in chunk_paths.iter().zip(chunk_out.iter_mut()) {
                scope.spawn(move || *slot = measure::measure(path));
            }
        });
    }
    out
}

/// Files changed and not committed in the worktree (an unknown answer counts as changed).
pub(crate) async fn has_changes(git: &Git, folder: &str) -> bool {
    // `--untracked-files=normal`: a never committed file is work too, even where `status.showUntrackedFiles` is `no`.
    run(git, &["status", "--porcelain", "--untracked-files=normal"], folder, GIT_TIMEOUT)
        .await
        .is_none_or(|r| r.exit_code != 0 || !r.stdout.trim().is_empty())
}

/// Whether a branch other than the worktree's own and the app's `mighty/*` ones (or a remote's) holds its HEAD, so its commits
/// outlive its branch.
pub(crate) async fn held_elsewhere(git: &Git, folder: &str) -> bool {
    let own = run(git, &["symbolic-ref", "-q", "HEAD"], folder, GIT_TIMEOUT).await.map(|r| r.stdout.trim().to_string()).unwrap_or_default();
    let Some(holders) =
        run(git, &["for-each-ref", "--contains", "HEAD", "--format=%(refname)", "refs/heads", "refs/remotes"], folder, GIT_TIMEOUT)
            .await
            .filter(|r| r.exit_code == 0)
    else {
        return false;
    };
    // Another of the app's own branches is no keeper: it may be a candidate too, and two worktrees at one commit would each count
    // the other's branch and both go.
    holders
        .stdout
        .lines()
        .map(str::trim)
        .any(|r| !r.is_empty() && r != own && !r.ends_with("/HEAD") && !r.starts_with("refs/heads/mighty/"))
}

/// The caches git ignores in the worktree (a folder it tracks files in is no cache).
async fn ignored(git: &Git, folder: &str, caches: Vec<(PathBuf, measure::Usage)>) -> Vec<(String, measure::Usage)> {
    if caches.is_empty() {
        return vec![];
    }
    let relative: Vec<String> =
        caches.iter().filter_map(|(p, _)| p.strip_prefix(folder).ok().map(|r| r.to_string_lossy().replace('\\', "/"))).collect();
    let mut ignored = check_ignore(git, folder, &relative).await;
    // A path inside a submodule fails the whole call (exit 128); then each path is asked alone, and those are left out.
    if ignored.is_none() && relative.len() > 1 {
        let mut each = HashSet::new();
        for path in &relative {
            each.extend(check_ignore(git, folder, std::slice::from_ref(path)).await.unwrap_or_default());
        }
        ignored = Some(each);
    }
    let Some(ignored) = ignored else { return vec![] };
    caches
        .into_iter()
        .filter(|(p, _)| p.strip_prefix(folder).is_ok_and(|r| ignored.contains(&r.to_string_lossy().replace('\\', "/"))))
        .map(|(p, u)| (p.to_string_lossy().into_owned(), u))
        .collect()
}

/// The paths git ignores, a non-ASCII name unescaped (`core.quotePath=false`); `None` when git could not answer.
async fn check_ignore(git: &Git, folder: &str, relative: &[String]) -> Option<HashSet<String>> {
    let mut arguments = vec!["-c", "core.quotePath=false", "check-ignore", "--"];
    arguments.extend(relative.iter().map(String::as_str));
    // Exit 1: none is ignored.
    let out = run(git, &arguments, folder, GIT_TIMEOUT).await.filter(|r| r.exit_code == 0 || r.exit_code == 1)?;
    Some(out.stdout.lines().map(|l| l.trim().trim_end_matches('/')).filter(|l| !l.is_empty()).map(str::to_string).collect())
}

// ── pins ────────────────────────────────────────────────────────────────────────────────────────────────────────────────

fn pins_path(host: &Host) -> PathBuf {
    host.data_dir.join("disk-cleanup-pins.json")
}

fn read_pins(host: &Host) -> HashSet<String> {
    std::fs::read(pins_path(host))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Vec<String>>(&bytes).ok())
        .unwrap_or_default()
        .into_iter()
        .collect()
}

fn pins(host: &Host) -> HashSet<String> {
    let mut state = lock(&STATE);
    state.pins.get_or_insert_with(|| read_pins(host)).clone()
}

/// Pins or unpins the row `id`: a pinned row is kept and never chosen. Saved in the profile.
pub fn pin(host: &Arc<Host>, id: &str, pinned: bool) -> bool {
    if id.is_empty() || id.len() > 400 || !(id.starts_with("wt:") || id.starts_with("cache:")) {
        return false;
    }
    // Read, changed and written under one lock, so two pins at once (the page and the phone) both stay.
    let mut state = lock(&STATE);
    let mut all = state.pins.take().unwrap_or_else(|| read_pins(host));
    if pinned {
        all.insert(id.to_string());
    } else {
        all.remove(id);
    }
    for row in state.rows.iter_mut().filter(|r| r.id == id) {
        row.pinned = pinned;
        if pinned {
            row.selected = false;
        }
    }
    let mut list: Vec<String> = all.iter().cloned().collect();
    state.pins = Some(all);
    if !host.writes() {
        return true;
    }
    list.sort();
    serde_json::to_vec(&list).is_ok_and(|bytes| mighty_core::automation::write_atomic(&pins_path(host), &bytes).is_ok())
}

// ── apply ───────────────────────────────────────────────────────────────────────────────────────────────────────────────

/// Removes the rows `ids` of the last scan (pinned rows, busy caches and caches of a worktree that goes anyway are skipped).
pub async fn apply(host: &Arc<Host>, ids: &[String]) -> Applied {
    let _turn = BUSY.lock().await;
    let chosen: HashSet<String> = ids.iter().cloned().collect();
    let (going, removals): (Vec<Candidate>, HashMap<String, Removal>) = {
        let state = lock(&STATE);
        (plan::to_remove(&state.rows, &chosen).into_iter().cloned().collect(), state.removals.clone())
    };
    let places = crate::pane_worktree::places();
    let mut removed = Vec::new();
    let mut failed = Vec::new();
    let mut freed = 0u64;
    for row in &going {
        let outcome = match (removals.get(&row.id), &places) {
            (_, None) => Err(host.locale.get("diskCleanup.error.unavailable")),
            (None, _) => Err(host.locale.get("diskCleanup.error.gone")),
            (Some(Removal::Child(id)), Some(places)) => match child_still_goes(host, &places.git, id, row).await {
                Ok(()) => crate::delegation::discard_for_cleanup(host, id).await,
                Err(why) => Err(why),
            },
            (Some(Removal::Kept { workspace_id, session_id }), _) => {
                crate::pane_worktree::delete_kept_worktree(host, workspace_id, session_id).await
            }
            (Some(Removal::Leftover(leftover)), Some(places)) => {
                if !still_leftover(host, leftover, &row.path) {
                    Err(host.locale.get("diskCleanup.error.changed"))
                } else if crate::pane_worktree::may_write(host, &[&places.root]) {
                    let failures = crate::worktree_cleanup::remove(&places.git, &places.root, std::slice::from_ref(leftover)).await;
                    if failures.is_empty() { Ok(()) } else { Err(failures.join("; ")) }
                } else {
                    Err(crate::setup::verification_mode())
                }
            }
            (Some(Removal::Cache { worktree }), Some(places)) => remove_cache(host, &places.root, worktree, &row.path).await,
        };
        match outcome {
            Ok(()) => {
                freed = freed.saturating_add(row.bytes);
                removed.push(row.id.clone());
            }
            Err(reason) => failed.push(Failure { id: row.id.clone(), title: row.title.clone(), reason }),
        }
    }
    let free = free_now().await;
    let retry = {
        let mut state = lock(&STATE);
        let gone: HashSet<&String> = removed.iter().collect();
        state.rows.retain(|r| !gone.contains(&r.id) && r.parent.as_ref().is_none_or(|p| !gone.contains(p)));
        state.refused.clone()
    };
    let retry = retry_targets(host, retry).len();
    match free {
        Some(free) if free >= MINIMUM_FREE_BYTES => found_enough(host),
        Some(free) => {
            lock(&STATE).low = Some(free);
            host.schedule();
        }
        None => {}
    }
    host.log.line(&format!("disk cleanup: removed {} ({} bytes), {} failed", removed.len(), freed, failed.len()));
    Applied { removed, failed, freed, free, minimum: MINIMUM_FREE_BYTES, retry }
}

/// The child `id` may still go as the scan showed it: merged, closed or failed, no run in it, no other pane working in its worktree,
/// and no uncommitted files the row did not name (it may have run again since the scan).
async fn child_still_goes(host: &Arc<Host>, git: &Git, id: &str, row: &Candidate) -> Result<(), String> {
    let changed = || host.locale.get("diskCleanup.error.changed");
    let rows = crate::delegation::app().map(|app| app.rows()).unwrap_or_default();
    let state = rows.iter().find(|c| c.id == id).map(|c| c.state);
    if !matches!(state, Some(ChildState::Merged | ChildState::Closed | ChildState::Failed)) || running(host, id) {
        return Err(changed());
    }
    let others = {
        let view = host.view();
        let sessions = view.snapshot.sessions().iter().map(|s| s.as_ref());
        mighty_delegation::pane_worktree::shared_worktree_panes(id, &row.path, sessions)
    };
    if !others.is_empty() {
        return Err(changed());
    }
    if !row.uncommitted && Path::new(&row.path).join(".git").exists() && has_changes(git, &row.path).await {
        return Err(changed());
    }
    Ok(())
}

/// The leftover is still one: no pane, kept worktree or live child has its id, and no pane works in its folder.
fn still_leftover(host: &Arc<Host>, leftover: &Leftover, folder: &str) -> bool {
    let id = leftover.id.to_lowercase();
    let live = crate::delegation::app().map(|app| app.live_child_ids()).unwrap_or_default();
    if live.iter().any(|c| c.to_lowercase() == id) {
        return false;
    }
    let view = host.view();
    let named = view.snapshot.sessions().iter().any(|s| s.id().to_lowercase() == id)
        || view.snapshot.workspaces().iter().any(|w| w.kept_pane_worktrees.iter().flatten().any(|k| k.session_id().to_lowercase() == id));
    let sessions = view.snapshot.sessions().iter().map(|s| s.as_ref());
    !named && mighty_delegation::pane_worktree::shared_worktree_panes("", folder, sessions).is_empty()
}

/// A cache folder removed with what is in it, once it is still a plain folder (no link) inside its worktree under the root, git
/// still ignores it and no run works in the worktree.
async fn remove_cache(host: &Arc<Host>, root: &str, worktree: &str, cache: &str) -> Result<(), String> {
    let locale = host.locale;
    if !crate::pane_worktree::may_write(host, &[worktree]) {
        return Err(crate::setup::verification_mode());
    }
    let busy = {
        let view = host.view();
        let sessions = view.snapshot.sessions().iter().map(|s| s.as_ref());
        let users = mighty_delegation::pane_worktree::shared_worktree_panes("", worktree, sessions);
        let named = Path::new(worktree).file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        users.iter().chain(std::iter::once(&named)).any(|id| running(host, id))
    };
    if busy {
        return Err(locale.get("diskCleanup.error.busy"));
    }
    let canonical = |p: &str| std::fs::canonicalize(p).unwrap_or_else(|_| PathBuf::from(p));
    let (root, worktree_path, cache_path) = (canonical(root), canonical(worktree), PathBuf::from(cache));
    let meta = std::fs::symlink_metadata(&cache_path).map_err(|_| locale.get("diskCleanup.error.gone"))?;
    let inside = cache_path.starts_with(&worktree_path) && worktree_path.parent() == Some(root.as_path()) && cache_path != worktree_path;
    if !meta.is_dir() || meta.file_type().is_symlink() || !inside || canonical(cache) != cache_path {
        return Err(locale.get("diskCleanup.error.notCache"));
    }
    let relative = cache_path.strip_prefix(&worktree_path).map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_default();
    let git = crate::pane_worktree::places().map(|p| p.git).ok_or_else(|| locale.get("diskCleanup.error.unavailable"))?;
    let worktree_text = worktree_path.to_string_lossy().into_owned();
    if run(&git, &["check-ignore", "-q", "--", &relative], &worktree_text, GIT_TIMEOUT).await.is_none_or(|r| r.exit_code != 0) {
        return Err(locale.get("diskCleanup.error.notCache"));
    }
    tauri::async_runtime::spawn_blocking(move || std::fs::remove_dir_all(&cache_path))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

// ── retry ───────────────────────────────────────────────────────────────────────────────────────────────────────────────

/// The refused panes still open. Takes the view lock, so it is called with STATE released: the shell frame holds the view
/// while it reads the banner (STATE), and the two locks taken in the other order would deadlock.
fn retry_targets(host: &Host, refused: Vec<String>) -> Vec<String> {
    let view = host.view();
    refused.into_iter().filter(|id| view.snapshot.session(id).is_some()).collect()
}

/// Asks each pane whose delegation was refused for low disk to try it again; how many took the request and the words of those that
/// did not. The list empties either way. `from`: where the person pressed it.
pub async fn retry(host: &Arc<Host>, from: RequestSourceKind) -> (usize, Vec<String>) {
    let refused = std::mem::take(&mut lock(&STATE).refused);
    let targets = retry_targets(host, refused);
    let prompt = host.locale.get("diskCleanup.retryPrompt");
    let mut asked = 0;
    let mut failed = Vec::new();
    for id in targets {
        match crate::pane_worktree::ask_pane(host, &id, &prompt, from).await {
            None => asked += 1,
            Some(why) => failed.push(why),
        }
    }
    (asked, failed)
}

// ── the page's methods ──────────────────────────────────────────────────────────────────────────────────────────────────

pub fn register(methods: &mut Registry) {
    methods.add("diskCleanupOpen", |host: Arc<Host>, _| async move {
        open(&host);
        Ok(Value::Null)
    });
    methods.add("diskCleanupScan", |host: Arc<Host>, _| async move { Ok(serde_json::to_value(scan(&host).await).unwrap_or(Value::Null)) });
    methods.add("diskCleanupApply", |host: Arc<Host>, args| async move {
        let ids = string_list(&args, "ids");
        Ok(serde_json::to_value(apply(&host, &ids).await).unwrap_or(Value::Null))
    });
    methods.add("diskCleanupPin", |host: Arc<Host>, args| async move {
        let id = crate::methods::text(&args, "id").unwrap_or_default();
        let pinned = args.get("pinned").and_then(Value::as_bool).unwrap_or(false);
        Ok(json!(pin(&host, id, pinned)))
    });
    methods.add("diskCleanupRetry", |host: Arc<Host>, _| async move {
        let (asked, failed) = retry(&host, RequestSourceKind::Desktop).await;
        Ok(json!({ "asked": asked, "failed": failed }))
    });
}

/// The phone's `POST /m1/disk-cleanup` (the router checked the action): the same as the page's methods.
pub async fn phone_act(host: &Arc<Host>, body: &Value) -> Value {
    match crate::methods::text(body, "action") {
        Some("apply") => serde_json::to_value(apply(host, &string_list(body, "ids")).await).unwrap_or(Value::Null),
        Some("pin") => {
            let id = crate::methods::text(body, "id").unwrap_or_default();
            json!({ "pinned": pin(host, id, body.get("pinned").and_then(Value::as_bool).unwrap_or(false)) })
        }
        Some("retry") => {
            let (asked, failed) = retry(host, RequestSourceKind::Phone).await;
            json!({ "asked": asked, "failed": failed })
        }
        _ => Value::Null,
    }
}

pub fn string_list(args: &Value, name: &str) -> Vec<String> {
    args.get(name)
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(Value::as_str).take(2_000).map(str::to_string).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_read_in_gigabytes_with_one_decimal() {
        assert_eq!(gigabytes(9_540_000_000), "9.5 GB");
        assert_eq!(gigabytes(0), "0.0 GB");
    }

    /// What git says decides the defaults: a worktree with a commit only its own branch holds is unmerged, one with a new file has
    /// uncommitted work, and only folders git ignores are offered as caches.
    #[tokio::test(flavor = "multi_thread")]
    async fn git_names_unmerged_work_uncommitted_files_and_ignored_caches() {
        if mighty_workmap::git::executable().is_none() {
            mighty_test_skip::skipped!("git is not here");
            return;
        }
        let parent = std::env::temp_dir().join(format!("mighty-disk-cleanup-git-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&parent);
        let repo = parent.join("repo");
        let worktree = parent.join("wt");
        std::fs::create_dir_all(&repo).unwrap();
        let git = Git::new(crate::platform::process_host(), parent.join("hooks"));
        let (repo_text, wt_text) = (repo.to_string_lossy().into_owned(), worktree.to_string_lossy().into_owned());
        let step = async |args: &[&str], dir: &str| {
            let out = run(&git, args, dir, GIT_TIMEOUT).await.expect("git ran");
            assert_eq!(out.exit_code, 0, "git {args:?}: {}", out.stderr);
        };
        step(&["init", "-q", "-b", "main"], &repo_text).await;
        step(&["config", "user.email", "t@example.com"], &repo_text).await;
        step(&["config", "user.name", "t"], &repo_text).await;
        std::fs::write(repo.join(".gitignore"), "target/\n").unwrap();
        step(&["add", "."], &repo_text).await;
        step(&["commit", "-q", "-m", "one"], &repo_text).await;
        step(&["worktree", "add", "-q", "-b", "mighty/wt", &wt_text, "main"], &repo_text).await;
        assert!(held_elsewhere(&git, &wt_text).await, "at main's head: main holds it");
        assert!(!has_changes(&git, &wt_text).await);
        std::fs::create_dir_all(worktree.join("target/debug")).unwrap();
        std::fs::create_dir_all(worktree.join("dist")).unwrap();
        std::fs::write(worktree.join("dist/kept.js"), "x").unwrap();
        let caches = measure::measure(&worktree).caches;
        let offered: Vec<String> = ignored(&git, &wt_text, caches).await.into_iter().map(|(p, _)| p).collect();
        assert_eq!(offered, [worktree.join("target").to_string_lossy().into_owned()], "dist is not ignored, so it is no cache");
        assert!(has_changes(&git, &wt_text).await, "dist/kept.js is new and not ignored");
        step(&["add", "."], &wt_text).await;
        step(&["commit", "-q", "-m", "two"], &wt_text).await;
        assert!(!held_elsewhere(&git, &wt_text).await, "a commit only mighty/wt holds");
        step(&["branch", "mighty/other", "HEAD"], &wt_text).await;
        assert!(!held_elsewhere(&git, &wt_text).await, "another app branch at the same commit keeps nothing: it may go too");
        step(&["branch", "keep", "HEAD"], &wt_text).await;
        assert!(held_elsewhere(&git, &wt_text).await, "a branch of the person's own keeps it");
        let _ = std::fs::remove_dir_all(&parent);
    }

    async fn scratch_repo(name: &str) -> (Git, std::path::PathBuf, String, String) {
        let parent = std::env::temp_dir().join(format!("mighty-disk-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&parent);
        let repo = parent.join("repo");
        let worktree = parent.join("wt");
        std::fs::create_dir_all(&repo).unwrap();
        let git = Git::new(crate::platform::process_host(), parent.join("hooks"));
        let (repo_text, wt_text) = (repo.to_string_lossy().into_owned(), worktree.to_string_lossy().into_owned());
        for args in [&["init", "-q", "-b", "main"][..], &["config", "user.email", "t@example.com"], &["config", "user.name", "t"]] {
            assert_eq!(run(&git, args, &repo_text, GIT_TIMEOUT).await.unwrap().exit_code, 0);
        }
        std::fs::write(repo.join(".gitignore"), "target/\nnode_modules/\n").unwrap();
        for args in [&["add", "."][..], &["commit", "-q", "-m", "one"], &["worktree", "add", "-q", "-b", "mighty/wt", &wt_text, "main"]] {
            assert_eq!(run(&git, args, &repo_text, GIT_TIMEOUT).await.unwrap().exit_code, 0);
        }
        (git, parent, repo_text, wt_text)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_never_committed_file_is_work_whatever_status_show_untracked_files_says() {
        let (git, parent, repo, wt) = scratch_repo("untracked").await;
        std::fs::write(Path::new(&wt).join("notes-never-committed.md"), "work").unwrap();
        assert!(has_changes(&git, &wt).await);
        assert_eq!(run(&git, &["config", "status.showUntrackedFiles", "no"], &repo, GIT_TIMEOUT).await.unwrap().exit_code, 0);
        let uncommitted = has_changes(&git, &wt).await;
        let found = Found {
            name: "wt".into(),
            path: wt.clone(),
            owner: Owner::Child { id: "wt".into(), title: "t".into(), state: "failed" },
            total: Default::default(),
            caches: vec![],
            uncommitted,
            unmerged: !held_elsewhere(&git, &wt).await,
        };
        let rows = plan::candidates(&[found], &HashSet::new(), SystemTime::now());
        let _ = std::fs::remove_dir_all(&parent);
        assert!(uncommitted);
        assert!(!rows[0].selected);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_cache_under_a_non_ascii_folder_is_offered() {
        let (git, parent, _repo, wt) = scratch_repo("quoted").await;
        std::fs::create_dir_all(Path::new(&wt).join("패키지/node_modules/pkg")).unwrap();
        std::fs::create_dir_all(Path::new(&wt).join("target/debug")).unwrap();
        let caches = measure::measure(Path::new(&wt)).caches;
        let mut measured: Vec<String> = caches.iter().map(|(p, _)| p.to_string_lossy().into_owned()).collect();
        measured.sort();
        let mut offered: Vec<String> = ignored(&git, &wt, caches).await.into_iter().map(|(p, _)| p).collect();
        offered.sort();
        let _ = std::fs::remove_dir_all(&parent);
        assert_eq!(offered.len(), 2);
        assert_eq!(offered, measured);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_cache_in_a_submodule_does_not_hide_the_other_caches() {
        let (git, parent, _repo, wt) = scratch_repo("submodule").await;
        let sub = parent.join("subrepo");
        std::fs::create_dir_all(&sub).unwrap();
        let sub_text = sub.to_string_lossy().into_owned();
        std::fs::write(sub.join("a"), "a").unwrap();
        for args in [
            &["init", "-q", "-b", "main"][..],
            &["config", "user.email", "t@example.com"],
            &["config", "user.name", "t"],
            &["add", "."],
            &["commit", "-q", "-m", "s"],
        ] {
            assert_eq!(run(&git, args, &sub_text, GIT_TIMEOUT).await.unwrap().exit_code, 0);
        }
        let added = run(&git, &["-c", "protocol.file.allow=always", "submodule", "add", "-q", &sub_text, "vendor/lib"], &wt, GIT_TIMEOUT)
            .await
            .unwrap();
        assert_eq!(added.exit_code, 0, "{}", added.stderr);
        assert_eq!(run(&git, &["commit", "-q", "-m", "sub"], &wt, GIT_TIMEOUT).await.unwrap().exit_code, 0);
        std::fs::create_dir_all(Path::new(&wt).join("vendor/lib/node_modules/pkg")).unwrap();
        std::fs::create_dir_all(Path::new(&wt).join("target/debug")).unwrap();
        let caches = measure::measure(Path::new(&wt)).caches;
        let offered: Vec<String> = ignored(&git, &wt, caches).await.into_iter().map(|(p, _)| p).collect();
        let _ = std::fs::remove_dir_all(&parent);
        assert!(offered.iter().any(|p| Path::new(p).ends_with("target")), "{offered:?}");
        assert!(!offered.iter().any(|p| p.contains("vendor")), "{offered:?}");
    }

    #[test]
    fn a_method_takes_only_string_ids() {
        assert_eq!(string_list(&json!({"ids": ["wt:a", 3, "cache:a/target"]}), "ids"), ["wt:a", "cache:a/target"]);
        assert!(string_list(&json!({}), "ids").is_empty());
    }
}
