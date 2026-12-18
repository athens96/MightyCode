//! Persistent token & cost ledger (`<data>/usage-ledger.json`, Swift `UsageLedger.swift`): records each finished run's CLI-reported
//! cost and tokens, deduplicating `session`-scoped cumulative totals per pane, aggregating over 7/30-day windows by day, workspace,
//! model, and agent, and detecting daily budget crossings once per day.

use std::collections::BTreeMap;
use std::path::Path;

use chrono::{Duration as ChronoDuration, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::model::SessionUsage;

pub const FILE_NAME: &str = "usage-ledger.json";
pub const KEEP_DAYS: i64 = 120;
/// MC-474: the ledger's format. 2: its records were checked once for whole running totals counted again
/// ([`UsageLedger::repair_double_counts`]); every save by this app writes it. A file without it (an older app's) is checked on load.
pub const VERSION: u32 = 2;
/// The copy of the ledger as it was before the MC-474 repair rewrote it.
pub const BACKUP_NAME: &str = "usage-ledger.json.v1.bak";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageRecord {
    pub day: String,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    pub provider: String,
    pub model: String,
    #[serde(rename = "costUSD")]
    pub cost_usd: f64,
    pub tokens: i64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct UsageLast {
    #[serde(rename = "providerSessionId", skip_serializing_if = "Option::is_none", default)]
    pub provider_session_id: Option<String>,
    #[serde(rename = "costUSD", skip_serializing_if = "Option::is_none", default)]
    pub cost_usd: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub tokens: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct UsageSeen {
    #[serde(rename = "costUSD", skip_serializing_if = "Option::is_none", default)]
    pub cost_usd: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub tokens: Option<i64>,
    /// MC-474: the last cost reading below `cost_usd` (a source that covers less than the whole session), whose growth counts.
    #[serde(rename = "costLow", skip_serializing_if = "Option::is_none", default)]
    pub cost_low: Option<f64>,
    #[serde(rename = "tokensLow", skip_serializing_if = "Option::is_none", default)]
    pub tokens_low: Option<i64>,
    /// MC-474: the baseline came from a file an older app wrote, where a stopped run could have wiped it (no cost, one
    /// response's tokens). The session's next running total sets it again and counts nothing: at most one run's growth is left
    /// out, rather than the whole running total counted again.
    #[serde(rename = "costRebase", skip_serializing_if = "std::ops::Not::not", default)]
    pub cost_rebase: bool,
    #[serde(rename = "tokensRebase", skip_serializing_if = "std::ops::Not::not", default)]
    pub tokens_rebase: bool,
    /// The day it was last seen (`yyyy-MM-dd`); entries older than the ledger's records are dropped on save.
    #[serde(default)]
    pub day: String,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct UsageLedger {
    #[serde(default)]
    pub records: Vec<UsageRecord>,
    #[serde(default)]
    pub last: BTreeMap<String, UsageLast>,
    /// MC-430: the last running total each provider session reported, whichever pane ran it. It outlives the pane (closing it,
    /// or the retention sweep, drops only `last`), so a session resumed later counts only its growth.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub sessions: BTreeMap<String, UsageSeen>,
    #[serde(rename = "dailyBudgetUSD", skip_serializing_if = "Option::is_none", default)]
    pub daily_budget_usd: Option<f64>,
    /// MC-474: [`VERSION`] once the ledger was checked for double counts; 0 for a file an older app wrote.
    #[serde(default)]
    pub version: u32,
}

/// MC-474: what [`UsageLedger::repair_double_counts`] changed.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Repair {
    /// Records whose cost was a session's whole running total counted again, now 0.
    pub costs: usize,
    /// Records whose tokens were a session's whole running total, now only its growth since the session's previous one.
    pub tokens: usize,
    pub cost_removed: f64,
    pub tokens_removed: i64,
}

/// A record's cost at or above this may be a whole running total counted again; below it, it is left alone.
const REPAIR_COST_FLOOR: f64 = 100.0;
/// The same for tokens.
const REPAIR_TOKEN_FLOOR: i64 = 100_000_000;

#[derive(Debug, Clone, PartialEq)]
pub struct UsageTotal {
    pub key: String,
    pub cost_usd: f64,
    pub tokens: i64,
    pub runs: usize,
}

/// MC-474: how much of one running figure (a session's cost or its tokens) the ledger has counted so far.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Series<T> {
    /// The highest running total counted (plus what runs that reported only their own figure added on top).
    counted: Option<T>,
    /// The last reading below `counted`: a source that reports less than the whole session (a new process's own total, a
    /// running total that started over). Its growth counts; a reading back at or above `counted` counts only from there.
    low: Option<T>,
    /// The baseline may be wiped (see [`UsageSeen::cost_rebase`]): the next running total sets it and counts nothing.
    rebase: bool,
}

trait Amount: Copy + PartialOrd + std::ops::Sub<Output = Self> {
    const ZERO: Self;
    fn plus(self, other: Self) -> Self;
}

impl Amount for f64 {
    const ZERO: f64 = 0.0;
    fn plus(self, other: f64) -> f64 {
        self + other
    }
}

impl Amount for i64 {
    const ZERO: i64 = 0;
    fn plus(self, other: i64) -> i64 {
        self.saturating_add(other)
    }
}

impl<T: Amount> Series<T> {
    /// What one finished run adds. A missing figure adds nothing and leaves the baseline alone (a run stopped before the agent
    /// said anything used to wipe it, and the next run then counted the whole running total again). A figure that covers only
    /// this run or its last response (not the session) counts as it is and moves the baseline up by as much, so the session's
    /// next running total does not count it twice. A running total below the baseline counts nothing; only its growth after that
    /// does, and a later total back above the baseline counts only what lies above it.
    fn step(&mut self, value: Option<T>, session_scope: bool) -> T {
        let Some(v) = value else { return T::ZERO };
        if session_scope && self.rebase {
            self.rebase = false;
            if self.counted.is_none_or(|counted| v >= counted) {
                self.counted = Some(v);
                self.low = None;
                return T::ZERO;
            }
        }
        if !session_scope {
            self.counted = Some(self.counted.unwrap_or(T::ZERO).plus(v));
            return v;
        }
        match self.counted {
            Some(counted) if v < counted => {
                let grown = match self.low {
                    Some(low) if v >= low => v - low,
                    _ => T::ZERO,
                };
                self.low = Some(v);
                grown
            }
            counted => {
                self.counted = Some(v);
                self.low = None;
                counted.map_or(v, |c| v - c)
            }
        }
    }
}

impl UsageLedger {
    /// Records the finished run's delta for `pane_id` on `day` (`yyyy-MM-dd`); returns `None` when neither cost nor tokens grew.
    pub fn record(
        &mut self,
        pane_id: &str,
        workspace_id: &str,
        provider: &str,
        model: &str,
        usage: &SessionUsage,
        day: &str,
    ) -> Option<UsageRecord> {
        let same = |prev: &UsageLast| prev.provider_session_id.is_some() && prev.provider_session_id == usage.provider_session_id;
        // MC-430: a session resumed in another pane, or after its pane closed, carries on the same running total, so its
        // baseline is the last total that session reported anywhere, not this pane's own (possibly older) one, and not zero.
        // A ledger written before `sessions` existed falls back to the pane baselines.
        let session_id = usage.provider_session_id.as_deref().filter(|id| !id.is_empty());
        let seen: Option<UsageSeen> = match session_id {
            None => None,
            Some(id) => self.sessions.get(id).cloned().or_else(|| {
                self.last
                    .get(pane_id)
                    .filter(|prev| same(prev))
                    .or_else(|| self.last.values().filter(|prev| same(prev)).max_by_key(|prev| prev.tokens.unwrap_or(0)))
                    .map(|prev| UsageSeen { cost_usd: prev.cost_usd, tokens: prev.tokens, ..UsageSeen::default() })
            }),
        };

        let cost_value = usage.cost_usd.filter(|n| n.is_finite() && *n >= 0.0);
        let token_value = usage.total_tokens.filter(|n| *n >= 0);
        let (cost, tokens) = match session_id {
            // Without a session there is no running total to follow: the figures count as they are.
            None => (cost_value.unwrap_or(0.0), token_value.unwrap_or(0)),
            Some(id) => {
                let seen = seen.unwrap_or_default();
                let mut cost_series = Series { counted: seen.cost_usd, low: seen.cost_low, rebase: seen.cost_rebase };
                let mut token_series = Series { counted: seen.tokens, low: seen.tokens_low, rebase: seen.tokens_rebase };
                let cost = cost_series.step(cost_value, usage.cost_scope.as_deref() == Some("session"));
                let tokens = token_series.step(token_value, usage.token_scope == "session");
                self.sessions.insert(
                    id.to_string(),
                    UsageSeen {
                        cost_usd: cost_series.counted,
                        tokens: token_series.counted,
                        cost_low: cost_series.low,
                        tokens_low: token_series.low,
                        cost_rebase: cost_series.rebase,
                        tokens_rebase: token_series.rebase,
                        day: day.to_string(),
                    },
                );
                (cost, tokens)
            }
        };

        // The pane's baseline: what an older app reads when it finds no `sessions` entry.
        let pane_last = match session_id.and_then(|id| self.sessions.get(id)) {
            Some(seen) => {
                UsageLast { provider_session_id: usage.provider_session_id.clone(), cost_usd: seen.cost_usd, tokens: seen.tokens }
            }
            None => {
                UsageLast { provider_session_id: usage.provider_session_id.clone(), cost_usd: usage.cost_usd, tokens: usage.total_tokens }
            }
        };
        self.last.insert(pane_id.to_string(), pane_last);

        if cost <= 0.0 && tokens <= 0 {
            return None;
        }

        let chosen_model = usage.model.as_deref().filter(|m| !m.trim().is_empty()).unwrap_or(model).to_string();
        let entry = UsageRecord {
            day: day.to_string(),
            workspace_id: workspace_id.to_string(),
            provider: provider.to_string(),
            model: chosen_model,
            cost_usd: cost,
            tokens,
        };
        self.records.push(entry.clone());
        Some(entry)
    }

    /// MC-28: a one-off run's cost and tokens (an `/advisor` opinion), recorded as they are under the pane's workspace, with no
    /// per-pane baseline (each such run reports its own totals). None when it reported neither.
    pub fn record_once(
        &mut self,
        workspace_id: &str,
        provider: &str,
        model: &str,
        cost_usd: Option<f64>,
        tokens: Option<i64>,
        day: &str,
    ) -> Option<UsageRecord> {
        let cost = cost_usd.filter(|c| c.is_finite() && *c > 0.0).unwrap_or(0.0);
        let tokens = tokens.filter(|t| *t > 0).unwrap_or(0);
        if cost <= 0.0 && tokens <= 0 {
            return None;
        }
        let entry = UsageRecord {
            day: day.to_string(),
            workspace_id: workspace_id.to_string(),
            provider: provider.to_string(),
            model: model.to_string(),
            cost_usd: cost,
            tokens,
        };
        self.records.push(entry.clone());
        Some(entry)
    }

    pub fn forget(&mut self, pane_id: &str) {
        self.last.remove(pane_id);
    }

    /// Removes per-pane deduplication baselines in `self.last` for panes no longer present in `live_session_ids`.
    pub fn prune_closed_sessions(&mut self, live_session_ids: &std::collections::HashSet<String>) -> usize {
        let before = self.last.len();
        self.last.retain(|pane_id, _| live_session_ids.contains(pane_id));
        before - self.last.len()
    }

    /// Inclusive `[today - (days - 1) ..= today]` filter.
    pub fn recent(&self, days: i64, today: NaiveDate) -> Vec<UsageRecord> {
        let days = days.max(1);
        let first = (today - ChronoDuration::days(days - 1)).format("%Y-%m-%d").to_string();
        let last_day = today.format("%Y-%m-%d").to_string();
        self.records.iter().filter(|r| r.day >= first && r.day <= last_day).cloned().collect()
    }

    /// Groups `records` by `key_fn`, sorted descending by `(cost_usd, tokens)` then ascending by `key`.
    pub fn totals(records: &[UsageRecord], key_fn: impl Fn(&UsageRecord) -> String) -> Vec<UsageTotal> {
        let mut sums: BTreeMap<String, UsageTotal> = BTreeMap::new();
        for record in records {
            let key = key_fn(record);
            let entry = sums.entry(key.clone()).or_insert(UsageTotal { key, cost_usd: 0.0, tokens: 0, runs: 0 });
            entry.cost_usd += record.cost_usd;
            entry.tokens += record.tokens;
            entry.runs += 1;
        }
        let mut out: Vec<UsageTotal> = sums.into_values().collect();
        out.sort_by(|a, b| {
            b.cost_usd
                .partial_cmp(&a.cost_usd)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.tokens.cmp(&a.tokens))
                .then_with(|| a.key.cmp(&b.key))
        });
        out
    }

    /// One total per day of the last `days` days up to `today`, oldest first, zero-filled for idle days.
    pub fn daily(&self, days: i64, today: NaiveDate) -> Vec<UsageTotal> {
        let days = days.max(1);
        let recent = self.recent(days, today);
        let by_day: BTreeMap<String, UsageTotal> =
            Self::totals(&recent, |r| r.day.clone()).into_iter().map(|t| (t.key.clone(), t)).collect();
        (0..days)
            .rev()
            .map(|back| {
                let d = (today - ChronoDuration::days(back)).format("%Y-%m-%d").to_string();
                by_day.get(&d).cloned().unwrap_or(UsageTotal { key: d, cost_usd: 0.0, tokens: 0, runs: 0 })
            })
            .collect()
    }

    pub fn cost_on(&self, day: &str) -> f64 {
        self.records.iter().filter(|r| r.day == day).map(|r| r.cost_usd).sum()
    }

    /// True once when `record` pushed `record.day`'s cumulative cost from `< budget` to `>= budget`.
    pub fn crossed_budget(&self, budget: f64, record: &UsageRecord) -> bool {
        if !budget.is_finite() || budget <= 0.0 || record.cost_usd <= 0.0 {
            return false;
        }
        let day_total = self.cost_on(&record.day);
        day_total >= budget && (day_total - record.cost_usd) < budget
    }

    /// The ledger as the file has it, checked for double counts when an older app wrote it (in memory only; see
    /// [`UsageLedger::load_and_repair`] to write the result back).
    pub fn load(directory: &Path) -> UsageLedger {
        Self::read(directory).0
    }

    fn read(directory: &Path) -> (UsageLedger, Option<Vec<u8>>, Repair) {
        let path = directory.join(FILE_NAME);
        let Ok(bytes) = std::fs::read(&path) else {
            return (UsageLedger { version: VERSION, ..UsageLedger::default() }, None, Repair::default());
        };
        let mut ledger = serde_json::from_slice::<UsageLedger>(&bytes).unwrap_or_default();
        let mut repair = Repair::default();
        if ledger.version < VERSION {
            repair = ledger.repair_double_counts();
            ledger.mark_old_baselines();
            ledger.version = VERSION;
            return (ledger, Some(bytes), repair);
        }
        (ledger, None, repair)
    }

    /// MC-474: every running total an older app kept (in `sessions`, or only in a pane's `last`) is set again by its session's
    /// next one, since a stopped run could have wiped it.
    fn mark_old_baselines(&mut self) {
        let day = self.records.iter().map(|r| r.day.clone()).max().unwrap_or_default();
        for last in self.last.values() {
            let Some(id) = last.provider_session_id.clone().filter(|id| !id.is_empty()) else { continue };
            self.sessions.entry(id).or_insert_with(|| UsageSeen {
                cost_usd: last.cost_usd,
                tokens: last.tokens,
                day: day.clone(),
                ..UsageSeen::default()
            });
        }
        for seen in self.sessions.values_mut() {
            seen.cost_rebase = true;
            seen.tokens_rebase = true;
        }
    }

    /// MC-474: [`UsageLedger::load`], and when it was an older file, the old bytes kept as [`BACKUP_NAME`] (an earlier copy is
    /// never replaced) and the checked ledger written back with [`VERSION`], so the check runs once. `persist` false (a host
    /// that must not write) checks in memory only.
    pub fn load_and_repair(directory: &Path, persist: bool) -> (UsageLedger, Repair) {
        let (ledger, old, repair) = Self::read(directory);
        if persist && let Some(old) = old {
            let backup = directory.join(BACKUP_NAME);
            let kept = backup.exists() || std::fs::write(&backup, &old).is_ok();
            if kept {
                let _ = ledger.write(directory);
            }
        }
        (ledger, repair)
    }

    /// MC-474: before 0.8.7 a run could lose its session's baseline (a run stopped before the agent reported anything left
    /// none; a figure for one response replaced the session's) and the next run then counted the session's whole running total
    /// again: costs of thousands of dollars a day and tens of billions of tokens. Such records are found from the running
    /// totals the ledger still knows (`sessions` and `last`): walking back from each, a record of the same workspace and
    /// provider whose figure is at most that total and at least half the previous one found is an earlier reading of that
    /// same running total. The oldest reading of a chain is the session's first and stays; each later one was counted again:
    /// its cost becomes 0 (the run's own few dollars go with it, and are left out rather than guessed), its tokens become the
    /// growth since the reading before it. Figures under 100 USD or 100 million tokens are never touched.
    pub fn repair_double_counts(&mut self) -> Repair {
        let mut anchors: BTreeMap<String, (Option<f64>, Option<i64>)> = BTreeMap::new();
        let mut take = |key: String, cost: Option<f64>, tokens: Option<i64>| {
            let entry = anchors.entry(key).or_insert((None, None));
            entry.0 = match (entry.0, cost.filter(|c| c.is_finite())) {
                (Some(a), Some(b)) => Some(a.max(b)),
                (a, b) => a.or(b),
            };
            entry.1 = entry.1.max(tokens);
        };
        for (id, seen) in &self.sessions {
            take(id.clone(), seen.cost_usd, seen.tokens);
        }
        for (pane, last) in &self.last {
            let key = last.provider_session_id.clone().filter(|id| !id.is_empty()).unwrap_or_else(|| format!("pane:{pane}"));
            take(key, last.cost_usd, last.tokens);
        }
        let mut anchors: Vec<(Option<f64>, Option<i64>)> = anchors.into_values().collect();
        // Records carry no session id, so honest runs of several sessions in one workspace can line up like one running
        // total. A total counted again makes the records add up to more than every session's running total together (by at
        // least the floor); when they do not, nothing was counted twice and that figure is left alone.
        let recorded_cost: f64 = self.records.iter().map(|r| r.cost_usd).filter(|c| c.is_finite()).sum();
        let recorded_tokens: i64 = self.records.iter().map(|r| r.tokens).sum();
        let known_cost: f64 = anchors.iter().filter_map(|a| a.0).sum();
        let known_tokens: i64 = anchors.iter().filter_map(|a| a.1).sum();
        let costs_over = recorded_cost > known_cost * 1.01 + REPAIR_COST_FLOOR;
        let tokens_over = recorded_tokens as f64 > known_tokens as f64 * 1.01 + REPAIR_TOKEN_FLOOR as f64;
        // The biggest totals first, so a smaller session's chain cannot take a bigger one's readings.
        anchors.sort_by_key(|anchor| std::cmp::Reverse(anchor.1.unwrap_or(0)));

        let mut claimed_cost = vec![false; self.records.len()];
        let mut claimed_tokens = vec![false; self.records.len()];
        let mut cost_fix: BTreeMap<usize, f64> = BTreeMap::new();
        let mut token_fix: BTreeMap<usize, i64> = BTreeMap::new();
        for (cost, tokens) in anchors {
            let cost_chain = match cost.filter(|c| costs_over && *c >= REPAIR_COST_FLOOR) {
                Some(top) => chain(&self.records, &mut claimed_cost, top, REPAIR_COST_FLOOR, |r| r.cost_usd),
                None => vec![],
            };
            let token_chain = match tokens.filter(|t| tokens_over && *t >= REPAIR_TOKEN_FLOOR) {
                Some(top) => chain(&self.records, &mut claimed_tokens, top as f64, REPAIR_TOKEN_FLOOR as f64, |r| r.tokens as f64),
                None => vec![],
            };
            let Some(first) = cost_chain.first().into_iter().chain(token_chain.first()).min().copied() else { continue };
            for &index in cost_chain.iter().filter(|i| **i > first) {
                cost_fix.insert(index, 0.0);
            }
            for pair in token_chain.windows(2) {
                if pair[1] > first {
                    token_fix.insert(pair[1], (self.records[pair[1]].tokens - self.records[pair[0]].tokens).max(0));
                }
            }
        }
        let mut repair = Repair::default();
        for (index, cost) in cost_fix {
            repair.costs += 1;
            repair.cost_removed += self.records[index].cost_usd - cost;
            self.records[index].cost_usd = cost;
        }
        for (index, tokens) in token_fix {
            repair.tokens += 1;
            repair.tokens_removed += self.records[index].tokens - tokens;
            self.records[index].tokens = tokens;
        }
        repair
    }

    fn write(&self, directory: &Path) -> std::io::Result<()> {
        let mut json = serde_json::to_vec(self).map_err(std::io::Error::other)?;
        json.push(b'\n');
        let target = directory.join(FILE_NAME);
        let temp = directory.join(format!("{FILE_NAME}.{}.tmp", std::process::id()));
        std::fs::write(&temp, &json)?;
        if let Err(err) = std::fs::rename(&temp, &target) {
            let _ = std::fs::remove_file(&temp);
            return Err(err);
        }
        Ok(())
    }

    pub fn save(&self, directory: &Path, today: NaiveDate) -> std::io::Result<()> {
        std::fs::create_dir_all(directory)?;
        let kept = UsageLedger {
            records: self.recent(KEEP_DAYS, today),
            last: self.last.clone(),
            sessions: {
                let oldest = (today - ChronoDuration::days(KEEP_DAYS - 1)).format("%Y-%m-%d").to_string();
                self.sessions.iter().filter(|(_, seen)| seen.day >= oldest).map(|(k, v)| (k.clone(), v.clone())).collect()
            },
            daily_budget_usd: self.daily_budget_usd.filter(|b| b.is_finite() && *b > 0.0),
            version: VERSION,
        };
        kept.write(directory)
    }
}

/// The records, newest first, that read as one running total going back from `top`: same workspace and provider as the first
/// found, each at least `floor`, at most 1% over the one after it and at least half of it. Oldest first; each is claimed.
fn chain(records: &[UsageRecord], claimed: &mut [bool], top: f64, floor: f64, figure: impl Fn(&UsageRecord) -> f64) -> Vec<usize> {
    let mut found = Vec::new();
    let mut bound = top;
    let mut owner: Option<(&str, &str)> = None;
    for (index, record) in records.iter().enumerate().rev() {
        let value = figure(record);
        let key = (record.workspace_id.as_str(), record.provider.as_str());
        if claimed[index] || owner.is_some_and(|o| o != key) || !value.is_finite() {
            continue;
        }
        if value >= floor && value <= bound * 1.01 && value >= bound * 0.5 {
            found.push(index);
            bound = value;
            owner = Some(key);
        }
    }
    for &index in &found {
        claimed[index] = true;
    }
    found.reverse();
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_usage(session_id: &str, scope: &str, cost: Option<f64>, tokens: Option<i64>, model: &str) -> SessionUsage {
        SessionUsage {
            provider: "claude".into(),
            source: "cli".into(),
            token_scope: scope.into(),
            model: Some(model.into()),
            selected_model: None,
            provider_session_id: Some(session_id.into()),
            input_tokens: None,
            output_tokens: None,
            cache_read_tokens: None,
            cache_write_tokens: None,
            reasoning_tokens: None,
            total_tokens: tokens,
            context_used_tokens: None,
            context_window_tokens: None,
            cost_usd: cost,
            cost_scope: Some(scope.into()),
            rate_limits: None,
            rate_limits_updated_at: None,
            updated_at: "2026-11-22T00:00:00Z".into(),
        }
    }

    // MC-474 judge: a 0.8.6 file whose last run of a long session was stopped kept no cost and one response's tokens as that
    // session's baseline. The first run after the update counts only its own growth, not the whole running total again.
    #[test]
    fn the_first_run_after_the_update_does_not_count_a_wiped_baseline_again() {
        let dir = std::env::temp_dir().join(format!("ledger-wiped-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let old = r#"{"records":[{"day":"2026-12-17","workspaceId":"ws","provider":"claude","model":"m","costUSD":5300.0,"tokens":13000000000},{"day":"2026-12-17","workspaceId":"ws","provider":"claude","model":"m","costUSD":0.0,"tokens":150000}],"last":{"pane":{"providerSessionId":"s1","tokens":150000}},"sessions":{"s1":{"tokens":150000,"day":"2026-12-17"}}}"#;
        std::fs::write(dir.join(FILE_NAME), old).unwrap();
        let (mut ledger, _) = UsageLedger::load_and_repair(&dir, true);
        let next = sample_usage("s1", "session", Some(5306.99), Some(13_000_256_323), "claude-opus-5-5");
        let counted = ledger.record("pane", "ws", "claude", "m", &next, "2026-12-18");
        assert!(counted.as_ref().is_none_or(|r| r.cost_usd < 10.0 && r.tokens < 1_000_000), "{counted:?}");
        // The ledger written back keeps that, and the session's next run counts its growth as usual.
        ledger.write(&dir).unwrap();
        let (mut reloaded, _) = UsageLedger::load_and_repair(&dir, true);
        let after = sample_usage("s1", "session", Some(5310.0), Some(13_000_300_000), "claude-opus-5-5");
        let grown = reloaded.record("pane", "ws", "claude", "m", &after, "2026-12-18").unwrap();
        assert!((grown.cost_usd - 3.01).abs() < 1e-6 && grown.tokens == 43_677, "{grown:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_session_resumed_in_another_pane_records_only_its_growth() {
        let mut ledger = UsageLedger::default();
        let first = sample_usage("s1", "session", Some(4.0), Some(12_000), "claude-opus-5-5");
        assert_eq!(ledger.record("pane-1", "ws-1", "claude", "default", &first, "2026-12-16").unwrap().tokens, 12_000);
        // MC-430: the resumed session reports the whole running total again; only the new run's growth counts.
        let resumed = sample_usage("s1", "session", Some(4.5), Some(12_700), "claude-opus-5-5");
        let record = ledger.record("pane-2", "ws-1", "claude", "default", &resumed, "2026-12-16").unwrap();
        assert!(record.tokens == 700 && (record.cost_usd - 0.5).abs() < 1e-9, "{record:?}");
        // A session no pane has seen still counts in full.
        let other = sample_usage("s2", "session", Some(1.0), Some(300), "claude-opus-5-5");
        assert_eq!(ledger.record("pane-3", "ws-1", "claude", "default", &other, "2026-12-16").unwrap().tokens, 300);
    }

    #[test]
    fn returning_to_the_first_pane_counts_only_what_the_session_grew_since_any_pane_ran_it() {
        let mut ledger = UsageLedger::default();
        let day = "2026-12-16";
        let usage = |cost, tokens| sample_usage("s1", "session", Some(cost), Some(tokens), "claude-opus-5-5");
        ledger.record("pane-A", "ws", "claude", "m", &usage(4.0, 12_000), day).unwrap();
        ledger.record("pane-B", "ws", "claude", "m", &usage(4.5, 12_700), day).unwrap();
        // MC-430: pane A's own baseline (12 000) is older than B's; only the 300 tokens since B count.
        let again = ledger.record("pane-A", "ws", "claude", "m", &usage(4.8, 13_000), day).unwrap();
        assert!(again.tokens == 300 && (again.cost_usd - 0.3).abs() < 1e-9, "{again:?}");
        let total: i64 = ledger.records.iter().map(|r| r.tokens).sum();
        let cost: f64 = ledger.records.iter().map(|r| r.cost_usd).sum();
        assert!(total == 13_000 && (cost - 4.8).abs() < 1e-9, "{total} {cost}");
    }

    #[test]
    fn a_session_resumed_after_its_pane_closed_counts_only_its_growth() {
        let day = "2026-12-16";
        let usage = |cost, tokens| sample_usage("s1", "session", Some(cost), Some(tokens), "claude-opus-5-5");
        for close in [0, 1] {
            let mut ledger = UsageLedger::default();
            ledger.record("pane-A", "ws", "claude", "m", &usage(4.0, 12_000), day).unwrap();
            // MC-430: closing the pane (the phone's close, or the retention sweep) drops its baseline, not the session's.
            if close == 0 {
                ledger.forget("pane-A");
            } else {
                ledger.prune_closed_sessions(&std::collections::HashSet::new());
            }
            let again = ledger.record("pane-B", "ws", "claude", "m", &usage(4.2, 12_500), day).unwrap();
            assert!(again.tokens == 500 && (again.cost_usd - 0.2).abs() < 1e-9, "{again:?}");
        }
    }

    #[test]
    fn session_baselines_survive_a_save_and_old_ones_are_dropped() {
        let dir = std::env::temp_dir().join(format!("mighty-ledger-sessions-{}", uuid::Uuid::new_v4()));
        let mut ledger = UsageLedger::default();
        let today = NaiveDate::from_ymd_opt(2026, 12, 16).unwrap();
        ledger.record("pane-A", "ws", "claude", "m", &sample_usage("old", "session", Some(1.0), Some(10), "m"), "2026-01-01");
        ledger.record("pane-B", "ws", "claude", "m", &sample_usage("new", "session", Some(1.0), Some(10), "m"), "2026-12-16");
        ledger.save(&dir, today).unwrap();
        let loaded = UsageLedger::load(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(loaded.sessions.contains_key("new") && !loaded.sessions.contains_key("old"), "{:?}", loaded.sessions);
    }

    fn usage_of(session: &str, cost: Option<f64>, cost_scope: &str, tokens: Option<i64>, token_scope: &str) -> SessionUsage {
        SessionUsage {
            cost_scope: Some(cost_scope.into()),
            token_scope: token_scope.into(),
            ..sample_usage(session, "session", cost, tokens, "claude-opus-5-5")
        }
    }

    fn day_total(ledger: &UsageLedger) -> (f64, i64) {
        (ledger.records.iter().map(|r| r.cost_usd).sum(), ledger.records.iter().map(|r| r.tokens).sum())
    }

    // MC-474: a run stopped before the agent said anything left no figures; it used to wipe the session's baseline, and the
    // next run counted the whole running total ($5,306.99 for one run that used 256,323 tokens).
    #[test]
    fn a_run_without_figures_keeps_the_baseline() {
        let mut ledger = UsageLedger::default();
        let day = "2026-12-18";
        ledger.record("pane", "ws", "claude", "m", &usage_of("s", Some(5300.0), "session", Some(13_000_000_000), "session"), day);
        assert!(ledger.record("pane", "ws", "claude", "m", &usage_of("s", None, "session", None, "session"), day).is_none());
        let next =
            ledger.record("pane", "ws", "claude", "m", &usage_of("s", Some(5306.99), "session", Some(13_000_256_323), "session"), day);
        let next = next.unwrap();
        assert!((next.cost_usd - 6.99).abs() < 1e-6 && next.tokens == 256_323, "{next:?}");
    }

    // MC-474: a stopped run's figure covers only its last response; it used to become the session's token baseline, and the next
    // run counted the session's whole 13 billion tokens.
    #[test]
    fn a_response_figure_counts_once_and_the_session_total_counts_only_the_rest() {
        let mut ledger = UsageLedger::default();
        let day = "2026-12-18";
        ledger.record("pane", "ws", "claude", "m", &usage_of("s", Some(100.0), "session", Some(1_000_000), "session"), day);
        let stopped = ledger.record("pane", "ws", "claude", "m", &usage_of("s", Some(101.0), "session", Some(300_000), "response"), day);
        assert_eq!(stopped.unwrap().tokens, 300_000);
        let next = ledger.record("pane", "ws", "claude", "m", &usage_of("s", Some(102.0), "session", Some(2_000_000), "session"), day);
        assert_eq!(next.unwrap().tokens, 700_000);
        let (cost, tokens) = day_total(&ledger);
        assert!((cost - 102.0).abs() < 1e-9 && tokens == 2_000_000, "{cost} {tokens}");
        // A response figure bigger than what the session grew: the next total below the baseline counts nothing, the one after only
        // its growth past it.
        ledger.record("pane", "ws", "claude", "m", &usage_of("s", None, "session", Some(900_000), "response"), day);
        assert!(ledger.record("pane", "ws", "claude", "m", &usage_of("s", None, "session", Some(2_500_000), "session"), day).is_none());
        let after = ledger.record("pane", "ws", "claude", "m", &usage_of("s", None, "session", Some(3_000_000), "session"), day).unwrap();
        assert_eq!(after.tokens, 100_000);
        assert_eq!(day_total(&ledger).1, 3_000_000);
    }

    // MC-474: two sources that disagree on the range they cover (one process vs the whole resumed session) used to swap the
    // baseline back and forth, each swap back counting the whole running total again.
    #[test]
    fn alternating_sources_never_count_the_running_total_twice() {
        let mut ledger = UsageLedger::default();
        let day = "2026-12-18";
        let run = |ledger: &mut UsageLedger, pane: &str, cost: f64| {
            ledger.record(pane, "ws", "claude", "m", &usage_of("s", Some(cost), "session", None, "session"), day).map(|r| r.cost_usd)
        };
        assert_eq!(run(&mut ledger, "A", 5_306.99), Some(5_306.99));
        // A reading that covers only the new process: nothing counted yet, its growth from here does.
        assert_eq!(run(&mut ledger, "A", 1.57), None);
        assert!((run(&mut ledger, "B", 2.07).unwrap() - 0.5).abs() < 1e-9);
        // The whole session's total again: only what lies above the highest total counted.
        assert!((run(&mut ledger, "A", 5_316.64).unwrap() - 9.65).abs() < 1e-6);
        assert_eq!(run(&mut ledger, "B", 0.4), None);
        assert!((run(&mut ledger, "A", 5_330.55).unwrap() - 13.91).abs() < 1e-6);
        let (cost, _) = day_total(&ledger);
        assert!(cost < 5_331.06 && cost > 5_330.0, "{cost}");
    }

    // MC-474: a running total that starts over (a compacted or re-created session that reports from zero) keeps counting its
    // growth, and the old total coming back counts only past the highest one.
    #[test]
    fn a_total_that_starts_over_counts_its_growth() {
        let mut ledger = UsageLedger::default();
        let day = "2026-12-18";
        let run = |ledger: &mut UsageLedger, cost: f64| {
            ledger.record("pane", "ws", "claude", "m", &usage_of("s", Some(cost), "session", None, "session"), day).map(|r| r.cost_usd)
        };
        run(&mut ledger, 50.0);
        assert_eq!(run(&mut ledger, 2.0), None);
        assert_eq!(run(&mut ledger, 5.0), Some(3.0));
        assert_eq!(run(&mut ledger, 9.0), Some(4.0));
        assert_eq!(run(&mut ledger, 51.0), Some(1.0));
    }

    // MC-474: the baselines, the lower readings included, come back after a restart.
    #[test]
    fn the_baselines_survive_a_restart() {
        let dir = std::env::temp_dir().join(format!("mighty-ledger-restart-{}", uuid::Uuid::new_v4()));
        let today = NaiveDate::from_ymd_opt(2026, 12, 18).unwrap();
        let day = "2026-12-18";
        let mut ledger = UsageLedger::default();
        ledger.record("pane", "ws", "claude", "m", &usage_of("s", Some(5_000.0), "session", Some(10_000), "session"), day);
        ledger.record("pane", "ws", "claude", "m", &usage_of("s", Some(1.0), "session", Some(500), "response"), day);
        ledger.record("pane", "ws", "claude", "m", &usage_of("s", Some(0.5), "session", None, "session"), day);
        ledger.save(&dir, today).unwrap();
        let mut loaded = UsageLedger::load(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(loaded.version, VERSION);
        assert_eq!(loaded.sessions["s"].cost_low, Some(0.5));
        assert_eq!(loaded.sessions["s"].tokens, Some(10_500));
        let next = loaded.record("other", "ws", "claude", "m", &usage_of("s", Some(5_002.0), "session", Some(11_000), "session"), day);
        let next = next.unwrap();
        assert!((next.cost_usd - 2.0).abs() < 1e-9 && next.tokens == 500, "{next:?}");
    }

    fn record_of(day: &str, cost: f64, tokens: i64) -> UsageRecord {
        UsageRecord {
            day: day.into(),
            workspace_id: "C98F2B69".into(),
            provider: "claude".into(),
            model: "claude-opus-5-5".into(),
            cost_usd: cost,
            tokens,
        }
    }

    /// Modelled on the ledger of MC-474: one Claude session resumed for weeks (`6e08c782`, now $5,375.69 and 13.19 billion tokens)
    /// whose whole running total was counted again now and then (cost) or at every run (tokens, before 0.8.5), among ordinary runs.
    fn inflated_ledger() -> UsageLedger {
        let records = vec![
            record_of("2026-11-10", 179.80, 456_092_242),
            record_of("2026-11-10", 0.61, 458_361_093),
            record_of("2026-11-25", 27.58, 7_519_333_330),
            record_of("2026-11-25", 2.18, 7_832_792_900),
            record_of("2026-11-25", 2_725.51, 7_831_693_331),
            record_of("2026-12-09", 4_218.99, 10_891_996_061),
            record_of("2026-12-12", 4_787.83, 12_069_628_672),
            record_of("2026-12-16", 5_163.24, 12_798_168_367),
            UsageRecord { workspace_id: "other".into(), ..record_of("2026-12-16", 66.11, 197_973_723) },
            record_of("2026-12-17", 1.37, 4_777_574),
            record_of("2026-12-18", 0.90, 2_831_694),
            record_of("2026-12-18", 5_306.99, 256_323),
            record_of("2026-12-18", 1.57, 5_545_732),
            record_of("2026-12-18", 5_316.64, 13_084_244_017),
            record_of("2026-12-18", 5_330.55, 159_284),
            record_of("2026-12-18", 0.30, 13_111_469_291),
            record_of("2026-12-18", 2.64, 5_545_090),
        ];
        let mut sessions = BTreeMap::new();
        sessions.insert(
            "6e08c782".to_string(),
            UsageSeen { cost_usd: Some(5_375.69), tokens: Some(13_187_347_643), day: "2026-12-18".into(), ..UsageSeen::default() },
        );
        UsageLedger { records, sessions, ..UsageLedger::default() }
    }

    #[test]
    fn the_repair_takes_out_whole_running_totals_counted_again_and_nothing_else() {
        let mut ledger = inflated_ledger();
        let repair = ledger.repair_double_counts();
        let cost_on = |day: &str| ledger.cost_on(day);
        let tokens_on = |day: &str| ledger.records.iter().filter(|r| r.day == day).map(|r| r.tokens).sum::<i64>();
        assert_eq!(repair.costs, 7, "{repair:?}");
        assert!((cost_on("2026-12-18") - (0.90 + 1.57 + 0.30 + 2.64)).abs() < 1e-6, "{}", cost_on("2026-12-18"));
        assert!((cost_on("2026-12-16") - 66.11).abs() < 1e-6 && (cost_on("2026-12-12")).abs() < 1e-6);
        // The ordinary runs and the session's first reading in the ledger stay as they were.
        assert!((cost_on("2026-11-10") - 180.41).abs() < 1e-6 && (cost_on("2026-11-25") - 29.76).abs() < 1e-6);
        assert_eq!(ledger.records[0].tokens, 456_092_242);
        assert_eq!(ledger.records[8].tokens, 197_973_723);
        assert_eq!(ledger.records[11].tokens, 256_323);
        // Tokens: each whole total became the growth since the session's previous one.
        assert_eq!(ledger.records[3].tokens, 7_832_792_900 - 7_519_333_330);
        assert_eq!(ledger.records[4].tokens, 0);
        assert_eq!(ledger.records[15].tokens, 13_111_469_291 - 13_084_244_017);
        assert!(tokens_on("2026-12-18") < 400_000_000, "{}", tokens_on("2026-12-18"));
        // A second pass finds nothing more.
        assert_eq!(ledger.repair_double_counts(), Repair::default());
    }

    #[test]
    fn the_repair_leaves_an_honest_ledger_alone() {
        let mut ledger = UsageLedger::default();
        let day = "2026-12-18";
        let mut total = 0.0;
        let mut tokens = 0;
        for run in 1..=40 {
            total += 30.0 + f64::from(run);
            tokens += 150_000_000 + i64::from(run) * 1_000_000;
            ledger.record("pane", "ws", "claude", "m", &usage_of("s", Some(total), "session", Some(tokens), "session"), day);
        }
        // A new session's first run that cost a lot is its own, not a repeat.
        ledger.record("new", "ws", "claude", "m", &usage_of("t", Some(400.0), "session", Some(900_000_000), "session"), day);
        let before = ledger.records.clone();
        assert_eq!(ledger.repair_double_counts(), Repair::default());
        assert_eq!(ledger.records, before);
    }

    // Records carry no session id, so honest runs of two sessions in one workspace can line up like one running total
    // (session s: 100M, 150M, 150M of growth; session t's first run: 160M). The sessions' totals add up to the records, so
    // nothing was counted twice and nothing may be taken out.
    #[test]
    fn the_repair_leaves_honest_runs_of_two_sessions_alone() {
        let mut ledger = UsageLedger::default();
        let day = "2026-12-10";
        for (cost, tokens) in [(30.0, 100_000_000), (75.0, 250_000_000), (120.0, 400_000_000)] {
            ledger.record("A", "ws", "claude", "m", &usage_of("s", Some(cost), "session", Some(tokens), "session"), day);
        }
        ledger.record("B", "ws", "claude", "m", &usage_of("t", Some(50.0), "session", Some(160_000_000), "session"), day);
        let before = ledger.records.clone();
        assert_eq!(ledger.repair_double_counts(), Repair::default());
        assert_eq!(ledger.records, before);
    }

    // The same for costs: session s ran $110 and $120 (total $230), session t's first run cost $115.
    #[test]
    fn the_repair_leaves_an_honest_cost_of_another_session_alone() {
        let mut ledger = UsageLedger::default();
        let day = "2026-12-10";
        ledger.record("A", "ws", "claude", "m", &usage_of("s", Some(110.0), "session", Some(1_000_000), "session"), day);
        ledger.record("A", "ws", "claude", "m", &usage_of("s", Some(230.0), "session", Some(2_000_000), "session"), day);
        ledger.record("B", "ws", "claude", "m", &usage_of("t", Some(115.0), "session", Some(1_000_000), "session"), day);
        let before = ledger.records.clone();
        assert_eq!(ledger.repair_double_counts(), Repair::default());
        assert_eq!(ledger.records, before);
    }

    // Two conversations, each with one large first run, are not one running total.
    #[test]
    fn the_repair_leaves_two_large_first_runs_alone() {
        let mut ledger = UsageLedger::default();
        let day = "2026-12-18";
        ledger.record("pane-a", "ws", "claude", "m", &usage_of("a", Some(120.0), "session", Some(120_000_000), "session"), day);
        ledger.record("pane-b", "ws", "claude", "m", &usage_of("b", Some(150.0), "session", Some(150_000_000), "session"), day);
        let before = ledger.records.clone();
        assert_eq!(ledger.repair_double_counts(), Repair::default());
        assert_eq!(ledger.records, before);
    }

    #[test]
    fn an_older_file_is_repaired_once_and_kept_as_a_backup() {
        let dir = std::env::temp_dir().join(format!("mighty-ledger-repair-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let old = serde_json::to_vec(&inflated_ledger()).unwrap();
        std::fs::write(dir.join(FILE_NAME), &old).unwrap();
        // A host that must not write checks in memory only.
        let (dry, _) = UsageLedger::load_and_repair(&dir, false);
        assert!(dry.cost_on("2026-12-18") < 10.0);
        assert_eq!(std::fs::read(dir.join(FILE_NAME)).unwrap(), old);
        assert!(!dir.join(BACKUP_NAME).exists());

        let (ledger, repair) = UsageLedger::load_and_repair(&dir, true);
        assert_eq!(repair.costs, 7);
        assert_eq!(std::fs::read(dir.join(BACKUP_NAME)).unwrap(), old);
        let written: UsageLedger = serde_json::from_slice(&std::fs::read(dir.join(FILE_NAME)).unwrap()).unwrap();
        assert_eq!(written.version, VERSION);
        assert_eq!(written.records, ledger.records);
        // Once marked, it is not checked again, and the backup is never replaced.
        let (again, repair) = UsageLedger::load_and_repair(&dir, true);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(repair, Repair::default());
        assert_eq!(again.records, ledger.records);
    }

    #[test]
    fn deduplicates_session_scope_and_crosses_budget_exactly_once() {
        let mut ledger = UsageLedger::default();
        let u1 = sample_usage("s1", "session", Some(1.25), Some(1000), "claude-sonnet-4-6");
        let r1 = ledger.record("pane-1", "ws-1", "claude", "default", &u1, "2026-11-22").unwrap();
        assert!((r1.cost_usd - 1.25).abs() < 1e-9 && r1.tokens == 1000);
        assert!(!ledger.crossed_budget(2.0, &r1));

        // Repeated identical session snapshot produces no new record.
        assert!(ledger.record("pane-1", "ws-1", "claude", "default", &u1, "2026-11-22").is_none());

        // Cumulative session growth records only the delta (2.30 - 1.25 = 1.05) and crosses the $2.00 budget!
        let u2 = sample_usage("s1", "session", Some(2.30), Some(2500), "claude-sonnet-4-6");
        let r2 = ledger.record("pane-1", "ws-1", "claude", "default", &u2, "2026-11-22").unwrap();
        assert!((r2.cost_usd - 1.05).abs() < 1e-9 && r2.tokens == 1500);
        assert!(ledger.crossed_budget(2.0, &r2));

        // Subsequent run on the same day stays above budget and does NOT cross again.
        let u3 = sample_usage("s1", "session", Some(2.80), Some(3000), "claude-sonnet-4-6");
        let r3 = ledger.record("pane-1", "ws-1", "claude", "default", &u3, "2026-11-22").unwrap();
        assert!(!ledger.crossed_budget(2.0, &r3));

        let today = NaiveDate::from_ymd_opt(2026, 11, 22).unwrap();
        let daily = ledger.daily(7, today);
        assert_eq!(daily.len(), 7);
        assert!((daily[6].cost_usd - 2.80).abs() < 1e-9);
        assert_eq!(daily[6].tokens, 3000);
        assert_eq!(daily[6].runs, 3);
    }
}
