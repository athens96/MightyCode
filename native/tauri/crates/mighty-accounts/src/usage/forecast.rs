//! MC-564: where a quota window is heading. The average pace since the window opened, carried on to its reset: how much of the limit
//! will be used by then and, when that is all of it, when it runs out.

use chrono::{DateTime, TimeDelta, Utc};

use super::{AccountUsageWindow, date, window};

/// Below this share of the window gone the pace is noise, so nothing is said.
const LEAST_ELAPSED: f64 = 0.05;
/// A value older than this share of the window says nothing about the pace now.
const OLDEST_VALUE: f64 = 0.10;

/// A window's percent at its reset if the pace so far goes on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AccountUsageForecast {
    /// Of the limit; over 100 when it runs out first.
    pub percent: f64,
    /// When the limit runs out, if that comes before the reset.
    pub runs_out: Option<DateTime<Utc>>,
}

/// Whether the window's reset has come since its value was read: the percent is the last window's, not this one's.
pub fn passed(value: &AccountUsageWindow, now: DateTime<Utc>) -> bool {
    date(value.resets_at.as_deref()).is_some_and(|reset| reset <= now)
}

/// The window's length: as its provider gave it, else by what it is.
pub(crate) fn length(value: &AccountUsageWindow) -> Option<TimeDelta> {
    if let Some(minutes) = value.window_minutes.filter(|m| *m > 0) {
        return Some(TimeDelta::minutes(minutes.into()));
    }
    let kind = window(&value.kind).to_lowercase();
    match kind.as_str() {
        "session" | "5h" | "primary" => Some(TimeDelta::hours(5)),
        "weekly" | "7d" | "secondary" => Some(TimeDelta::days(7)),
        "daily" => Some(TimeDelta::days(1)),
        _ if kind.starts_with("five_hour") => Some(TimeDelta::hours(5)),
        _ if kind.starts_with("seven_day") => Some(TimeDelta::days(7)),
        _ => None,
    }
}

/// The forecast of a window whose value was `measured`; None without a reset or a known length, too early in the window, with nothing
/// used or nothing left, and for a value too old to speak for the pace now.
pub fn forecast(value: &AccountUsageWindow, measured: DateTime<Utc>, now: DateTime<Utc>) -> Option<AccountUsageForecast> {
    let reset = date(value.resets_at.as_deref()).filter(|reset| *reset > now)?;
    let length = length(value)?;
    let seconds = |span: TimeDelta| span.num_milliseconds() as f64 / 1000.0;
    let (whole, start) = (seconds(length), reset - length);
    let elapsed = seconds(measured - start);
    let used = value.used_percent;
    if !(whole * LEAST_ELAPSED..=whole).contains(&elapsed) || used <= 0.0 || used >= 100.0 || seconds(now - measured) > whole * OLDEST_VALUE
    {
        return None;
    }
    let percent = used / elapsed * whole;
    let runs_out = (percent >= 100.0)
        .then(|| start + TimeDelta::milliseconds((elapsed * 100.0 / used * 1000.0) as i64))
        .filter(|at| *at > now && *at < reset);
    Some(AccountUsageForecast { percent, runs_out })
}
