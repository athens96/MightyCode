//! MC-446 / MC-447: a one-time request said in plain words ("tell me once when the pool posts a new sign-up, until Friday evening"):
//! the draft the bot's chat shows before anything is watched, what is still unknown or vague in it, the exact trigger it registers
//! (a web watch with `policy.maxRuns: 1` and `policy.until`, wait.rs), and the waiting request that follows it to its end.
//!
//! - [`read_when`]: a time as a person says it, in any of the app's languages (the words come from `locales/*.json`): exact
//!   ("12월 18일 오후 6시"), vague with a proposal to confirm ("금요일 저녁" → that Friday 18:00) or unknown.
//! - [`OnceDraft`]: where to check, the condition, until when, where to tell; its [`Gap`]s; [`OnceDraft::trigger`] and
//!   [`OnceTerms`], the terms the screen shows and the registered trigger is checked against.
//! - [`OnceRecord`]: the request once registered: its question, last and next check, how it ended ([`OnceStatus`]) and the one
//!   result it delivered ([`OnceRecord::arrive`]), to the original chat or, without it, the report box.
//! - [`assess`]: whether a page can tell new posts apart at all (a list of items) or needs a sign-in.

use std::collections::HashMap;
use std::sync::LazyLock;

use chrono::{DateTime, Datelike, Days, Duration, NaiveDate, NaiveDateTime, NaiveTime, Timelike, Utc};
use regex::Regex;
use serde::{Deserialize, Serialize};

use super::policy::Policy;
use super::recurrence::Zone;
use super::spec::{ActionKind, TriggerSource, TriggerSpec, With};
use super::wait;
use super::web_watch::{self, ParsedWebResponse, WebMode};
use crate::bot_spec::BotTrigger;
use crate::locale::{LANGUAGES, Locale, catalogue};

/// The most characters of the question a request keeps.
pub const MAX_QUESTION_CHARS: usize = 300;
/// How long an ended request stays on the cards, in days, and the most requests kept.
pub const KEEP_ENDED_DAYS: i64 = 7;
pub const MAX_RECORDS: usize = 100;

// ── a time as said ─────────────────────────────────────────────────────────────────────────────────────────────────────────

/// What a person's words say of a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Said {
    /// A day and a clock time: nothing to ask.
    Exact(NaiveDateTime),
    /// Something of a time ("금요일 저녁", "tomorrow", "오후 6시"): the proposal is confirmed before it is used.
    Vague(NaiveDateTime),
    /// No time, or one already past.
    Unknown,
}

impl Said {
    pub fn at(self) -> Option<NaiveDateTime> {
        match self {
            Said::Exact(at) | Said::Vague(at) => Some(at),
            Said::Unknown => None,
        }
    }
}

/// One language's words for times (`botOnce.said.*`).
struct Words {
    weekdays: Vec<Vec<String>>,
    days: Vec<Vec<String>>,
    parts: Vec<Vec<String>>,
    /// MC-446: words that put a weekday in the next week ("다음 주 금요일"), and words that may (a bare "next Friday"): asked.
    next_week: Vec<String>,
    next_asked: Vec<String>,
    am: Vec<String>,
    pm: Vec<String>,
    clock: String,
    half: Vec<String>,
    month_day: String,
    months: Vec<Vec<String>>,
}

fn entry(language: &str, key: &str) -> String {
    catalogue(language).get(key).cloned().unwrap_or_default()
}

fn alternatives(text: &str) -> Vec<String> {
    text.split('|').map(|w| w.trim().to_lowercase()).filter(|w| !w.is_empty()).collect()
}

fn list(text: &str) -> Vec<Vec<String>> {
    text.split(',').map(alternatives).collect()
}

impl Words {
    fn of(language: &str) -> Words {
        Words {
            weekdays: list(&entry(language, "botOnce.said.weekdays")),
            days: list(&entry(language, "botOnce.said.days")),
            parts: list(&entry(language, "botOnce.said.parts")),
            next_week: alternatives(&entry(language, "botOnce.said.nextWeek")),
            next_asked: alternatives(&entry(language, "botOnce.said.nextAsked")),
            am: alternatives(&entry(language, "botOnce.said.am")),
            pm: alternatives(&entry(language, "botOnce.said.pm")),
            clock: entry(language, "botOnce.said.clock").to_lowercase(),
            half: alternatives(&entry(language, "botOnce.said.half")),
            month_day: entry(language, "botOnce.said.monthDay").to_lowercase(),
            months: list(&entry(language, "botOnce.said.months")),
        }
    }
}

/// Whether `text` holds `word`: as a whole word when it is written in ASCII letters (so "sat" is not found in "satisfied").
fn holds(text: &str, word: &str) -> bool {
    if word.is_empty() {
        return false;
    }
    if !word.is_ascii() {
        return text.contains(word);
    }
    let edge = |c: Option<char>| c.is_none_or(|c| !c.is_ascii_alphanumeric());
    text.match_indices(word).any(|(at, _)| edge(text[..at].chars().next_back()) && edge(text[at + word.len()..].chars().next()))
}

fn any_of(alternatives: &[String]) -> String {
    let mut sorted: Vec<&String> = alternatives.iter().collect();
    sorted.sort_by_key(|w| std::cmp::Reverse(w.len()));
    sorted.iter().map(|w| regex::escape(w)).collect::<Vec<_>>().join("|")
}

/// A `botOnce.said.*` template (`{h}시 {min}분|{h}시`) as a regex: each placeholder a named group, a space any space or none.
fn template(text: &str, words: &Words) -> Option<Regex> {
    let months: Vec<String> = words.months.iter().flatten().cloned().collect();
    let alts: Vec<String> = text
        .split('|')
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .enumerate()
        .map(|(n, alt)| {
            let mut pattern = regex::escape(alt).replace(' ', r"\s*");
            for (name, group) in
                [("h", r"\d{1,2}"), ("min", r"\d{2}|\d"), ("d", r"\d{1,2}"), ("half", &any_of(&words.half)), ("mon", &any_of(&months))]
            {
                pattern = pattern.replace(&regex::escape(&format!("{{{name}}}")), &format!("(?P<{name}{n}>{group})"));
            }
            format!(r"(?:^|[^\d]){pattern}")
        })
        .collect();
    (!alts.is_empty()).then(|| Regex::new(&format!("(?:{})", alts.join("|"))).ok()).flatten()
}

/// One language's words and the patterns made of them, read once.
struct Lang {
    words: Words,
    month_day: Option<Regex>,
    clock: Option<Regex>,
    /// "6pm", "6:30 a.m.": a number right before an AM (false) or PM (true) word written in ASCII.
    marked: Vec<(Regex, bool)>,
}

static LANGS: LazyLock<Vec<Lang>> = LazyLock::new(|| {
    LANGUAGES
        .iter()
        .map(|language| {
            let words = Words::of(language);
            let marked = [(&words.am, false), (&words.pm, true)]
                .into_iter()
                .filter_map(|(marks, pm)| {
                    let ascii: Vec<String> = marks.iter().filter(|w| w.is_ascii()).cloned().collect();
                    let pattern = format!(r"(?:^|[^\d])(\d{{1,2}})(?::(\d{{2}}))?\s*(?:{})(?:[^a-z]|$)", any_of(&ascii));
                    (!ascii.is_empty()).then(|| Regex::new(&pattern).ok().map(|r| (r, pm))).flatten()
                })
                .collect();
            Lang { month_day: template(&words.month_day, &words), clock: template(&words.clock, &words), marked, words }
        })
        .collect()
});

fn group<'t>(caps: &regex::Captures<'t>, name: &str) -> Option<&'t str> {
    (0..8).find_map(|n| caps.name(&format!("{name}{n}")).map(|m| m.as_str()))
}

#[derive(Default)]
struct Found {
    date: Option<NaiveDate>,
    weekday: Option<u32>,
    offset: Option<u64>,
    hour: Option<u32>,
    minute: u32,
    am: bool,
    pm: bool,
    /// Written as a 24-hour clock (`08:15`).
    full_clock: bool,
    part: Option<usize>,
    /// MC-446: the next week was named: sure (`다음 주`, `next week`) or maybe (a bare `next`), then asked.
    next_week: Option<bool>,
}

fn month_of(words: &Words, name: &str) -> Option<u32> {
    words.months.iter().position(|alts| alts.iter().any(|a| a == name)).map(|i| i as u32 + 1)
}

/// What `text` says of a time, read against `now` (this computer's wall clock) in every language the app has.
pub fn read_when(text: &str, now: NaiveDateTime) -> Said {
    let text = text.trim().to_lowercase();
    if text.is_empty() {
        return Said::Unknown;
    }
    let mut found = Found::default();
    let year_month_day = Regex::new(r"(\d{4})[-./](\d{1,2})[-./](\d{1,2})").ok();
    let month_slash_day = Regex::new(r"(?:^|[^\d/])(\d{1,2})/(\d{1,2})(?:[^\d/]|$)").ok();
    let colon = Regex::new(r"(?:^|[^\d])(\d{1,2}):(\d{2})(?:[^\d]|$)").ok();
    if let Some(caps) = year_month_day.and_then(|r| r.captures(&text)) {
        let n = |i: usize| caps.get(i).and_then(|m| m.as_str().parse::<u32>().ok());
        found.date = NaiveDate::from_ymd_opt(n(1).unwrap_or(0) as i32, n(2).unwrap_or(0), n(3).unwrap_or(0));
    } else if let Some(caps) = month_slash_day.and_then(|r| r.captures(&text)) {
        let n = |i: usize| caps.get(i).and_then(|m| m.as_str().parse::<u32>().ok());
        found.date = this_or_next_year(now.date(), n(1).unwrap_or(0), n(2).unwrap_or(0));
    }
    if let Some(caps) = colon.and_then(|r| r.captures(&text)) {
        found.hour = caps.get(1).and_then(|m| m.as_str().parse().ok());
        found.minute = caps.get(2).and_then(|m| m.as_str().parse().ok()).unwrap_or(0);
        found.full_clock = caps.get(1).is_some_and(|m| m.as_str().len() == 2);
    }
    for language in LANGS.iter() {
        let words = &language.words;
        if found.date.is_none()
            && let Some(caps) = language.month_day.as_ref().and_then(|r| r.captures(&text))
        {
            let month = group(&caps, "mon").and_then(|m| month_of(words, m));
            let day = group(&caps, "d").and_then(|d| d.parse().ok());
            if let (Some(month), Some(day)) = (month, day) {
                found.date = this_or_next_year(now.date(), month, day);
            }
        }
        if found.hour.is_none()
            && let Some(caps) = language.clock.as_ref().and_then(|r| r.captures(&text))
        {
            found.hour = group(&caps, "h").and_then(|h| h.parse().ok());
            found.minute = match (group(&caps, "min"), group(&caps, "half")) {
                (Some(min), _) => min.parse().unwrap_or(0),
                (None, Some(_)) => 30,
                _ => 0,
            };
        }
        // "6pm", "6:30 p.m.": a number right before an AM or PM word.
        if found.hour.is_none() {
            for (marked, pm) in &language.marked {
                if let Some(caps) = marked.captures(&text) {
                    found.hour = caps.get(1).and_then(|m| m.as_str().parse().ok());
                    found.minute = caps.get(2).and_then(|m| m.as_str().parse().ok()).unwrap_or(0);
                    found.am |= !pm;
                    found.pm |= *pm;
                }
            }
        }
        found.am |= words.am.iter().any(|w| holds(&text, w));
        found.pm |= words.pm.iter().any(|w| holds(&text, w));
        if found.weekday.is_none() {
            found.weekday = words.weekdays.iter().position(|alts| alts.iter().any(|w| holds(&text, w))).map(|i| i as u32);
        }
        if found.offset.is_none() {
            // The longest first: "day after tomorrow" before "tomorrow".
            found.offset = (0..words.days.len()).rev().find(|i| words.days[*i].iter().any(|w| holds(&text, w))).map(|i| i as u64);
        }
        if found.part.is_none() {
            found.part = words.parts.iter().position(|alts| alts.iter().any(|w| holds(&text, w)));
        }
        if found.next_week != Some(true) {
            if words.next_week.iter().any(|w| holds(&text, w)) {
                found.next_week = Some(true);
            } else if found.next_week.is_none() && words.next_asked.iter().any(|w| holds(&text, w)) {
                found.next_week = Some(false);
            }
        }
    }
    resolve(&found, now)
}

fn this_or_next_year(today: NaiveDate, month: u32, day: u32) -> Option<NaiveDate> {
    let this = NaiveDate::from_ymd_opt(today.year(), month, day)?;
    if this >= today { Some(this) } else { NaiveDate::from_ymd_opt(today.year() + 1, month, day) }
}

/// The hour each part of the day stands for (morning, noon, afternoon, evening, night), and whether it is after noon.
const PART_HOURS: [(u32, bool); 5] = [(9, false), (12, false), (15, true), (18, true), (21, true)];

fn resolve(found: &Found, now: NaiveDateTime) -> Said {
    let today = now.date();
    let part = found.part.and_then(|p| PART_HOURS.get(p).copied());
    let pm = found.pm || part.is_some_and(|(_, after_noon)| after_noon);
    let (time, clear_time) = match found.hour {
        Some(hour) if hour <= 23 && found.minute <= 59 => {
            let (hour, sure) = match hour {
                // MC-446: 오전 12시 / 12 a.m. is midnight, never noon; people say it both ways, so it is proposed for confirming.
                12 if found.am && !found.pm => (0, false),
                0 | 12..=23 => (hour, true),
                h if pm => (h + 12, true),
                h if found.am || found.full_clock => (h, true),
                // "6시" alone: most likely the evening; asked.
                h if h <= 7 => (h + 12, false),
                h => (h, false),
            };
            (NaiveTime::from_hms_opt(hour, found.minute, 0), sure)
        }
        Some(_) => return Said::Unknown,
        None => (part.and_then(|(hour, _)| NaiveTime::from_hms_opt(hour, 0, 0)), false),
    };
    let named_day = found.date.or_else(|| found.offset.and_then(|n| today.checked_add_days(Days::new(n))));
    // MC-446: the next week (Monday to Sunday after this one): its weekday, or its end when no day is named.
    let next_monday = today - Duration::days(today.weekday().num_days_from_monday() as i64) + Duration::days(7);
    let next_week_day =
        found.next_week.filter(|_| named_day.is_none()).map(|_| next_monday + Duration::days(found.weekday.unwrap_or(6) as i64));
    let date = named_day.or(next_week_day).or_else(|| {
        found.weekday.map(|target| {
            let ahead = (7 + target as i64 - today.weekday().num_days_from_monday() as i64) % 7;
            let day = today + Duration::days(ahead);
            let late = time.is_some_and(|t| day.and_time(t) <= now);
            if late { day + Duration::days(7) } else { day }
        })
    });
    if date.is_none() && time.is_none() {
        return Said::Unknown;
    }
    let time_or_end = time.unwrap_or_else(|| NaiveTime::from_hms_opt(23, 59, 0).unwrap_or(NaiveTime::MIN));
    let mut at = date.unwrap_or(today).and_time(time_or_end);
    if date.is_none() && at <= now {
        at += Duration::days(1);
    }
    if at <= now {
        return Said::Unknown;
    }
    // A next week said only maybe (a bare "next"), or named without its day, is proposed for confirming.
    let next_sure = next_week_day.is_none() || (found.next_week == Some(true) && found.weekday.is_some());
    if date.is_some() && found.hour.is_some() && clear_time && next_sure { Said::Exact(at) } else { Said::Vague(at) }
}

/// A local minute as the deadline the policy keeps (`2026-12-18 18:00`, wait.rs).
pub fn minute_text(at: NaiveDateTime) -> String {
    at.format("%Y-%m-%d %H:%M").to_string()
}

/// A deadline as kept (`2026-12-18 18:00`, a day, or RFC 3339) as this computer's wall time.
pub fn wall_of(text: &str, zone: &dyn Zone) -> Option<NaiveDateTime> {
    wait::deadline(text, zone).map(|at| zone.wall(at))
}

/// The wall time `at` in words: "12월 18일 금요일 오후 6시".
pub fn when_words(l: &Locale, at: NaiveDateTime) -> String {
    let names = l.get("botOnce.weekdayNames");
    let weekday = names.split(',').nth(at.weekday().num_days_from_monday() as usize).unwrap_or_default().trim().to_string();
    let (hour, minute) = (at.hour(), at.minute());
    let minute_words = match minute {
        0 => String::new(),
        m if l.language() == "en" => l.get_with("botOnce.clock.minute", &[("minute", &format!("{m:02}"))]),
        m => l.get_with("botOnce.clock.minute", &[("minute", &m.to_string())]),
    };
    let twelve = match hour % 12 {
        0 => 12,
        h => h,
    };
    let key = if hour < 12 { "botOnce.clock.am" } else { "botOnce.clock.pm" };
    let clock = l.get_with(key, &[("hour", &twelve.to_string()), ("minute", &minute_words)]);
    l.get_with(
        "botOnce.when",
        &[("month", &at.month().to_string()), ("day", &at.day().to_string()), ("weekday", &weekday), ("clock", &clock)],
    )
}

// ── the draft ──────────────────────────────────────────────────────────────────────────────────────────────────────────────

/// Something the draft cannot start without: asked on its card, and only these.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Gap {
    /// No address, or one that cannot be read.
    Url,
    /// No words to look for, and the person did not say any new post will do.
    Condition,
    /// No time it ends.
    Until,
    /// A time said vaguely: `proposed` (a local minute) to confirm, with the words as said.
    #[serde(rename_all = "camelCase")]
    ConfirmUntil { proposed: String, said: Option<String> },
}

/// Whether a look at the page found what a request needs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Look {
    /// A list of `items` (feed items or text lines): new ones can be told apart.
    Items { items: usize, feed: bool },
    /// It asks for a sign-in.
    Login,
    /// Nothing that lists posts (an empty page or one drawn by script).
    NoItems,
    /// It did not open (the reason, short).
    Failed { reason: String },
}

impl Look {
    /// Whether the request cannot work on this address at all.
    pub fn blocks(&self) -> bool {
        matches!(self, Look::Login | Look::NoItems)
    }
}

/// The fewest distinct lines a page shows for its new ones to be told apart.
pub const MIN_ITEMS: usize = 2;

/// What a fetched page (`status` its HTTP status; `parsed` its body as the watch reads it, `raw` the body) says of a request on it.
pub fn assess(status: u16, raw: &str, parsed: &ParsedWebResponse) -> Look {
    if matches!(status, 401 | 403 | 407) {
        return Look::Login;
    }
    if web_watch::asks_to_sign_in(raw, parsed) {
        return Look::Login;
    }
    match parsed {
        ParsedWebResponse::Feed(feed) if !feed.items.is_empty() => Look::Items { items: feed.items.len(), feed: true },
        ParsedWebResponse::Feed(_) => Look::NoItems,
        ParsedWebResponse::Page(page) => {
            let lines = page.text.lines().filter(|l| !l.trim().is_empty()).collect::<std::collections::HashSet<_>>().len();
            if lines < MIN_ITEMS { Look::NoItems } else { Look::Items { items: lines, feed: false } }
        }
    }
}

/// What the screen shows and the registered trigger must say alike: the address, the words, the end, once, the chat, the pace, the
/// part of the page read (its selector and how it is read) and what the bot is asked when it finds one (MC-446).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnceTerms {
    pub url: String,
    pub keywords: Vec<String>,
    /// A local minute (`2026-12-18 18:00`).
    pub until: String,
    pub max_runs: u32,
    /// The chat it tells: `@handle`.
    pub chat: String,
    pub every_minutes: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selector: Option<String>,
    /// How the page is read (a feed, a page, or told by what comes back).
    #[serde(default)]
    pub mode: WebMode,
    /// What the bot is asked when one is found.
    #[serde(default)]
    pub prompt: String,
}

/// The most characters of the request a card shows.
pub const MAX_PROMPT_FACT_CHARS: usize = 300;

impl OnceTerms {
    /// The terms a registered trigger carries; None when it is no one-time web watch.
    pub fn of(trigger: &TriggerSpec) -> Option<OnceTerms> {
        let TriggerSource::Web { url, mode, every_minutes, selector, keywords } = &trigger.on else { return None };
        Some(OnceTerms {
            url: url.clone(),
            keywords: keywords.clone(),
            until: trigger.policy.until.clone()?,
            max_runs: trigger.policy.max_runs?,
            chat: trigger.action.pane.clone()?,
            every_minutes: *every_minutes,
            selector: selector.clone(),
            mode: *mode,
            prompt: trigger.action.prompt.clone(),
        })
    }

    /// Where it looks, in words: the address's host and path.
    pub fn place(&self) -> String {
        place_of(&self.url)
    }

    /// What it looks for, in words.
    pub fn what(&self, l: &Locale) -> String {
        if self.keywords.is_empty() {
            l.get("botOnce.what.any")
        } else {
            l.get_with("botOnce.what.keywords", &[("keywords", &self.keywords.join(", "))])
        }
    }

    /// The one sentence the card leads with.
    pub fn summary(&self, l: &Locale) -> String {
        let (place, what) = (self.place(), self.what(l));
        match NaiveDateTime::parse_from_str(&self.until, "%Y-%m-%d %H:%M") {
            Ok(at) => l.get_with("botOnce.summary", &[("until", &when_words(l, at)), ("place", &place), ("what", &what)]),
            Err(_) => l.get_with("botOnce.summary.noUntil", &[("place", &place), ("what", &what)]),
        }
    }

    /// The card's facts: the end in words, the pace, the computer, what it reads and where it tells.
    pub fn facts(&self, l: &Locale, computer: &str) -> Vec<String> {
        let mut facts = vec![];
        if let Ok(at) = NaiveDateTime::parse_from_str(&self.until, "%Y-%m-%d %H:%M") {
            facts.push(l.get_with("botOnce.fact.until", &[("when", &when_words(l, at))]));
        }
        facts.push(if self.every_minutes.is_multiple_of(60) {
            l.get_with("botOnce.fact.everyHours", &[("hours", &(self.every_minutes / 60).to_string())])
        } else {
            l.get_with("botOnce.fact.every", &[("minutes", &self.every_minutes.to_string())])
        });
        facts.push(l.get_with("botOnce.fact.computer", &[("computer", computer)]));
        facts.push(l.get_with("botOnce.fact.scope", &[("url", &self.url)]));
        // MC-446: the part of the page it reads and how, as it is registered.
        if let Some(selector) = self.selector.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            facts.push(l.get_with("botOnce.fact.selector", &[("selector", selector)]));
        }
        if self.mode == WebMode::Feed {
            facts.push(l.get("botOnce.fact.feed"));
        }
        facts.push(l.get_with("botOnce.fact.chat", &[("handle", self.chat.trim_start_matches('@'))]));
        // MC-446: what the bot is asked when it finds one, as it is registered.
        if !self.prompt.trim().is_empty() {
            let prompt: String = self.prompt.trim().chars().take(MAX_PROMPT_FACT_CHARS).collect();
            let more = if self.prompt.trim().chars().count() > MAX_PROMPT_FACT_CHARS { "…" } else { "" };
            facts.push(l.get_with("botOnce.fact.prompt", &[("prompt", &format!("{prompt}{more}"))]));
        }
        facts
    }
}

/// An address as a short place: `swim.example.com/notice`.
pub fn place_of(url: &str) -> String {
    match url::Url::parse(url.trim()) {
        Ok(parsed) => {
            let host = parsed.host_str().unwrap_or_default().trim_start_matches("www.").to_string();
            let path = parsed.path().trim_end_matches('/');
            let place = format!("{host}{path}");
            if place.chars().count() > 60 { format!("{}…", place.chars().take(59).collect::<String>()) } else { place }
        }
        Err(_) => url.trim().to_string(),
    }
}

/// The person's answers to a draft's gaps, from its card.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Answers {
    #[serde(default)]
    pub url: Option<String>,
    /// A local minute or an RFC 3339 time (`2026-12-18 18:00`, `2026-12-18T18:00`).
    #[serde(default)]
    pub until: Option<String>,
    /// The proposed end confirmed as it is.
    #[serde(default)]
    pub confirm_until: bool,
    #[serde(default)]
    pub keywords: Option<Vec<String>>,
    #[serde(default)]
    pub any_new: bool,
}

/// A one-time request before the person starts it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnceDraft {
    pub id: String,
    pub handle: String,
    /// The bot's pane: the chat it was asked in and tells.
    pub pane: String,
    /// The question's entry in that chat, and its words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<String>,
    #[serde(default)]
    pub question: String,
    /// The trigger's name (`once-<id>`).
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub mode: WebMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selector: Option<String>,
    pub keywords: Vec<String>,
    /// Any new post will do (no words to look for).
    #[serde(default)]
    pub any_new: bool,
    /// The end as a local minute, and the words it was said in; `until_sure` once it needs no confirming.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until_said: Option<String>,
    #[serde(default)]
    pub until_sure: bool,
    pub every_minutes: u32,
    #[serde(default)]
    pub prompt: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look: Option<Look>,
    /// MC-446: what the look before it started saw, the watch's starting point (all of it old); None until a look that read the page.
    #[serde(skip)]
    pub baseline: Option<web_watch::WebWatchState>,
}

/// Whether `trigger` (of an `update_bot` spec) asks for a one-time web watch: a web source started at most once, that asks its bot
/// and nothing more. MC-446: a trigger with more than the card can say (conditions on its events, another action, what that takes,
/// any other policy, steps) is no one-time request: turned into one it would lose them and run on wider terms than asked, so it goes
/// to the approval sheet as it is, where all of it shows.
pub fn is_once(trigger: &BotTrigger) -> bool {
    matches!(trigger.on, TriggerSource::Web { .. })
        && trigger.policy.max_runs == Some(1)
        && trigger.policy == Policy { max_runs: Some(1), until: trigger.policy.until.clone(), ..Policy::default() }
        && trigger.conditions.is_empty()
        && trigger.kind == ActionKind::Ask
        && trigger.with.is_empty()
        && trigger.steps.is_empty()
}

impl OnceDraft {
    /// The draft of `trigger` the bot `handle` proposed in its `pane`, after the person's `question` (its entry `entry`); `now` the
    /// wall clock. The end is the trigger's `until` when it is a time, else what its words or the question say; it is confirmed
    /// whenever the person's own words for it were vague.
    #[allow(clippy::too_many_arguments)]
    pub fn from_trigger(
        id: &str,
        handle: &str,
        pane: &str,
        entry: Option<String>,
        question: &str,
        trigger: &BotTrigger,
        now: NaiveDateTime,
        zone: &dyn Zone,
    ) -> OnceDraft {
        let (url, mode, every_minutes, selector, keywords) = match &trigger.on {
            TriggerSource::Web { url, mode, every_minutes, selector, keywords } => {
                (url.trim().to_string(), *mode, *every_minutes, selector.clone(), keywords.clone())
            }
            _ => (String::new(), WebMode::Auto, web_watch::DEFAULT_WEB_MINUTES, None, vec![]),
        };
        let keywords: Vec<String> = keywords.into_iter().map(|k| k.trim().to_string()).filter(|k| !k.is_empty()).collect();
        let asked = read_when(question, now);
        let said = trigger.policy.until.as_deref().map(str::trim).filter(|u| !u.is_empty());
        let machine = said.and_then(|u| wait::deadline(u, zone)).map(|at| zone.wall(at));
        let (until, until_said, until_sure) = match (machine, said.map(|u| read_when(u, now))) {
            // A time the bot wrote out: as sure as the person's own words were.
            (Some(at), _) if at > now => (Some(at), None, !matches!(asked, Said::Vague(_))),
            (_, Some(Said::Exact(at))) => (Some(at), None, true),
            (_, Some(Said::Vague(at))) => (Some(at), said.map(str::to_string), false),
            _ => match asked {
                Said::Exact(at) => (Some(at), None, true),
                Said::Vague(at) => (Some(at), None, false),
                Said::Unknown => (None, None, false),
            },
        };
        OnceDraft {
            id: id.to_string(),
            handle: handle.to_string(),
            pane: pane.to_string(),
            entry,
            question: question.chars().take(MAX_QUESTION_CHARS).collect(),
            name: format!("once-{}", id.chars().take(8).collect::<String>()),
            url,
            mode,
            selector,
            any_new: false,
            keywords,
            until: until.map(minute_text),
            until_said,
            until_sure,
            every_minutes: every_minutes.clamp(web_watch::MIN_WEB_MINUTES, web_watch::MAX_WEB_MINUTES),
            prompt: trigger.prompt.trim().to_string(),
            look: None,
            baseline: None,
        }
    }

    /// MC-446: an end that went by while the card was open (kept from before, never re-asked) is dropped, so the card asks for a new
    /// one and nothing registers past it. Whether it was.
    pub fn drop_past_end(&mut self, now: NaiveDateTime, zone: &dyn Zone) -> bool {
        let past = self.until.as_deref().is_some_and(|until| wall_of(until, zone).is_none_or(|at| at <= now));
        if past {
            self.until = None;
            self.until_sure = false;
        }
        past
    }

    /// What it still needs from the person, and only that.
    pub fn gaps(&self) -> Vec<Gap> {
        let mut gaps = vec![];
        if web_watch::validate_url(&self.url).is_err() {
            gaps.push(Gap::Url);
        }
        if self.keywords.is_empty() && !self.any_new {
            gaps.push(Gap::Condition);
        }
        match (&self.until, self.until_sure) {
            (None, _) => gaps.push(Gap::Until),
            (Some(proposed), false) => gaps.push(Gap::ConfirmUntil { proposed: proposed.clone(), said: self.until_said.clone() }),
            _ => {}
        }
        gaps
    }

    /// The person's answers taken in; an answer that is no time or no address is refused with why.
    /// MC-446: every answer is checked before any is taken, so one refused (a time that is not ahead) leaves the draft as it was: never
    /// a new address kept without the look that goes with it.
    pub fn answer(&mut self, answers: &Answers, now: NaiveDateTime, zone: &dyn Zone) -> Result<(), String> {
        let url = answers.url.as_deref().map(str::trim).filter(|u| !u.is_empty());
        if let Some(url) = url {
            web_watch::validate_url(url)?;
        }
        let until = match answers.until.as_deref().map(str::trim).filter(|u| !u.is_empty()) {
            Some(until) => Some(wall_of(until, zone).filter(|at| *at > now).ok_or_else(|| format!("'{until}' is no time ahead"))?),
            None => None,
        };
        if let Some(url) = url.filter(|url| *url != self.url) {
            self.url = url.to_string();
            self.look = None;
            self.baseline = None;
        }
        if let Some(at) = until {
            self.until = Some(minute_text(at));
            self.until_sure = true;
        } else if answers.confirm_until && self.until.is_some() {
            self.until_sure = true;
        }
        // MC-446: 새 글이면 모두, chosen where the request had no words, is the condition: words sent with it are not. Never where
        // the request already had words (that would widen it beyond what the person asked).
        if answers.any_new && self.keywords.is_empty() {
            self.any_new = true;
        } else if let Some(words) = &answers.keywords {
            let words: Vec<String> = words.iter().map(|w| w.trim().to_string()).filter(|w| !w.is_empty()).collect();
            if !words.is_empty() {
                self.keywords = words;
            }
        }
        Ok(())
    }

    /// The terms it registers (and the screen shows).
    pub fn terms(&self) -> OnceTerms {
        OnceTerms {
            url: self.url.clone(),
            keywords: self.keywords.clone(),
            until: self.until.clone().unwrap_or_default(),
            max_runs: 1,
            chat: format!("@{}", self.handle),
            every_minutes: self.every_minutes,
            selector: self.selector.clone(),
            mode: self.mode,
            prompt: self.prompt.clone(),
        }
    }

    /// The trigger an `update_bot` with `addJobs` adds: the web watch, started once, until its end, asking `fallback_prompt` when the
    /// bot gave no request of its own.
    pub fn trigger(&self, fallback_prompt: &str) -> BotTrigger {
        let prompt = if self.prompt.is_empty() { fallback_prompt.to_string() } else { self.prompt.clone() };
        BotTrigger {
            name: Some(self.name.clone()),
            on: TriggerSource::Web {
                url: self.url.clone(),
                mode: self.mode,
                every_minutes: self.every_minutes,
                selector: self.selector.clone(),
                keywords: self.keywords.clone(),
            },
            conditions: vec![],
            prompt,
            kind: ActionKind::Ask,
            with: With::default(),
            policy: Policy { max_runs: Some(1), until: self.until.clone(), ..Policy::default() },
            steps: vec![],
        }
    }
}

// ── the waiting request ────────────────────────────────────────────────────────────────────────────────────────────────────

/// Where the one result went.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Delivered {
    /// The chat it was asked in.
    Chat,
    /// The bot's report box: that chat was gone.
    Reports,
}

/// The one result of a request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnceResult {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Where it came from (`web:swim.example.com`).
    pub source: String,
    /// RFC 3339.
    pub at: String,
    /// The item's fingerprint: the same notice again is the same result.
    pub hash: String,
    pub to: Delivered,
}

/// How a request stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OnceStatus {
    Watching,
    /// What it waited for came.
    Met,
    /// The person cancelled it (or its trigger is gone).
    Cancelled,
    /// Its end passed before it came.
    Expired,
    /// Still on, but its last look failed.
    Unreachable,
    /// MC-447: its watch is off for now (its trigger turned off, its bot asleep, or 모두 멈춤): it looks at nothing until it is on again.
    Paused,
}

impl OnceStatus {
    pub fn ended(self) -> bool {
        matches!(self, OnceStatus::Met | OnceStatus::Cancelled | OnceStatus::Expired)
    }
}

/// What came of an item that reached a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrival {
    /// Its one result: the run tells it in the chat it was asked in.
    ToChat,
    /// Its one result, kept in the report box: the chat is gone (never another chat or bot).
    ToReports,
    /// The same result again: nothing more.
    Duplicate,
    /// It has ended (cancelled, found something else, past its end): nothing.
    Closed,
}

/// A request registered: its trigger's key, where it was asked, its terms, its looks and its end.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnceRecord {
    pub id: String,
    pub key: String,
    pub handle: String,
    pub pane: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<String>,
    #[serde(default)]
    pub question: String,
    pub terms: OnceTerms,
    /// RFC 3339.
    pub asked_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_check: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_check: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancelled_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<OnceResult>,
}

fn parse_at(text: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(text).ok().map(|at| at.with_timezone(&Utc))
}

impl OnceRecord {
    /// The request `draft` became once its trigger `key` was registered at `now`.
    pub fn of(draft: &OnceDraft, key: &str, now: DateTime<Utc>) -> OnceRecord {
        OnceRecord {
            id: draft.id.clone(),
            key: key.to_string(),
            handle: draft.handle.clone(),
            pane: draft.pane.clone(),
            entry: draft.entry.clone(),
            question: draft.question.clone(),
            terms: draft.terms(),
            asked_at: now.to_rfc3339(),
            last_check: None,
            next_check: None,
            cancelled_at: None,
            result: None,
        }
    }

    /// Its end as an instant.
    pub fn deadline(&self, zone: &dyn Zone) -> Option<DateTime<Utc>> {
        wait::deadline(&self.terms.until, zone)
    }

    /// How it stands at `now`: `registered` whether its trigger is still listed, `on` whether its watch looks now (MC-447: not turned
    /// off, its bot awake, no 모두 멈춤), `problem` whether its last look failed.
    pub fn status(&self, registered: bool, on: bool, problem: bool, now: DateTime<Utc>, zone: &dyn Zone) -> OnceStatus {
        if self.cancelled_at.is_some() {
            OnceStatus::Cancelled
        } else if self.result.is_some() {
            OnceStatus::Met
        } else if self.deadline(zone).is_some_and(|end| now >= end) {
            OnceStatus::Expired
        } else if !registered {
            OnceStatus::Cancelled
        } else if !on {
            OnceStatus::Paused
        } else if problem {
            OnceStatus::Unreachable
        } else {
            OnceStatus::Watching
        }
    }

    /// A look begins at `now`; the next is `every_minutes` on.
    pub fn looked(&mut self, now: DateTime<Utc>, every_minutes: u32) {
        self.last_check = Some(now.to_rfc3339());
        self.next_check = Some((now + Duration::minutes(i64::from(every_minutes))).to_rfc3339());
    }

    /// An item (`hash` its fingerprint) that passed its words reached it at `now`; `chat_alive` whether the chat it was asked in is
    /// still there as the same bot's. The first one is its result; the same one again, or any once it ended, is nothing more.
    #[allow(clippy::too_many_arguments)]
    pub fn arrive(
        &mut self,
        hash: &str,
        title: &str,
        url: Option<&str>,
        source: &str,
        now: DateTime<Utc>,
        chat_alive: bool,
        zone: &dyn Zone,
    ) -> Arrival {
        if let Some(result) = &self.result {
            return if result.hash == hash { Arrival::Duplicate } else { Arrival::Closed };
        }
        if self.cancelled_at.is_some() || self.deadline(zone).is_some_and(|end| now >= end) {
            return Arrival::Closed;
        }
        let to = if chat_alive { Delivered::Chat } else { Delivered::Reports };
        self.result = Some(OnceResult {
            title: title.chars().take(300).collect(),
            url: url.map(str::to_string).filter(|u| u.starts_with("https://") || u.starts_with("http://")),
            source: source.to_string(),
            at: now.to_rfc3339(),
            hash: hash.to_string(),
            to,
        });
        if chat_alive { Arrival::ToChat } else { Arrival::ToReports }
    }

    /// MC-447: the run that was to tell the result `hash` in its chat came to nothing (refused by its policy, over a budget, declined
    /// by the person): the result goes to the bot's report box instead, so it is still told once and never lost or held as told.
    /// Whether it was that result, still meant for the chat.
    pub fn told_elsewhere(&mut self, hash: &str) -> bool {
        match &mut self.result {
            Some(result) if result.hash == hash && result.to == Delivered::Chat => {
                result.to = Delivered::Reports;
                true
            }
            _ => false,
        }
    }

    /// Whether it still waits: no result, not cancelled, its end not passed.
    pub fn waiting(&self, now: DateTime<Utc>, zone: &dyn Zone) -> bool {
        self.ended_at(now, zone).is_none()
    }

    /// When it ended, for keeping it a while: its result's time, its cancel's, else its end once passed.
    fn ended_at(&self, now: DateTime<Utc>, zone: &dyn Zone) -> Option<DateTime<Utc>> {
        self.cancelled_at
            .as_deref()
            .and_then(parse_at)
            .or_else(|| self.result.as_ref().and_then(|r| parse_at(&r.at)))
            .or_else(|| self.deadline(zone).filter(|end| now >= *end))
    }
}

/// Drops the requests that ended more than [`KEEP_ENDED_DAYS`] ago, then the oldest past [`MAX_RECORDS`].
pub fn prune(records: &mut HashMap<String, OnceRecord>, now: DateTime<Utc>, zone: &dyn Zone) {
    records.retain(|_, r| r.ended_at(now, zone).is_none_or(|end| now - end < Duration::days(KEEP_ENDED_DAYS)));
    if records.len() > MAX_RECORDS {
        let mut by_age: Vec<(String, String)> = records.iter().map(|(k, r)| (r.asked_at.clone(), k.clone())).collect();
        by_age.sort();
        for (_, key) in by_age.into_iter().take(records.len() - MAX_RECORDS) {
            records.remove(&key);
        }
    }
}

#[cfg(test)]
mod tests {
    use chrono::MappedLocalTime;

    use super::*;
    use crate::bot_spec::BotSpec;

    /// Nine hours ahead of UTC, all year.
    struct Seoul;
    impl Zone for Seoul {
        fn resolve(&self, wall: NaiveDateTime) -> MappedLocalTime<DateTime<Utc>> {
            MappedLocalTime::Single((wall - Duration::hours(9)).and_utc())
        }
        fn wall(&self, at: DateTime<Utc>) -> NaiveDateTime {
            at.naive_utc() + Duration::hours(9)
        }
    }

    fn wall(text: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").unwrap()
    }

    /// Thursday 2026-12-17, 10:00.
    fn now() -> NaiveDateTime {
        wall("2026-12-17 10:00")
    }

    fn utc(text: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(text).unwrap().with_timezone(&Utc)
    }

    #[test]
    fn a_time_said_exactly_needs_no_asking() {
        for (said, at) in [
            ("12월 18일 오후 6시까지", "2026-12-18 18:00"),
            ("12월 18일 금요일 오후 6시 30분", "2026-12-18 18:30"),
            ("12월 18일 저녁 7시 반", "2026-12-18 19:30"),
            ("금요일 18:00까지", "2026-12-18 18:00"),
            ("내일 오전 9시", "2026-12-18 09:00"),
            ("until Friday 6pm", "2026-12-18 18:00"),
            ("by Dec 18, 6:30 pm", "2026-12-18 18:30"),
            ("2026-12-20 08:15", "2026-12-20 08:15"),
            ("12月18日午後6時まで", "2026-12-18 18:00"),
            ("明天下午3点", "2026-12-18 15:00"),
        ] {
            assert_eq!(read_when(said, now()), Said::Exact(wall(at)), "{said}");
        }
    }

    #[test]
    fn a_vague_time_is_proposed_for_confirming_and_no_time_is_unknown() {
        for (said, at) in [
            ("금요일 저녁", "2026-12-18 18:00"),
            ("금요일까지", "2026-12-18 23:59"),
            ("내일", "2026-12-18 23:59"),
            ("오늘 밤", "2026-12-17 21:00"),
            ("오후 6시", "2026-12-17 18:00"),
            ("12월 18일 6시", "2026-12-18 18:00"),
            ("friday evening", "2026-12-18 18:00"),
            ("tomorrow", "2026-12-18 23:59"),
            ("今週の金曜日の夜", "2026-12-18 21:00"),
            ("周五晚上", "2026-12-18 18:00"),
            ("목요일 아침", "2026-12-24 09:00"),
        ] {
            assert_eq!(read_when(said, now()), Said::Vague(wall(at)), "{said}");
        }
        for said in ["", "새 글이 올라오면 알려줘", "오늘 아침", "a saturated market", "25시"] {
            assert_eq!(read_when(said, now()), Said::Unknown, "{said}");
        }
    }

    /// MC-446: an end kept on the card that went by while it was open is dropped and asked for again, never registered.
    #[test]
    fn an_end_that_went_by_while_the_card_was_open_is_asked_again() {
        let mut draft = OnceDraft::from_trigger("a", "kong", "p1", None, "12월 18일 오후 6시까지", &trigger(POOL), now(), &Seoul);
        assert_eq!(draft.until.as_deref(), Some("2026-12-18 18:00"));
        assert!(!draft.drop_past_end(now(), &Seoul), "still ahead");
        assert_eq!(draft.until.as_deref(), Some("2026-12-18 18:00"));
        let later = wall("2026-12-18 18:00");
        assert!(draft.drop_past_end(later, &Seoul));
        assert_eq!(draft.until, None);
        assert!(draft.gaps().contains(&Gap::Until), "the card asks for a new end");
    }

    /// MC-446: "다음 주 금요일" is the next week's Friday, never the nearest one (asked on a Thursday it is eight days ahead, not one);
    /// a bare "next Friday", said both ways, is proposed for confirming; "다음 주까지" is the next week's end, asked.
    #[test]
    fn next_week_s_friday_is_in_the_next_week() {
        // now(): Thursday 2026-12-17.
        for (said, at) in [
            ("다음 주 금요일 오후 6시", "2026-12-25 18:00"),
            ("다음주 금요일 오후 6시까지", "2026-12-25 18:00"),
            ("next week friday 6pm", "2026-12-25 18:00"),
            ("来週の金曜日午後6時", "2026-12-25 18:00"),
            ("下周五下午6点", "2026-12-25 18:00"),
            ("다음 주 월요일 오전 9시", "2026-12-21 09:00"),
        ] {
            assert_eq!(read_when(said, now()), Said::Exact(wall(at)), "{said}");
        }
        assert_eq!(read_when("next friday 6pm", now()), Said::Vague(wall("2026-12-25 18:00")));
        assert_eq!(read_when("다음 주까지", now()), Said::Vague(wall("2026-12-27 23:59")));
        assert_eq!(read_when("금요일 오후 6시", now()), Said::Exact(wall("2026-12-18 18:00")), "this week's still the nearest");
    }

    /// MC-446: 오전 12시 (12 a.m.) is the midnight that starts that day, never its noon, and as people say it both ways it is proposed
    /// for confirming instead of taken as sure; 오후 12시 and 12 p.m. stay noon.
    #[test]
    fn twelve_in_the_morning_is_midnight_proposed_for_confirming() {
        for said in ["내일 오전 12시", "tomorrow 12am", "明日午前12時"] {
            assert_eq!(read_when(said, now()), Said::Vague(wall("2026-12-18 00:00")), "{said}");
        }
        for said in ["내일 오후 12시", "tomorrow 12pm"] {
            assert_eq!(read_when(said, now()), Said::Exact(wall("2026-12-18 12:00")), "{said}");
        }
    }

    #[test]
    fn a_time_is_shown_in_each_language() {
        let at = wall("2026-12-18 18:00");
        assert_eq!(when_words(&Locale::new("ko"), at), "12월 18일 금요일 오후 6시");
        assert_eq!(when_words(&Locale::new("en"), at), "Fri 12/18, 6 PM");
        assert_eq!(when_words(&Locale::new("en"), wall("2026-12-18 00:05")), "Fri 12/18, 12:05 AM");
        assert_eq!(when_words(&Locale::new("ja"), wall("2026-12-18 09:30")), "12月18日(金) 午前9時30分");
        assert_eq!(when_words(&Locale::new("ko"), wall("2026-12-18 09:30")), "12월 18일 금요일 오전 9시 30분");
    }

    fn trigger(json: &str) -> BotTrigger {
        let spec = BotSpec::parse(&format!(r#"{{"name":"kong","addJobs":true,"triggers":[{json}]}}"#)).unwrap();
        spec.triggers[0].clone()
    }

    const POOL: &str = r#"{"on":{"type":"web","url":"https://swim.example.com/notice","keywords":["신청"]},"prompt":"","policy":{"maxRuns":1,"until":"금요일 저녁"}}"#;

    #[test]
    fn a_once_draft_asks_only_what_it_does_not_know() {
        let pool = trigger(POOL);
        assert!(is_once(&pool));
        let draft =
            OnceDraft::from_trigger("abcdef1234", "kong", "p1", None, "수영장 새 신청 글 금요일 저녁까지 알려줘", &pool, now(), &Seoul);
        assert_eq!(draft.name, "once-abcdef12");
        assert_eq!(draft.gaps(), vec![Gap::ConfirmUntil { proposed: "2026-12-18 18:00".into(), said: Some("금요일 저녁".into()) }]);

        // The bot wrote the time out, but the person said it vaguely: still confirmed.
        let written = trigger(&POOL.replace("금요일 저녁", "2026-12-18 18:00"));
        let draft = OnceDraft::from_trigger("a", "kong", "p1", None, "금요일 저녁까지 알려줘", &written, now(), &Seoul);
        assert!(matches!(draft.gaps().as_slice(), [Gap::ConfirmUntil { .. }]));
        // Clear words: nothing to ask.
        let draft = OnceDraft::from_trigger("a", "kong", "p1", None, "12월 18일 오후 6시까지 알려줘", &written, now(), &Seoul);
        assert_eq!(draft.gaps(), vec![]);
        assert_eq!(draft.until.as_deref(), Some("2026-12-18 18:00"));

        // No end, no words, no address: each asked.
        let bare = trigger(r#"{"on":{"type":"web","url":""},"prompt":"","policy":{"maxRuns":1}}"#);
        let mut draft = OnceDraft::from_trigger("a", "kong", "p1", None, "새 글 올라오면 알려줘", &bare, now(), &Seoul);
        assert_eq!(draft.gaps(), vec![Gap::Url, Gap::Condition, Gap::Until]);
        assert!(draft.answer(&Answers { url: Some("http://localhost/x".into()), ..Answers::default() }, now(), &Seoul).is_err());
        assert!(draft.answer(&Answers { until: Some("2026-12-01 10:00".into()), ..Answers::default() }, now(), &Seoul).is_err());
        let answers = Answers {
            url: Some("https://swim.example.com/notice".into()),
            until: Some("2026-12-18T18:00".into()),
            any_new: true,
            ..Answers::default()
        };
        draft.answer(&answers, now(), &Seoul).unwrap();
        assert_eq!(draft.gaps(), vec![]);
        assert!(draft.keywords.is_empty(), "never widened beyond what the person said: any new post was their answer");

        let not_once = trigger(r#"{"on":{"type":"web","url":"https://a.example.com"},"prompt":"x"}"#);
        assert!(!is_once(&not_once));
    }

    #[test]
    fn what_the_card_says_is_what_is_registered() {
        let mut draft = OnceDraft::from_trigger("abcdef1234", "kong", "p1", None, "금요일 저녁", &trigger(POOL), now(), &Seoul);
        draft.answer(&Answers { confirm_until: true, ..Answers::default() }, now(), &Seoul).unwrap();
        assert!(draft.gaps().is_empty());
        // The app decides the request before the card shows (bot_once::propose): the card and the registration say the same one.
        draft.prompt = "새 신청 글을 한 줄로 알려 주세요".into();
        let spec = BotSpec { name: Some("kong".into()), add_jobs: true, triggers: vec![draft.trigger("fallback")], ..BotSpec::default() };
        spec.validate(&["claude"], crate::normalize::permission_modes).unwrap();
        let (_, registered) = spec.jobs("kong");
        let terms = OnceTerms::of(&registered[0]).unwrap();
        assert_eq!(terms, draft.terms());
        assert_eq!(terms.max_runs, 1);
        assert_eq!(terms.chat, "@kong");
        assert_eq!(registered[0].name, "once-abcdef12");
        assert_eq!(registered[0].action.prompt, "새 신청 글을 한 줄로 알려 주세요");
        // MC-446: a registration that asks another thing, or reads the page another way, is not what the card said.
        assert_ne!(OnceTerms { prompt: "something else".into(), ..terms.clone() }, draft.terms());
        assert_ne!(OnceTerms { mode: WebMode::Feed, ..terms.clone() }, draft.terms());
        assert_ne!(OnceTerms { selector: Some("#other".into()), ..terms.clone() }, draft.terms());
        let l = Locale::new("ko");
        let summary = terms.summary(&l);
        assert_eq!(summary, draft.terms().summary(&l));
        assert_eq!(
            summary,
            "12월 18일 금요일 오후 6시까지 swim.example.com/notice에서 ‘신청’ 관련 새 글을 확인해 이 대화에 한 번 알려드릴게요."
        );
        let facts = terms.facts(&l, "Mac");
        assert!(facts.iter().any(|f| f.contains("1시간마다")), "{facts:?}");
        assert!(facts.iter().any(|f| f.contains("새 신청 글을 한 줄로 알려 주세요")), "the request it asks, as registered: {facts:?}");
        assert!(!facts.iter().any(|f| f.contains("botOnce")), "{facts:?}");
        let narrow = OnceTerms { selector: Some("#notices .new".into()), mode: WebMode::Feed, ..terms.clone() };
        let facts = narrow.facts(&l, "Mac");
        assert!(facts.iter().any(|f| f.contains("#notices .new")), "the part it reads: {facts:?}");
        assert_eq!(facts.len(), terms.facts(&l, "Mac").len() + 2, "the selector and the feed each said: {facts:?}");
        assert!(facts.iter().any(|f| f.contains("Mac")) && facts.iter().any(|f| f.contains("@kong")), "{facts:?}");
        for language in LANGUAGES {
            let summary = terms.summary(&Locale::new(language));
            assert!(!summary.contains("botOnce") && summary.contains("swim.example.com"), "{language}: {summary}");
        }
    }

    #[test]
    fn a_look_tells_a_list_from_a_sign_in_or_an_empty_page() {
        let page = |html: &str| web_watch::parse_response(WebMode::Page, None, None, html.as_bytes());
        let list = "<ul><li>Notice 1</li><li>Notice 2</li><li>Notice 3</li></ul>";
        assert_eq!(assess(200, list, &page(list)), Look::Items { items: 3, feed: false });
        let login = "<form><input name=id><input type=\"password\"></form>";
        assert_eq!(assess(200, login, &page(login)), Look::Login);
        assert_eq!(assess(401, "", &page("")), Look::Login);
        let script = "<html><body><div id=app></div><script>render()</script></body></html>";
        assert_eq!(assess(200, script, &page(script)), Look::NoItems);
        assert!(Look::Login.blocks() && Look::NoItems.blocks() && !Look::Failed { reason: "x".into() }.blocks());
    }

    /// MC-446: only lines that were not there at the first look are new, and only they are matched against the words.
    #[test]
    fn only_posts_added_since_the_first_look_count_and_old_words_never_do() {
        use super::web_watch::{WebWatchState, fresh_lines};
        let url = "https://swim.example.com/notice";
        let words = vec!["신청".to_string()];
        let page = |rows: &[&str]| format!("<main><ul>{}</ul></main>", rows.iter().map(|r| format!("<li>{r}</li>")).collect::<String>());
        let mut state = WebWatchState::default();
        let look =
            |state: &mut WebWatchState, rows: &[&str]| state.observe(url, WebMode::Page, Some("main"), &words, None, page(rows).as_bytes());
        // The first look learns what is there, the old sign-up post included.
        assert!(look(&mut state, &["11월 수영 신청 안내", "휴관 안내"]).is_empty());
        // A new post without the words: nothing.
        assert!(look(&mut state, &["주차 안내", "11월 수영 신청 안내", "휴관 안내"]).is_empty());
        // An old line moving or changing around it is no news either.
        assert!(look(&mut state, &["휴관 안내", "11월 수영 신청 안내", "주차 안내"]).is_empty());
        // A line taken away is no news.
        assert!(look(&mut state, &["11월 수영 신청 안내", "주차 안내"]).is_empty());
        // The new sign-up post: one event, its diff the new line alone.
        let events = look(&mut state, &["12월 수영 신청 시작", "11월 수영 신청 안내", "주차 안내"]);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].fields["web.diff"], "12월 수영 신청 시작");
        // Seen again: no second event.
        assert!(look(&mut state, &["12월 수영 신청 시작", "11월 수영 신청 안내", "주차 안내", "x"]).is_empty());

        let mut known = vec![];
        assert_eq!(fresh_lines(&mut known, "a\nb\n  b  \n"), vec!["a", "b"]);
        assert_eq!(fresh_lines(&mut known, "b\nc\na"), vec!["c"]);
        let many: String = (0..2_000).map(|n| format!("line {n}\n")).collect();
        fresh_lines(&mut known, &many);
        assert_eq!(known.len(), web_watch::MAX_PAGE_LINES + 3, "a look reads its first lines; the ones seen before stay");
        for round in 0..10 {
            let page: String = (0..web_watch::MAX_PAGE_LINES).map(|n| format!("round {round} line {n}\n")).collect();
            fresh_lines(&mut known, &page);
        }
        assert_eq!(known.len(), web_watch::MAX_LINE_HASHES, "what is remembered stays bounded");
    }

    /// MC-446: a post that was on the page at the first look, left it for a look and came back is no new post: the one-time request
    /// is not told of it. A truly new one still is.
    #[test]
    fn a_post_that_left_the_page_and_came_back_is_not_new() {
        use super::web_watch::{ExtractedPage, ParsedWebResponse, WebWatchState};
        let page = |lines: &[&str]| ParsedWebResponse::Page(ExtractedPage { title: Some("수영장".into()), text: lines.join("\n") });
        let mut state = WebWatchState::default();
        let words = vec!["신청".to_string()];
        let mut look = |lines: &[&str]| state.apply_parsed("https://swim.example.com/notice", &words, page(lines));
        assert!(look(&["12월 수영 신청 안내", "주차 안내"]).is_empty(), "the first look is the starting point");
        assert!(look(&["주차 안내"]).is_empty(), "taken away for a look");
        assert!(look(&["12월 수영 신청 안내", "주차 안내"]).is_empty(), "back again: seen before, not new");
        let events = look(&["1월 수영 신청 시작", "12월 수영 신청 안내", "주차 안내"]);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].fields["web.diff"], "1월 수영 신청 시작");
    }

    /// MC-446: a feed's items there at the first look are old; a new one is matched on its own title and summary.
    #[test]
    fn a_feed_counts_only_items_after_the_first_look() {
        use super::web_watch::WebWatchState;
        let rss = |items: &[(&str, &str)]| {
            let body: String = items.iter().map(|(id, title)| format!("<item><guid>{id}</guid><title>{title}</title></item>")).collect();
            format!(r#"<?xml version="1.0"?><rss version="2.0"><channel><title>Pool</title>{body}</channel></rss>"#)
        };
        let words = vec!["신청".to_string()];
        let mut state = WebWatchState::default();
        let mut look = |items: &[(&str, &str)]| {
            state.observe("https://swim.example.com/rss", WebMode::Feed, None, &words, None, rss(items).as_bytes())
        };
        assert!(look(&[("1", "11월 신청 안내")]).is_empty());
        assert!(look(&[("2", "휴관"), ("1", "11월 신청 안내")]).is_empty());
        let events = look(&[("3", "12월 신청 시작"), ("2", "휴관"), ("1", "11월 신청 안내")]);
        assert_eq!(events.iter().map(|e| e.title.as_str()).collect::<Vec<_>>(), vec!["12월 신청 시작"]);
    }

    fn record() -> OnceRecord {
        let mut draft =
            OnceDraft::from_trigger("abcdef1234", "kong", "p1", Some("e9".into()), "금요일 저녁", &trigger(POOL), now(), &Seoul);
        draft.answer(&Answers { confirm_until: true, ..Answers::default() }, now(), &Seoul).unwrap();
        OnceRecord::of(&draft, "w:app:t:once-abcdef12", utc("2026-12-17T01:00:00Z"))
    }

    #[test]
    fn a_request_tells_how_it_stands() {
        let r = record();
        let before = utc("2026-12-17T02:00:00Z");
        let after = utc("2026-12-18T09:00:00Z");
        assert_eq!(r.status(true, true, false, before, &Seoul), OnceStatus::Watching);
        assert_eq!(r.status(true, true, true, before, &Seoul), OnceStatus::Unreachable);
        assert_eq!(r.status(false, true, false, before, &Seoul), OnceStatus::Cancelled, "a trigger gone is no longer watching");
        assert_eq!(r.status(true, true, false, after, &Seoul), OnceStatus::Expired);
        let mut cancelled = r.clone();
        cancelled.cancelled_at = Some(before.to_rfc3339());
        assert_eq!(cancelled.status(true, true, false, before, &Seoul), OnceStatus::Cancelled);
        let mut met = r.clone();
        assert_eq!(met.arrive("h1", "Sign-up open", Some("https://swim.example.com/1"), "web:swim", before, true, &Seoul), Arrival::ToChat);
        assert_eq!(met.status(true, true, false, after, &Seoul), OnceStatus::Met);
        assert!(OnceStatus::Met.ended() && !OnceStatus::Unreachable.ended());

        let mut looked = r;
        looked.looked(before, 60);
        assert_eq!(looked.next_check.as_deref(), Some("2026-12-17T03:00:00+00:00"));
    }

    /// MC-446: 새 글이면 모두, chosen with words still sent beside it, is the condition registered: no words. A request that had words
    /// of its own is never widened by it.
    #[test]
    fn any_new_post_chosen_is_what_is_registered_not_the_words_beside_it() {
        let bare = trigger(
            r#"{"on":{"type":"web","url":"https://swim.example.com/notice"},"prompt":"","policy":{"maxRuns":1,"until":"2026-12-18 18:00"}}"#,
        );
        let mut draft = OnceDraft::from_trigger("a", "kong", "p1", None, "12월 18일 오후 6시까지 새 글 알려줘", &bare, now(), &Seoul);
        assert_eq!(draft.gaps(), vec![Gap::Condition]);
        let answers = Answers { keywords: Some(vec!["신청".into()]), any_new: true, ..Answers::default() };
        draft.answer(&answers, now(), &Seoul).unwrap();
        assert!(draft.gaps().is_empty());
        assert!(draft.keywords.is_empty() && draft.terms().keywords.is_empty(), "any new post, as chosen");
        let mut worded = OnceDraft::from_trigger("b", "kong", "p1", None, "금요일 저녁", &trigger(POOL), now(), &Seoul);
        worded.answer(&Answers { any_new: true, ..Answers::default() }, now(), &Seoul).unwrap();
        assert_eq!(worded.keywords, vec!["신청".to_string()], "never widened past the words it had");
    }

    /// MC-446: a new address sent with an end that is not ahead is refused whole: the address stays the one looked at, so the next
    /// answer that brings the new address is a change and is looked at, never kept unlooked with 이대로 시작 held off for good.
    #[test]
    fn a_refused_end_does_not_keep_the_new_address_beside_it() {
        let mut draft = OnceDraft::from_trigger("a", "kong", "p1", None, "금요일 저녁", &trigger(POOL), now(), &Seoul);
        let before = draft.url.clone();
        let answers =
            Answers { url: Some("https://pool.example.com/board".into()), until: Some("2026-12-01 10:00".into()), ..Answers::default() };
        assert!(draft.answer(&answers, now(), &Seoul).is_err());
        assert_eq!(draft.url, before, "nothing taken from a refused answer");
        assert!(!draft.until_sure);
        let answers =
            Answers { url: Some("https://pool.example.com/board".into()), until: Some("2026-12-18 18:00".into()), ..Answers::default() };
        draft.answer(&answers, now(), &Seoul).unwrap();
        assert_eq!(draft.url, "https://pool.example.com/board", "the address changes once the answer is taken, so it is looked at");
        assert!(draft.look.is_none());
    }

    /// MC-447: a request whose watch is off (turned off, its bot asleep, 모두 멈춤) is not shown as watching; a problem while it is off
    /// does not matter, and an end still wins.
    #[test]
    fn a_request_whose_watch_is_off_is_paused_not_watching() {
        let r = record();
        let at = utc("2026-12-17T03:00:00Z");
        assert_eq!(r.status(true, true, false, at, &Seoul), OnceStatus::Watching);
        assert_eq!(r.status(true, false, false, at, &Seoul), OnceStatus::Paused);
        assert_eq!(r.status(true, false, true, at, &Seoul), OnceStatus::Paused);
        assert_eq!(r.status(false, false, false, at, &Seoul), OnceStatus::Cancelled);
        assert_eq!(r.status(true, false, false, utc("2026-12-19T00:00:00Z"), &Seoul), OnceStatus::Expired);
        assert!(!OnceStatus::Paused.ended(), "it may be cancelled, and goes on when on again");
    }

    #[test]
    fn the_same_notice_is_one_result_and_a_gone_chat_keeps_it_in_the_reports() {
        let at = utc("2026-12-17T02:00:00Z");
        let mut r = record();
        assert_eq!(r.arrive("h1", "Sign-up open", Some("javascript:x"), "web:swim", at, true, &Seoul), Arrival::ToChat);
        assert_eq!(r.result.as_ref().unwrap().url, None, "only http links");
        for _ in 0..3 {
            assert_eq!(r.arrive("h1", "Sign-up open", None, "web:swim", at, true, &Seoul), Arrival::Duplicate);
        }
        assert_eq!(r.arrive("h2", "Another", None, "web:swim", at, true, &Seoul), Arrival::Closed);

        let mut orphan = record();
        assert_eq!(orphan.arrive("h1", "Sign-up open", None, "web:swim", at, false, &Seoul), Arrival::ToReports);
        assert_eq!(orphan.result.as_ref().unwrap().to, Delivered::Reports);

        let mut late = record();
        assert_eq!(late.arrive("h1", "x", None, "web:swim", utc("2026-12-18T09:00:00Z"), true, &Seoul), Arrival::Closed);
        let mut cancelled = record();
        cancelled.cancelled_at = Some(at.to_rfc3339());
        assert_eq!(cancelled.arrive("h1", "x", None, "web:swim", at, true, &Seoul), Arrival::Closed);
    }

    #[test]
    fn ended_requests_are_kept_a_week() {
        let mut records = HashMap::new();
        let mut done = record();
        done.cancelled_at = Some("2026-12-01T00:00:00Z".into());
        records.insert("old".to_string(), done);
        records.insert("live".to_string(), record());
        prune(&mut records, utc("2026-12-17T02:00:00Z"), &Seoul);
        assert_eq!(records.keys().collect::<Vec<_>>(), vec!["live"]);
        for n in 0..(MAX_RECORDS + 5) {
            let mut r = record();
            r.asked_at = format!("2026-12-17T01:{:02}:{:02}Z", n / 60, n % 60);
            records.insert(format!("k{n}"), r);
        }
        prune(&mut records, utc("2026-12-17T02:00:00Z"), &Seoul);
        assert_eq!(records.len(), MAX_RECORDS);
    }
}

#[cfg(test)]
mod not_run_tests {
    use super::*;

    /// MC-447: a result whose run in the chat did not start is moved to the report box once; another result, or one already kept
    /// there, is left as it is.
    #[test]
    fn a_result_whose_run_did_not_start_goes_to_the_reports_once() {
        let mut r = OnceRecord {
            id: "a".into(),
            key: "k".into(),
            handle: "kong".into(),
            pane: "p1".into(),
            entry: None,
            question: String::new(),
            terms: OnceTerms {
                url: "https://swim.example.com/notice".into(),
                keywords: vec!["sign-up".into()],
                until: "2026-12-18 18:00".into(),
                max_runs: 1,
                chat: "@kong".into(),
                every_minutes: 60,
                selector: None,
                mode: WebMode::Auto,
                prompt: String::new(),
            },
            asked_at: "2026-12-17T01:00:00Z".into(),
            last_check: None,
            next_check: None,
            cancelled_at: None,
            result: None,
        };
        assert!(!r.told_elsewhere("h1"), "nothing found yet");
        let at = DateTime::parse_from_rfc3339("2026-12-17T02:00:00Z").unwrap().with_timezone(&Utc);
        r.result = Some(OnceResult {
            title: "Sign-up open".into(),
            url: None,
            source: "web:swim".into(),
            at: at.to_rfc3339(),
            hash: "h1".into(),
            to: Delivered::Chat,
        });
        assert!(!r.told_elsewhere("h2"), "another notice");
        assert!(r.told_elsewhere("h1"));
        assert_eq!(r.result.as_ref().unwrap().to, Delivered::Reports);
        assert!(!r.told_elsewhere("h1"), "kept there once");
    }
}

#[cfg(test)]
mod wider_terms_tests {
    use super::*;

    fn trigger(extra: &str) -> BotTrigger {
        let text = format!(
            r#"{{"on":{{"type":"web","url":"https://swim.example.com/notice","keywords":["sign-up"]}},"prompt":"","policy":{{"maxRuns":1,"until":"2026-12-18 18:00"}}{extra}}}"#
        );
        serde_json::from_str(&text).unwrap()
    }

    /// MC-446: only a trigger the card says all of becomes a one-time request; one with conditions on its events, another action or
    /// more policy keeps them and goes to the approval sheet, never run on wider terms than asked.
    #[test]
    fn a_trigger_with_more_than_the_card_says_is_no_one_time_request() {
        assert!(is_once(&trigger("")));
        assert!(!is_once(&trigger(r#","where":[{"field":"title","op":"matches","value":"adult"}]"#)), "conditions");
        assert!(!is_once(&trigger(r#","do":"run","with":{"command":"echo hi"}"#)), "another action");
        let mut wider = trigger("");
        wider.policy.approve = Some(true);
        assert!(!is_once(&wider), "more policy");
    }
}
