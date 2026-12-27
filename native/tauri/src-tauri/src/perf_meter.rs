//! MC-299: the app's everyday performance record and the counters the perf scenario (perf.rs) reads.
//!
//! - Every host → page message (host.rs' outbox, surface.rs' pushes) is counted by its kind: how many and how many bytes of JSON. One
//!   lock and a map lookup per message, no allocation once a kind has been seen.
//! - The page reports its long tasks (100 ms or more; the page's `app/longTasks.ts`) through `perfLongTasks`: how many and the longest.
//!   MC-328: a report is dropped when the main window could not be seen at any time it may cover ([`REPORT_SPAN`]: the Mac's occlusion
//!   state and its displays' sleep, [`watch_window`]). WebKit then holds the page's 1 s probe timer back to about 2 s while
//!   `document.hidden` stays false, and every probe read as a ~1.2 s task (153 five-minute lines of 0.7.7 with `long tasks 150 max
//!   ~1180ms sampled`, the display asleep).
//! - Every 5 minutes one line goes to `<data>/perf.log`, the file the diagnostics bundle already takes: the host's and the page
//!   engine's resident memory, CPU and wakeups ([`crate::platform::process_usage`]), the pushes' bytes a second and the long tasks since
//!   the line before. Nothing leaves the computer; the file is moved to `perf.log.1` past 1 MiB. Not in a smoke, whose profile is
//!   compared file by file (the perf scenario writes one line itself at its end).
//!
//! The line has no " ms " in it, so the perf scenario's step reader (`perf::log_steps`) passes over it.

use std::collections::HashMap;
use std::io::Write as _;
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use mighty_platform::usage::{ProcessUsage, Rate, rate};
use serde_json::{Value, json};

use crate::host::{Host, Registry, lock};
use crate::methods::{flag, number};

/// How often the everyday line is written.
pub const INTERVAL: Duration = Duration::from_secs(5 * 60);
/// perf.log moves aside past this.
const MAX_BYTES: u64 = 1024 * 1024;
/// The kinds a phase's push volume lists, the most bytes first.
#[cfg_attr(not(feature = "dev-harness"), allow(dead_code))]
const TOP_KINDS: usize = 8;

// ── the pushes ──

/// Each kind's messages and bytes since the app started.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Pushes(HashMap<String, (u64, u64)>);

static PUSHES: LazyLock<Mutex<Pushes>> = LazyLock::new(Default::default);

/// One host → page message of `kind`, `bytes` of JSON long.
pub fn pushed(kind: &str, bytes: usize) {
    lock(&PUSHES).add(kind, bytes as u64);
}

/// Every kind's count now (the scenario and the everyday line take the difference of two).
pub fn pushes() -> Pushes {
    lock(&PUSHES).clone()
}

impl Pushes {
    fn add(&mut self, kind: &str, bytes: u64) {
        match self.0.get_mut(kind) {
            Some((count, total)) => {
                *count += 1;
                *total += bytes;
            }
            None => {
                self.0.insert(kind.to_string(), (1, bytes));
            }
        }
    }

    /// All kinds' messages and bytes.
    pub fn totals(&self) -> (u64, u64) {
        self.0.values().fold((0, 0), |(c, b), (count, bytes)| (c + count, b + bytes))
    }

    /// What was pushed after `before`, by kind.
    pub fn since(&self, before: &Pushes) -> Pushes {
        let mut out = Pushes::default();
        for (kind, (count, bytes)) in &self.0 {
            let (was_count, was_bytes) = before.0.get(kind).copied().unwrap_or_default();
            if *count > was_count {
                out.0.insert(kind.clone(), (count - was_count, bytes.saturating_sub(was_bytes)));
            }
        }
        out
    }

    /// The scenario's `pushVolume`: the messages, the bytes, the bytes a second over `seconds` and the kinds that sent the most bytes.
    #[cfg_attr(not(feature = "dev-harness"), allow(dead_code))]
    pub fn json(&self, seconds: f64) -> Value {
        let (count, bytes) = self.totals();
        let mut kinds: Vec<(&String, &(u64, u64))> = self.0.iter().collect();
        kinds.sort_by(|a, b| b.1.1.cmp(&a.1.1).then(b.1.0.cmp(&a.1.0)).then(a.0.cmp(b.0)));
        let top: Vec<Value> = kinds
            .into_iter()
            .take(TOP_KINDS)
            .map(|(kind, (count, bytes))| json!({"kind": kind, "pushes": count, "bytes": bytes}))
            .collect();
        let per_second = if seconds > 0.0 { round1(bytes as f64 / seconds) } else { 0.0 };
        json!({"pushes": count, "bytes": bytes, "bytesPerSecond": per_second, "top": top})
    }
}

// ── the page's long tasks ──

/// The page's long tasks since they were last taken.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct LongTasks {
    pub count: u64,
    pub max_ms: f64,
    /// Seen by the page's timer rather than the Long Tasks API (WebKit has none): a lower bound.
    pub sampled: bool,
}

static LONG_TASKS: Mutex<LongTasks> = Mutex::new(LongTasks { count: 0, max_ms: 0.0, sampled: false });

/// The time a page report may cover: its 10 s delay after the first task (`REPORT_DELAY_MS`), a probe's second and some slack.
pub const REPORT_SPAN: Duration = Duration::from_secs(13);

/// Whether the main window can be seen, and since when it has been (None: not since it last could not be, or never told).
#[derive(Debug, Clone, Copy)]
struct WindowSeen {
    visible: bool,
    since: Option<Instant>,
}

static WINDOW: Mutex<WindowSeen> = Mutex::new(WindowSeen { visible: true, since: None });

impl WindowSeen {
    fn set(&mut self, visible: bool, now: Instant) {
        if self.visible != visible {
            *self = WindowSeen { visible, since: visible.then_some(now) };
        }
    }

    /// A report arriving `now` counts: the window was seen the whole [`REPORT_SPAN`] before it.
    fn seen_through(&self, now: Instant) -> bool {
        self.visible && self.since.is_none_or(|since| now.saturating_duration_since(since) >= REPORT_SPAN)
    }
}

/// The main window can be seen (`true`) or cannot (MC-328; told by [`watch_window`]).
pub fn window_visible(visible: bool) {
    lock(&WINDOW).set(visible, Instant::now());
}

/// MC-328: follows the main window's visibility for the long tasks and the host's clocks (`Host::set_window_occluded`). Not in a smoke
/// (a CI runner's window may count as covered; the smoke's timings stay as they were).
pub fn watch_window(host: &Arc<Host>, window: &tauri::Window<crate::host::Shell>) {
    if host.smoke.is_some() {
        return;
    }
    let weak = Arc::downgrade(host);
    let seen = Arc::new(move |visible: bool| {
        window_visible(visible);
        if let Some(host) = weak.upgrade() {
            host.set_window_occluded(!visible);
        }
    });
    if let Err(error) = crate::platform::watch_window_visible(window, seen) {
        host.log.line(&format!("window visibility: {error}"));
    }
}

fn add_long_tasks(count: f64, max_ms: f64, sampled: bool) {
    if !lock(&WINDOW).seen_through(Instant::now()) {
        return;
    }
    // The page's numbers, kept within what a page can mean (a report is at most a few minutes of tasks).
    let count = if count.is_finite() { count.clamp(0.0, 1_000_000.0) as u64 } else { 0 };
    let max_ms = if max_ms.is_finite() { max_ms.clamp(0.0, 3_600_000.0) } else { 0.0 };
    if count == 0 {
        return;
    }
    let mut tasks = lock(&LONG_TASKS);
    tasks.count += count;
    tasks.max_ms = tasks.max_ms.max(max_ms);
    tasks.sampled |= sampled;
}

fn take_long_tasks() -> LongTasks {
    std::mem::take(&mut *lock(&LONG_TASKS))
}

pub fn register(methods: &mut Registry) {
    // The page's long tasks since its last report (`app/longTasks.ts`): `{count, maxMs, sampled}`.
    methods.add("perfLongTasks", |_host: Arc<Host>, args| async move {
        add_long_tasks(number(&args, "count").unwrap_or(0.0), number(&args, "maxMs").unwrap_or(0.0), flag(&args, "sampled"));
        Ok(Value::Null)
    });
}

// ── the everyday line ──

/// What the last line was measured from.
struct Mark {
    at: Instant,
    usage: ProcessUsage,
    pushes: Pushes,
}

static LAST: Mutex<Option<Mark>> = Mutex::new(None);

/// The everyday record: a line every [`INTERVAL`], from the start of the app (not in a smoke).
pub fn start(host: &Arc<Host>) {
    if host.smoke.is_some() {
        return;
    }
    let host = host.clone();
    let _ = std::thread::Builder::new().name("perf-usage".into()).spawn(move || {
        begin();
        while host.wait_or_close(INTERVAL) {
            write_line(&host.data_dir.join("perf.log"));
        }
    });
}

/// Takes the starting point of the next line now.
pub fn begin() {
    let mark = Mark { at: Instant::now(), usage: crate::platform::process_usage(), pushes: pushes() };
    let _ = take_long_tasks();
    *lock(&LAST) = Some(mark);
}

/// Writes the line for the time since the last one (or since [`begin`]) to `path`, and returns it.
pub fn write_line(path: &Path) -> String {
    let now = Mark { at: Instant::now(), usage: crate::platform::process_usage(), pushes: pushes() };
    let long = take_long_tasks();
    let text = {
        let mut last = lock(&LAST);
        let text = match last.as_ref() {
            Some(before) => line(before.at, &before.usage, &before.pushes, &now, long),
            None => line(now.at, &now.usage, &now.pushes, &now, long),
        };
        *last = Some(now);
        text
    };
    append(path, &text);
    text
}

/// One line: `usage` over the seconds since `from`: the host, the web processes, the pushes and the long tasks.
fn line(from: Instant, before: &ProcessUsage, pushes_before: &Pushes, now: &Mark, long: LongTasks) -> String {
    let seconds = now.at.duration_since(from).as_secs_f64();
    let host = rate(before.host, now.usage.host, seconds);
    let web = rate(before.web, now.usage.web, seconds);
    let (count, bytes) = now.pushes.since(pushes_before).totals();
    let per = |x: u64| if seconds > 0.0 { x as f64 / seconds } else { 0.0 };
    // The web processes could not be looked for (a Mac without the call that finds them): unknown, not none.
    let web = if before.web_known && now.usage.web_known {
        format!("x{} {}", now.usage.web_processes, part(&web))
    } else {
        "unknown".to_string()
    };
    format!(
        "    usage   over {:.0} s | host {} | web {} | push {:.1} KB/s {:.1}/s | long tasks {} max {:.0}ms{}",
        seconds,
        part(&host),
        web,
        per(bytes) / 1024.0,
        per(count),
        long.count,
        long.max_ms,
        if long.sampled { " sampled" } else { "" }
    )
}

fn part(rate: &Rate) -> String {
    let wake = rate.wakeups_per_second.map_or_else(|| "-".to_string(), |w| format!("{w:.1}/s"));
    format!("rss {:.1} MB cpu {:.2}% wake {wake}", rate.rss_bytes as f64 / 1_048_576.0, rate.cpu_percent)
}

fn append(path: &Path, text: &str) {
    if std::fs::metadata(path).is_ok_and(|m| m.len() > MAX_BYTES) {
        let _ = std::fs::rename(path, path.with_extension("log.1"));
    }
    let stamp = chrono::Local::now().format("%Y-%m-%dT%H:%M:%S%.3f");
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{stamp} {text}");
    }
}

pub fn round1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

#[cfg(test)]
mod tests {
    use mighty_platform::usage::Usage;

    use super::*;

    #[test]
    fn pushes_are_counted_by_kind_and_a_difference_keeps_only_what_moved() {
        let mut before = Pushes::default();
        before.add("delta", 100);
        let mut after = before.clone();
        after.add("delta", 50);
        after.add("delta", 70);
        after.add("result", 10);
        after.add("snapshot", 5000);
        let moved = after.since(&before);
        assert_eq!(moved.totals(), (4, 5130));
        let volume = moved.json(2.0);
        assert_eq!(volume["pushes"], 4);
        assert_eq!(volume["bytes"], 5130);
        assert_eq!(volume["bytesPerSecond"], 2565.0);
        assert_eq!(volume["top"][0], json!({"kind": "snapshot", "pushes": 1, "bytes": 5000}));
        assert_eq!(volume["top"][1], json!({"kind": "delta", "pushes": 2, "bytes": 120}));
        assert!(Pushes::default().since(&after).totals() == (0, 0), "nothing new is nothing");
    }

    #[test]
    fn the_top_kinds_are_capped() {
        let mut pushes = Pushes::default();
        for k in 0..20 {
            pushes.add(&format!("k{k:02}"), k);
        }
        let top = pushes.json(1.0)["top"].as_array().unwrap().clone();
        assert_eq!(top.len(), TOP_KINDS);
        assert_eq!(top[0]["kind"], "k19");
    }

    #[test]
    fn a_report_counts_only_when_the_window_was_seen_through_its_span() {
        let start = Instant::now();
        let mut seen = WindowSeen { visible: true, since: None };
        assert!(seen.seen_through(start), "never told: seen");
        seen.set(false, start);
        assert!(!seen.seen_through(start + Duration::from_secs(60)), "covered or asleep");
        let back = start + Duration::from_secs(100);
        seen.set(true, back);
        assert!(!seen.seen_through(back + Duration::from_secs(5)), "a report may cover the time before it showed");
        seen.set(true, back + Duration::from_secs(10));
        assert!(seen.seen_through(back + REPORT_SPAN), "a second `visible` does not start the span again");
    }

    #[test]
    fn the_page_s_long_tasks_add_up_until_taken_and_odd_numbers_are_kept_in_range() {
        let _ = take_long_tasks();
        add_long_tasks(2.0, 120.0, false);
        add_long_tasks(1.0, 340.5, true);
        add_long_tasks(0.0, 9999.0, false);
        add_long_tasks(f64::NAN, 1.0, false);
        assert_eq!(take_long_tasks(), LongTasks { count: 3, max_ms: 340.5, sampled: true });
        assert_eq!(take_long_tasks(), LongTasks::default());
    }

    #[test]
    fn the_everyday_line_reads_as_written_and_has_no_step_in_it() {
        let from = Instant::now() - Duration::from_secs(300);
        let mb = 1_048_576;
        let before = ProcessUsage {
            host: Usage { rss_bytes: 100 * mb, cpu_ns: 0, wakeups: Some(0), idle_wakeups: Some(0) },
            web: Usage { rss_bytes: 0, cpu_ns: 0, wakeups: None, idle_wakeups: None },
            web_processes: 2,
            web_known: true,
        };
        let mut pushed = Pushes::default();
        pushed.add("delta", 300 * 1024);
        let now = Mark {
            at: from + Duration::from_secs(300),
            usage: ProcessUsage {
                host: Usage { rss_bytes: 200 * mb, cpu_ns: 3_000_000_000, wakeups: Some(3000), idle_wakeups: Some(30) },
                web: Usage { rss_bytes: 300 * mb, cpu_ns: 1_500_000_000, wakeups: None, idle_wakeups: None },
                web_processes: 3,
                web_known: true,
            },
            pushes: pushed,
        };
        let text = line(from, &before, &Pushes::default(), &now, LongTasks { count: 2, max_ms: 180.4, sampled: true });
        assert_eq!(
            text,
            "    usage   over 300 s | host rss 200.0 MB cpu 1.00% wake 10.0/s | web x3 rss 300.0 MB cpu 0.50% wake - | push 1.0 KB/s 0.0/s | long tasks 2 max 180ms sampled"
        );
        assert!(!text.contains(" ms "), "perf::log_steps would read it as a timed step");
        let unknown = Mark { usage: ProcessUsage { web_known: false, ..now.usage.clone() }, ..now };
        let text = line(from, &before, &Pushes::default(), &unknown, LongTasks::default());
        assert!(text.contains("| web unknown |"), "{text}");
    }

    #[test]
    fn the_line_is_appended_and_a_big_log_moves_aside() {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("mighty-perf-meter-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("perf.log");
        std::fs::write(&path, vec![b'x'; (MAX_BYTES + 1) as usize]).unwrap();
        append(&path, "    usage   one");
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.ends_with(" usage   one\n") && text.lines().count() == 1, "{text}");
        assert_eq!(std::fs::metadata(dir.join("perf.log.1")).unwrap().len(), MAX_BYTES + 1);
        let _ = std::fs::remove_dir_all(dir);
    }
}
