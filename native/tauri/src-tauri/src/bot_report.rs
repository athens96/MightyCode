//! MC-73: a bot's report of the work it just finished — its status (✅ ok · 📝 report · ⚠️ needs · ❌ failed), a one-line summary,
//! up to three items with their links, its cost, time and what fired it — kept for the report box (shell/ReportBox.tsx), its last
//! one on the bot's sidebar row, and appended to `<data>/bots/<handle>/reports/<date>.md`.
//!
//! A report comes three ways: the bot files it with mighty-terminal's `bot_report` tool; a schedule's or a trigger's run that ends
//! with none filed gets one made from its last answer; a run that fails or is skipped gets a ❌ one saying why. A report that says
//! what the last one of the same bot said is counted on that one (`repeat`) instead. ⚠️ and ❌ notify the person (the OS and the
//! phone); 📝 and ✅ wait in the box.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex};

use chrono::{DateTime, Local, Utc};
use mighty_core::automation::records::{RecordState, RunRecord};
use mighty_core::model::RequestSource;
use mighty_core::shell::SidebarReport;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::host::{Host, Registry};
use crate::methods::text as arg;

/// The most reports kept.
const MAX_REPORTS: usize = 400;
/// The longest summary and item line kept, in characters.
const SUMMARY_CHARS: usize = 200;
const ITEM_CHARS: usize = 300;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportItem {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub id: String,
    pub handle: String,
    #[serde(default)]
    pub pane: Option<String>,
    /// `ok`, `report`, `needs` or `failed`.
    pub status: String,
    pub summary: String,
    #[serde(default)]
    pub items: Vec<ReportItem>,
    /// RFC 3339.
    pub at: String,
    /// The run it reports (a schedule's or a trigger's), its job's name and what fired it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_url: Option<String>,
    #[serde(default)]
    pub read: bool,
    /// MC-582: the person answered what it asked, in its pane or on its card; it may still be unread in the box.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub answered: bool,
    /// 👍 (true) or 👎 (false).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumb: Option<bool>,
    /// MC-186: the one-line reason the person gave with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumb_reason: Option<String>,
    /// How many times in a row it said the same (1 for once).
    #[serde(default = "one")]
    pub repeat: u32,
    /// MC-90: the diagram's run of its pane the report is about (이동 aims at its request block).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
    /// MC-179: non-Git folder snapshot for this bot run (changed files and one-click revert).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<mighty_core::bot_snapshot::FolderSnapshotSummary>,
}

/// The newest run of `pane`'s diagram.
fn newest_run(host: &Host, pane: Option<&str>) -> Option<String> {
    let view = host.view();
    view.snapshot.session(pane?)?.graph_runs().iter().rev().find_map(|r| r.id.clone())
}

fn one() -> u32 {
    1
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Store {
    #[serde(default)]
    digest_time: Option<String>,
    #[serde(default)]
    digest_sent: Option<i64>,
    #[serde(default)]
    digest_ids: Vec<String>,
    reports: Vec<Report>,
}

static STORE: LazyLock<Mutex<Option<Store>>> = LazyLock::new(Default::default);

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn path(host: &Host) -> PathBuf {
    host.data_dir.join("bot-reports.json")
}

/// Runs `edit` over the reports (read from disk the first time) and saves them when it says so.
fn with_store<T>(host: &Host, edit: impl FnOnce(&mut Store) -> (T, bool)) -> T {
    let mut slot = lock(&STORE);
    let store = slot
        .get_or_insert_with(|| std::fs::read(path(host)).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default());
    let (out, changed) = edit(store);
    if changed && let Ok(bytes) = serde_json::to_vec(store) {
        let _ = mighty_core::automation::write_atomic(&path(host), &bytes);
    }
    out
}

fn cut(text: &str, max: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// MC-144: a bot's words without a line that holds a secret or what no one sees.
fn safe_text(text: &str) -> String {
    // MC-148: assignments, bearer values and key blocks too, as a bot's notes are kept.
    let (text, _) = mighty_core::shared_memory::sanitize_secrets_in_words(&mighty_core::automation::outside::clean(text));
    crate::git_workbench::redact_secret_text(&text)
}

/// MC-144: a link a report may carry: http or https, on one line, no secret in it.
fn safe_url(url: &str) -> Option<String> {
    let url = url.trim();
    let web = url.starts_with("https://") || url.starts_with("http://");
    // MC-148: a value handed over in the address, and a name and password before the host.
    let named = ["token", "password", "passwd", "secret", "api_key", "apikey", "key", "sig", "signature", "auth"];
    let secret = url.split(['?', '&', '#', ';']).skip(1).filter_map(|part| part.split_once('=')).any(|(name, value)| {
        let name = name.to_ascii_lowercase();
        !value.is_empty() && named.iter().any(|n| name == *n || name.ends_with(&format!("_{n}")) || name.ends_with(&format!("-{n}")))
    });
    let login = url.split_once("://").is_some_and(|(_, rest)| rest.split(['/', '?', '#']).next().unwrap_or_default().contains('@'));
    (web && !secret && !login && url.len() <= 2_000 && !url.contains(char::is_whitespace) && safe_text(url) == url).then(|| url.to_string())
}

/// The status a word names, `report` when it names none.
pub fn status_of(word: &str) -> &'static str {
    match word.trim() {
        "ok" => "ok",
        "needs" => "needs",
        "failed" => "failed",
        _ => "report",
    }
}

/// A report made from a run's last answer: ✅ when it said nothing (or `NO_REPLY`), else 📝 with its first sentence and the links in
/// it (three at most).
pub fn from_answer(answer: &str) -> (&'static str, String, Vec<ReportItem>) {
    match first_sentence(answer) {
        Some(sentence) => ("report", sentence, answer_links(answer.trim())),
        None => ("ok", String::new(), vec![]),
    }
}

/// The first sentence of an answer, past its headings and fences; None when it said nothing (or `NO_REPLY`).
pub fn first_sentence(answer: &str) -> Option<String> {
    let text = answer.trim();
    let quiet = text.is_empty() || text.lines().last().is_some_and(|l| l.trim().trim_matches(|c: char| c == '*' || c == '`') == "NO_REPLY");
    if quiet {
        return None;
    }
    let first = text.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with("```")).unwrap_or(text);
    // MC-443: a titled link in it reads as its title (`[공지](https://…)` → `공지`), so its address does not cut the sentence.
    let first = TITLED_LINK.replace_all(first.trim_start_matches(['-', '*', '>', ' ']), "$1");
    let first = first.as_ref();
    // The end of the first sentence, after its stop (a CJK `。` is three bytes, so the cut follows the character's own length); a
    // Latin stop ends it only before a space, never inside an address or a number.
    let stop = first
        .char_indices()
        .find(|&(at, c)| c == '。' || (matches!(c, '.' | '!' | '?') && first[at + 1..].starts_with(char::is_whitespace)));
    let sentence = match stop {
        Some((at, stop)) if at + stop.len_utf8() < first.len() && at > 10 => &first[..at + stop.len_utf8()],
        _ => first,
    };
    Some(cut(sentence, SUMMARY_CHARS))
}

/// MC-443: a titled markdown link (`[title](https://…)`, an image's `![alt](…)` too), its title and its address.
static TITLED_LINK: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r#"!?\[([^\]\n]*)\]\(\s*<?(https?://[^\s<>()]+(?:\([^\s<>()]*\)[^\s<>()]*)*)>?(?:\s+"[^"\n]*")?\s*\)"#)
        .expect("titled link pattern")
});
/// MC-443: an address written as it is.
static BARE_LINK: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r#"https?://[^\s<>"'`\[\]]+"#).expect("bare link pattern"));

/// An address without the stop, comma or closing bracket written after it (a bracket it opened itself stays).
fn trim_url(url: &str) -> &str {
    let mut url = url;
    loop {
        let trimmed = url.trim_end_matches(['.', ',', ';', ':', '!', '?']);
        let trimmed = match trimmed.strip_suffix(')') {
            Some(rest) if trimmed.matches('(').count() < trimmed.matches(')').count() => rest,
            _ => trimmed,
        };
        if trimmed.len() == url.len() {
            return url;
        }
        url = trimmed;
    }
}

/// MC-443: the links an answer names, in the order it names them (three at most): a titled markdown link with its title, an address
/// written as it is with the words of its line. Each address once (a title found for it later names it), only an http(s) one with no
/// secret in it (MC-144), and never an item without words.
fn answer_links(text: &str) -> Vec<ReportItem> {
    // Titled links blanked out (to the same length, so places stay) before the bare addresses are read, so none is read twice.
    let mut blank = text.to_string();
    let mut found: Vec<(usize, Option<String>, String)> = Vec::new();
    for link in TITLED_LINK.captures_iter(text) {
        let whole = link.get(0).expect("whole match");
        found.push((whole.start(), Some(link[1].to_string()), link[2].to_string()));
        blank.replace_range(whole.range(), &" ".repeat(whole.len()));
    }
    for bare in BARE_LINK.find_iter(&blank) {
        found.push((bare.start(), None, trim_url(bare.as_str()).to_string()));
    }
    found.sort_by_key(|(at, _, _)| *at);
    let words = |text: &str| -> String {
        let text = cut(&safe_text(text), ITEM_CHARS);
        text.trim_matches(|c: char| {
            c.is_whitespace() || matches!(c, '-' | '*' | '(' | ')' | ':' | '[' | ']' | '`' | '_' | '<' | '>' | '.' | ',' | ';')
        })
        .to_string()
    };
    // Each item and whether a title names it.
    let mut items: Vec<(ReportItem, bool)> = Vec::new();
    for (at, title, url) in found {
        let Some(url) = safe_url(&url) else { continue };
        let title = title.map(|t| words(&t)).filter(|t| !t.is_empty());
        if let Some((same, titled)) = items.iter_mut().find(|(i, _)| i.url.as_deref() == Some(url.as_str())) {
            if let Some(title) = title
                && !*titled
            {
                (same.text, *titled) = (title, true);
            }
            continue;
        }
        if items.len() == 3 {
            continue;
        }
        let titled = title.is_some();
        let text = title.unwrap_or_else(|| {
            let start = text[..at].rfind('\n').map_or(0, |n| n + 1);
            let end = text[at..].find('\n').map_or(text.len(), |n| at + n);
            let line = TITLED_LINK.replace_all(&text[start..end], "$1").replace(&url, "");
            Some(words(&line)).filter(|w| !w.is_empty()).unwrap_or_else(|| url.clone())
        });
        items.push((ReportItem { text, url: Some(url) }, titled));
    }
    items.into_iter().map(|(item, _)| item).collect()
}

/// MC-439: whether two reports are the same run's (its record, or with none the same job and diagram run): only those are
/// counted as one. Two runs that say the same stay apart, each with its own job, record and rerun; the box folds them when shown.
fn same_run(last: &Report, next: &Report) -> bool {
    match (&last.record, &next.record) {
        (Some(a), Some(b)) => a == b,
        (None, None) => last.job == next.job && last.run == next.run,
        _ => false,
    }
}

/// Whether `next` is `last` filed again (same bot and run, saying the same): it is counted on `last`.
/// Reports carrying a non-Git folder snapshot stay separate so each run's revert action stays accessible.
fn repeats(last: &Report, next: &Report) -> bool {
    last.snapshot.is_none()
        && next.snapshot.is_none()
        && same_run(last, next)
        && last.handle == next.handle
        && last.status == next.status
        && last.summary == next.summary
        && last.items == next.items
}

/// Keeps `report` (or counts it on the bot's last one when it says the same), writes it to the bot's reports file, and notifies the
/// person when it needs them or failed. The report kept.
pub fn keep(host: &Arc<Host>, report: Report) -> Report {
    let kept = with_store(host, |store| (store.keep(report), true));
    append_file(host, &kept);
    // MC-144: a muted bot's reports wait in the box without a notice.
    let muted = crate::automation::is_muted_bot(host, &kept.handle);
    if matches!(kept.status.as_str(), "needs" | "failed") && kept.repeat == 1 && !muted {
        notify(host, &kept);
    }
    host.log.line(&format!("bot report: @{} {} · {}", kept.handle, kept.status, kept.summary));
    host.schedule();
    kept
}

fn notify(host: &Arc<Host>, report: &Report) {
    let l = host.locale;
    let handle = [("handle", report.handle.as_str())];
    let title = if report.status == "needs" {
        l.get_with("bot.report.notify.needs", &handle)
    } else {
        l.get_with("bot.report.notify.failed", &handle)
    };
    crate::notifications::notify_custom(host, title.clone(), report.summary.clone());
    if report.status == "needs" {
        let question = mighty_remote::push::message::QUESTION;
        crate::mobile::ask_phones(host, question, &push_key(&report.id), &title, &report.summary, push_session(report));
    } else if let Some(push) = crate::mobile::push(host) {
        let _ = push.send_custom(mighty_remote::push::message::FAILED, &title, &report.summary, push_session(report));
    }
}

/// MC-107: a report with no pane (a skipped run) opens the phone's 봇 tab instead (a push without a session is dropped).
fn push_session(report: &Report) -> &str {
    report.pane.as_deref().unwrap_or(crate::phone_bots::REPORT_PUSH)
}

/// MC-580: names the phones' alert of the ⚠️ report `id`, taken down once the person read or answered it.
fn push_key(id: &str) -> String {
    format!("report:{id}")
}

/// The ⚠️ reports whose alert was taken down since the app started, so each new request in a bot's pane does not do it again.
static ANSWERED: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);

/// Taking an alert down costs a push, so only the newest ones are: at most this many at once, none older than [`ANSWERED_DAYS`].
const MAX_ANSWERED: usize = 20;
const ANSWERED_DAYS: i64 = 7;

/// The unread ⚠️ reports `which` takes, the newest first: those whose alert may still be on a phone.
fn waiting(reports: &[Report], now: DateTime<Utc>, which: impl Fn(&Report) -> bool) -> Vec<Report> {
    let since = (now - chrono::Duration::days(ANSWERED_DAYS)).timestamp_millis();
    let asks = |r: &&Report| r.status == "needs" && !r.read && activity(r) >= since && which(r);
    reports.iter().rev().filter(asks).take(MAX_ANSWERED).cloned().collect()
}

fn answered(host: &Host, reports: &[Report]) {
    for report in reports {
        // One that cannot go out now (remote access is off) is tried again at the next answer.
        if lock(&ANSWERED).insert(report.id.clone()) && !crate::mobile::answered(host, &push_key(&report.id), push_session(report)) {
            lock(&ANSWERED).remove(&report.id);
        }
    }
}

/// MC-580: a request goes to the bot's pane, as a run of its own or into the one that runs there. One a person wrote answers what the
/// bot asked there; a schedule's, a loop's or another agent's answers nothing. The reports stay unread in the box.
pub fn on_request(host: &Host, pane: &str, source: Option<&RequestSource>) {
    if source.is_some_and(|source| source.kind.by_person()) {
        answer(host, |r| r.pane.as_deref() == Some(pane));
    }
}

/// MC-580: what the ⚠️ report `id` asked was answered where it is asked besides the box.
pub fn settled(host: &Host, id: &str) {
    answer(host, |r| r.id == id);
}

/// The ⚠️ reports `which` takes were answered: kept so (MC-582: also when no phone can be told now), and told to the phones.
fn answer(host: &Host, which: impl Fn(&Report) -> bool) {
    let reports = with_store(host, |store| {
        let mut changed = false;
        for report in store.reports.iter_mut().filter(|r| asks(r) && which(r)) {
            report.answered = true;
            changed = true;
        }
        (waiting(&store.reports, Utc::now(), &which), changed)
    });
    answered(host, &reports);
}

/// Whether the ⚠️ report still waits for the person: neither read nor answered.
fn asks(report: &Report) -> bool {
    report.status == "needs" && !report.read && !report.answered
}

/// MC-582: the keys of the alerts the bots' questions wait under.
pub fn waiting_alerts(host: &Host) -> Vec<String> {
    with_store(host, |store| (store.reports.iter().filter(|r| asks(r)).map(|r| push_key(&r.id)).collect(), false))
}

/// `<data>/bots/<handle>/reports/<date>.md`: one section a report.
fn append_file(host: &Host, report: &Report) {
    use std::io::Write as _;
    let at = DateTime::parse_from_rfc3339(&report.at).map(|t| t.with_timezone(&Local)).unwrap_or_else(|_| Local::now());
    let folder = host.data_dir.join("bots").join(&report.handle).join("reports");
    if std::fs::create_dir_all(&folder).is_err() {
        return;
    }
    let mark = match report.status.as_str() {
        "ok" => "✅",
        "needs" => "⚠️",
        "failed" => "❌",
        _ => "📝",
    };
    let mut text = format!("\n## {} {mark} {}\n", at.format("%H:%M"), report.summary);
    if let Some(job) = &report.job {
        text.push_str(&format!("\n- {job}{}\n", report.reason.as_deref().map(|r| format!(" · {r}")).unwrap_or_default()));
    }
    for item in &report.items {
        match &item.url {
            Some(url) => text.push_str(&format!("- [{}]({url})\n", item.text)),
            None => text.push_str(&format!("- {}\n", item.text)),
        }
    }
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(folder.join(format!("{}.md", at.format("%Y-%m-%d")))) {
        let _ = file.write_all(text.as_bytes());
    }
}

/// The reports filed during a run, by pane: the run's end fills in its cost and time instead of making one.
static FILED: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);

/// mighty-terminal's `bot_report` from the agent in pane `caller`: `value` is the tool's checked JSON (status, summary, items).
pub fn file(host: &Arc<Host>, caller: &str, value: &str) -> Value {
    let args: Value = serde_json::from_str(value).unwrap_or_default();
    let handle = host.view().snapshot.session(caller).and_then(|p| p.bot.as_ref()).map(|b| b.handle.clone());
    let Some(handle) = handle else { return json!({ "refused": host.locale.get("bot.report.notABot") }) };
    let items: Vec<ReportItem> = args
        .get("items")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|i| {
                    // MC-144: what a bot writes goes to a file and to the phone: no secret and no link but http(s).
                    let text = cut(&safe_text(i.get("text").and_then(Value::as_str)?), ITEM_CHARS);
                    Some(ReportItem { text, url: i.get("url").and_then(Value::as_str).and_then(safe_url) })
                })
                .take(3)
                .collect()
        })
        .unwrap_or_default();
    // MC-140: what it keeps for its later conversations, and what no longer holds.
    let notes = |name: &str| -> Vec<String> {
        let list = args.get(name).and_then(Value::as_array);
        list.map(|l| l.iter().filter_map(Value::as_str).map(safe_text).collect()).unwrap_or_default()
    };
    let (remember, forget) = (notes("remember"), notes("forget"));
    let (kept_notes, dropped_notes) = match remember.is_empty() && forget.is_empty() {
        true => (0, 0),
        false => crate::bot_memory::change(host, caller, &remember, &forget),
    };
    if kept_notes + dropped_notes > 0 {
        host.log.line(&format!("bot memory: @{handle} kept {kept_notes} and dropped {dropped_notes}"));
    }
    // MC-184: a silent memory save's report keeps its notes and nothing else: no report box, no notice.
    if crate::bot_memory::flushing(host, caller) {
        return json!({ "kept": true, "status": "ok", "remembered": kept_notes, "forgotten": dropped_notes });
    }
    let record = crate::automation::fire::open_record_of(host, caller);
    let (job, reason, event_url) =
        record.as_ref().map(|r| (Some(r.name.clone()), Some(r.reason.clone()), r.event_url.clone())).unwrap_or_default();
    let report = Report {
        id: uuid::Uuid::new_v4().simple().to_string(),
        handle,
        pane: Some(caller.to_string()),
        status: status_of(args.get("status").and_then(Value::as_str).unwrap_or("report")).to_string(),
        summary: cut(&safe_text(args.get("summary").and_then(Value::as_str).unwrap_or_default()), SUMMARY_CHARS),
        items,
        at: Utc::now().to_rfc3339(),
        record: record.as_ref().map(|r| r.id.clone()),
        job,
        reason: reason.filter(|r| !r.is_empty()),
        cost_usd: None,
        seconds: None,
        event_url,
        read: false,
        answered: false,
        thumb: None,
        thumb_reason: None,
        repeat: 1,
        run: newest_run(host, Some(caller)),
        snapshot: None,
    };
    let kept = keep(host, report);
    if let Some(rec) = &record {
        lock(&FILED).insert(rec.id.clone(), kept.id.clone());
    }
    let mut answer = json!({ "kept": true, "status": kept.status });
    if !(remember.is_empty() && forget.is_empty()) {
        answer["remembered"] = json!(kept_notes);
        answer["forgotten"] = json!(dropped_notes);
    }
    answer
}

/// MC-140: what the bot's trigger `job` waited for did not come by its deadline: a ⚠️ report saying so (`words`), without a run.
pub fn missed(host: &Arc<Host>, handle: &str, job: &str, words: String) {
    let found = {
        let view = host.view();
        view.snapshot.bot_pane(handle).map(|p| (p.id().to_string(), p.bot.as_ref().map(|b| b.handle.clone())))
    };
    let Some((pane, Some(handle))) = found else { return };
    let report = Report {
        id: uuid::Uuid::new_v4().simple().to_string(),
        handle,
        pane: Some(pane),
        status: "needs".into(),
        summary: cut(&words, SUMMARY_CHARS),
        items: vec![],
        at: Utc::now().to_rfc3339(),
        record: None,
        job: Some(job.to_string()),
        reason: None,
        cost_usd: None,
        seconds: None,
        event_url: None,
        read: false,
        answered: false,
        thumb: None,
        thumb_reason: None,
        repeat: 1,
        run: None,
        snapshot: None,
    };
    keep(host, report);
}

/// MC-426: the bot's pane `pane` stopped on something only the person may decide (`words`): a ⚠️ report saying so, with its run. Its id.
pub fn needs_on_pane(host: &Arc<Host>, pane: &str, words: String) -> Option<String> {
    let handle = host.view().snapshot.session(pane).and_then(|p| p.bot.as_ref().map(|b| b.handle.clone()))?;
    let report = Report {
        id: uuid::Uuid::new_v4().simple().to_string(),
        handle,
        pane: Some(pane.to_string()),
        status: "needs".into(),
        summary: cut(&words, SUMMARY_CHARS),
        items: vec![],
        at: Utc::now().to_rfc3339(),
        record: None,
        job: None,
        reason: None,
        cost_usd: None,
        seconds: None,
        event_url: None,
        read: false,
        answered: false,
        thumb: None,
        thumb_reason: None,
        repeat: 1,
        run: newest_run(host, Some(pane)),
        snapshot: None,
    };
    Some(keep(host, report).id)
}

/// A schedule's or a trigger's run of a bot settled (finished, failed or skipped): fills in the report it filed, or makes one.
pub fn on_record(host: &Arc<Host>, record: &RunRecord) {
    let Some(handle) = handle_of(host, record) else { return };
    let seconds = record.finished_at.as_deref().and_then(|end| {
        let (a, b) = (DateTime::parse_from_rfc3339(&record.fired_at).ok()?, DateTime::parse_from_rfc3339(end).ok()?);
        u64::try_from((b - a).num_seconds()).ok()
    });
    // MC-445: the person asked for this run (지금 실행, 다시 실행).
    let by_hand = crate::automation::checks::take_asked(record);
    // The report the bot filed during this run: its cost and time.
    let filed = lock(&FILED).remove(&record.id);
    if let Some(id) = filed {
        let found = with_store(host, |store| match store.reports.iter_mut().find(|r| r.id == id) {
            Some(report) => {
                report.cost_usd = record.cost_usd;
                report.seconds = seconds;
                report.record = Some(record.id.clone());
                if record.snapshot.is_some() {
                    report.snapshot = record.snapshot.clone();
                }
                (Some(report.clone()), true)
            }
            None => (None, false),
        });
        if let Some(report) = found {
            // MC-445: what the look came to, by what the bot filed; a look that went through tells the windows it could not look in.
            if record.state == RecordState::Done {
                let kind = mighty_core::automation::checks::of_report_status(&report.status);
                crate::automation::checks::note_record(host, record, kind, true, by_hand);
                if kind.checked()
                    && let Some(words) = crate::automation::checks::tell(host, record)
                {
                    with_store(host, |store| match store.reports.iter_mut().find(|r| r.id == report.id) {
                        Some(kept) => {
                            kept.items.insert(0, ReportItem { text: words, url: None });
                            if kept.status == "ok" {
                                kept.status = "report".into();
                            }
                            ((), true)
                        }
                        None => ((), false),
                    });
                }
            }
            // MC-186: a long run that ended ok proposes a skill.
            crate::bot_skills::on_report_settled(host, &report, &record.kind);
            host.schedule();
            return;
        }
    }
    let failed = matches!(record.state, RecordState::Failed | RecordState::Skipped);
    if failed {
        // MC-445: a skip was noted where it was decided; a failed run is noted here (its ❌ report says it).
        if record.state == RecordState::Failed {
            crate::automation::checks::note_record(host, record, mighty_core::automation::checks::CheckKind::Failed, true, by_hand);
        }
        let why = record.error.clone().filter(|e| !e.trim().is_empty()).unwrap_or_else(|| host.locale.get("bot.report.failedNoWhy"));
        keep(host, made(host, record, &handle, seconds, "failed", cut(&why, SUMMARY_CHARS), vec![]));
        return;
    }
    let (host, record) = (host.clone(), record.clone());
    tauri::async_runtime::spawn(async move {
        let answer = match &record.pane {
            Some(pane) => crate::bot::answer(&host, pane).await.get("answer").and_then(Value::as_str).unwrap_or_default().to_string(),
            None => String::new(),
        };
        let (status, summary, items) = from_answer(&answer);
        let summary = if summary.is_empty() { host.locale.get("bot.report.nothing") } else { summary };
        // MC-445: an empty answer is never "nothing new", a look the person asked for says what and when, and a look that went
        // through tells once the windows it could not look in.
        let (status, summary, items) =
            match (record.state == RecordState::Done).then(|| crate::automation::checks::of_run(&host, &record, &answer, by_hand)) {
                Some(kind) => {
                    let told = if kind.checked() { crate::automation::checks::tell(&host, &record) } else { None };
                    checked_report(&host.locale, kind, by_hand, &record.name, Utc::now(), told, (status, summary, items))
                }
                None => (status, summary, items),
            };
        let kept = keep(&host, made(&host, &record, &handle, seconds, status, summary, items));
        crate::bot_skills::on_report_settled(&host, &kept, &record.kind);
    });
}

/// MC-445: a run's report by what its look came to (`kind`): an empty answer says so instead of "nothing to report", a look the
/// person asked for that found nothing says what it looked at and when, and `told` (the windows it could not look in) comes first.
pub(crate) fn checked_report(
    l: &mighty_core::locale::Locale,
    kind: mighty_core::automation::checks::CheckKind,
    by_hand: bool,
    target: &str,
    now: DateTime<Utc>,
    told: Option<String>,
    (status, summary, mut items): (&'static str, String, Vec<ReportItem>),
) -> (&'static str, String, Vec<ReportItem>) {
    use mighty_core::automation::checks::CheckKind;
    let (mut status, summary) = match kind {
        CheckKind::NoAnswer => ("report", l.get("checks.noAnswer.report")),
        CheckKind::NothingNew if by_hand => (status, crate::automation::checks::checked_nothing(l, target, now)),
        _ => (status, summary),
    };
    if let Some(words) = told {
        items.insert(0, ReportItem { text: words, url: None });
        // A quiet report that tells a window is one the person sees.
        if status == "ok" {
            status = "report";
        }
    }
    (status, summary, items)
}

/// MC-187: a `report` step: the bot `handle` says `words` for the run `record_id` of `job` (a report, nothing to answer).
pub fn from_step(host: &Arc<Host>, record_id: &str, job: &str, handle: &str, words: &str) -> Report {
    let pane = host.view().snapshot.bot_pane(handle).map(|p| p.id().to_string());
    let redacted = crate::git_workbench::redact_secret_text(words);
    let report = Report {
        id: uuid::Uuid::new_v4().simple().to_string(),
        handle: handle.to_string(),
        pane,
        status: "report".into(),
        summary: cut(&safe_text(&redacted), SUMMARY_CHARS),
        items: vec![],
        at: Utc::now().to_rfc3339(),
        record: Some(record_id.to_string()),
        job: Some(job.to_string()),
        reason: None,
        cost_usd: None,
        seconds: None,
        event_url: None,
        read: false,
        answered: false,
        thumb: None,
        thumb_reason: None,
        repeat: 1,
        run: None,
        snapshot: None,
    };
    keep(host, report)
}

/// A report of `record`'s run by the bot `handle`.
fn made(
    host: &Host,
    record: &RunRecord,
    handle: &str,
    seconds: Option<u64>,
    status: &str,
    summary: String,
    items: Vec<ReportItem>,
) -> Report {
    Report {
        id: uuid::Uuid::new_v4().simple().to_string(),
        handle: handle.to_string(),
        pane: record.pane.clone(),
        status: status.to_string(),
        summary,
        items,
        at: Utc::now().to_rfc3339(),
        record: Some(record.id.clone()),
        job: Some(record.name.clone()),
        reason: Some(record.reason.clone()).filter(|r| !r.is_empty()),
        cost_usd: record.cost_usd,
        seconds,
        event_url: record.event_url.clone(),
        read: false,
        answered: false,
        thumb: None,
        thumb_reason: None,
        repeat: 1,
        run: newest_run(host, record.pane.as_deref()),
        snapshot: record.snapshot.clone(),
    }
}

/// MC-179: marks any stored report referencing `snapshot_id` as reverted at `reverted_at`.
pub fn mark_snapshot_reverted(host: &Host, snapshot_id: &str, reverted_at: &str) {
    with_store(host, |store| {
        let mut changed = false;
        for report in &mut store.reports {
            if let Some(snap) = report.snapshot.as_mut()
                && snap.id == snapshot_id
            {
                snap.reverted_at = Some(reverted_at.to_string());
                changed = true;
            }
        }
        ((), changed)
    });
}

/// The bot a run was for: the bot of its pane, else (a skipped run, which has none) the `@handle` its job sends to.
fn handle_of(host: &Host, record: &RunRecord) -> Option<String> {
    let bot = record.pane.as_ref().and_then(|pane| host.view().snapshot.session(pane).and_then(|p| p.bot.clone()));
    if let Some(bot) = bot {
        return Some(bot.handle);
    }
    crate::automation::bot_of_record(record)
}

/// The bots' rows' last reports and the unread count, for the frame model.
pub fn decorate(host: &Host, model: &mut mighty_core::shell::ShellModel) {
    // MC-186: with the proposals waiting for the person's 적용 or 버리기.
    model.bot_reports_unread =
        with_store(host, |store| (store.reports.iter().filter(|r| unread(r)).count(), false)) + crate::bot_skills::waiting(host);
    last_reports(host, &mut model.bots);
}

/// A report that waits for the person: not read, and saying more than "nothing to do".
fn unread(report: &Report) -> bool {
    !report.read && report.status != "ok"
}

/// Each bot's last report, as its row shows it (the frame model's and MC-107's phone's).
pub fn last_reports(host: &Host, bots: &mut [mighty_core::shell::SidebarBot]) {
    with_store(host, |store| {
        for bot in bots.iter_mut() {
            bot.report = store
                .reports
                .iter()
                .rev()
                .find(|r| mighty_core::model::PaneBot::key(&r.handle) == mighty_core::model::PaneBot::key(&bot.handle))
                .map(|r| SidebarReport {
                    id: r.id.clone(),
                    status: r.status.clone(),
                    summary: r.summary.clone(),
                    at: r.at.clone(),
                    unread: unread(r),
                });
        }
        ((), false)
    });
}

/// MC-107: the newest reports first, at most `max`, of the bots `shown` takes (the phone sees only its workspaces' bots).
pub fn newest(host: &Host, max: usize, shown: impl Fn(&str) -> bool) -> Vec<Report> {
    with_store(host, |store| (newest_of(&store.reports, max, shown), false))
}

/// MC-443: a report's last activity (its `at`, which a report counted again moves), in milliseconds; the oldest when unreadable.
fn activity(report: &Report) -> i64 {
    DateTime::parse_from_rfc3339(&report.at).map_or(i64::MIN, |t| t.timestamp_millis())
}

/// MC-443: `newest` over `reports`: those `shown` takes first (what another bot or workspace filed never takes a place), then by
/// their last activity, the newest first (the later kept first at the same time), then at most `max`.
pub(crate) fn newest_of(reports: &[Report], max: usize, shown: impl Fn(&str) -> bool) -> Vec<Report> {
    let mut seen: Vec<(usize, &Report)> = reports.iter().enumerate().filter(|(_, r)| shown(&r.handle)).collect();
    seen.sort_by_cached_key(|(index, report)| std::cmp::Reverse((activity(report), *index)));
    seen.into_iter().take(max).map(|(_, r)| r.clone()).collect()
}

/// MC-107: what the reports are, cheaply (the phone reads them again when it moves). MC-443: every report's own changing parts —
/// a report counted again anywhere in the list, its cost and time filled in late, read, 👍 — not only the last one's.
pub fn digest(host: &Host) -> String {
    with_store(host, |store| (store_digest(store), false))
}

fn store_digest(store: &Store) -> String {
    use std::hash::{Hash, Hasher};
    let mut hash = std::hash::DefaultHasher::new();
    for r in &store.reports {
        (&r.id, &r.handle, &r.pane, &r.status, &r.summary, &r.at, &r.job, &r.reason, &r.event_url).hash(&mut hash);
        (r.repeat, r.read, r.thumb, r.seconds, r.cost_usd.map(f64::to_bits), r.record.is_some()).hash(&mut hash);
        r.snapshot.as_ref().map(|s| (&s.id, &s.reverted_at)).hash(&mut hash);
        for item in &r.items {
            (&item.text, &item.url).hash(&mut hash);
        }
    }
    (store.digest_sent, &store.digest_ids).hash(&mut hash);
    format!("{}\u{1f}{:016x}", store.reports.len(), hash.finish())
}

/// MC-492: the run `run` of a bot's pane cost `cost`: a report of it that is no schedule's or trigger's run (those take their record's
/// cost) and says no cost yet shows it, so a request's report carries its own run's cost, never another's.
pub fn run_cost(host: &Arc<Host>, run: &str, cost: f64) {
    let changed = with_store(host, |store| {
        let mut changed = false;
        for report in store.reports.iter_mut().filter(|r| r.run.as_deref() == Some(run) && r.record.is_none() && r.cost_usd.is_none()) {
            report.cost_usd = Some(cost);
            changed = true;
        }
        (changed, changed)
    });
    if changed {
        host.schedule();
    }
}

/// The report `id`, if it is kept.
pub fn find(host: &Host, id: &str) -> Option<Report> {
    with_store(host, |store| (store.reports.iter().find(|r| r.id == id).cloned(), false))
}

/// Read: one report (`id`), or every one when None.
pub fn mark_read(host: &Arc<Host>, id: Option<&str>) {
    let read = with_store(host, |store| {
        let read = waiting(&store.reports, Utc::now(), |r| id.is_none_or(|id| r.id == id));
        for report in store.reports.iter_mut().filter(|r| id.is_none_or(|id| r.id == id)) {
            report.read = true;
        }
        (read, true)
    });
    answered(host, &read);
    host.schedule();
}

/// 다시 실행: the run the report `id` came from, fired again (its words when it cannot be).
pub async fn rerun(host: &Arc<Host>, id: &str, shown: Option<&str>) -> Result<(), String> {
    let Some(report) = find(host, id) else { return Err(host.locale.get("automation.retry.gone")) };
    let kept = report.record.as_deref().and_then(crate::automation::record);
    let record = rerun_record(&report, kept.as_ref()).map_err(|key| host.locale.get(key))?;
    crate::automation::retry(host, &record, shown).await
}

/// MC-439: the record a report's 다시 실행 fires, or the words key saying why it does not: it has none, or the record kept is another
/// job's than the one the card names (an older box counted two jobs' same words on one card and kept the later one's run), and running
/// it would start what the person did not pick.
fn rerun_record(report: &Report, kept: Option<&RunRecord>) -> Result<String, &'static str> {
    let id = report.record.clone().ok_or("automation.retry.gone")?;
    match (kept, report.job.as_deref()) {
        (Some(record), Some(job)) if record.name != job => Err("bot.report.rerunMismatch"),
        _ => Ok(id),
    }
}

fn due(time: &str, last: Option<DateTime<Utc>>, now: DateTime<Local>) -> bool {
    let Ok(at) = chrono::NaiveTime::parse_from_str(time, "%H:%M") else { return false };
    now.time() >= at && last.is_none_or(|t| t.with_timezone(&Local).date_naive() < now.date_naive())
}

pub fn digest_deadline(host: &Host) -> Option<DateTime<Utc>> {
    with_store(host, |store| (store.next_digest(Local::now()), false))
}

impl Store {
    /// [`keep`]'s step on the list: `report` counted on the bot's last one when it repeats it, else kept (the oldest dropped past
    /// [`MAX_REPORTS`]). The report kept.
    fn keep(&mut self, report: Report) -> Report {
        if let Some(index) = self.reports.iter().rposition(|r| r.handle == report.handle)
            && repeats(&self.reports[index], &report)
        {
            // MC-443: counted again, it is the newest activity: it moves to the end, so the box, the phone's newest and the trim
            // of the oldest all see it as new, however many other bots' reports came between.
            let mut last = self.reports.remove(index);
            last.repeat += 1;
            last.at = report.at.clone();
            last.read = last.read && report.status == "ok";
            last.answered = false;
            last.cost_usd = report.cost_usd.or(last.cost_usd);
            last.seconds = report.seconds.or(last.seconds);
            last.run = report.run.clone().or(last.run.take());
            self.reports.push(last.clone());
            return last;
        }
        self.reports.push(report.clone());
        let over = self.reports.len().saturating_sub(MAX_REPORTS);
        self.reports.drain(..over);
        report
    }

    fn next_digest(&self, now: DateTime<Local>) -> Option<DateTime<Utc>> {
        let time = chrono::NaiveTime::parse_from_str(self.digest_time.as_deref()?, "%H:%M").ok()?;
        let today = now.date_naive();
        let sent = self.digest_sent.and_then(DateTime::from_timestamp_millis);
        let day = if sent.is_some_and(|s| s.with_timezone(&Local).date_naive() >= today) { today.succ_opt()? } else { today };
        // The first valid minute after a spring-forward gap, the first occurrence on a repeated hour.
        let start = day.and_time(time);
        (0..=180).find_map(|minutes| (start + chrono::Duration::minutes(minutes)).and_local_timezone(Local).earliest()).map(|d| d.to_utc())
    }

    fn collect_digest(&mut self, now: DateTime<Local>, muted: impl Fn(&str) -> bool) -> Option<usize> {
        let sent = self.digest_sent.and_then(DateTime::from_timestamp_millis);
        if !due(self.digest_time.as_deref()?, sent, now) {
            return None;
        }
        let since = sent.unwrap_or_else(|| now.to_utc() - chrono::Duration::days(1));
        self.digest_ids = self
            .reports
            .iter()
            .rev()
            .filter(|r| {
                r.status == "report"
                    && !r.read
                    && !r.pane.as_deref().is_some_and(&muted)
                    && DateTime::parse_from_rfc3339(&r.at).is_ok_and(|t| t > since && t <= now)
            })
            .map(|r| r.id.clone())
            .collect();
        self.digest_sent = Some(now.timestamp_millis());
        Some(self.digest_ids.len())
    }

    fn briefing(&self, visible: impl Fn(&Report) -> bool) -> Value {
        let Some(at) = self.digest_sent else { return Value::Null };
        let ids: std::collections::HashSet<_> = self.digest_ids.iter().collect();
        let rows: Vec<_> = self
            .reports
            .iter()
            .rev()
            .filter(|r| ids.contains(&r.id) && r.status == "report" && visible(r))
            .map(|r| json!({"id":r.id,"handle":r.handle,"summary":r.summary}))
            .collect();
        if rows.is_empty() { Value::Null } else { json!({"at":at,"rows":rows}) }
    }
}

pub fn briefing(host: &Host, visible: impl Fn(&Report) -> bool) -> Value {
    with_store(host, |store| (store.briefing(visible), false))
}

// Keep contents inside the paired channel. Shared notifications only mention a count.
pub fn daily_digest(host: &Arc<Host>) {
    let count = with_store(host, |store| {
        let count = store.collect_digest(Local::now(), crate::automation::is_muted);
        (count.unwrap_or_default(), count.is_some())
    });
    if count == 0 {
        return;
    }
    let title = host.locale.get("bot.report.digest");
    let body = host.locale.get_with("bot.report.digestCount", &[("count", &count.to_string())]);
    crate::notifications::notify_custom(host, title.clone(), body.clone());
    if let Some(push) = crate::mobile::push(host) {
        let _ = push.send_custom(mighty_remote::push::message::COMPLETED, &title, &body, crate::phone_bots::REPORT_PUSH);
    }
}

// Resolve only the run recorded with this report, never a later turn in the same pane.
#[cfg(test)]
mod digest_tests {
    use super::*;

    #[test]
    fn daily_local_time_once() {
        let now = Local::now();
        let mut store = Store::default();
        assert!(store.next_digest(now).is_none());
        store.digest_time = Some("12:34".into());
        let at = store.next_digest(now).unwrap().with_timezone(&Local);
        assert_eq!(at.date_naive(), now.date_naive());
        assert_eq!(at.format("%H:%M").to_string(), "12:34");
        store.digest_sent = Some(now.timestamp_millis());
        assert_eq!(store.next_digest(now).unwrap().with_timezone(&Local).date_naive(), now.date_naive().succ_opt().unwrap());
        assert!(due("00:00", None, now));
        assert!(!due("00:00", Some(now.to_utc()), now));
        assert!(!due("25:77", None, now));
    }

    #[test]
    fn briefing_is_scoped_and_never_includes_urgent_read_or_muted_reports() {
        let now = Local::now();
        let mut store = Store { digest_time: Some("00:00".into()), ..Default::default() };
        for (id, status) in
            [("a", "report"), ("b", "report"), ("read", "report"), ("quiet", "report"), ("failed", "failed"), ("needs", "needs")]
        {
            store.reports.push(
                serde_json::from_value(json!({
                    "id":id, "pane":id, "status":status, "handle":id, "summary":"summary", "read":id=="read",
                    "at":now.to_rfc3339(), "record":"local-only"
                }))
                .unwrap(),
            );
        }
        assert_eq!(store.collect_digest(now, |p| p == "quiet"), Some(2));
        assert_eq!(store.collect_digest(now, |_| false), None);
        assert_eq!(store.briefing(|r| r.handle == "a")["rows"], json!([{"id":"a","handle":"a","summary":"summary"}]));
        assert_eq!(store.briefing(|_| false), Value::Null);
        let loaded: Store = serde_json::from_slice(&serde_json::to_vec(&store).unwrap()).unwrap();
        assert_eq!(loaded.briefing(|_| true)["rows"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn report_uses_its_own_result() {
        let run = mighty_core::graph::MightyGraphRun { final_output: Some("**done**".into()), ..Default::default() };
        assert_eq!(report_detail(&run)["body"], "**done**");
    }
}

fn report_detail(run: &mighty_core::graph::MightyGraphRun) -> Value {
    let mut paths = std::collections::BTreeSet::new();
    for change in run.checkpoints().iter().filter(|c| c.kind != "start").flat_map(|c| &c.files) {
        if change.status == "D" {
            paths.remove(&change.path);
        } else {
            paths.insert(&change.path);
        }
    }
    let steps: Vec<_> = run.steps.iter().flatten().filter_map(|s| s.content.as_deref()).take(100).map(|s| cut(s, 300)).collect();
    let mut text = mighty_graph::view_model::result_texts(run);
    if text.is_empty()
        && let Some(answer) = mighty_core::model::answer_entry(run.root_entries())
    {
        text.push(answer.text().to_string());
    }
    let body: String = text.join("\n\n").chars().take(128_000).collect();
    json!({"body": body, "files": paths.into_iter().take(100).collect::<Vec<_>>(), "steps": steps})
}

pub fn register(methods: &mut Registry) {
    methods.add("botReportDetail", |host: Arc<Host>, args| async move {
        let Some(report) = arg(&args, "id").and_then(|id| find(&host, id)) else { return Ok(Value::Null) };
        let (Some(pane), Some(run)) = (report.pane, report.run) else { return Ok(Value::Null) };
        let loader = host.clone();
        let id = pane.clone();
        let _ = tauri::async_runtime::spawn_blocking(move || crate::bodies::ensure(&loader, &[id.as_str()])).await;
        let view = host.view();
        let Some(session) = view.snapshot.session(&pane) else { return Ok(Value::Null) };
        Ok(session.graph_runs().iter().find(|r| r.id.as_deref() == Some(run.as_str())).map(report_detail).unwrap_or(Value::Null))
    });
    methods.add("botReportDigest", |host: Arc<Host>, args| async move {
        let time = arg(&args, "time").unwrap_or("");
        if !time.is_empty() && (time.len() != 5 || chrono::NaiveTime::parse_from_str(time, "%H:%M").is_err()) {
            return Ok(json!(false));
        }
        with_store(&host, |store| {
            store.digest_time = (!time.is_empty()).then(|| time.to_owned());
            if time.is_empty() {
                store.digest_ids.clear();
            }
            ((), true)
        });
        crate::automation::digest_changed();
        Ok(json!(true))
    });
    // The report box: every report kept, the newest first.
    methods.add("botReports", |host: Arc<Host>, _args| async move {
        Ok(with_store(&host, |store| {
            (
                json!({
                    "reports": store.reports.iter().rev().collect::<Vec<_>>(),
                    "digestTime": store.digest_time,
                    "briefing": store.briefing(|_| true)
                }),
                false,
            )
        }))
    });
    // Read: one report (`id`), or every one.
    methods.add("botReportRead", |host: Arc<Host>, args| async move {
        mark_read(&host, arg(&args, "id"));
        Ok(Value::Null)
    });
    // 👍 / 👎 (`up`: true, false, or null to take it back). MC-186: with a one-line `reason`, kept as the bot's feedback (bot_skills.rs),
    // which may propose lines for its instructions or a skill.
    methods.add("botReportThumb", |host: Arc<Host>, args| async move {
        let (id, up) = (arg(&args, "id").map(str::to_string), args.get("up").and_then(Value::as_bool));
        let reason = mighty_core::bot_skills::line_of(arg(&args, "reason").unwrap_or_default(), crate::bot_skills::REASON_CHARS);
        let thumbed = with_store(&host, |store| {
            let found = store.reports.iter_mut().find(|r| Some(&r.id) == id.as_ref());
            let thumbed = found.map(|report| {
                report.thumb = up;
                report.thumb_reason = up.and(Some(reason.clone())).filter(|r| !r.is_empty());
                report.clone()
            });
            (thumbed, true)
        });
        if let Some(report) = thumbed {
            crate::bot_skills::on_thumb(&host, &report, up, &reason);
        }
        Ok(Value::Null)
    });
    // 다시 실행: the run the report came from, fired again.
    methods.add("botReportRerun", |host: Arc<Host>, args| async move {
        // MC-441: the desktop's screens always send the version their check showed: a yes without one is no yes to a check.
        Ok(match rerun(&host, arg(&args, "id").unwrap_or_default(), Some(arg(&args, "version").unwrap_or_default())).await {
            Ok(()) => json!({ "ok": true }),
            Err(words) => json!({ "error": words }),
        })
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_keeps_no_secret_in_its_words_or_links() {
        for (words, secret) in [
            ("token ghp_abcdefghijklmnopqrstuvwxyz0123456789", "ghp_abcdef"),
            ("Called it with Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.c2ln", "eyJhbGciOiJIUzI1NiJ9"),
            ("DB_PASSWORD=Tr0ub4dor-3xyz-99", "Tr0ub4dor"),
            ("the env has DEPLOY_TOKEN=9f8e7d6c5b4a39281706 set", "9f8e7d6c5b4a39281706"),
        ] {
            assert!(!safe_text(words).contains(secret), "{words} → {}", safe_text(words));
        }
        for url in ["https://h.example/d?token=9f8e7d6c", "https://h.example/d?a=1&access_token=x", "https://me:pw@h.example/"] {
            assert_eq!(safe_url(url), None, "{url}");
        }
        for url in ["https://github.com/a/b/pull/3", "https://h.example/d?page=2#token", "https://h.example/@me?x=a@b"] {
            assert_eq!(safe_url(url).as_deref(), Some(url));
        }
    }

    #[test]
    fn an_answer_makes_a_quiet_report_or_one_with_its_first_sentence_and_links() {
        assert_eq!(from_answer("  ").0, "ok");
        assert_eq!(from_answer("Nothing new today.\n\n**NO_REPLY**").0, "ok");
        let (status, summary, items) = from_answer(
            "## Review\nOne of the three open pull requests has a risky change. More below.\n- #412 double charge on retry https://github.com/o/r/pull/412\n- see (https://github.com/o/r/pull/418).\n- again https://github.com/o/r/pull/412",
        );
        assert_eq!(status, "report");
        assert_eq!(summary, "One of the three open pull requests has a risky change.");
        assert_eq!(items.len(), 2, "each link once: {items:?}");
        assert_eq!(items[0].url.as_deref(), Some("https://github.com/o/r/pull/412"));
        assert_eq!(items[0].text, "#412 double charge on retry");
        assert_eq!(items[1].url.as_deref(), Some("https://github.com/o/r/pull/418"));
    }

    #[test]
    fn a_first_sentence_ending_in_a_cjk_stop_is_cut_after_it() {
        let (_, summary, _) = from_answer("今天检查了三个打开的拉取请求并且没有发现问题。下面是详细内容。");
        assert_eq!(summary, "今天检查了三个打开的拉取请求并且没有发现问题。");
        let (_, summary, _) = from_answer("本日のレビューでは三つのプルリクエストを確認しました。詳細は以下です。");
        assert_eq!(summary, "本日のレビューでは三つのプルリクエストを確認しました。");
    }

    /// MC-580: the alerts taken down when the person reads or answers: only what still asks, the newest, and not what is long past.
    #[test]
    fn only_an_unread_question_of_the_last_days_is_taken_off_the_phones() {
        let now = Utc::now();
        let report = |id: &str, status: &str, pane: Option<&str>, days: i64| -> Report {
            let at = (now - chrono::Duration::days(days)).to_rfc3339();
            serde_json::from_value(
                json!({ "id": id, "handle": "콩이", "pane": pane, "status": status, "summary": id, "items": [], "at": at,
                "read": false, "repeat": 1 }),
            )
            .unwrap()
        };
        let ids = |found: Vec<Report>| found.into_iter().map(|r| r.id).collect::<Vec<_>>();
        let mut reports = vec![
            report("old", "needs", Some("p"), 8),
            report("first", "needs", Some("p"), 2),
            report("elsewhere", "needs", Some("q"), 1),
            report("failed", "failed", Some("p"), 1),
            report("read", "needs", Some("p"), 1),
            report("last", "needs", Some("p"), 0),
        ];
        reports[4].read = true;
        assert_eq!(ids(waiting(&reports, now, |r| r.pane.as_deref() == Some("p"))), ["last", "first"]);
        assert_eq!(ids(waiting(&reports, now, |_| true)), ["last", "elsewhere", "first"]);
        let many: Vec<Report> = (0..30).map(|n| report(&n.to_string(), "needs", None, 0)).collect();
        assert_eq!(waiting(&many, now, |_| true).len(), MAX_ANSWERED);
        assert_eq!(push_session(&many[0]), crate::phone_bots::REPORT_PUSH, "no pane: the 봇 tab");
        assert_eq!(push_session(&reports[0]), "p");
    }

    #[test]
    fn the_same_report_again_is_counted_and_a_status_word_is_read() {
        let report = |summary: &str| Report {
            id: "x".into(),
            handle: "콩이".into(),
            pane: None,
            status: "ok".into(),
            summary: summary.into(),
            items: vec![],
            at: String::new(),
            record: None,
            job: None,
            reason: None,
            cost_usd: None,
            seconds: None,
            event_url: None,
            read: false,
            answered: false,
            thumb: None,
            thumb_reason: None,
            repeat: 1,
            run: None,
            snapshot: None,
        };
        assert!(repeats(&report("nothing"), &report("nothing")));
        assert!(!repeats(&report("nothing"), &report("something")));
        assert_eq!((status_of("needs"), status_of("ok"), status_of("whatever")), ("needs", "ok", "report"));
        assert_eq!(cut(&"가".repeat(10), 5), "가가가가…");
    }

    fn of_job(job: &str, record: Option<&str>, status: &str) -> Report {
        Report {
            id: uuid::Uuid::new_v4().simple().to_string(),
            handle: "콩이".into(),
            pane: Some("p1".into()),
            status: status.into(),
            summary: "새 소식이 없었어요.".into(),
            items: vec![],
            at: Utc::now().to_rfc3339(),
            record: record.map(Into::into),
            job: Some(job.into()),
            reason: None,
            cost_usd: None,
            seconds: None,
            event_url: None,
            read: false,
            answered: false,
            thumb: None,
            thumb_reason: None,
            repeat: 1,
            run: Some("g1".into()),
            snapshot: None,
        }
    }

    #[test]
    fn two_jobs_saying_the_same_stay_two_reports_each_with_its_own_rerun() {
        let library = of_job("도서관 공지 확인", Some("r-library"), "report");
        let pool = of_job("수영장 공지 확인", Some("r-pool"), "report");
        assert!(!repeats(&library, &pool), "another job's run is never counted on this card");
        // Two runs of the same job that both need the person stay two (each notifies, reading one leaves the other).
        assert!(!repeats(&of_job("수영장 공지 확인", Some("r1"), "needs"), &of_job("수영장 공지 확인", Some("r2"), "needs")));
        // The same run filing it twice is counted once.
        assert!(repeats(&pool, &of_job("수영장 공지 확인", Some("r-pool"), "report")));
        // Without a record, the same job's same diagram run only.
        assert!(repeats(&of_job("x", None, "report"), &of_job("x", None, "report")));
        assert!(!repeats(&of_job("x", None, "report"), &Report { run: Some("g2".into()), ..of_job("x", None, "report") }));
        assert!(!repeats(&of_job("x", None, "needs"), &Report { run: None, ..of_job("x", None, "needs") }));
    }

    #[test]
    fn a_rerun_fires_the_card_s_own_job_or_says_why_it_cannot() {
        let record = |name: &str| -> RunRecord {
            serde_json::from_value(json!({
                "id": "r-pool", "workspace": "w", "name": name, "origin": "app", "kind": "schedule",
                "firedAt": "2026-12-16T00:10:00Z", "state": "done"
            }))
            .unwrap()
        };
        let pool = of_job("수영장 공지 확인", Some("r-pool"), "report");
        assert_eq!(rerun_record(&pool, Some(&record("수영장 공지 확인"))), Ok("r-pool".into()));
        // An older box paired the library card with the pool's run: it does not start the pool's.
        let mixed = of_job("도서관 공지 확인", Some("r-pool"), "report");
        assert_eq!(rerun_record(&mixed, Some(&record("수영장 공지 확인"))), Err("bot.report.rerunMismatch"));
        assert_eq!(rerun_record(&of_job("x", None, "report"), None), Err("automation.retry.gone"));
        // A record no longer kept is the retry's own "cannot run" answer.
        assert_eq!(rerun_record(&pool, None), Ok("r-pool".into()));
    }
}

#[cfg(test)]
mod mc443_tests {
    use super::*;

    fn filed(handle: &str, summary: &str, record: &str, at: &str) -> Report {
        Report {
            id: uuid::Uuid::new_v4().simple().to_string(),
            handle: handle.into(),
            pane: Some(format!("pane-{handle}")),
            status: "report".into(),
            summary: summary.into(),
            items: vec![],
            at: at.into(),
            record: Some(record.into()),
            job: Some("수영장 공지 확인".into()),
            reason: None,
            cost_usd: None,
            seconds: None,
            event_url: None,
            read: false,
            answered: false,
            thumb: None,
            thumb_reason: None,
            repeat: 1,
            run: Some("g1".into()),
            snapshot: None,
        }
    }

    fn minute(n: u32) -> String {
        format!("2026-12-16T{:02}:{:02}:00Z", 1 + n / 60, n % 60)
    }

    /// The same result filed again after 50 other bots' reports is the newest activity: first in the phone's newest 50 and in the
    /// box's order, counted once, and the change is noticed.
    #[test]
    fn a_result_counted_again_after_fifty_others_is_still_the_newest() {
        let mut store = Store::default();
        let pool = store.keep(filed("콩이", "수영장 신청 안내를 찾았어요.", "r-pool", &minute(0)));
        for n in 1..=50 {
            store.keep(filed(&format!("bot{n}"), &format!("other {n}"), &format!("r{n}"), &minute(n)));
        }
        assert!(!newest_of(&store.reports, 50, |_| true).iter().any(|r| r.id == pool.id), "50 newer reports push it out first");
        let before = store_digest(&store);
        let again = store.keep(filed("콩이", "수영장 신청 안내를 찾았어요.", "r-pool", &minute(51)));
        assert_eq!((again.id.as_str(), again.repeat, again.at.as_str()), (pool.id.as_str(), 2, minute(51).as_str()));
        assert_eq!(store.reports.len(), 51, "counted on the same card, not kept twice");
        let newest = newest_of(&store.reports, 50, |_| true);
        assert_eq!(newest[0].id, pool.id, "the repeat is the newest activity");
        assert_eq!(store.reports.last().map(|r| r.id.as_str()), Some(pool.id.as_str()), "the box (newest last) sees it too");
        assert_ne!(before, store_digest(&store), "the phone reads it again");
    }

    /// An older list (a repeat counted in place) is still ordered by activity, and ties keep the later kept first.
    #[test]
    fn the_newest_are_ordered_by_activity_not_by_place() {
        let reports = vec![
            filed("a", "a", "ra", &minute(9)),
            filed("b", "b", "rb", &minute(1)),
            filed("c", "c", "rc", &minute(1)),
            filed("d", "d", "rd", ""),
        ];
        let order: Vec<_> = newest_of(&reports, 10, |_| true).into_iter().map(|r| r.handle).collect();
        assert_eq!(order, ["a", "c", "b", "d"], "an unreadable time sinks to the end");
    }

    /// Only the bots shown take a place: the newest of another workspace never push the phone's own out of its limit.
    #[test]
    fn the_scope_is_applied_before_the_limit() {
        let mut reports = vec![filed("mine", "m", "rm", &minute(0))];
        reports.extend((1..=60).map(|n| filed("theirs", &format!("t{n}"), &format!("t{n}"), &minute(n))));
        let shown = newest_of(&reports, 50, |h| h == "mine");
        assert_eq!(shown.iter().map(|r| r.handle.as_str()).collect::<Vec<_>>(), ["mine"]);
        assert_eq!(newest_of(&reports, 50, |_| true).len(), 50);
    }

    /// The cost and time a run fills in after its report (and read, 👍) move the digest, though nothing else does.
    #[test]
    fn a_late_cost_or_time_moves_the_digest() {
        let mut store = Store::default();
        let first = store.keep(filed("콩이", "first", "r1", &minute(0)));
        store.keep(filed("두부", "second", "r2", &minute(1)));
        let base = store_digest(&store);
        assert_eq!(base, store_digest(&store));
        let index = store.reports.iter().position(|r| r.id == first.id).unwrap();
        store.reports[index].seconds = Some(42);
        let timed = store_digest(&store);
        assert_ne!(base, timed, "time filled in late on a report that is not the last");
        store.reports[index].cost_usd = Some(0.03);
        let costed = store_digest(&store);
        assert_ne!(timed, costed);
        store.reports[index].thumb = Some(true);
        assert_ne!(costed, store_digest(&store));
    }

    /// Titled links and bare addresses both become items, each address once (a title names it), and only safe http(s) ones.
    #[test]
    fn titled_and_bare_links_both_open_and_none_twice() {
        let (status, summary, items) = from_answer(
            "[수영장 신청 안내](https://city.example/pool/notice?id=7)를 찾았어요. 오전 10시 15분에 확인했어요.\n\
             - 신청서: https://city.example/pool/form\n\
             - 같은 공지 https://city.example/pool/notice?id=7\n\
             - [로그인](https://me:pw@city.example/x) [토큰](https://city.example/d?token=abc) [파일](./out/result.md)",
        );
        assert_eq!(status, "report");
        assert_eq!(summary, "수영장 신청 안내를 찾았어요.");
        assert_eq!(
            items,
            vec![
                ReportItem { text: "수영장 신청 안내".into(), url: Some("https://city.example/pool/notice?id=7".into()) },
                ReportItem { text: "신청서".into(), url: Some("https://city.example/pool/form".into()) },
            ]
        );
        // A bare address first, its title later: one item, named by the title.
        let (_, _, items) = from_answer("Found it: https://a.example/n.\nSee [공지 원문](https://a.example/n) for the rest.");
        assert_eq!(items, vec![ReportItem { text: "공지 원문".into(), url: Some("https://a.example/n".into()) }]);
        // An address alone on its line is named by itself, never an empty item; an empty title falls back the same way.
        let (_, _, items) = from_answer("Done today.\n<https://b.example/report>\n[](https://c.example/x)");
        assert_eq!(items.iter().map(|i| i.text.as_str()).collect::<Vec<_>>(), ["https://b.example/report", "https://c.example/x"]);
        // No link: no item; a bracketed address keeps its own brackets.
        assert!(from_answer("Nothing to open here.").2.is_empty());
        let (_, _, items) = from_answer("Read (https://en.example/wiki/A_(b)).");
        assert_eq!(items[0].url.as_deref(), Some("https://en.example/wiki/A_(b)"));
    }

    /// Three at most, in the order the answer names them.
    #[test]
    fn at_most_three_links_in_their_order() {
        let (_, _, items) =
            from_answer("Links:\n[one](https://x.example/1) https://x.example/2 [three](https://x.example/3) https://x.example/4");
        let urls: Vec<_> = items.iter().filter_map(|i| i.url.as_deref()).collect();
        assert_eq!(urls, ["https://x.example/1", "https://x.example/2", "https://x.example/3"]);
    }
}
