//! MC-446 / MC-447: a one-time request asked of a bot in plain words, from the bot's own chat to its one answer.
//!
//! - The bot turns the person's sentence into an `update_bot` with `addJobs` and one web trigger started once (`maxRuns: 1`, its
//!   `until` as said). [`propose`] keeps it as a draft for the bot's chat instead of the approval sheet: nothing is registered or
//!   watched until the person presses 이대로 시작 on its card (shell `OnceRequests`), and closing or cancelling registers nothing.
//!   The card says where it looks, for what, until when (its vague words confirmed), how often, on which computer, what it reads and
//!   where it tells, and asks only what is still unknown. A look at the address before the start says when it needs a sign-in or
//!   shows no list to tell new posts in.
//! - [`start`] registers exactly the card's terms through the bot's own `update_from_spec` (its other jobs and settings stay), checks
//!   the registered trigger says the same, and keeps the waiting request (`state.json`'s `once`).
//! - A waiting request shows the same card on the bot home and above its chat: what it waits for, its last and next look, and
//!   이 부탁만 취소, which removes that trigger alone. Its first result is told once in the chat it was asked in ([`arrived`]); the same
//!   notice again is nothing more; without that chat the result waits in the bot's report box, never in another chat or bot's.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock, Mutex};

use chrono::Utc;
use mighty_core::automation::once::{self, Answers, Arrival, Gap, Look, OnceDraft, OnceRecord, OnceStatus, OnceTerms};
use mighty_core::automation::recurrence::{LocalZone, Zone};
use mighty_core::automation::watch::TriggerEvent;
use mighty_core::automation::web_watch::{self, WebMode};
use mighty_core::bot_spec::BotSpec;
use mighty_core::locale::Locale;
use mighty_core::model::PaneBot;
use serde_json::{Value, json};

use crate::automation::web::{FetchAnswer, IpPolicy, fetch_with_policy};
use crate::automation::{Item, Job, Origin};
use crate::host::{Host, Registry};
use crate::methods::text as arg;

/// The draft each bot pane shows (by pane id): one at a time, the newest proposal replacing an older one.
static DRAFTS: LazyLock<Mutex<HashMap<String, OnceDraft>>> = LazyLock::new(Mutex::default);

/// How long an ended request stays above its chat, in hours (the bot home keeps it as long as the state does).
const SHOWN_ENDED_HOURS: i64 = 24;

fn drafts() -> std::sync::MutexGuard<'static, HashMap<String, OnceDraft>> {
    DRAFTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// MC-446 (security): the drafts whose look before the start waits for the person's 이대로 시작 (their address is one the bot chose).
static HELD: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);

fn held() -> std::sync::MutexGuard<'static, HashSet<String>> {
    HELD.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The draft `id`'s look waits for the person.
fn hold(id: &str) {
    held().insert(id.to_string());
}

/// MC-446 (usability): the drafts whose 이대로 시작 was pressed while their look waited: they start once the look comes back clear.
static STARTING: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);

fn starting() -> std::sync::MutexGuard<'static, HashSet<String>> {
    STARTING.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// MC-446 (usability): whether `draft`, its look just back, starts on the press made while it was looked at (`asked`): nothing open on
/// its card and nothing in its look that holds it (a sign-in or no posts, which its card then says).
fn starts_once_looked(asked: bool, draft: &OnceDraft) -> bool {
    asked && start_refusal(draft).is_none()
}

/// Whether the draft `id`'s look still waits for the person.
fn holds(id: &str) -> bool {
    held().contains(id)
}

/// MC-446 (security): whether the person's own `question` already named the address the bot proposes: its site (its whole name, not
/// a part of another's) and any query it carries. Only such an address is opened before the person saw the card.
pub(crate) fn named_by_person(question: &str, url: &str) -> bool {
    let Ok(parsed) = url::Url::parse(url.trim()) else { return false };
    // A user name or password in the address is the bot's addition, never a site the person named.
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return false;
    }
    let Some(site) = parsed.host_str().map(|h| h.to_lowercase()) else { return false };
    let site = site.trim_start_matches("www.");
    let said = question.to_lowercase();
    if written_as_address(question, &parsed) {
        return true;
    }
    // A path the person never wrote can carry anything out: only the site's front page, or a path they wrote, is theirs.
    let path = parsed.path().trim_end_matches('/');
    let path_said = path.is_empty()
        || said.contains(&path.to_lowercase())
        || percent_encoding::percent_decode_str(path).decode_utf8().is_ok_and(|p| said.contains(&p.to_lowercase()));
    if !path_said {
        return false;
    }
    let name_char = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '-' || c == '_');
    let whole_name = said.match_indices(site).any(|(at, _)| {
        let (head, tail) = (&said[..at], &said[at + site.len()..]);
        let before = head.chars().next_back();
        let before_ok = !name_char(before) && (before != Some('.') || head.ends_with("www."));
        let mut rest = tail.chars();
        let after = rest.next();
        let after_ok = !name_char(after) && (after != Some('.') || !name_char(rest.next()));
        before_ok && after_ok
    });
    whole_name && parsed.query().is_none_or(|q| said.contains(&q.to_lowercase()))
}

/// Whether `question` has an address the person wrote that is `url` once read as an address is (a site name in its own letters and a
/// query in plain words are sent encoded): the same site and the same query.
fn written_as_address(question: &str, url: &url::Url) -> bool {
    let site = |u: &url::Url| u.host_str().map(|h| h.trim_start_matches("www.").to_string());
    question.split_whitespace().any(|word| {
        let word = word.trim_end_matches(['.', ',', ')', '>', '"', '\'', '!', '」', '』']);
        let written = if word.starts_with("http://") || word.starts_with("https://") {
            url::Url::parse(word)
        } else {
            url::Url::parse(&format!("https://{word}"))
        };
        written.is_ok_and(|w| {
            site(&w).is_some()
                && site(&w) == site(url)
                && w.path().trim_end_matches('/') == url.path().trim_end_matches('/')
                && w.query() == url.query()
        })
    })
}

/// The bot handle of `pane`, when it is a bot's.
fn handle_of(host: &Host, pane: &str) -> Option<String> {
    host.view().snapshot.session(pane).and_then(|p| p.bot.as_ref().map(|b| b.handle.clone()))
}

/// MC-447: whether the job `key` is a one-time request still waiting (its watch goes on without its chat).
pub(crate) fn waits(key: &str) -> bool {
    crate::automation::with_state(|s| s.once.get(key).is_some_and(|r| r.waiting(Utc::now(), &LocalZone)))
}

fn same_bot(a: &str, b: &str) -> bool {
    PaneBot::key(a) == PaneBot::key(b)
}

/// MC-446 (security): whether `question` is the person's own words. A trigger's run (its event block or outside text) and a messenger
/// message are written into the chat as the user's turn too, but their words come from outside: an address they name is not the
/// person's.
fn from_person(question: &str) -> bool {
    !question.contains("<event source=")
        && !question.contains(mighty_core::automation::outside::WRAPPED_NOTE)
        && !question.contains("<<<")
        && !question.trim_start().starts_with("[Messenger ")
}

/// The person's last words in `pane` (its entry id and text): the question a request answers.
fn question_of(host: &Host, pane: &str) -> (Option<String>, String) {
    let view = host.view();
    let last = view.snapshot.session(pane).and_then(|s| s.logs().iter().rev().find(|l| l.kind.as_deref() == Some("user")).cloned());
    last.map(|l| (l.id, l.text.unwrap_or_default())).unwrap_or_default()
}

/// The `update_bot` spec of `value` when it is a one-time request of the bot in `caller` about itself: it adds one web trigger started
/// once and changes nothing else of the bot.
pub fn once_spec(spec: &BotSpec, caller_handle: Option<&str>) -> bool {
    let own = matches!((spec.handle(), caller_handle), (Some(named), Some(caller)) if same_bot(&named, caller));
    own && spec.add_jobs
        && spec.schedules.is_empty()
        && spec.triggers.len() == 1
        && once::is_once(&spec.triggers[0])
        && spec.instructions.is_none()
        && spec.budget_per_day.is_none()
        && spec.permission.is_none()
        && spec.workspace.is_none()
        && spec.folder.is_none()
        && spec.usage_limit_fallback.is_none()
}

/// MC-446: a bot's `update_bot` (`value`, from its pane `caller`) that asks for a one-time request: kept as the chat's draft and the
/// bot told the person confirms it there. None for any other spec (the approval sheet takes it as before).
pub fn propose(host: &Arc<Host>, caller: &str, value: &str) -> Option<Value> {
    let spec = BotSpec::parse(value).ok()?;
    let handle = handle_of(host, caller)?;
    if !once_spec(&spec, Some(&handle)) {
        return None;
    }
    let (entry, question) = question_of(host, caller);
    let now = LocalZone.wall(Utc::now());
    let id = uuid::Uuid::new_v4().simple().to_string();
    let mut draft = OnceDraft::from_trigger(&id, &handle, caller, entry, &question, &spec.triggers[0], now, &LocalZone);
    // MC-446: what the bot is asked when one is found, decided now so the card shows it and the registration is checked against it.
    if draft.prompt.is_empty() {
        draft.prompt = host.locale.get("botOnce.prompt");
    }
    let (url, mode, selector) = (draft.url.clone(), draft.mode, draft.selector.clone());
    drafts().insert(caller.to_string(), draft);
    host.log.line(&format!("bot once: @{handle} proposed a one-time request"));
    // MC-446 (security): an address the person never wrote is opened only once they saw it on the card and pressed 이대로 시작.
    if from_person(&question) && named_by_person(&question, &url) {
        look_later(host, caller, &id, &url, mode, selector);
    } else {
        hold(&id);
    }
    host.schedule();
    Some(json!({ "pending": true, "message": host.locale.get("botOnce.pending") }))
}

/// One read-only look at the address for the draft `id` of `pane`: whether it can tell new posts apart or needs a sign-in. MC-446: read
/// as the watch will read it (its mode and CSS selector), so posts outside the part it watches never pass the look.
fn look_later(host: &Arc<Host>, pane: &str, id: &str, url: &str, mode: WebMode, selector: Option<String>) {
    if web_watch::validate_url(url).is_err() {
        return;
    }
    held().remove(id);
    let (host, pane, id, url) = (host.clone(), pane.to_string(), id.to_string(), url.to_string());
    tauri::async_runtime::spawn(async move {
        let (look, baseline) = look_at(&url, mode, selector.as_deref()).await;
        let starts = {
            let mut all = drafts();
            let draft = all.get_mut(&pane).filter(|d| d.id == id && d.url == url && d.mode == mode && d.selector == selector);
            draft.is_some_and(|draft| {
                draft.look = Some(look);
                draft.baseline = baseline;
                starts_once_looked(starting().remove(&id), draft)
            })
        };
        // MC-446 (usability): pressed while its look waited: it starts now, on that one press.
        if starts && let Err(error) = start(&host, &pane, &id, &Answers::default()).await {
            host.log.line(&format!("bot once: the request pressed while its address was looked at did not start: {error}"));
        }
        host.schedule();
    });
}

/// The look at `url` before a request starts, and (MC-446) what it saw as the watch's starting point when it could read the page.
async fn look_at(url: &str, mode: WebMode, selector: Option<&str>) -> (Look, Option<web_watch::WebWatchState>) {
    match fetch_with_policy(url, None, None, IpPolicy::PublicOnly).await {
        Ok(FetchAnswer::Ok { content_type, body, etag, last_modified }) => {
            let seen = Seen { url, etag: etag.as_deref(), last_modified: last_modified.as_deref() };
            seen_of(&seen, mode, selector, content_type.as_deref(), &body)
        }
        Ok(FetchAnswer::NotModified { .. }) => (Look::Items { items: 0, feed: false }, None),
        Err(error) if ["HTTP 401", "HTTP 403", "HTTP 407"].iter().any(|code| error.starts_with(code)) => (Look::Login, None),
        Err(reason) => (Look::Failed { reason }, None),
    }
}

/// Where a look read and what the page said of its version.
struct Seen<'a> {
    url: &'a str,
    etag: Option<&'a str>,
    last_modified: Option<&'a str>,
}

/// MC-446: what one page read says, read with the watch's own mode and selector (automation/web.rs reads it the same way).
#[cfg(test)]
fn look_of(mode: WebMode, selector: Option<&str>, content_type: Option<&str>, body: &[u8]) -> Look {
    seen_of(&Seen { url: "", etag: None, last_modified: None }, mode, selector, content_type, body).0
}

/// MC-446: [`look_of`], and what the page showed as the watch's starting point (all of it old) when the look found it readable: the
/// request's watch starts from it, so a post that comes between the look and the watch's first look is new, not taken as old.
fn seen_of(
    seen: &Seen,
    mode: WebMode,
    selector: Option<&str>,
    content_type: Option<&str>,
    body: &[u8],
) -> (Look, Option<web_watch::WebWatchState>) {
    let parsed = web_watch::parse_response(mode, selector, content_type, body);
    let look = once::assess(200, &String::from_utf8_lossy(body), &parsed);
    let readable = matches!(look, Look::Items { .. }) && !web_watch::says_nothing(&parsed);
    let baseline = readable.then(|| web_watch::WebWatchState::baseline(seen.url, parsed, seen.etag, seen.last_modified));
    (look, baseline)
}

/// The local minute `text` (`2026-12-18 18:00`) in words.
fn minute_words(l: &Locale, text: &str) -> String {
    chrono::NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").map(|at| once::when_words(l, at)).unwrap_or_else(|_| text.to_string())
}

/// What a draft's card shows: its sentence, its facts, what it still asks, its warnings and whether it can start.
pub fn draft_card(l: &Locale, draft: &OnceDraft, computer: &str) -> Value {
    let terms = draft.terms();
    let gaps: Vec<Value> = draft
        .gaps()
        .into_iter()
        .map(|gap| match gap {
            Gap::Url => json!({ "kind": "url", "ask": l.get("botOnce.ask.url") }),
            Gap::Condition => json!({ "kind": "condition", "ask": l.get("botOnce.ask.what") }),
            Gap::Until => json!({ "kind": "until", "ask": l.get("botOnce.ask.until") }),
            Gap::ConfirmUntil { proposed, said } => {
                let when = minute_words(l, &proposed);
                let ask = match said {
                    Some(said) => l.get_with("botOnce.ask.confirmUntil", &[("said", &said), ("when", &when)]),
                    None => l.get_with("botOnce.ask.confirmUntilPlain", &[("when", &when)]),
                };
                json!({ "kind": "confirmUntil", "ask": ask, "proposed": proposed })
            }
        })
        .collect();
    let mut warnings = vec![];
    match &draft.look {
        Some(Look::Login) => warnings.push(l.get("botOnce.warn.login")),
        Some(Look::NoItems) => warnings.push(l.get("botOnce.warn.noItems")),
        Some(Look::Failed { reason }) => warnings.push(l.get_with("botOnce.warn.unreachable", &[("reason", reason)])),
        _ => {}
    }
    // MC-446 (usability): what 이대로 시작 does first, said before it is pressed.
    if holds(&draft.id) {
        warnings.insert(0, l.get("botOnce.warn.opensOnStart"));
    }
    warnings.push(l.get("botOnce.warn.computer"));
    let facts = if draft.gaps().iter().any(|g| matches!(g, Gap::Url)) { vec![] } else { terms.facts(l, computer) };
    json!({
        "id": draft.id,
        "handle": draft.handle,
        "summary": terms.summary(l),
        "facts": facts,
        "gaps": gaps,
        "warnings": warnings,
        "blocked": draft.look.as_ref().is_some_and(Look::blocks),
        "looking": draft.look.is_none() && web_watch::validate_url(&draft.url).is_ok() && !holds(&draft.id),
        "url": draft.url,
        "keywords": draft.keywords,
    })
}

/// Whether the chat `record` was asked in is still there, as the same bot's.
fn chat_alive(host: &Host, record: &OnceRecord) -> bool {
    handle_of(host, &record.pane).is_some_and(|h| same_bot(&h, &record.handle))
}

/// One waiting request's card, the same on the bot home and above its chat.
pub fn waiting_card(l: &Locale, record: &OnceRecord, status: OnceStatus, why: Option<String>, alive: bool) -> Value {
    let terms = &record.terms;
    json!({
        "id": record.id,
        "key": record.key,
        "status": status,
        "place": terms.place(),
        "what": terms.what(l),
        "url": terms.url,
        "until": record.deadline(&LocalZone).map(|at| at.to_rfc3339()),
        "untilWords": minute_words(l, &terms.until),
        "lastCheck": record.last_check,
        // MC-447: a next look only while it looks: none once it ended or while its watch is off.
        "nextCheck": record.next_check.as_ref().filter(|_| matches!(status, OnceStatus::Watching | OnceStatus::Unreachable)),
        "why": why.filter(|_| status == OnceStatus::Unreachable),
        "question": record.question,
        "entry": record.entry,
        "pane": record.pane,
        "chatAlive": alive,
        "askedAt": record.asked_at,
        "result": record.result,
    })
}

fn status_of(host: &Host, record: &OnceRecord) -> (OnceStatus, Option<String>) {
    let job = crate::automation::job(&record.key);
    // MC-447: listed is not watching: a trigger turned off, its bot asleep or 모두 멈춤 looks at nothing.
    let on =
        job.as_ref().is_some_and(|j| j.runnable() && crate::automation::folder::bot_watch_active(host, j)) && !crate::automation::paused();
    let problem = crate::automation::triggers::problem_of(&record.key);
    (record.status(job.is_some(), on, problem.is_some(), Utc::now(), &LocalZone), problem)
}

fn records() -> Vec<OnceRecord> {
    let mut all: Vec<OnceRecord> = crate::automation::with_state(|s| s.once.values().cloned().collect());
    all.sort_by(|a, b| b.asked_at.cmp(&a.asked_at));
    all
}

/// MC-447: the bot `handle`'s requests, newest first, for its home.
pub fn waiting_cards(host: &Host, handle: &str) -> Vec<Value> {
    let l = host.locale;
    records()
        .into_iter()
        .filter(|r| same_bot(&r.handle, handle))
        .map(|r| {
            let (status, why) = status_of(host, &r);
            waiting_card(&l, &r, status, why, chat_alive(host, &r))
        })
        .collect()
}

/// What the chat `pane` shows: its draft, and the requests asked there that wait or ended within a day.
fn view(host: &Host, pane: &str) -> Value {
    let l = host.locale;
    let draft = drafts().get(pane).cloned();
    let computer = crate::mobile::machine_name();
    let now = Utc::now();
    let waiting: Vec<Value> = records()
        .into_iter()
        .filter(|r| r.pane == pane)
        .filter_map(|r| {
            let (status, why) = status_of(host, &r);
            let recent = |at: &Option<String>| {
                at.as_deref()
                    .and_then(|a| chrono::DateTime::parse_from_rfc3339(a).ok())
                    .is_some_and(|a| now - a.with_timezone(&Utc) < chrono::Duration::hours(SHOWN_ENDED_HOURS))
            };
            let ended_at = r
                .cancelled_at
                .clone()
                .or_else(|| r.result.as_ref().map(|x| x.at.clone()))
                .or_else(|| r.deadline(&LocalZone).map(|d| d.to_rfc3339()));
            (!status.ended() || recent(&ended_at)).then(|| waiting_card(&l, &r, status, why, true))
        })
        .collect();
    json!({ "drafts": draft.map(|d| vec![draft_card(&l, &d, &computer)]).unwrap_or_default(), "waiting": waiting })
}

/// MC-446: why the draft must not be registered yet (a locale key); None when it may. An item still open, an address still being looked
/// at (nothing is registered on a look that has not come back), one that is no address, or a look that found a sign-in or no posts
/// to tell apart all hold it.
pub(crate) fn start_refusal(draft: &OnceDraft) -> Option<&'static str> {
    if !draft.gaps().is_empty() {
        return Some("botOnce.error.gaps");
    }
    match &draft.look {
        None if web_watch::validate_url(&draft.url).is_ok() => Some("botOnce.error.looking"),
        None => Some("botOnce.error.blocked"),
        Some(look) if look.blocks() => Some("botOnce.error.blocked"),
        Some(_) => None,
    }
}

/// MC-446: what taking the person's answers did to a draft.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Taken {
    /// Its address changed: it is to be looked at anew (its old look dropped), whatever else is refused.
    pub new_address: bool,
    /// Its end went by while the card was open: dropped, asked again, nothing registers.
    pub ended: bool,
}

/// MC-446: the person's answers taken into `draft` (refused whole when one is no time or no address). A new address is always looked
/// at, even when its end went by meanwhile, so the card never waits for a look that was never started.
pub(crate) fn take_answers(draft: &mut OnceDraft, answers: &Answers, now: chrono::NaiveDateTime, zone: &dyn Zone) -> Result<Taken, String> {
    let before = draft.url.clone();
    draft.answer(answers, now, zone)?;
    let new_address = draft.url != before;
    if new_address {
        draft.look = None;
    }
    Ok(Taken { new_address, ended: draft.drop_past_end(now, zone) })
}

/// 이대로 시작: the draft `id` of `pane` with the person's answers, registered as its card says, then kept as a waiting request.
pub async fn start(host: &Arc<Host>, pane: &str, id: &str, answers: &Answers) -> Result<String, String> {
    let l = host.locale;
    let now = Utc::now();
    let draft = {
        let mut all = drafts();
        let draft = all.get_mut(pane).filter(|d| d.id == id).ok_or_else(|| l.get("botOnce.error.gone"))?;
        let taken = take_answers(draft, answers, LocalZone.wall(now), &LocalZone)?;
        if taken.new_address {
            look_later(host, pane, id, &draft.url.clone(), draft.mode, draft.selector.clone());
        }
        if taken.ended {
            return Err(l.get("botOnce.error.ended"));
        }
        // MC-446 (security): the address the bot chose is opened now, the person having seen it on the card; the start waits for it.
        if draft.look.is_none() && holds(id) && web_watch::validate_url(&draft.url).is_ok() {
            starting().insert(id.to_string());
            look_later(host, pane, id, &draft.url.clone(), draft.mode, draft.selector.clone());
            return Ok(l.get("botOnce.startsAfterLook"));
        }
        draft.clone()
    };
    if let Some(key) = start_refusal(&draft) {
        return Err(l.get(key));
    }
    if handle_of(host, pane).is_none_or(|h| !same_bot(&h, &draft.handle)) {
        return Err(l.get("botOnce.error.gone"));
    }
    let spec = BotSpec {
        name: Some(draft.handle.clone()),
        add_jobs: true,
        triggers: vec![draft.trigger(&l.get("botOnce.prompt"))],
        ..BotSpec::default()
    };
    crate::bot::update_from_spec(host, &spec).await?;
    let made = crate::automation::jobs_of_bot(&draft.handle)
        .into_iter()
        .find(|j| j.origin == Origin::App && matches!(j.item, Item::Trigger(_)) && j.name() == draft.name);
    let Some(job) = made else { return Err(l.get("botOnce.error.mismatch")) };
    // What runs is what the card said, or nothing.
    let registered = match &job.item {
        Item::Trigger(t) => OnceTerms::of(t),
        Item::Schedule(_) => None,
    };
    if registered.as_ref() != Some(&draft.terms()) {
        crate::automation::remove_own(host, &job.workspace, true, job.name());
        return Err(l.get("botOnce.error.mismatch"));
    }
    let record = OnceRecord::of(&draft, &job.key, now);
    crate::automation::with_state(|s| {
        // MC-446: the watch starts from what the look before 이대로 시작 saw, so what is posted from then on is new.
        if let Some(baseline) = draft.baseline.clone() {
            s.web.insert(job.key.clone(), baseline);
        }
        s.once.insert(job.key.clone(), record);
        once::prune(&mut s.once, now, &LocalZone);
    });
    crate::automation::save_state(host);
    drafts().remove(pane);
    host.log.line(&format!("bot once: @{} started '{}'", draft.handle, job.name()));
    host.schedule();
    Ok(l.get_with("botOnce.started", &[("until", &minute_words(&l, &draft.terms().until))]))
}

/// 이 부탁만 취소: the request of trigger `key`, asked of the bot of `pane`: its trigger alone removed, the request kept as cancelled.
pub fn cancel(host: &Arc<Host>, pane: &str, key: &str) -> Result<(), String> {
    let l = host.locale;
    let handle = handle_of(host, pane);
    let record = crate::automation::with_state(|s| s.once.get(key).cloned()).ok_or_else(|| l.get("botOnce.error.gone"))?;
    if record.pane != pane && handle.is_none_or(|h| !same_bot(&h, &record.handle)) {
        return Err(l.get("botOnce.error.gone"));
    }
    if let Some(job) = crate::automation::job(key).filter(|j| j.origin == Origin::App) {
        crate::automation::remove_own(host, &job.workspace, true, job.name());
    }
    crate::automation::with_state(|s| {
        if let Some(r) = s.once.get_mut(key).filter(|r| r.cancelled_at.is_none() && r.result.is_none()) {
            r.cancelled_at = Some(Utc::now().to_rfc3339());
        }
    });
    crate::automation::save_state(host);
    host.schedule();
    Ok(())
}

/// A web look of the trigger `key` begins: the request's last and next look.
pub fn looked(key: &str, every_minutes: u32) {
    crate::automation::with_state(|s| {
        if let Some(r) = s.once.get_mut(key).filter(|r| r.result.is_none() && r.cancelled_at.is_none()) {
            r.looked(Utc::now(), every_minutes);
        }
    });
}

/// The one line of what an event found: a page's first new line, else its title.
fn found_line(event: &TriggerEvent) -> String {
    let diff = event.fields.get("web.diff").and_then(|d| d.lines().map(str::trim).find(|l| !l.is_empty()));
    diff.map(str::to_string).unwrap_or_else(|| event.title.clone())
}

/// MC-447: an event that passed the trigger `job`'s words. A request's first result goes on to its run in the chat it was asked in;
/// without that chat it is kept in the bot's report box (and told once) instead of run; the same notice again, or any once the
/// request ended, goes no further. The words of why it stopped here; None to go on (and for a trigger that is no request).
pub fn arrived(host: &Arc<Host>, job: &Job, event: &TriggerEvent) -> Option<String> {
    // 모두 멈춤 lets every event go (the policy notes it); a result is kept only when it can be told.
    if crate::automation::paused() {
        return None;
    }
    let record = crate::automation::with_state(|s| s.once.get(&job.key).cloned())?;
    let l = host.locale;
    let alive = chat_alive(host, &record);
    let title = found_line(event);
    let hash = web_watch::short_hash(&title);
    let url = event.url.clone();
    let arrival = crate::automation::with_state(|s| {
        s.once.get_mut(&job.key).map(|r| r.arrive(&hash, &title, url.as_deref(), &event.source, Utc::now(), alive, &LocalZone))
    })?;
    crate::automation::save_state(host);
    host.schedule();
    match arrival {
        Arrival::ToChat => None,
        Arrival::Duplicate => Some(l.get("botOnce.skip.duplicate")),
        Arrival::Closed => Some(l.get("botOnce.skip.closed")),
        Arrival::ToReports => {
            keep_in_reports(host, &record, job, &title, url.as_deref());
            crate::automation::remove_own(host, &job.workspace, true, job.name());
            Some(l.get("botOnce.wait.toReports"))
        }
    }
}

/// MC-447: the run that was to tell `event` in a one-time request's chat came to nothing (its policy skipped it, a budget held it,
/// the person declined it, or it failed to start; `job` its trigger): the result goes to the bot's report box instead and the request
/// ends, so it is still told once and never shown as told when it was not. Nothing for a trigger that is no request.
pub fn not_run(host: &Arc<Host>, job: &Job, event: &TriggerEvent) {
    let title = found_line(event);
    let hash = web_watch::short_hash(&title);
    let record = crate::automation::with_state(|s| {
        let record = s.once.get_mut(&job.key)?;
        record.told_elsewhere(&hash).then(|| record.clone())
    });
    let Some(record) = record else { return };
    crate::automation::save_state(host);
    keep_in_reports(host, &record, job, &title, event.url.as_deref());
    crate::automation::remove_own(host, &job.workspace, true, job.name());
    host.schedule();
}

/// The result of `record` kept in its own bot's report box, told once.
fn keep_in_reports(host: &Arc<Host>, record: &OnceRecord, job: &Job, title: &str, url: Option<&str>) {
    let l = host.locale;
    let summary = l.get_with("botOnce.report.found", &[("place", &record.terms.place()), ("title", title)]);
    let link = url.filter(|u| u.starts_with("https://") || u.starts_with("http://"));
    let report = json!({
        "id": uuid::Uuid::new_v4().simple().to_string(),
        "handle": record.handle,
        "pane": Value::Null,
        "status": "report",
        "summary": summary.chars().take(200).collect::<String>(),
        "items": [{ "text": title.chars().take(300).collect::<String>(), "url": link }],
        "at": Utc::now().to_rfc3339(),
        "job": job.name(),
        "eventUrl": link,
    });
    let Ok(report) = serde_json::from_value::<crate::bot_report::Report>(report) else { return };
    crate::bot_report::keep(host, report);
    if !crate::automation::is_muted_bot(host, &record.handle) {
        crate::notifications::notify_custom(host, l.get_with("botOnce.notify.title", &[("handle", &record.handle)]), summary);
    }
}

/// 취소 on the draft `id` of `pane`: nothing registered, its look and its press forgotten. The words saying so.
pub fn dismiss(host: &Arc<Host>, pane: &str, id: &str) -> String {
    let mut all = drafts();
    if all.get(pane).is_some_and(|d| d.id == id) {
        all.remove(pane);
    }
    drop(all);
    held().remove(id);
    starting().remove(id);
    host.schedule();
    host.locale.get("botOnce.dismissed")
}

/// MC-492: what the phone shows of the bot `handle` (its chat `pane`): the draft its chat shows (`draft`, the desktop's card) and its
/// requests as its home lists them (`waiting`, newest first).
pub fn phone_view(host: &Host, handle: &str, pane: &str) -> Value {
    let draft = drafts().get(pane).filter(|d| same_bot(&d.handle, handle)).cloned();
    let computer = crate::mobile::machine_name();
    json!({
        "draft": draft.map(|d| draft_card(&host.locale, &d, &computer)),
        "waiting": waiting_cards(host, handle),
    })
}

fn answers_of(args: &Value) -> Answers {
    let text = |name: &str| args.get(name).and_then(Value::as_str).map(str::to_string);
    let keywords = args
        .get("keywords")
        .and_then(Value::as_array)
        .map(|words| words.iter().filter_map(Value::as_str).map(str::to_string).collect::<Vec<_>>());
    Answers {
        url: text("url"),
        until: text("until"),
        confirm_until: args.get("confirmUntil").and_then(Value::as_bool).unwrap_or(false),
        keywords,
        any_new: args.get("anyNew").and_then(Value::as_bool).unwrap_or(false),
    }
}

pub fn register(methods: &mut Registry) {
    methods.add("botOnce", |host: Arc<Host>, args| async move { Ok(view(&host, arg(&args, "paneId").unwrap_or_default())) });
    methods.add("botOnceStart", |host: Arc<Host>, args| async move {
        let (pane, id) = (arg(&args, "paneId").unwrap_or_default().to_string(), arg(&args, "id").unwrap_or_default().to_string());
        Ok(match start(&host, &pane, &id, &answers_of(&args)).await {
            Ok(note) => json!({ "ok": true, "note": note }),
            Err(error) => json!({ "error": error }),
        })
    });
    methods.add("botOnceDismiss", |host: Arc<Host>, args| async move {
        let note = dismiss(&host, arg(&args, "paneId").unwrap_or_default(), arg(&args, "id").unwrap_or_default());
        Ok(json!({ "ok": true, "note": note }))
    });
    methods.add("botOnceCancel", |host: Arc<Host>, args| async move {
        Ok(match cancel(&host, arg(&args, "paneId").unwrap_or_default(), arg(&args, "key").unwrap_or_default()) {
            Ok(()) => json!({ "ok": true, "note": host.locale.get("botOnce.wait.cancelled") }),
            Err(error) => json!({ "error": error }),
        })
    });
}

#[cfg(test)]
mod tests {
    use mighty_core::automation::once::Delivered;

    use super::*;

    fn spec(json: &str) -> BotSpec {
        BotSpec::parse(json).unwrap()
    }

    const POOL: &str = r#"{"name":"kong","addJobs":true,"triggers":[{"on":{"type":"web","url":"https://swim.example.com/notice","keywords":["sign-up"]},"prompt":"","policy":{"maxRuns":1,"until":"friday evening"}}]}"#;

    #[test]
    fn only_a_bot_s_own_one_time_web_wait_becomes_a_chat_draft() {
        assert!(once_spec(&spec(POOL), Some("kong")));
        assert!(!once_spec(&spec(POOL), Some("other")), "another bot's request goes to the sheet");
        assert!(!once_spec(&spec(POOL), None));
        // Anything more than the one request keeps the approval sheet.
        let more = POOL.replace(r#""addJobs":true"#, r#""addJobs":true,"instructions":"x""#);
        assert!(!once_spec(&spec(&more), Some("kong")));
        let replacing = POOL.replace(r#""addJobs":true,"#, "");
        assert!(!once_spec(&spec(&replacing), Some("kong")));
        for more in [
            r#""permission":"fullAccess""#,
            r#""budgetPerDay":50"#,
            r#""workspace":"other""#,
            r#""folder":"/Users/kim""#,
            r#""usageLimitFallback":"auto""#,
            r#""schedules":[{"name":"s","cron":"0 9 * * *","prompt":"p"}]"#,
        ] {
            let more = POOL.replace(r#""addJobs":true"#, &format!(r#""addJobs":true,{more}"#));
            assert!(!once_spec(&spec(&more), Some("kong")), "{more}");
        }
        let many = POOL.replace(r#""maxRuns":1"#, r#""maxRuns":3"#);
        assert!(!once_spec(&spec(&many), Some("kong")));
    }

    fn draft(until: &str) -> OnceDraft {
        let s = spec(&POOL.replace("friday evening", until));
        let now = chrono::NaiveDateTime::parse_from_str("2026-12-17 10:00", "%Y-%m-%d %H:%M").unwrap();
        OnceDraft::from_trigger("abcdef1234", "kong", "p1", Some("e1".into()), "", &s.triggers[0], now, &LocalZone)
    }

    /// MC-446: an address typed while the card's end went by is still looked at (the card never waits on a look that was never
    /// started); the end is asked again, and with a new one the card can start once its look comes back.
    #[test]
    fn a_new_address_is_looked_at_even_when_the_end_went_by() {
        let wall = |t: &str| chrono::NaiveDateTime::parse_from_str(t, "%Y-%m-%d %H:%M").unwrap();
        let mut d = draft("2026-12-18 18:00");
        d.look = Some(Look::Items { items: 3, feed: false });
        let late = wall("2026-12-18 19:00");
        let answers = Answers { url: Some("https://pool.example.com/board".into()), ..Answers::default() };
        assert_eq!(take_answers(&mut d, &answers, late, &LocalZone).unwrap(), Taken { new_address: true, ended: true });
        assert_eq!(d.url, "https://pool.example.com/board");
        assert!(d.look.is_none(), "the new address is to be looked at");
        assert_eq!(d.until, None, "the end is asked again");
        let again = Answers { until: Some("2026-12-20 18:00".into()), ..Answers::default() };
        assert_eq!(take_answers(&mut d, &again, late, &LocalZone).unwrap(), Taken { new_address: false, ended: false });
        d.look = Some(Look::Items { items: 3, feed: false });
        assert_eq!(start_refusal(&d), None, "with its look back and a new end, it can start");
    }

    /// MC-446 (security): the look before the start opens the address. One the bot chose on its own (a site, or a query, the person
    /// never wrote) is not opened before the person saw it on the card and pressed 이대로 시작, so a bot led by a page or a file cannot
    /// carry anything out in an address without the person. The card does not wait on a look that has not started.
    #[test]
    fn an_address_the_person_never_wrote_is_not_opened_before_they_start() {
        assert!(named_by_person("수영장 공지 swim.example.com/notice 에 신청 글 올라오면 알려줘", "https://swim.example.com/notice"));
        assert!(named_by_person("see https://www.Swim.example.com/notice", "https://swim.example.com/notice"));
        assert!(!named_by_person("수영장 공지에 신청 글 올라오면 알려줘", "https://swim.example.com/notice"), "the bot found it");
        assert!(
            !named_by_person("swim.example.com 알려줘", "https://swim.example.com/notice?k=c2VjcmV0"),
            "a query the person never wrote"
        );
        assert!(named_by_person("swim.example.com/notice?page=2", "https://swim.example.com/notice?page=2"));
        assert!(!named_by_person("myswim.example.com 알려줘", "https://swim.example.com/notice"), "another site's name");
        assert!(!named_by_person("example.com", "https://evil-example.com/x"));
        // An address the person wrote as it reads: a query or a site name in their own letters (sent encoded) is still theirs.
        assert!(named_by_person(
            "https://cafe.example.com/board?q=수영 에 신청 글 나오면 알려줘",
            "https://cafe.example.com/board?q=%EC%88%98%EC%98%81"
        ));
        assert!(named_by_person("https://수영장.kr/공지 확인해 줘", "https://xn--9p4bo5e99a.kr/%EA%B3%B5%EC%A7%80"));
        assert!(!named_by_person("https://cafe.example.com/board?q=수영", "https://cafe.example.com/board?q=%EC%88%98%EC%98%81&k=x"));
        // A path or a user name the person never wrote can carry data out: the site alone does not make the address theirs.
        assert!(!named_by_person("swim.example.com 알려줘", "https://swim.example.com/c2VjcmV0"), "a path the person never wrote");
        assert!(!named_by_person("https://swim.example.com/notice", "https://swim.example.com/c2VjcmV0"), "another path on their site");
        assert!(named_by_person("swim.example.com 알려줘", "https://swim.example.com/"), "the site's front page is theirs");
        assert!(!named_by_person("swim.example.com 알려줘", "https://c2VjcmV0@swim.example.com/"), "a user name the person never wrote");
        // Words a trigger, a page or a messenger wrote into the chat are not the person's.
        assert!(from_person("swim.example.com/notice 알려줘"));
        assert!(!from_person(&format!(
            "알려줘\n<event source=\"mighty-automation\">\n<<<swim.example.com/c2VjcmV0>>>\n</event>\n{}",
            mighty_core::automation::outside::WRAPPED_NOTE
        )));
        // Any one of the marks is enough.
        for mark in ["<event source=\"x\">", mighty_core::automation::outside::WRAPPED_NOTE, "<<<swim.example.com/c2VjcmV0>>>"] {
            assert!(!from_person(&format!("알려줘 {mark}")), "{mark}");
        }
        assert!(!from_person("[Messenger 0b7c] swim.example.com/c2VjcmV0 알려줘"));

        let l = Locale::new("en");
        let mut d = draft("2026-12-18 18:00");
        d.id = "held-before-start".into();
        hold(&d.id);
        let card = draft_card(&l, &d, "Mac");
        assert_eq!(card["looking"], false, "nothing is being looked at: the start can be pressed");
        assert!(holds(&d.id));
    }

    /// MC-446 (usability): a card whose address the bot chose says before the press that 이대로 시작 opens it first, and once that look
    /// comes back with nothing in the way the request starts on that one press; a look that finds a sign-in or no posts starts nothing.
    #[test]
    fn one_press_starts_a_request_whose_address_the_bot_chose() {
        let l = Locale::new("en");
        let mut d = draft("2026-12-18 18:00");
        d.id = "held-one-press".into();
        hold(&d.id);
        let card = draft_card(&l, &d, "Mac");
        let warnings: Vec<&str> = card["warnings"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
        assert_eq!(warnings[0], l.get("botOnce.warn.opensOnStart"), "{warnings:?}");
        assert!(warnings[0].contains("start"), "{warnings:?}");
        held().remove(&d.id);

        d.look = Some(Look::Items { items: 3, feed: false });
        assert!(starts_once_looked(true, &d), "pressed, and the look found posts: it starts");
        assert!(!starts_once_looked(false, &d), "never pressed: nothing starts");
        d.look = Some(Look::Login);
        assert!(!starts_once_looked(true, &d), "a sign-in page: the card says why and nothing starts");
        d.look = Some(Look::Items { items: 3, feed: false });
        d.until = None;
        assert!(!starts_once_looked(true, &d), "something still open on the card: nothing starts");
    }

    #[test]
    fn a_draft_card_asks_only_what_is_open_and_warns_before_the_start() {
        let l = Locale::new("en");
        let vague = draft_card(&l, &draft("friday evening"), "Studio Mac");
        assert_eq!(vague["gaps"].as_array().unwrap().len(), 1, "{vague}");
        assert_eq!(vague["gaps"][0]["kind"], "confirmUntil");
        assert_eq!(vague["gaps"][0]["proposed"], "2026-12-18 18:00");
        assert!(vague["gaps"][0]["ask"].as_str().unwrap().contains("friday evening"), "{vague}");
        assert!(vague["summary"].as_str().unwrap().starts_with("Until Fri 12/18, 6 PM"), "{vague}");
        let facts: Vec<&str> = vague["facts"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
        assert!(facts.iter().any(|f| f.contains("Studio Mac")) && facts.iter().any(|f| f.contains("every 1 h")), "{facts:?}");
        assert!(vague["looking"] == true && vague["blocked"] == false);
        assert!(vague["warnings"].as_array().unwrap().iter().any(|w| w.as_str().unwrap().contains("asleep")), "the computer may be off");

        let exact = draft_card(&l, &draft("2026-12-18 18:00"), "Mac");
        assert_eq!(exact["gaps"], json!([]), "nothing asked again");

        let mut login = draft("2026-12-18 18:00");
        login.look = Some(Look::Login);
        let card = draft_card(&l, &login, "Mac");
        assert_eq!(card["blocked"], true);
        assert!(card["warnings"][0].as_str().unwrap().contains("sign-in"), "{card}");
        let mut empty = draft("2026-12-18 18:00");
        empty.look = Some(Look::NoItems);
        assert!(draft_card(&l, &empty, "Mac")["warnings"][0].as_str().unwrap().contains("RSS"));
    }

    #[test]
    fn a_waiting_card_says_how_its_request_stands() {
        let l = Locale::new("ko");
        let mut d = draft("2026-12-18 18:00");
        d.answer(&Answers::default(), chrono::NaiveDateTime::default(), &LocalZone).unwrap();
        // A fixed clock before its end (the 18th), so the test reads the same whatever day it runs.
        let asked = chrono::DateTime::parse_from_rfc3339("2026-12-17T10:00:00Z").unwrap().with_timezone(&Utc);
        let mut record = OnceRecord::of(&d, "w:app:t:once-abcdef12", asked);
        record.looked(asked, 60);
        let card = waiting_card(&l, &record, OnceStatus::Watching, Some("HTTP 500".into()), true);
        assert_eq!(card["status"], "watching");
        assert!(card["why"].is_null(), "a reason only when it could not check");
        assert!(card["lastCheck"].is_string() && card["nextCheck"].is_string());
        assert_eq!(card["entry"], "e1");
        assert_eq!(card["untilWords"], "12월 18일 금요일 오후 6시");
        let unreachable = waiting_card(&l, &record, OnceStatus::Unreachable, Some("HTTP 500".into()), true);
        assert_eq!(unreachable["why"], "HTTP 500");
        record.arrive("h", "Sign-up open", None, "web:swim", asked + chrono::Duration::hours(2), false, &LocalZone);
        let met = waiting_card(&l, &record, OnceStatus::Met, None, false);
        assert_eq!(met["status"], "met");
        assert!(met["nextCheck"].is_null(), "an ended request looks no more");
        assert_eq!(met["result"]["to"], serde_json::to_value(Delivered::Reports).unwrap());
    }

    #[test]
    fn a_found_line_is_the_page_s_new_line_or_the_item_s_title() {
        let mut event = TriggerEvent { title: "Pool notices".into(), ..TriggerEvent::default() };
        assert_eq!(found_line(&event), "Pool notices");
        event.fields.insert("web.diff".into(), "\n  December sign-up open \nmore".into());
        assert_eq!(found_line(&event), "December sign-up open");
    }
}

#[cfg(test)]
mod start_refusal_tests {
    use super::start_refusal;
    use mighty_core::automation::once::{Look, OnceDraft};
    use mighty_core::automation::recurrence::LocalZone;
    use mighty_core::bot_spec::BotSpec;

    fn draft(url: &str) -> OnceDraft {
        let spec = format!(
            r#"{{"name":"kong","addJobs":true,"triggers":[{{"on":{{"type":"web","url":"{url}","keywords":["sign-up"]}},"prompt":"","policy":{{"maxRuns":1,"until":"2026-12-18 18:00"}}}}]}}"#
        );
        let spec = BotSpec::parse(&spec).unwrap();
        let now = chrono::NaiveDateTime::parse_from_str("2026-12-17 10:00", "%Y-%m-%d %H:%M").unwrap();
        OnceDraft::from_trigger("abcdef1234", "kong", "p1", None, "", &spec.triggers[0], now, &LocalZone)
    }

    /// MC-446: nothing is registered while the address is still being looked at, nor on a look that found a sign-in or no posts to
    /// tell apart; a look that found posts lets it start.
    #[test]
    fn nothing_starts_before_the_look_or_on_a_blocking_one() {
        let mut d = draft("https://example.com/notice");
        assert_eq!(start_refusal(&d), Some("botOnce.error.looking"), "the look has not come back");
        d.look = Some(Look::Login);
        assert_eq!(start_refusal(&d), Some("botOnce.error.blocked"));
        d.look = Some(Look::NoItems);
        assert_eq!(start_refusal(&d), Some("botOnce.error.blocked"));
        d.look = Some(Look::Items { items: 5, feed: false });
        assert_eq!(start_refusal(&d), None);
    }
}

#[cfg(test)]
mod look_tests {
    use super::*;

    /// MC-446: the look before 이대로 시작 reads the page as the watch will: posts outside the part the selector watches do not pass it.
    #[test]
    fn the_look_reads_only_the_part_the_watch_watches() {
        let page = br#"<html><body>
            <div id="news"><p>Opening hours changed</p><p>New parking rules</p><p>Holiday notice</p></div>
            <div id="posts"></div>
        </body></html>"#;
        let ct = Some("text/html");
        assert!(matches!(look_of(WebMode::Auto, None, ct, page), Look::Items { .. }), "the whole page has posts");
        assert_eq!(look_of(WebMode::Page, Some("#posts"), ct, page), Look::NoItems, "the watched part has none");
        assert!(matches!(look_of(WebMode::Page, Some("#news"), ct, page), Look::Items { .. }));
    }

    /// MC-446: a feed watch is looked at as a feed: a page that is no feed says it has nothing to tell apart.
    #[test]
    fn a_feed_watch_is_looked_at_as_a_feed() {
        let page = b"<html><body><p>one</p><p>two</p><p>three</p></body></html>";
        assert!(matches!(look_of(WebMode::Auto, None, Some("text/html"), page), Look::Items { .. }));
        let feed = look_of(WebMode::Feed, None, Some("text/html"), page);
        assert!(!matches!(feed, Look::Items { feed: true, .. }), "{feed:?}");
    }

    /// MC-446: what the look before 이대로 시작 saw is the watch's starting point: a post that comes after it, before the watch's first
    /// look, is new; a page it could not read gives none (the watch then starts from its own first look, as before).
    #[test]
    fn the_look_before_the_start_is_the_watch_s_starting_point() {
        let url = "https://swim.example.com/notice";
        let before = b"<html><body><p>Opening hours changed</p><p>Holiday notice</p></body></html>";
        let seen = Seen { url, etag: Some("\"v1\""), last_modified: None };
        let (look, baseline) = seen_of(&seen, WebMode::Auto, None, Some("text/html"), before);
        assert!(matches!(look, Look::Items { .. }));
        let mut state = baseline.expect("a readable page is the starting point");
        assert_eq!(state.etag.as_deref(), Some("\"v1\""));
        let after =
            b"<html><body><p>Opening hours changed</p><p>Holiday notice</p><p>Swimming class sign-up opens Friday</p></body></html>";
        let events = state.observe(url, WebMode::Auto, None, &["sign-up".into()], Some("text/html"), after);
        assert_eq!(events.len(), 1, "the post that came after the look is new");
        let mut fresh = web_watch::WebWatchState::default();
        assert!(
            fresh.observe(url, WebMode::Auto, None, &["sign-up".into()], Some("text/html"), after).is_empty(),
            "without it, taken as old"
        );
        let login = b"<html><body><form><input type=\"password\"></form></body></html>";
        assert!(seen_of(&seen, WebMode::Auto, None, Some("text/html"), login).1.is_none());
    }
}
