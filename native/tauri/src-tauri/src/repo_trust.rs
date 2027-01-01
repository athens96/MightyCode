//! MC-592: what the person allowed a folder to make an agent run by itself, and the card that asks.
//!
//! The runner reads the folder before each run of Claude, Codex, opencode or Antigravity, here or on an SSH machine (MC-599), and asks here
//! ([`gate`]). What was allowed is kept by content under the workspace, in the profile alone (`claude-project-trust.json`), so no file
//! of a repository can change the answer: one hash for every file that makes something run, so a worktree with fewer of them, or a file
//! as it was once before, is not asked about again.
//!
//! - A person who sent the request in this window gets a card in front of the run ([`RepoConfigCard`]) and the run waits for it.
//! - Every other run (a bot's, a loop's, a schedule's, a child's, a phone's, a browser's, another computer's) goes on without them.
//! - MC-604: Antigravity has no switch to leave them out, so a run that is not allowed is not started at all: the card's no is for that
//!   run alone (the next one asks again), and every run nobody is there for ends with the reason.
//! - The first start of the app with this file missing allows what the workspaces used before already ran hold at that moment, once
//!   ([`earlier_folders`]); a folder opened after that is asked about. For the agents and machines MC-599 and MC-604 added, the first
//!   start with a file of a version before does it ([`asked_before`]). An SSH machine is not asked as the app starts: what its folder holds the next time it is
//!   read ([`Allowed::carry`]), within [`CARRY_DAYS`], stands for it.
//! - A yes on one machine says nothing about another: an SSH folder is kept under its host and path together.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};

use mighty_composer::cards::{RepoConfigCard, RepoConfigItem, RepoConfigSource};
use mighty_core::model::{AppSnapshot, Workspace};
use mighty_core::wire;
use mighty_run::repo_config::{self, Agent, CodexTrust, Found, LeaveOut, Own, RepoAsk, RepoGate, visible};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::Manager as _;
use tokio::sync::{OnceCell, oneshot};

use crate::host::{Host, Reply, lock};
use crate::methods::{flag, text};
use crate::repo_tasks::canonical_workspace_key;

const FILE_NAME: &str = "claude-project-trust.json";
/// 1: Claude on this computer. 2: Codex, opencode and SSH machines too. 3: Antigravity too.
const VERSION: u32 = 3;
/// How long an SSH folder used before MC-599 (Antigravity's: MC-604) may still be read for the first time and count as allowed.
const CARRY_DAYS: u64 = 30;
/// The hashes kept for one workspace; the oldest go first.
const MAXIMUM_HASHES: usize = 256;
/// The characters one card shows. What a person cannot see they cannot allow.
const MAXIMUM_SHOWN: usize = 60_000;

/// `claude-project-trust.json`: workspace folder ([`folder_key`]) → the hashes allowed there.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Allowed {
    version: u32,
    approved: BTreeMap<String, Vec<String>>,
    /// The SSH folders used before MC-599 that were not read since ([`folder_key`]), until this second (Unix).
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    carry: BTreeSet<String>,
    #[serde(default)]
    carry_until: u64,
    /// MC-604: the same for Antigravity's of them, which came later.
    #[serde(default)]
    antigravity_until: u64,
}

impl Allowed {
    /// Whether all of `found` was allowed in the workspace `key`.
    fn holds(&self, key: &str, found: &Found) -> bool {
        found.sources.iter().all(|source| self.has(key, source.hash.as_deref()))
    }

    fn has(&self, key: &str, hash: Option<&str>) -> bool {
        hash.is_some_and(|hash| self.approved.get(key).is_some_and(|kept| kept.iter().any(|k| k == hash)))
    }

    /// The first look at a folder used before MC-599: what it holds is allowed, once. Whether something changed here.
    fn carry(&mut self, agent: Agent, key: &str, found: &Found) -> bool {
        if !self.carry.remove(key) {
            return false;
        }
        let until = if agent == Agent::Antigravity { self.antigravity_until } else { self.carry_until };
        if now() < until && ran_before(agent, found) {
            self.add(key, found.sources.iter().filter_map(|source| source.hash.clone()).collect());
        }
        true
    }

    fn add(&mut self, key: &str, hashes: Vec<String>) {
        let kept = self.approved.entry(key.to_string()).or_default();
        kept.retain(|hash| !hashes.contains(hash));
        kept.extend(hashes);
        let over = kept.len().saturating_sub(MAXIMUM_HASHES);
        kept.drain(..over);
    }
}

/// What an agent's folder is kept under: on this computer its real path, on an SSH machine the machine and the path together. Never a
/// real path here, which starts with `/` or a drive, as neither does another agent's than Claude's.
fn folder_key(agent: Agent, host: Option<&str>, workspace: &Workspace) -> String {
    let folder = match (host, &workspace.ssh) {
        (Some(host), Some(reference)) => format!("ssh:{host}:{}", reference.dir),
        // A machine without its folder: nothing is ever kept under it that another could have.
        (Some(host), None) => format!("ssh:{host}:{}", workspace.id()),
        _ => canonical_workspace_key(workspace.path()),
    };
    of_agent(agent, folder)
}

/// Claude's are as MC-592 kept them.
fn of_agent(agent: Agent, folder: String) -> String {
    match agent {
        Agent::Claude => folder,
        _ => format!("{} {folder}", agent.provider()),
    }
}

/// Whether the agent ran what `found` holds before the app asked: Codex only in a folder its own settings trust.
fn ran_before(agent: Agent, found: &Found) -> bool {
    agent != Agent::Codex || found.trusted
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_secs())
}

/// Whether a file of `version` (0: none) already asked about this agent there, so nothing of it is moved over.
fn asked_before(version: u32, agent: Agent, ssh: bool) -> bool {
    match version {
        0 => false,
        1 => agent == Agent::Claude && !ssh,
        _ => agent != Agent::Antigravity,
    }
}

/// A folder an agent ran in before this start.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Earlier {
    agent: Agent,
    key: String,
    /// None: on an SSH machine.
    folder: Option<PathBuf>,
}

/// A run that waits for its card.
struct Waiting {
    card: RepoConfigCard,
    key: String,
    found: Found,
    answer: oneshot::Sender<bool>,
}

struct Trust {
    earlier: Vec<Earlier>,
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
    let snapshot = host.view().snapshot.clone();
    let earlier = earlier_folders(&snapshot, &|workspace| ssh_host(host, workspace));
    host.app.manage(Arc::new(Trust {
        earlier,
        loaded: OnceCell::new(),
        allowed: Mutex::default(),
        waiting: Mutex::default(),
        left_out: Mutex::default(),
    }));
    host.app.state::<Arc<Trust>>().inner().clone()
}

/// The machine of an SSH workspace, as its runs name it.
fn ssh_host(host: &Host, workspace: &Workspace) -> Option<String> {
    Some(crate::ssh::machine(host, &workspace.ssh.as_ref()?.machine)?.parsed()?.to_string())
}

/// The folders of `snapshot` with a run that ended, each with its workspace's: a workspace on this computer and its panes' own
/// worktrees, or one on an SSH machine (`machine` names it).
fn earlier_folders(snapshot: &AppSnapshot, machine: &dyn Fn(&Workspace) -> Option<String>) -> Vec<Earlier> {
    let mut folders: Vec<Earlier> = vec![];
    let mut add = |entry: Earlier| {
        if !folders.contains(&entry) {
            folders.push(entry);
        }
    };
    for pane in snapshot.sessions() {
        let ran = pane.kind() == "claude"
            && (pane.resume_id.is_some() || pane.run_timing.as_ref().is_some_and(|timing| timing.finished_at.is_some()));
        let Some(agent) = Agent::of(pane.provider()).filter(|_| ran) else { continue };
        let Some(workspace) = snapshot.workspace(pane.workspace_id()).filter(|w| w.remote.is_none()) else { continue };
        if workspace.is_ssh() {
            if let Some(host) = machine(workspace) {
                add(Earlier { agent, key: folder_key(agent, Some(&host), workspace), folder: None });
            }
        } else if !workspace.path().is_empty() {
            for folder in [Some(workspace.path()), pane.working_folder.as_deref()].into_iter().flatten() {
                add(Earlier { agent, key: folder_key(agent, None, workspace), folder: Some(PathBuf::from(folder)) });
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
                host.log.line(&format!("claude project trust: allowed what {count} folder(s) used before already run"));
            }
            if let Err(error) = saved {
                host.log.line(&format!("claude project trust not saved: {error}"));
            }
        })
        .await;
    trust
}

/// The blocking part of [`loaded`]: how many folders were moved over (None: all were before), and whether that was kept.
fn read_first(trust: &Trust, data_dir: &Path, writes: bool) -> (Option<usize>, std::io::Result<()>) {
    let missing = std::fs::symlink_metadata(data_dir.join(FILE_NAME)).is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound);
    let mut allowed = if missing { Allowed::default() } else { load(data_dir) };
    if allowed.version >= VERSION {
        *lock(&trust.allowed) = allowed;
        return (None, Ok(()));
    }
    let (own, mut count) = (own(), 0);
    for earlier in &trust.earlier {
        if asked_before(allowed.version, earlier.agent, earlier.folder.is_none()) {
            continue;
        }
        let Some(folder) = &earlier.folder else {
            allowed.carry.insert(earlier.key.clone());
            let until = now() + CARRY_DAYS * 24 * 60 * 60;
            if earlier.agent == Agent::Antigravity {
                allowed.antigravity_until = until;
            } else {
                allowed.carry_until = until;
            }
            count += 1;
            continue;
        };
        if !folder.is_dir() {
            continue;
        }
        let found = repo_config::scan(earlier.agent, folder, &own);
        if !found.is_empty() && ran_before(earlier.agent, &found) {
            allowed.add(&earlier.key, found.sources.into_iter().filter_map(|source| source.hash).collect());
            count += 1;
        }
    }
    allowed.version = VERSION;
    let saved = if writes { save(data_dir, &allowed) } else { Ok(()) };
    *lock(&trust.allowed) = allowed;
    (Some(count), saved)
}

fn load(data_dir: &Path) -> Allowed {
    let read = crate::repo_tasks::read_private(data_dir, FILE_NAME).and_then(|bytes| serde_json::from_slice::<Allowed>(&bytes).ok());
    // A file that is there but cannot be read allows nothing, and moves nothing over again.
    read.map(|read| Allowed { version: read.version.max(1), ..read }).unwrap_or(Allowed { version: VERSION, ..Allowed::default() })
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
    let key = folder_key(ask.agent, ask.host.as_deref(), &ask.workspace);
    if ask.host.is_some() && lock(&trust.allowed).carry(ask.agent, &key, &ask.found) {
        keep(host, &trust).await;
    }
    if lock(&trust.allowed).holds(&key, &ask.found) {
        return true;
    }
    let refused = lock(&trust.left_out).get(&ask.session_id).is_some_and(|kept| kept.iter().any(|f| f.sources == ask.found.sources));
    if !ask.attended || refused {
        return false;
    }
    let folder = host.view().snapshot.session(&ask.session_id).and_then(|pane| pane.working_folder.clone());
    let shared = || ask.workspace.ssh.as_ref().map_or_else(|| ask.workspace.path().to_string(), |reference| reference.dir.clone());
    let card = card(&lock(&trust.allowed), &key, &ask, &folder.unwrap_or_else(shared));
    let (answer, answered) = oneshot::channel();
    let _card = Shown { host: host.clone(), trust: trust.clone(), pane: ask.session_id.clone(), id: card.id.clone() };
    lock(&trust.waiting).insert(ask.session_id, Waiting { card, key, found: ask.found, answer });
    host.shell_dirty();
    crate::panes::mark_all(host);
    answered.await.unwrap_or(false)
}

/// Writes what is allowed now.
async fn keep(host: &Host, trust: &Arc<Trust>) {
    if !host.writes() {
        return;
    }
    let (trust, data_dir) = (trust.clone(), host.data_dir.clone());
    // Written with the lock held, so a later answer is never written over by an earlier one.
    let saved = tauri::async_runtime::spawn_blocking(move || save(&data_dir, &lock(&trust.allowed))).await;
    if let Err(error) = saved.map_err(|e| e.to_string()).and_then(|saved| saved.map_err(|e| e.to_string())) {
        host.log.line(&format!("claude project trust not saved: {error}"));
    }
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
            if waiting.get(&self.pane).is_none_or(|w| w.card.id != self.id) {
                return;
            }
            waiting.remove(&self.pane);
        }
        self.host.shell_dirty();
        crate::panes::mark_all(&self.host);
    }
}

/// What the card shows. Every text of the repository's is made safe to draw.
fn card(allowed: &Allowed, key: &str, ask: &RepoAsk, folder: &str) -> RepoConfigCard {
    let found = &ask.found;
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
    let mut sources = vec![];
    for source in &found.sources {
        let path = source.path.strip_prefix(&found.folder).unwrap_or(&source.path).to_string_lossy();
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
        provider: ask.agent.provider(),
        agent: mighty_run::providers::name(ask.agent.provider()).to_string(),
        host: ask.host.as_deref().map(visible),
        folder: visible(folder),
        changed: allowed.approved.get(key).is_some_and(|kept| !kept.is_empty()),
        can_allow: whole && found.hashes().is_some(),
        can_leave_out: ask.agent.can_leave_out(),
        sources,
        kind: "repoConfig",
    }
}

/// Only the pane ids belong in desktop navigation. The decisions stay in the composer.
pub fn waiting_panes(host: &Host) -> HashSet<String> {
    let Some(trust) = host.app.try_state::<Arc<Trust>>() else { return Default::default() };
    lock(&trust.waiting).keys().cloned().collect()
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
    host.shell_dirty();
    crate::panes::mark_all(&host);
    if allow {
        let hashes = waiting.found.hashes().unwrap_or_default();
        lock(&trust.allowed).add(&waiting.key, hashes);
        keep(&host, &trust).await;
    } else if waiting.card.can_leave_out {
        lock(&trust.left_out).entry(pane.to_string()).or_default().push(waiting.found);
    }
    let _ = waiting.answer.send(allow);
    Ok(Value::Null)
}

/// For a one-off run of the app's own in `folder` (an advisor): the arguments that leave out what the folder makes its agent run; none
/// when nothing is there or all of it was allowed in the folder's workspace. Nobody is asked. An error: why the agent may not be started
/// there at all, as it cannot leave it out (MC-604).
pub async fn left_out_arguments(host: &Arc<Host>, provider: &str, folder: &str) -> Result<Vec<String>, String> {
    let Some(agent) = Agent::of(provider) else { return Ok(vec![]) };
    let trust = loaded(host).await;
    let path = PathBuf::from(folder);
    let found = tauri::async_runtime::spawn_blocking(move || repo_config::scan(agent, &path, &own()))
        .await
        .unwrap_or_else(|_| Found::unknown(Path::new(folder)));
    let workspace = {
        let view = host.view();
        let pane = view.snapshot.sessions().iter().find(|pane| pane.working_folder.as_deref() == Some(folder));
        pane.and_then(|pane| view.snapshot.workspace(pane.workspace_id())).map(|w| w.path().to_string())
    };
    let key = of_agent(agent, canonical_workspace_key(workspace.as_deref().unwrap_or(folder)));
    if lock(&trust.allowed).holds(&key, &found) {
        return Ok(vec![]);
    }
    Ok(match agent {
        Agent::Claude => LeaveOut::new(folder, &found).whole(),
        Agent::Codex => vec!["-c".into(), CodexTrust { trusted: false, projects: found.projects }.setting()],
        // Never a one-off of the app's own (advisor.rs), and its switch is no argument.
        Agent::Opencode => vec![],
        Agent::Antigravity => return Err(found.not_allowed(mighty_run::strings::provider_label(provider))),
    })
}

#[cfg(test)]
#[path = "repo_trust_tests.rs"]
mod tests;
