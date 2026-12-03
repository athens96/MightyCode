//! MC-224: Shared policy engine for usage-limit agent continuation across agent panes, standalone bots, and loops.
//!
//! Pure rules with zero Tauri/OS dependencies so selection, permission narrowing, exclusions, and once-per-request tracking can be
//! exhaustively tested.

use std::collections::{HashMap, HashSet};

use mighty_core::model::USAGE_LIMIT_PROVIDERS;

use crate::providers::widest_child_mode;

/// Initial providers participating in usage-limit handoff (`["claude", "codex", "gemini"]`).
pub const PROVIDERS: [&str; 3] = USAGE_LIMIT_PROVIDERS;

/// Maximum tracked continuation chains kept in memory at once.
const MAX_CHAINS: usize = 256;
/// TTL (seconds) for an attempt-tracking chain before automatic eviction.
const CHAIN_TTL_SECS: i64 = 2 * 3_600;

/// Installation, verified sign-in, and optional known quota exhaustion for one provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CandidateStatus {
    pub provider: String,
    pub installed: bool,
    pub signed_in: bool,
    /// When known to be exhausted until a future epoch timestamp, skip starting a doomed run on this provider.
    pub exhausted_until_epoch: Option<i64>,
}

impl CandidateStatus {
    pub fn ready_at(&self, now_epoch: i64) -> bool {
        self.installed && self.signed_in && self.exhausted_until_epoch.is_none_or(|until| until <= now_epoch)
    }
}

/// Per-entity fallback setting (used by standalone bots and loops; agent panes always use `Auto` when Labs switch is ON).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum FallbackTarget {
    #[default]
    Off,
    Auto,
    Specific(String),
}

impl FallbackTarget {
    /// Parses a stored setting string (`None` / `"off"` -> `Off`, `"auto"` -> `Auto`, known handoff provider -> `Specific`).
    /// Any unknown value safely falls back to `Off`.
    pub fn parse(raw: Option<&str>) -> Self {
        let Some(trimmed) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
            return Self::Off;
        };
        if trimmed.eq_ignore_ascii_case("off") {
            return Self::Off;
        }
        if trimmed.eq_ignore_ascii_case("auto") {
            return Self::Auto;
        }
        if let Some(known) = PROVIDERS.iter().find(|p| p.eq_ignore_ascii_case(trimmed)) {
            return Self::Specific((*known).to_string());
        }
        Self::Off
    }

    pub fn is_on(&self) -> bool {
        !matches!(self, Self::Off)
    }

    /// Canonical wire value (`None` when `Off`).
    pub fn as_wire(&self) -> Option<String> {
        match self {
            Self::Off => None,
            Self::Auto => Some("auto".to_string()),
            Self::Specific(p) => Some(p.clone()),
        }
    }
}

/// Validates a user/spec-provided `usageLimitFallback` string.
/// Returns `Ok(canonical_optional_value)` (`None` for `"off"`) or `Err(reason)` for invalid values.
pub fn validate_fallback_setting(raw: Option<&str>, primary_agent: &str, is_workspace_bot: bool) -> Result<Option<String>, &'static str> {
    let Some(trimmed) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if trimmed.eq_ignore_ascii_case("off") {
        return Ok(None);
    }
    if is_workspace_bot {
        return Err("workspace_bot_not_allowed");
    }
    if trimmed.eq_ignore_ascii_case("auto") {
        return Ok(Some("auto".to_string()));
    }
    let Some(known) = PROVIDERS.iter().find(|p| p.eq_ignore_ascii_case(trimmed)) else {
        return Err("unknown_provider");
    };
    if known.eq_ignore_ascii_case(primary_agent) {
        return Err("same_as_primary");
    }
    Ok(Some((*known).to_string()))
}

/// Structural eligibility gates (MC-224: Labs master switch ON; excludes SSH, remote mirrors, delegation children, compare runs).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EligibilityContext {
    pub labs_enabled: bool,
    pub is_ssh: bool,
    pub is_remote_mirror: bool,
    pub is_delegation_child: bool,
    pub is_compare_member: bool,
}

impl EligibilityContext {
    pub fn is_eligible(&self) -> bool {
        self.labs_enabled && !self.is_ssh && !self.is_remote_mirror && !self.is_delegation_child && !self.is_compare_member
    }
}

/// Selected fallback provider and its narrowed, edit-capable permission mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FallbackChoice {
    pub provider: String,
    pub permission_mode: String,
}

/// Selects the next fallback provider and permission mode according to MC-224 rules:
/// 1. `eligibility.is_eligible()` must hold and `target` must not be `Off`.
/// 2. Candidate must be in [`PROVIDERS`], distinct from `current_provider`, and not already in `tried_providers`.
/// 3. Candidate must be installed, verified signed-in, and not currently known to be quota-exhausted (`now_epoch`).
/// 4. Target permission mode comes from [`widest_child_mode`]: never wider than `current_permission_mode`, and skipped if no
///    file-editing mode exists for that provider.
#[allow(clippy::too_many_arguments)]
pub fn choose_fallback(
    eligibility: &EligibilityContext,
    target: &FallbackTarget,
    labs_order: &[String],
    current_provider: &str,
    current_permission_mode: &str,
    tried_providers: &HashSet<String>,
    statuses: &[CandidateStatus],
    now_epoch: i64,
) -> Option<FallbackChoice> {
    if !eligibility.is_eligible() || !target.is_on() {
        return None;
    }
    let candidates: Vec<&str> = match target {
        FallbackTarget::Off => return None,
        FallbackTarget::Auto => labs_order.iter().filter_map(|p| PROVIDERS.iter().copied().find(|k| *k == p.as_str())).collect(),
        FallbackTarget::Specific(p) => PROVIDERS.iter().copied().filter(|k| *k == p.as_str()).collect(),
    };
    for cand in candidates {
        if cand == current_provider || tried_providers.contains(cand) {
            continue;
        }
        let ready = statuses.iter().find(|s| s.provider == cand).is_some_and(|s| s.ready_at(now_epoch));
        if !ready {
            continue;
        }
        let Some(mode) = widest_child_mode(cand, current_provider, current_permission_mode) else {
            continue;
        };
        return Some(FallbackChoice { provider: cand.to_string(), permission_mode: mode.to_string() });
    }
    None
}

/// Computes the display ordering for Settings › Labs: enabled providers in configured order, then remaining known providers.
pub fn display_order(configured: Option<&[String]>) -> Vec<String> {
    let mut order: Vec<String> = match configured {
        Some(list) => list.iter().filter(|p| PROVIDERS.contains(&p.as_str())).cloned().collect(),
        None => PROVIDERS.iter().map(|p| (*p).to_string()).collect(),
    };
    for p in PROVIDERS {
        if !order.iter().any(|existing| existing == p) {
            order.push(p.to_string());
        }
    }
    order
}

/// Bounded in-memory tracker ensuring each request attempts every provider at most once (no ping-pong loops).
#[derive(Debug, Default)]
pub struct AttemptBook {
    chains: HashMap<String, ChainEntry>,
}

#[derive(Debug, Clone)]
struct ChainEntry {
    tried: HashSet<String>,
    updated_at: i64,
}

impl AttemptBook {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records `provider` as attempted for `chain_id`. Returns `false` if it was already attempted in this chain.
    pub fn record(&mut self, chain_id: &str, provider: &str, now_epoch: i64) -> bool {
        self.prune(now_epoch);
        let entry = self
            .chains
            .entry(chain_id.to_string())
            .or_insert_with(|| ChainEntry { tried: HashSet::new(), updated_at: now_epoch });
        entry.updated_at = now_epoch;
        entry.tried.insert(provider.to_string())
    }

    /// Returns the set of providers already tried for `chain_id`.
    pub fn tried(&self, chain_id: &str) -> HashSet<String> {
        self.chains.get(chain_id).map(|e| e.tried.clone()).unwrap_or_default()
    }

    /// Copies all tried providers from `from_chain` into `to_chain` (e.g. when handing off to a newly created pane).
    pub fn inherit(&mut self, from_chain: &str, to_chain: &str, next_provider: &str, now_epoch: i64) {
        self.prune(now_epoch);
        let mut tried = self.tried(from_chain);
        tried.insert(next_provider.to_string());
        self.chains.insert(to_chain.to_string(), ChainEntry { tried, updated_at: now_epoch });
    }

    pub fn clear(&mut self, chain_id: &str) {
        self.chains.remove(chain_id);
    }

    pub fn len(&self) -> usize {
        self.chains.len()
    }

    pub fn is_empty(&self) -> bool {
        self.chains.is_empty()
    }

    /// Evicts expired chains and enforces `MAX_CHAINS` capacity (dropping oldest entries first).
    pub fn prune(&mut self, now_epoch: i64) {
        self.chains.retain(|_, entry| now_epoch.saturating_sub(entry.updated_at) <= CHAIN_TTL_SECS);
        while self.chains.len() >= MAX_CHAINS {
            let Some(oldest) = self.chains.iter().min_by_key(|(_, e)| e.updated_at).map(|(k, _)| k.clone()) else {
                break;
            };
            self.chains.remove(&oldest);
        }
    }
}

/// Default cooldown (15 minutes) before automatically restoring a standalone bot to its primary agent when no explicit reset timestamp
/// was reported in the usage-limit error.
pub const DEFAULT_BOT_RESTORE_COOLDOWN_SECS: i64 = 15 * 60;

/// MC-226: decides whether a standalone bot currently running on a fallback provider should switch back to its original provider before
/// starting a new run.
///
/// Rules:
/// 1. The original provider must be installed, verified signed-in, and not currently known exhausted (`origin_ready`).
/// 2. When `resets_at_epoch` was captured, restore once `now_epoch >= resets_at_epoch`.
/// 3. Otherwise, restore after `DEFAULT_BOT_RESTORE_COOLDOWN_SECS` since `switched_at_epoch` (or immediately if `switched_at_epoch` is
///    absent).
pub fn should_restore_bot_origin(origin: &mighty_core::model::BotFallbackOrigin, origin_ready: bool, now_epoch: i64) -> bool {
    if !origin_ready {
        return false;
    }
    if let Some(reset_at) = origin.resets_at_epoch {
        return now_epoch >= reset_at;
    }
    match origin.switched_at_epoch {
        Some(switched) => now_epoch.saturating_sub(switched) >= DEFAULT_BOT_RESTORE_COOLDOWN_SECS,
        None => true,
    }
}
