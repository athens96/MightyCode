//! Browser grants are independent of mobile and mirror identities. An untrusted role string never
//! upgrades a mobile token. The authenticated browser lease is also checked before sending a reply.
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use mighty_core::model::{AppSnapshot, RunSession, Workspace};
use mighty_core::store::{atomic_write, portable_replace};
use mighty_platform::BoxFuture;
use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

use crate::identity::{hash, random_token};
use crate::phone::router::Router;

mod account;
mod receipts;
pub use account::{AccountClient, display_code, link_pictures};
pub(crate) use receipts::{Intent, Target};

pub const CODE_SECONDS: i64 = 300;
pub const LEASE_SECONDS: i64 = 12 * 3600;
const MAX_BROWSERS: usize = 32;

pub(crate) fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Scope {
    pub workspaces: Vec<String>,
    pub bots: Vec<String>,
    pub read: bool,
    pub execute: bool,
    pub respond: bool,
    /// MC-506: the browser may change a pane's model and permission mode (never to full access), with `execute` as well. Off unless
    /// the desktop allows it; left out of the file while off, so an older app still reads it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub settings: bool,
}

impl Scope {
    pub fn read_only() -> Self {
        Self { read: true, ..Self::default() }
    }

    /// MC-506: the settings grant counts only with `execute`.
    pub fn changes_settings(&self) -> bool {
        self.settings && self.execute
    }

    pub fn allows_workspace(&self, workspace: &Workspace) -> bool {
        self.read && workspace.is_local() && !workspace.is_bot_home() && self.workspaces.iter().any(|id| id == workspace.id())
    }

    pub fn workspace_ids(&self, snapshot: &AppSnapshot) -> Vec<String> {
        snapshot.workspaces().iter().filter(|w| self.allows_workspace(w)).map(|w| w.id().to_owned()).collect()
    }

    /// MC-507: every agent the desktop runs, in any permission mode. The desktop's grants (the workspaces, `read`, `execute`) are the
    /// boundary, so a pane in full access or an agent with no sandbox here shows and runs as the grants allow.
    pub fn allows_agent(provider: &str, platform: &str) -> bool {
        matches!(platform, "darwin" | "win32") && mighty_core::wire::PROVIDERS.contains(&provider)
    }

    pub fn allows_pane(&self, snapshot: &AppSnapshot, pane: &RunSession, platform: &str) -> bool {
        if !self.read
            || pane.kind() != "claude"
            || !Self::allows_agent(pane.provider(), platform)
            || pane.mirror.is_some()
            || pane.ask_target.is_some()
        {
            return false;
        }
        snapshot.workspace(pane.workspace_id()).is_some_and(|workspace| {
            self.allows_workspace(workspace)
                || (workspace.is_local() && workspace.is_bot_home() && pane.bot.is_some() && self.bots.iter().any(|id| id == pane.id()))
        })
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Browser {
    pub id: String,
    pub name: String,
    pub scope: Scope,
    generation: String,
    token_hash: Option<String>,
    pub expires: Option<i64>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    server: String,
    enabled: bool,
    initial: Scope,
    browsers: BTreeMap<String, Browser>,
    link: Option<account::Link>,
}

impl Default for Saved {
    fn default() -> Self {
        Self { server: String::new(), enabled: false, initial: Scope::read_only(), browsers: BTreeMap::new(), link: None }
    }
}

#[derive(Default)]
struct State {
    saved: Saved,
    code: Option<(String, i64)>,
    pairing: Option<account::Pairing>,
    pairing_error: Option<Refusal>,
    revision: u64,
}

/// Only labels and a snapshot of the proposed grants go to the approval dialog.
#[derive(Clone)]
pub struct Approval {
    pub name: String,
    pub scope: Scope,
}

pub type Approve = Arc<dyn Fn(Approval) -> BoxFuture<'static, bool> + Send + Sync>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Refusal {
    Disabled,
    Invalid,
    Denied,
    Timeout,
    Revoked,
    Busy,
    Unsaved,
    KeyChanged,
}

impl Refusal {
    pub fn reason(self) -> &'static str {
        match self {
            Self::Disabled | Self::Revoked => "revoked",
            Self::Invalid => "invalid",
            Self::Denied => "denied",
            Self::Timeout => "timeout",
            Self::Busy => "busy",
            Self::Unsaved => "failed",
            Self::KeyChanged => "keyChanged",
        }
    }
}

pub struct Pending {
    browser: Browser,
    token: Option<Zeroizing<String>>,
    revision: u64,
    session: Option<String>,
    expires: i64,
}

pub enum Admission {
    Pending(Pending),
    Ready(Lease),
}

#[derive(Clone)]
pub struct Lease {
    pub id: String,
    pub name: String,
    pub scope: Scope,
    generation: String,
    pub expires: i64,
    session: Option<String>,
}

impl Browser {
    fn lease(&self, expires: i64) -> Lease {
        Lease {
            id: self.id.clone(),
            name: self.name.clone(),
            scope: self.scope.clone(),
            generation: self.generation.clone(),
            expires,
            session: None,
        }
    }
}

pub struct Access {
    state: Mutex<State>,
    path: PathBuf,
    journal: receipts::Journal,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Credentials {
    Pair { code: String, name: String },
    Token { id: String, token: String },
}

impl Access {
    pub fn open(path: PathBuf, server: &str) -> std::io::Result<Self> {
        let saved: Saved = match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Saved::default(),
            Err(e) => return Err(e),
        };
        let saved = if saved.server == server { saved } else { Saved { server: server.into(), ..Saved::default() } };
        Ok(Self {
            state: Mutex::new(State { saved, ..State::default() }),
            journal: receipts::Journal::new(path.with_extension("requests")),
            path,
        })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn save(&self, state: &mut State, mut next: Saved) -> Result<(), Refusal> {
        next.browsers.retain(|_, b| b.expires.is_none_or(|end| end > now()));
        let bytes = serde_json::to_vec(&next).map_err(|_| Refusal::Unsaved)?;
        atomic_write(&self.path, &bytes, None, portable_replace).map_err(|_| Refusal::Unsaved)?;
        state.saved = next;
        state.revision += 1;
        Ok(())
    }

    pub fn enabled(&self) -> bool {
        self.lock().saved.enabled
    }

    pub fn initial(&self) -> Scope {
        self.lock().saved.initial.clone()
    }

    pub fn browsers(&self) -> Vec<Browser> {
        self.lock().saved.browsers.values().filter(|b| b.expires.is_none_or(|end| end > now())).cloned().collect()
    }

    pub fn reset(&self) -> Result<(), Refusal> {
        let mut state = self.lock();
        state.code = None;
        state.pairing = None;
        state.pairing_error = None;
        if self.path.try_exists().map_err(|_| Refusal::Unsaved)? {
            self.save(&mut state, Saved::default())?;
        } else {
            state.saved = Saved::default();
            state.revision += 1;
        }
        drop(state);
        let _ = self.journal.clear();
        Ok(())
    }

    // reset() has already invalidated durable grants before the host key changed.
    pub(crate) fn rebind(&self, server: String) {
        let mut state = self.lock();
        state.code = None;
        state.saved = Saved { server, ..Saved::default() };
        state.revision += 1;
    }

    pub fn set_enabled(&self, on: bool) -> Result<(), Refusal> {
        let mut state = self.lock();
        let mut next = state.saved.clone();
        next.enabled = on;
        state.code = None;
        if !on {
            state.pairing = None;
            state.pairing_error = None;
            next.browsers.clear();
            if let Some(link) = &mut next.link {
                link.cutoff = now();
            }
        }
        self.save(&mut state, next)?;
        drop(state);
        if !on {
            // Every browser grant ended with the switch, and with it every use of a receipt.
            let _ = self.journal.clear();
        }
        Ok(())
    }

    /// Browser receipts past their retention are deleted. Blocking: the first call of a process reads the folder.
    pub fn sweep_requests(&self) {
        let _ = self.journal.tidy();
    }

    pub fn set_scope(&self, id: Option<&str>, scope: Scope) -> Result<(), Refusal> {
        let mut state = self.lock();
        let mut next = state.saved.clone();
        if let Some(id) = id {
            let browser = next.browsers.get_mut(id).ok_or(Refusal::Revoked)?;
            browser.generation = random_token();
            browser.scope = scope;
        } else {
            state.code = None;
            next.initial = scope;
        }
        self.save(&mut state, next)
    }

    pub fn revoke(&self, id: &str) -> Result<(), Refusal> {
        let mut state = self.lock();
        let mut next = state.saved.clone();
        if let Some(browser) = next.browsers.remove(id)
            && browser.token_hash.is_none()
            && let Some(link) = &mut next.link
        {
            link.withdrawn.insert(id.to_owned(), now());
        }
        self.save(&mut state, next)
    }

    pub fn issue(&self) -> Result<Zeroizing<String>, Refusal> {
        let mut state = self.lock();
        if !state.saved.enabled || !state.saved.initial.read {
            return Err(Refusal::Disabled);
        }
        let code = Zeroizing::new(random_token());
        state.code = Some((hash(&code), now() + CODE_SECONDS));
        state.revision += 1;
        Ok(code)
    }

    pub fn admit(&self, credentials: Credentials) -> Result<Admission, Refusal> {
        let mut state = self.lock();
        if !state.saved.enabled {
            return Err(Refusal::Disabled);
        }
        match credentials {
            Credentials::Pair { code, name } => {
                let (expected, expires) = state.code.as_ref().ok_or(Refusal::Invalid)?;
                if now() >= *expires || !bool::from(hash(&code).as_bytes().ct_eq(expected.as_bytes())) {
                    return Err(Refusal::Invalid);
                }
                // Claim before waiting so concurrent registrations cannot share an approval.
                let (_, expires) = state.code.take().ok_or(Refusal::Invalid)?;
                let token = Zeroizing::new(random_token());
                let browser = Browser {
                    id: random_token(),
                    name: browser_name(&name)?,
                    scope: state.saved.initial.clone(),
                    token_hash: Some(hash(&token)),
                    generation: random_token(),
                    expires: Some(now() + LEASE_SECONDS),
                };
                Ok(Admission::Pending(Pending { browser, token: Some(token), expires, session: None, revision: state.revision }))
            }
            Credentials::Token { id, token } => {
                let b = state.saved.browsers.get(&id).ok_or(Refusal::Revoked)?;
                let end = b.expires.ok_or(Refusal::Revoked)?;
                let expected = b.token_hash.as_ref().ok_or(Refusal::Revoked)?;
                if end <= now() || !b.scope.read || !bool::from(hash(&token).as_bytes().ct_eq(expected.as_bytes())) {
                    return Err(Refusal::Revoked);
                }
                Ok(Admission::Ready(b.lease(end)))
            }
        }
    }

    pub async fn approve(&self, pending: Pending, ask: &Approve) -> Result<(Lease, Option<Zeroizing<String>>), Refusal> {
        let request = Approval { name: pending.browser.name.clone(), scope: pending.browser.scope.clone() };
        if !tokio::time::timeout(Duration::from_secs(60), ask(request)).await.map_err(|_| Refusal::Timeout)? {
            return Err(Refusal::Denied);
        }
        let mut state = self.lock();
        if !state.saved.enabled || state.revision != pending.revision || !pending.browser.scope.read {
            return Err(Refusal::Revoked);
        }
        if pending.expires <= now() {
            return Err(Refusal::Timeout);
        }
        let mut next = state.saved.clone();
        if next.browsers.values().filter(|b| b.expires.is_none_or(|end| end > now())).count() >= MAX_BROWSERS {
            return Err(Refusal::Busy);
        }
        let mut lease = pending.browser.lease(pending.browser.expires.unwrap_or(pending.expires));
        lease.session = pending.session;
        next.browsers.insert(lease.id.clone(), pending.browser);
        self.save(&mut state, next)?;
        Ok((lease, pending.token))
    }

    pub fn valid(&self, lease: &Lease) -> bool {
        let state = self.lock();
        state.saved.enabled
            && lease.expires > now()
            && lease.session.as_ref().is_none_or(|session| state.saved.link.as_ref().is_some_and(|link| link.accepts(&lease.id, session)))
            && state
                .saved
                .browsers
                .get(&lease.id)
                .is_some_and(|b| b.generation == lease.generation && b.scope.read && b.scope == lease.scope)
    }
}

fn browser_name(name: &str) -> Result<String, Refusal> {
    let value = name.trim();
    if value.is_empty()
        || value.chars().count() > 64
        || value.chars().any(|c| c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
    {
        Err(Refusal::Invalid)
    } else {
        Ok(value.into())
    }
}

pub struct Service {
    pub access: Arc<Access>,
    pub router: Router,
    pub approve: Approve,
}
