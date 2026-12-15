//! MC-418 / MC-421. A read-only view for the phone, paired computers, and this computer's pet.
//! Only completed usage deltas are added. Account limits come from the existing in-memory snapshots.
//! Neither a phone poll nor opening the pet can start a provider probe or read a credential.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use chrono::{DateTime, Local, TimeZone};
use mighty_accounts::usage::{self, AccountUsageSnapshot, AccountUsageWindow};
use mighty_core::model::AppSnapshot;
use mighty_core::usage_ledger::UsageRecord;
use mighty_core::wire::PROVIDERS;
use mighty_remote::remote::wire::RemoteConnectionStatus;
use serde::{Deserialize, Serialize};
use tauri::Manager;

use crate::host::Host;

const MAX_MODELS: usize = 128;
const MAX_QUOTAS: usize = 48;
const MAX_TOKENS: i64 = 9_007_199_254_740_991;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct ModelUsage {
    pub provider: String,
    pub model: String,
    pub tokens: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Quota {
    pub provider: String,
    pub group: String,
    pub period: String,
    pub used_percent: f64,
    pub measured_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<i64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GlanceUsage {
    pub version: u8,
    pub day: String,
    pub time_zone: String,
    pub today_until: i64,
    pub measured_at: i64,
    pub models: Vec<ModelUsage>,
    pub quota_state: String,
    pub quotas: Vec<Quota>,
}

/// Model slugs can be namespaced (e.g. openai/gpt-...). User-defined aliases can contain paths or
/// account data. Count their tokens under the provider, without exporting such labels.
fn model_label(value: &str) -> bool {
    let bytes = value.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 80
        && bytes[0].is_ascii_alphanumeric()
        && !value.contains("..")
        && !value.contains("//")
        && value.split('/').count() <= 2
        && bytes.iter().all(|c| c.is_ascii_alphanumeric() || b"-._+/ ".contains(c))
}

fn grouped_tokens(records: &[UsageRecord], day: &str, allowed: &HashSet<&str>) -> Vec<ModelUsage> {
    let mut totals: BTreeMap<(&str, &str), i64> = BTreeMap::new();
    for row in records {
        if row.day != day || row.tokens <= 0 || !allowed.contains(row.workspace_id.as_str()) || !PROVIDERS.contains(&row.provider.as_str())
        {
            continue;
        }
        let model = row.model.trim();
        let key = (row.provider.as_str(), if model_label(model) { model } else { &row.provider });
        let sum = totals.entry(key).or_default();
        *sum = sum.saturating_add(row.tokens).min(MAX_TOKENS);
    }
    let mut rows: Vec<_> = totals
        .into_iter()
        .map(|((provider, model), tokens)| ModelUsage { provider: provider.into(), model: model.into(), tokens })
        .collect();
    rows.sort_by_key(|row| std::cmp::Reverse(row.tokens));
    // Keep the total exact even for a large ledger full of custom aliases. Fold the long tail by provider.
    if rows.len() > MAX_MODELS {
        let tail = rows.split_off(MAX_MODELS - PROVIDERS.len());
        for row in tail {
            if let Some(bucket) = rows.iter_mut().find(|x| x.provider == row.provider && x.model == row.provider) {
                bucket.tokens = bucket.tokens.saturating_add(row.tokens).min(MAX_TOKENS);
            } else {
                rows.push(ModelUsage { model: row.provider.clone(), ..row });
            }
        }
        rows.sort_by_key(|row| std::cmp::Reverse(row.tokens));
    }
    rows
}

fn quota_period(window: &AccountUsageWindow) -> Option<String> {
    if let Some(minutes) = window.window_minutes.filter(|n| (1..=525_600).contains(n)) {
        return Some(if minutes % 1440 == 0 {
            format!("{}d", minutes / 1440)
        } else if minutes % 60 == 0 {
            format!("{}h", minutes / 60)
        } else {
            format!("{minutes}m")
        });
    }
    match usage::window(&window.kind).to_ascii_lowercase().as_str() {
        "session" | "five_hour" | "primary" | "5h" => Some("5h".into()),
        "weekly" | "seven_day" | "secondary" | "7d" | "seven_day_sonnet" => Some("7d".into()),
        "daily" => Some("1d".into()),
        period if valid_period(period) => Some(period.into()),
        _ => None,
    }
}

fn valid_period(s: &str) -> bool {
    let Some(unit) = s.strip_suffix(['h', 'm', 'd']) else { return false };
    unit.len() <= 6 && unit.bytes().all(|c| c.is_ascii_digit()) && unit.parse::<u32>().is_ok_and(|n| n > 0)
}

fn quota_rows(snapshots: impl IntoIterator<Item = AccountUsageSnapshot>) -> Vec<Quota> {
    let mut rows = BTreeMap::new();
    for snapshot in snapshots {
        if !PROVIDERS.contains(&snapshot.provider.as_str()) || snapshot.status != "available" {
            continue;
        }
        let Some(stamp) = usage::date(snapshot.fetched_at.as_deref()) else { continue };
        for window in &snapshot.windows {
            if window.kind == "spend_limit" || !(0.0..=100.0).contains(&window.used_percent) {
                continue;
            }
            let Some(period) = quota_period(window) else { continue };
            // The raw kind, account labels, emails, plan names and provider diagnostic strings never cross the wire.
            let group = match window.kind.split_once('@') {
                Some((_, "gemini")) => "Gemini",
                Some((_, "claude_gpt")) => "Claude + GPT",
                Some(_) => continue,
                None if window.kind.eq_ignore_ascii_case("seven_day_sonnet") => "Sonnet",
                None => snapshot.provider.as_str(),
            };
            let resets_at = usage::date(window.resets_at.as_deref()).map(|t| t.timestamp_millis());
            if window.resets_at.is_some() && resets_at.is_none() {
                continue;
            }
            let row = Quota {
                provider: snapshot.provider.clone(),
                group: group.to_string(),
                period,
                used_percent: window.used_percent,
                measured_at: stamp.timestamp_millis(),
                resets_at,
            };
            let key = (row.provider.clone(), row.group.clone(), row.period.clone());
            if rows.get(&key).is_none_or(|before: &Quota| before.measured_at < row.measured_at) {
                rows.insert(key, row);
            }
        }
    }
    rows.into_values().take(MAX_QUOTAS).collect()
}

/// Use the host calendar, including short and long days around daylight saving changes.
/// The first valid minute of the next day is midnight except in a few time zones.
fn day_end(now: DateTime<Local>) -> i64 {
    let tomorrow = now.date_naive().succ_opt().and_then(|day| day.and_hms_opt(0, 0, 0));
    tomorrow
        .and_then(|start| (0..=1440).find_map(|m| Local.from_local_datetime(&(start + chrono::Duration::minutes(m))).earliest()))
        .map_or_else(|| now.timestamp_millis(), |time| time.timestamp_millis())
}

fn scope<'a>(snapshot: &'a AppSnapshot, allowed: Option<&[String]>) -> HashSet<&'a str> {
    snapshot
        .workspaces()
        .iter()
        .filter(|space| space.remote.is_none() && !space.id().is_empty() && allowed.is_none_or(|ids| ids.iter().any(|id| id == space.id())))
        .map(|space| space.id())
        .collect()
}

fn read(host: &Host, workspace_ids: &HashSet<&str>, allow_limits: bool) -> GlanceUsage {
    let now = Local::now();
    let day = now.date_naive().to_string();
    let models = crate::usage_report::read_records(host, |records| grouped_tokens(records, &day, workspace_ids));
    let quotas = if allow_limits {
        host.app
            .try_state::<Arc<crate::usage::Usage>>()
            .map(|usage| quota_rows(usage.status.providers().into_iter().filter_map(|provider| usage.status.snapshot(&provider))))
            .unwrap_or_default()
    } else {
        vec![]
    };
    GlanceUsage {
        version: 1,
        day,
        time_zone: iana_time_zone::get_timezone().unwrap_or_else(|_| format!("UTC{}", now.format("%:z"))),
        today_until: day_end(now),
        measured_at: now.timestamp_millis(),
        models,
        quota_state: if !allow_limits {
            "private"
        } else if quotas.is_empty() {
            "unavailable"
        } else {
            "shared"
        }
        .into(),
        quotas,
    }
}

/// The pet on this computer. Remote workspaces are accounted for once, by their original host.
pub(crate) fn local(host: &Host) -> GlanceUsage {
    let snapshot = host.runs().map(|r| r.service.snapshot()).unwrap_or_default();
    read(host, &scope(&snapshot, None), true)
}

/// Both types of remote read pass explicit workspace IDs. Intersect them again with the live record;
/// there is no export for a peer without any remaining workspaces and no cascaded sharing.
pub(crate) fn shared(host: &Host, snapshot: &AppSnapshot, workspaces: &[String], computers: bool) -> Option<serde_json::Value> {
    let ids = scope(snapshot, Some(workspaces));
    let allowed = !ids.is_empty()
        && snapshot.mobile_remote.as_ref().is_some_and(|s| if computers { s.computer_share_limits } else { s.phone_share_limits });
    let usage = read(host, &ids, allowed);
    serde_json::to_value(usage).ok()
}

/// Strictly project a peer's optional summary. A bad extension can never prevent ordinary mirror use.
fn peer(value: serde_json::Value, now: i64) -> Option<GlanceUsage> {
    let data: GlanceUsage = serde_json::from_value(value).ok()?;
    let valid_time = |ms: i64| (1..=now.saturating_add(5 * 60_000)).contains(&ms);
    if data.version != 1
        || !valid_time(data.measured_at)
        || data.today_until <= now
        || data.today_until.saturating_sub(data.measured_at) > 27 * 3_600_000
        || data.day.len() != 10
        || chrono::NaiveDate::parse_from_str(&data.day, "%Y-%m-%d").is_err()
        || data.time_zone.is_empty()
        || data.time_zone.len() > 80
        || !data.time_zone.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_+/:".contains(&c))
        || data.models.len() > MAX_MODELS
        || data.quotas.len() > MAX_QUOTAS
        || !matches!(data.quota_state.as_str(), "private" | "unavailable" | "shared")
        || (data.quota_state != "shared" && !data.quotas.is_empty())
    {
        return None;
    }
    let mut seen = HashSet::new();
    for row in &data.models {
        if !PROVIDERS.contains(&row.provider.as_str())
            || !model_label(&row.model)
            || !(0..=MAX_TOKENS).contains(&row.tokens)
            || !seen.insert((&row.provider, &row.model))
        {
            return None;
        }
    }
    for quota in &data.quotas {
        if !PROVIDERS.contains(&quota.provider.as_str())
            || !(quota.group == quota.provider || matches!(quota.group.as_str(), "Gemini" | "Claude + GPT" | "Sonnet"))
            || !valid_period(&quota.period)
            || !(0.0..=100.0).contains(&quota.used_percent)
            || !valid_time(quota.measured_at)
            || quota.resets_at.is_some_and(|t| !(1..=253402300799999).contains(&t))
        {
            return None;
        }
    }
    Some(data)
}

pub(crate) fn live(connection_id: &str) -> bool {
    crate::mirror::desk().is_some_and(|desk| desk.is_current(connection_id))
}

pub(crate) fn remote(_host: &Host) -> Vec<(String, Option<GlanceUsage>)> {
    let Some(desk) = crate::mirror::desk() else { return vec![] };
    let now = chrono::Utc::now().timestamp_millis();
    desk.client()
        .connections()
        .into_iter()
        .map(|connection| {
            let usage = if connection.status == RemoteConnectionStatus::Connected {
                desk.glance(&connection.id).and_then(|v| peer(v, now))
            } else {
                None
            };
            (connection.id, usage)
        })
        .collect()
}
