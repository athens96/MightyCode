//! MC-592: what the person allowed a folder to make Claude Code run by itself, and the card that asks.
//!
//! The runner reads the folder before each local Claude run and asks here ([`gate`]). What was allowed is kept by content under the
//! workspace, in the profile alone (`claude-project-trust.json`), so no file of a repository can change the answer: one hash for every
//! file that makes something run, so a worktree with fewer of them, or a file as it was once before, is not asked about again.
//!
//! - A person who sent the request in this window gets a card in front of the run ([`RepoConfigCard`]) and the run waits for it.
//! - Every other run (a bot's, a loop's, a schedule's, a child's, a phone's, a browser's, another computer's) goes on without them.
//! - The first start of the app with this file missing allows what the workspaces Claude already ran in hold at that moment, once
//!   ([`earlier_folders`]); a folder opened after that is asked about.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};

use mighty_composer::cards::{RepoConfigCard, RepoConfigItem, RepoConfigSource};
use mighty_core::model::AppSnapshot;
use mighty_core::wire;
use mighty_run::repo_config::{self, Found, LeaveOut, Own, RepoAsk, RepoGate, visible};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::Manager as _;
use tokio::sync::{OnceCell, oneshot};

use crate::host::{Host, Reply, lock};
use crate::methods::{flag, text};
use crate::repo_tasks::canonical_workspace_key;

const FILE_NAME: &str = "claude-project-trust.json";
/// The hashes kept for one workspace; the oldest go first.
const MAXIMUM_HASHES: usize = 256;
/// The characters one card shows. What a person cannot see they cannot allow.
const MAXIMUM_SHOWN: usize = 60_000;

/// `claude-project-trust.json`: workspace folder → the hashes allowed there.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Allowed {
    version: u32,
    approved: BTreeMap<String, Vec<String>>,
}

impl Allowed {
    /// Whether all of `found` was allowed in the workspace `key`.
    fn holds(&self, key: &str, found: &Found) -> bool {
        found.sources.iter().all(|source| self.has(key, source.hash.as_deref()))
    }

    fn has(&self, key: &str, hash: Option<&str>) -> bool {
        hash.is_some_and(|hash| self.approved.get(key).is_some_and(|kept| kept.iter().any(|k| k == hash)))
    }

    fn add(&mut self, key: &str, hashes: Vec<String>) {
        let kept = self.approved.entry(key.to_string()).or_default();
        kept.retain(|hash| !hashes.contains(hash));
        kept.extend(hashes);
        let over = kept.len().saturating_sub(MAXIMUM_HASHES);
        kept.drain(..over);
    }
}

/// A run that waits for its card.
struct Waiting {
    card: RepoConfigCard,
    key: String,
    found: Found,
    answer: oneshot::Sender<bool>,
}

struct Trust {
    /// The folders Claude ran in before this start: (workspace, folder).
    earlier: Vec<(String, PathBuf)>,
    loaded: OnceCell<()>,
    allowed: Mutex<Allowed>,
    /// By pane.
    waiting: Mutex<HashMap<String, Waiting>>,
    /// What a pane's person said to leave out: not asked again there while the app runs.
    left_out: Mutex<HashMap<String, Vec<Found>>>,
}

fn of(host: &Host) -> Arc<Trust> {
    if let Some(trust) = host.app.try_state::<Arc<Trust>>() {
        return trust.inner().clone();
    }
    let earlier = earlier_folders(&host.view().snapshot);
    host.app.manage(Arc::new(Trust {
        earlier,
        loaded: OnceCell::new(),
        allowed: Mutex::default(),
        waiting: Mutex::default(),
        left_out: Mutex::default(),
    }));
    host.app.state::<Arc<Trust>>().inner().clone()
}

/// The folders of `snapshot` with a Claude run that ended, each with its workspace's: a workspace on this computer, and its panes' own
/// worktrees.
fn earlier_folders(snapshot: &AppSnapshot) -> Vec<(String, PathBuf)> {
    let mut folders: Vec<(String, PathBuf)> = vec![];
    for pane in snapshot.sessions() {
        let ran = pane.kind() == "claude"
            && pane.provider() == "claude"
            && (pane.resume_id.is_some() || pane.run_timing.as_ref().is_some_and(|timing| timing.finished_at.is_some()));
        let Some(workspace) = snapshot.workspace(pane.workspace_id()).filter(|w| ran && w.remote.is_none() && w.ssh.is_none()) else {
            continue;
        };
        if workspace.path().is_empty() {
            continue;
        }
        for folder in [Some(workspace.path()), pane.working_folder.as_deref()].into_iter().flatten() {
            let entry = (workspace.path().to_string(), PathBuf::from(folder));
            if !folders.contains(&entry) {
                folders.push(entry);
            }
        }
    }
    folders
}

/// What was allowed, read once; the first time ever, what the folders used before hold now is allowed and kept.
async fn loaded(host: &Arc<Host>) -> Arc<Trust> {
    let trust = of(host);
    trust
        .loaded
        .get_or_init(|| async {
            let (into, data_dir, writes) = (trust.clone(), host.data_dir.clone(), host.writes());
            let read = move || read_first(&into, &data_dir, writes);
            let (moved, saved) = tauri::async_runtime::spawn_blocking(read).await.unwrap_or((None, Ok(())));
            if let Some(count) = moved {
                host.log.line(&format!("claude project trust: allowed what {count} workspace(s) used before already run"));
            }
            if let Err(error) = saved {
                host.log.line(&format!("claude project trust not saved: {error}"));
            }
        })
        .await;
    trust
}

/// The blocking part of [`loaded`]: how many workspaces were moved over (None: the file was there), and whether that was kept.
fn read_first(trust: &Trust, data_dir: &Path, writes: bool) -> (Option<usize>, std::io::Result<()>) {
    let missing = std::fs::symlink_metadata(data_dir.join(FILE_NAME)).is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound);
    if !missing {
        // A file that is there but cannot be read allows nothing, and moves nothing over again.
        *lock(&trust.allowed) = load(data_dir);
        return (None, Ok(()));
    }
    let own = own();
    let mut allowed = Allowed { version: 1, ..Allowed::default() };
    for (workspace, folder) in trust.earlier.iter().filter(|(_, folder)| folder.is_dir()) {
        let hashes: Vec<String> = repo_config::scan(folder, &own).sources.into_iter().filter_map(|source| source.hash).collect();
        if !hashes.is_empty() {
            allowed.add(&canonical_workspace_key(workspace), hashes);
        }
    }
    let saved = if writes { save(data_dir, &allowed) } else { Ok(()) };
    let count = allowed.approved.len();
    *lock(&trust.allowed) = allowed;
    (Some(count), saved)
}

fn load(data_dir: &Path) -> Allowed {
    let read = crate::repo_tasks::read_private(data_dir, FILE_NAME).and_then(|bytes| serde_json::from_slice::<Allowed>(&bytes).ok());
    read.unwrap_or(Allowed { version: 1, ..Allowed::default() })
}

fn save(data_dir: &Path, allowed: &Allowed) -> std::io::Result<()> {
    let mut bytes = serde_json::to_vec_pretty(allowed).map_err(std::io::Error::other)?;
    bytes.push(b'\n');
    crate::repo_tasks::write_private(data_dir, FILE_NAME, &bytes)
}

fn own() -> Own {
    Own::of(&std::env::vars_os().filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?))).collect())
}

/// The runner's question ([`mighty_run::RunManagerOptions::repo_gate`]), and the first read started, so what was used before is noted
/// before anything new runs.
pub fn gate(host: &Arc<Host>) -> RepoGate {
    of(host);
    let first = host.clone();
    tauri::async_runtime::spawn(async move {
        loaded(&first).await;
    });
    let host: Weak<Host> = Arc::downgrade(host);
    Arc::new(move |ask| {
        let host = host.upgrade();
        Box::pin(async move {
            match host {
                Some(host) => decide(&host, ask).await,
                None => false,
            }
        })
    })
}

async fn decide(host: &Arc<Host>, ask: RepoAsk) -> bool {
    let trust = loaded(host).await;
    let key = canonical_workspace_key(ask.workspace.path());
    if lock(&trust.allowed).holds(&key, &ask.found) {
        return true;
    }
    let refused = lock(&trust.left_out).get(&ask.session_id).is_some_and(|kept| kept.iter().any(|f| f.sources == ask.found.sources));
    if !ask.attended || refused {
        return false;
    }
    let folder = host.view().snapshot.session(&ask.session_id).and_then(|pane| pane.working_folder.clone());
    let folder = folder.unwrap_or_else(|| ask.workspace.path().to_string());
    let card = card(&lock(&trust.allowed), &key, &ask.found, &folder);
    let (answer, answered) = oneshot::channel();
    let _card = Shown { host: host.clone(), trust: trust.clone(), pane: ask.session_id.clone(), id: card.id.clone() };
    lock(&trust.waiting).insert(ask.session_id, Waiting { card, key, found: ask.found, answer });
    crate::panes::mark_all(host);
    answered.await.unwrap_or(false)
}

/// The card on its pane; it goes with the wait (answered, or the run stopped).
struct Shown {
    host: Arc<Host>,
    trust: Arc<Trust>,
    pane: String,
    id: String,
}

impl Drop for Shown {
    fn drop(&mut self) {
        {
            let mut waiting = lock(&self.trust.waiting);
            if waiting.get(&self.pane).is_some_and(|w| w.card.id == self.id) {
                waiting.remove(&self.pane);
            }
        }
        crate::panes::mark_all(&self.host);
    }
}

/// What the card shows. Every text of the repository's is made safe to draw.
fn card(allowed: &Allowed, key: &str, found: &Found, folder: &str) -> RepoConfigCard {
    let mut room = MAXIMUM_SHOWN;
    let mut whole = true;
    let mut shown = |text: &str| {
        let text = visible(text);
        let length = text.chars().count();
        if length <= room {
            room -= length;
            return text;
        }
        whole = false;
        let cut: String = text.chars().take(room).collect();
        room = 0;
        format!("{cut}…")
    };
    let real = std::fs::canonicalize(folder).unwrap_or_else(|_| PathBuf::from(folder));
    let mut sources = vec![];
    for source in &found.sources {
        let path = source.path.strip_prefix(&real).unwrap_or(&source.path).to_string_lossy();
        let mut items = vec![];
        for item in &source.items {
            items.push(RepoConfigItem {
                kind: item.kind.name(),
                name: shown(&item.name),
                detail: shown(&item.detail),
                hidden: item.hidden.iter().map(|name| shown(name)).collect(),
            });
        }
        sources.push(RepoConfigSource { path: shown(&path), allowed: allowed.has(key, source.hash.as_deref()), items });
    }
    RepoConfigCard {
        id: wire::new_id(),
        folder: visible(folder),
        changed: allowed.approved.get(key).is_some_and(|kept| !kept.is_empty()),
        can_allow: whole && found.hashes().is_some(),
        sources,
        kind: "repoConfig",
    }
}

/// The pane's card while its run waits for the answer.
pub fn input(host: &Host, pane: &str) -> Option<RepoConfigCard> {
    let trust = host.app.try_state::<Arc<Trust>>()?;
    lock(&trust.waiting).get(pane).map(|waiting| waiting.card.clone())
}

/// `repoConfigAnswer{paneId, id, allow}`: the card's two buttons, from this computer's window alone.
pub async fn answer(host: Arc<Host>, args: Value) -> Reply {
    let (Some(pane), Some(id)) = (text(&args, "paneId"), text(&args, "id")) else { return Ok(Value::Null) };
    let allow = flag(&args, "allow");
    let trust = of(&host);
    let waiting = {
        let mut waiting = lock(&trust.waiting);
        // An older card's answer says nothing about what is shown now, and what cannot be shown whole cannot be allowed.
        if !waiting.get(pane).is_some_and(|w| w.card.id == id && (w.card.can_allow || !allow)) {
            return Ok(Value::Null);
        }
        waiting.remove(pane)
    };
    let Some(waiting) = waiting else { return Ok(Value::Null) };
    if allow {
        let hashes = waiting.found.hashes().unwrap_or_default();
        lock(&trust.allowed).add(&waiting.key, hashes);
        if host.writes() {
            let (trust, data_dir) = (trust.clone(), host.data_dir.clone());
            // Written with the lock held, so a later answer is never written over by an earlier one.
            let saved = tauri::async_runtime::spawn_blocking(move || save(&data_dir, &lock(&trust.allowed))).await;
            if let Err(error) = saved.map_err(|e| e.to_string()).and_then(|saved| saved.map_err(|e| e.to_string())) {
                host.log.line(&format!("claude project trust not saved: {error}"));
            }
        }
    } else {
        lock(&trust.left_out).entry(pane.to_string()).or_default().push(waiting.found);
    }
    let _ = waiting.answer.send(allow);
    Ok(Value::Null)
}

/// For a one-off Claude of the app's own in `folder` (an advisor): what it leaves out; None when nothing is there or all of it was
/// allowed in the folder's workspace. Nobody is asked.
pub async fn leave_out(host: &Arc<Host>, folder: &str) -> Option<LeaveOut> {
    let trust = loaded(host).await;
    let path = PathBuf::from(folder);
    let found = tauri::async_runtime::spawn_blocking(move || repo_config::scan(&path, &own()))
        .await
        .unwrap_or_else(|_| Found::unknown(Path::new(folder)));
    let workspace = {
        let view = host.view();
        let pane = view.snapshot.sessions().iter().find(|pane| pane.working_folder.as_deref() == Some(folder));
        pane.and_then(|pane| view.snapshot.workspace(pane.workspace_id())).map(|w| w.path().to_string())
    };
    let key = canonical_workspace_key(workspace.as_deref().unwrap_or(folder));
    (!lock(&trust.allowed).holds(&key, &found)).then(|| LeaveOut::new(folder, &found))
}

#[cfg(test)]
#[path = "repo_trust_tests.rs"]
mod tests;
