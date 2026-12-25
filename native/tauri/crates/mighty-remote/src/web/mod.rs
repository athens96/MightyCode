//! Browser grants are independent of mobile and mirror identities. An untrusted role string never
//! upgrades a mobile token. The authenticated browser lease is also checked before sending a reply.
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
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
mod asking;
mod receipts;
pub use account::{AccountClient, display_code};
pub use asking::{AnswerError, Asking};
pub(crate) use receipts::{Intent, Target};

pub const CODE_SECONDS: i64 = 300;
pub const LEASE_SECONDS: i64 = 12 * 3600;
/// The browser waits this long after `auth_pending` (the web gives up at 65 s), in line and at the prompt together.
const APPROVAL_SECONDS: u64 = 60;
/// A browser whose turn comes later than this before its time runs out is told `timeout` instead of a prompt that would close
/// at once. It may try again; a one-time code stays usable.
const SHORTEST_PROMPT: Duration = Duration::from_secs(10);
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
    /// MC-521: a new browser is let in without asking.
    auto_allow: bool,
    /// The browsers a person disconnected here: these are asked about even while `auto_allow` is on, or they would be back at once.
    disconnected: BTreeSet<String>,
}

impl Default for Saved {
    fn default() -> Self {
        Self {
            server: String::new(),
            enabled: false,
            initial: Scope::read_only(),
            browsers: BTreeMap::new(),
            link: None,
            auto_allow: false,
            disconnected: BTreeSet::new(),
        }
    }
}

#[derive(Default)]
struct State {
    saved: Saved,
    code: Option<(String, i64)>,
    pairing: Option<account::Pairing>,
    pairing_error: Option<Refusal>,
    revision: u64,
    /// MC-393: the browser being asked about, while a paired phone may answer.
    offer: Option<asking::Offer>,
}

/// Only labels and a snapshot of the proposed grants go to the approval dialog.
#[derive(Clone)]
pub struct Approval {
    /// The name the browser gave itself. Anyone can copy it.
    pub name: String,
    pub scope: Scope,
    /// MC-513: the browser's device id, the SHA-256 of its key as base64url, which this computer derived from the certificate.
    /// None for a one-time code, which has no key.
    pub device: Option<String>,
}

pub type Approve = Arc<dyn Fn(Approval) -> BoxFuture<'static, bool> + Send + Sync>;
/// Told of a browser that was let in without asking (MC-521).
pub type Joined = Box<dyn Fn(Approval) + Send + Sync>;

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
    /// The one-time code this request claimed (its hash and end), handed back if the request only ran out of time.
    code: Option<(String, i64)>,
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

impl Pending {
    /// The grant asked for when a phone may answer too: a browser with a key. None for a one-time code.
    pub(crate) fn phone_scope(&self) -> Option<&Scope> {
        self.token.is_none().then_some(&self.browser.scope)
    }

    fn approval(&self) -> Approval {
        let device = self.token.is_none().then(|| self.browser.id.clone());
        Approval { name: self.browser.name.clone(), scope: self.browser.scope.clone(), device }
    }

    fn automatic(&self, state: &State) -> bool {
        state.saved.auto_allow && !state.saved.disconnected.contains(&self.browser.id)
    }

    /// The lease of a browser with this key that is in already. An error once the grants changed since this one asked.
    fn standing(&self, state: &State) -> Result<Option<Lease>, Refusal> {
        if !state.saved.enabled || state.revision != self.revision || !self.browser.scope.read {
            return Err(Refusal::Revoked);
        }
        let known = state.saved.browsers.get(&self.browser.id).filter(|known| self.token.is_none() && known.token_hash.is_none());
        let Some(browser) = known else { return Ok(None) };
        if !browser.scope.read {
            return Err(Refusal::Revoked);
        }
        let mut lease = browser.lease(self.expires);
        lease.session = self.session.clone();
        Ok(Some(lease))
    }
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
    /// One browser is asked about at a time, first come first asked (MC-513).
    asking: tokio::sync::Mutex<()>,
    joined: OnceLock<Joined>,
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
        let mut saved = if saved.server == server { saved } else { Saved { server: server.into(), ..Saved::default() } };
        // 0.8.10 kept a disconnected browser only as `withdrawn`: it is not let in without asking either.
        if let Some(link) = &saved.link {
            saved.disconnected.extend(link.withdrawn.keys().filter(|id| !saved.browsers.contains_key(*id)).cloned());
        }
        Ok(Self {
            state: Mutex::new(State { saved, ..State::default() }),
            journal: receipts::Journal::new(path.with_extension("requests")),
            path,
            asking: tokio::sync::Mutex::new(()),
            joined: OnceLock::new(),
        })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn save(&self, state: &mut State, next: Saved) -> Result<(), Refusal> {
        self.write(state, next)?;
        state.revision += 1;
        Ok(())
    }

    /// Saves without a new revision: a browser let in leaves the other requests waiting for their answer valid.
    fn write(&self, state: &mut State, mut next: Saved) -> Result<(), Refusal> {
        next.browsers.retain(|_, b| b.expires.is_none_or(|end| end > now()));
        let bytes = serde_json::to_vec(&next).map_err(|_| Refusal::Unsaved)?;
        atomic_write(&self.path, &bytes, None, portable_replace).map_err(|_| Refusal::Unsaved)?;
        state.saved = next;
        Ok(())
    }

    pub fn enabled(&self) -> bool {
        self.lock().saved.enabled
    }

    pub fn initial(&self) -> Scope {
        self.lock().saved.initial.clone()
    }

    pub fn auto_allow(&self) -> bool {
        self.lock().saved.auto_allow
    }

    /// MC-521: whether new browsers are let in without asking. A browser being asked about now keeps its question.
    pub fn set_auto_allow(&self, on: bool) -> Result<(), Refusal> {
        let mut state = self.lock();
        let next = Saved { auto_allow: on, ..state.saved.clone() };
        self.write(&mut state, next)
    }

    /// Who hears of the browsers let in without asking. Set once, by the app.
    pub fn on_joined(&self, joined: Joined) {
        let _ = self.joined.set(joined);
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
            next.disconnected.insert(id.to_owned());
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
                // A name nobody can be asked about does not spend the code.
                let name = browser_name(&name)?;
                // Claim before waiting so concurrent registrations cannot share an approval.
                let code = state.code.take().ok_or(Refusal::Invalid)?;
                let expires = code.1;
                let token = Zeroizing::new(random_token());
                let browser = Browser {
                    id: random_token(),
                    name,
                    scope: state.saved.initial.clone(),
                    token_hash: Some(hash(&token)),
                    generation: random_token(),
                    expires: Some(now() + LEASE_SECONDS),
                };
                Ok(Admission::Pending(Pending {
                    browser,
                    token: Some(token),
                    expires,
                    session: None,
                    revision: state.revision,
                    code: Some(code),
                }))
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

    /// Puts the browser to the person here (or on a paired phone, MC-393), one browser at a time: a second one waits for the first answer, within the same
    /// [`APPROVAL_SECONDS`] from `auth_pending`. A one-time code is spent by a refusal or a grant, and handed back when the
    /// request only ran out of time or went away (docs/web-client.md).
    pub async fn approve(&self, mut pending: Pending, ask: &Approve) -> Result<(Lease, Option<Zeroizing<String>>), Refusal> {
        let mut code = Return { access: self, code: pending.code.take(), revision: pending.revision };
        let deadline = tokio::time::Instant::now() + Duration::from_secs(APPROVAL_SECONDS);
        let _turn = tokio::time::timeout_at(deadline, self.asking.lock()).await.map_err(|_| Refusal::Timeout)?;
        // Another tab of the same browser key was let in while this one waited: the person already answered.
        let standing = pending.standing(&self.lock())?;
        if let Some(lease) = standing {
            return Ok((lease, None));
        }
        let left = deadline.saturating_duration_since(tokio::time::Instant::now());
        if left < SHORTEST_PROMPT {
            return Err(Refusal::Timeout);
        }
        let (allowed, phone) = self.ask(pending.approval(), pending.revision, left, ask).await?;
        // Answered: the code is spent either way.
        code.code = None;
        let result = self.grant(pending, allowed);
        if let Some(phone) = phone {
            let _ = phone.send(result.as_ref().map(|_| ()).map_err(|refusal| *refusal));
        }
        result
    }

    /// The answer carried out, whoever gave it: every condition is looked at again before the browser is let in.
    fn grant(&self, pending: Pending, allowed: bool) -> Result<(Lease, Option<Zeroizing<String>>), Refusal> {
        if !allowed {
            return Err(Refusal::Denied);
        }
        self.enter(&mut self.lock(), pending)
    }

    /// MC-521: whether this browser needs no question: the setting is on, and nobody disconnected this browser here.
    pub fn automatic(&self, pending: &Pending) -> bool {
        pending.automatic(&self.lock())
    }

    /// Lets the browser in without asking, by every other check an answer goes through, and tells [`Self::on_joined`]. A setting
    /// switched off since [`Self::automatic`] wins: the browser hears `timeout` and may try again, and is then asked about.
    pub fn let_in(&self, pending: Pending) -> Result<(Lease, Option<Zeroizing<String>>), Refusal> {
        let approval = pending.approval();
        let entered = {
            let mut state = self.lock();
            if !pending.automatic(&state) {
                return Err(Refusal::Timeout);
            }
            // Another tab of the same browser came first: one browser, told of once.
            if let Some(lease) = pending.standing(&state)? {
                return Ok((lease, None));
            }
            self.enter(&mut state, pending)?
        };
        if let Some(joined) = self.joined.get() {
            joined(approval);
        }
        Ok(entered)
    }

    fn enter(&self, state: &mut State, pending: Pending) -> Result<(Lease, Option<Zeroizing<String>>), Refusal> {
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
        next.disconnected.remove(&lease.id);
        next.browsers.insert(lease.id.clone(), pending.browser);
        self.write(state, next)?;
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

/// Hands a claimed one-time code back unless the request was answered: when it ran out of time, waited in vain or its browser
/// left. Only while the code is still valid, no newer code was issued and nothing changed the grants since it was claimed.
struct Return<'a> {
    access: &'a Access,
    code: Option<(String, i64)>,
    revision: u64,
}

impl Drop for Return<'_> {
    fn drop(&mut self) {
        let Some(code) = self.code.take() else { return };
        let mut state = self.access.lock();
        if state.code.is_none() && state.saved.enabled && state.revision == self.revision && code.1 > now() {
            state.code = Some(code);
        }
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
