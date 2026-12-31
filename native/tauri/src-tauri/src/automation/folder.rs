//! MC-178: OS-event folder watch runtime (`TriggerSource::Folder`).
//!
//! Uses `notify::recommended_watcher` (FSEvents on macOS, ReadDirectoryChangesW on Windows, inotify on Linux) so the app
//! never busy-polls and stays idle with zero wake-ups when no files change.
//!
//! Safety & loop prevention:
//! - Debounces OS events until a file is quiet and its size stops changing (`debounce_secs`, default 4s).
//! - Ignores OS/app temporary files (`.DS_Store`, `.crdownload`, `.part`, `.tmp`, `.git/`, `.mighty/`, etc.).
//! - Enforces canonical path boundary (`folder_watch::is_within_root`) so symlinks escaping the watched folder are ignored.
//! - Suppresses self-write loops via [`folder_watch::LoopGuard`] (active bot run + post-run grace window + recent content hash
//!   deduplication for bot moves/renames) and works alongside default `oncePer: subject` (`<rel_path>@<hash>`) in `policy.rs`.
//!   Files that arrive while the bot runs are held, and once it is done those the person put there are delivered; the bot's own
//!   writes never are. Which are whose is told from the run's tool calls (MC-323, [`folder_watch::HeldEvidence`]): what they name,
//!   and whether a file appeared while one of them ran.
//! - MC-602: whether the bot ran is asked of when the file itself last changed ([`changed_at`]) as well as of when its events came:
//!   on a busy computer they can come after the bot's time is over.
//! - MC-605: a file that came before the run it was held for is the person's too, unless that run names it ([`run_told_by`]).
//!   What a run left in the folder is noted as it ends ([`note_left_files`]): a tag or a mode set on it later does not make it theirs.
//! - MC-103: with 앱이 꺼져 있어도 예약·트리거 실행 on, the app's quit keeps what each folder held ([`keep_baselines`]) and the next
//!   start compares: files that arrived while the app was closed fire then. Not kept while the bot runs, on in the daemon too, or
//!   has just ended (what it writes after the quit is its own) nor after a crash: the start then only learns what is there, as with
//!   the setting off. A list no watch has compared yet (the folder was away, a quick quit) and what stood in a place that could not
//!   be read are kept on for the start after.
//! - Stops cleanly when the bot sleeps, is deleted, is paused, or the app closes (dropping the `notify` watcher).

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant, SystemTime};

use mighty_core::automation::checks::CheckKind;
use mighty_core::automation::folder_watch::{
    self, DebounceQueue, FolderBaseline, FolderEventKind, HeldEvidence, HeldFile, LoopGuard, fingerprint_file, is_ignored_path,
    is_within_root, matches_patterns, resolve_folder,
};
use mighty_core::model::{AgentActivity, BackgroundWork, PaneBot};
use notify::event::ModifyKind;
use notify::{Event, EventKind, RecursiveMode, Watcher};
use tokio::sync::mpsc;

use super::Job;
use crate::host::Host;

/// Grace window after a bot finishes a run during which file writes in its watched folder are still treated as self-writes.
const SELF_WRITE_GRACE_MS: u64 = 4_000;
/// Maximum recent `(start, end + grace)` windows kept per bot.
const MAX_BOT_RUN_WINDOWS: usize = 64;
/// Maximum existing files scanned during initial baseline seeding.
const MAX_SEED_FILES: usize = 4_096;
/// Maximum places a start names as unread before it takes the whole folder for unread.
const MAX_UNREAD: usize = 256;
/// Maximum directory recursion depth when `recursive` is enabled.
const MAX_SEED_DEPTH: usize = 12;
/// Bounded channel capacity for raw OS notifications.
const RAW_EVENT_CAPACITY: usize = 512;
/// MC-323: how long before a tool call's start and after its end a file's event still counts as the tool's: the run's events and
/// the watcher's reach the host each on its own path, and the OS batches file events.
const TOOL_LEAD: Duration = Duration::from_secs(2);
const TOOL_SETTLE: Duration = Duration::from_secs(3);
/// MC-605: how much earlier than it was a file's change can be told: rounded down to the OS clock's tick (16 ms on Windows) and to the
/// watch's millisecond.
const CHANGE_TICK: Duration = Duration::from_millis(20);
/// MC-610: how far the wall clock and [`Instant`] may drift apart before a moment on both is kept, and how many are kept per bot.
const CLOCK_DRIFT: Duration = Duration::from_millis(1);
const MAX_CLOCK_MARKS: usize = 1_024;
/// Maximum ended tool calls `(start, end)` and tool-call subjects kept per bot.
const MAX_TOOL_WINDOWS: usize = 512;
const MAX_TOOL_SUBJECTS: usize = 256;

#[derive(Debug, Default)]
struct BotRunTracker {
    active_runs: usize,
    active_since: Option<Now>,
    windows: VecDeque<(Now, Instant)>,
    /// MC-610: the starts and ends of its runs and tool calls on both clocks, oldest first, for [`BotRunTracker::placed`]. Those
    /// between which the clocks ran alike are left out.
    marks: VecDeque<Now>,
    /// MC-323: the bot's tool calls running now (activity id to its start), those that ended, and what each was about (its command
    /// or path, with when it was last seen).
    tools: HashMap<String, Instant>,
    tool_windows: VecDeque<(Instant, Instant)>,
    tool_subjects: VecDeque<(Instant, String)>,
    /// The earliest a tool call reported only once ended can have started: the run's start or the activity before it.
    last_activity: Option<Instant>,
    /// MC-333: when the run first left a command running in the background (`nohup … &`, a background task). Its files come after
    /// its tool call ended, so from then until the run ends counts as a tool call's time.
    background_since: Option<Instant>,
    /// MC-605: the start of the first run that left such a command: it may still write files after that run.
    left_background: Option<Now>,
    /// MC-605: up to here a run may be missing from `windows`: one whose start was not seen, or one dropped for newer ones.
    unsure_until: Option<Instant>,
    /// MC-605: the files its tools left in the watched folders, as they were when the run ended ([`note_left_files`]).
    left: HashMap<PathBuf, LeftFile>,
}

impl BotRunTracker {
    fn mark(&mut self, now: Now) {
        // Read before another thread's, noted after it.
        if self.marks.back().is_some_and(|last| now.at < last.at) {
            return;
        }
        if let [.., first, last] = *self.marks.make_contiguous()
            && first.drift(last) <= CLOCK_DRIFT
            && first.drift(now) <= CLOCK_DRIFT
        {
            self.marks.pop_back();
        }
        self.marks.push_back(now);
        while self.marks.len() > MAX_CLOCK_MARKS {
            self.marks.pop_front();
        }
    }

    /// The stretches of time between the marks, the last one up to `now`.
    fn stretches(&self, now: Now) -> impl Iterator<Item = (Now, Now)> {
        let ends = self.marks.iter().skip(1).copied().chain(self.marks.back().filter(|last| last.at < now.at).map(|_| now));
        self.marks.iter().copied().zip(ends)
    }

    /// MC-610: when a file's `time` was, on the clock runs are timed by: between the marks around it, so it stays on its side of each
    /// run's and tool call's start and end though the computer slept or its clock was adjusted since. A time the wall clock showed
    /// twice (it was set back) is taken for a tool call's, else for a run's. None from before the computer started.
    fn placed(&self, time: SystemTime, now: Now) -> Option<Instant> {
        let first = self.marks.front().copied().unwrap_or(now);
        let shown =
            self.stretches(now).filter(|&(from, to)| earliest(from, to) <= time && time <= to.wall.max(from.wall + (to.at - from.at)));
        shown
            .map(|(from, to)| match to.at.checked_sub(to.since(time)) {
                Some(at) if at >= from.at && time <= to.wall => at,
                // Before the sleep or the adjustment.
                _ => (from.at + time.duration_since(from.wall).unwrap_or_default()).min(to.at),
            })
            .max_by_key(|&at| (self.tool_ran_between(at, at), self.active_at(at), at))
            .or_else(|| if time < first.wall { first.at.checked_sub(first.since(time)) } else { Some(now.at) })
    }

    /// MC-610: the earliest a file made since `start` can be stamped: earlier than `start` where the clock was set back since.
    fn earliest_since(&self, start: Now, now: Now) -> SystemTime {
        self.stretches(now).filter(|(from, _)| from.at >= start.at).map(|(from, to)| earliest(from, to)).fold(start.wall, SystemTime::min)
    }

    fn tool_ran_between(&self, from: Instant, to: Instant) -> bool {
        let lead = |start: Instant| start.checked_sub(TOOL_LEAD).unwrap_or(start);
        self.tool_windows.iter().any(|&(start, end)| lead(start) <= to && end + TOOL_SETTLE >= from)
            || self.tools.values().any(|&start| lead(start) <= to)
            || self.background_since.is_some_and(|start| lead(start) <= to)
    }

    fn active_at(&self, at: Instant) -> bool {
        // A change as the run began may be told a tick early.
        let at_most = at + CHANGE_TICK;
        (self.active_runs > 0 && self.active_since.is_some_and(|start| at_most >= start.at))
            || self.windows.iter().any(|&(start, end)| at_most >= start.at && at <= end)
    }
}

/// The earliest the wall clock can have shown between `from` and `to`.
fn earliest(from: Now, to: Now) -> SystemTime {
    to.wall.checked_sub(to.at - from.at).map_or(from.wall, |wall| wall.min(from.wall))
}

/// [`BotRunTracker::placed`] for the bot `bot_key`; without one, or a run of its known, as long before `now` as the wall clock says.
fn placed(bot_key: Option<&str>, time: SystemTime, now: Now) -> Option<Instant> {
    let map = super::lock(bot_runs());
    match bot_key.and_then(|key| map.get(key)) {
        Some(entry) => entry.placed(time, now),
        None => now.at.checked_sub(now.since(time)),
    }
}

/// MC-605: a file as a bot's run left it.
#[derive(Debug, Clone, Copy)]
struct LeftFile {
    modified: SystemTime,
    size: u64,
    /// When it had last changed by then.
    changed: Instant,
}

fn bot_runs() -> &'static Mutex<HashMap<String, BotRunTracker>> {
    static RUNS: OnceLock<Mutex<HashMap<String, BotRunTracker>>> = OnceLock::new();
    RUNS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// MC-323: the sessions running a bot's turn now and the bot's key, so a tool call's activity finds its bot without reading the state.
fn run_sessions() -> &'static Mutex<HashMap<String, String>> {
    static SESSIONS: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn bot_key_for_session(host: &Host, session_id: &str) -> Option<String> {
    let view = host.view();
    let pane = view.snapshot.session(session_id)?;
    if let Some(bot) = &pane.bot {
        return Some(PaneBot::key(&bot.handle));
    }
    let parent_id = pane.parent_session_id.as_deref()?;
    let parent = view.snapshot.session(parent_id)?;
    parent.bot.as_ref().map(|bot| PaneBot::key(&bot.handle))
}

fn record_bot_run_started(bot_key: &str, now: Now) {
    let mut map = super::lock(bot_runs());
    let entry = map.entry(bot_key.to_string()).or_default();
    entry.mark(now);
    if entry.active_runs == 0 {
        entry.active_since = Some(now);
        entry.last_activity = Some(now.at);
    }
    entry.active_runs = entry.active_runs.saturating_add(1);
}

/// MC-323: one of the bot's tool calls started (`running`) or ended, at `now`, about `subject` (its command or path).
fn record_tool_activity(bot_key: &str, id: &str, running: bool, subject: &str, now: Now) {
    let mut map = super::lock(bot_runs());
    let Some(entry) = map.get_mut(bot_key) else { return };
    entry.mark(now);
    let at = now.at;
    let start = if running {
        *entry.tools.entry(id.to_string()).or_insert(at)
    } else {
        let start = entry.tools.remove(id).or(entry.last_activity).unwrap_or(at);
        entry.tool_windows.push_back((start, at));
        keep_tool_windows(&mut entry.tool_windows);
        start
    };
    if starts_background(subject) {
        entry.background_since = Some(entry.background_since.map_or(start, |since| since.min(start)));
    }
    entry.last_activity = Some(at);
    let subject = subject.trim();
    if !subject.is_empty() {
        entry.tool_subjects.retain(|(_, seen)| seen != subject);
        entry.tool_subjects.push_back((at, subject.to_string()));
        while entry.tool_subjects.len() > MAX_TOOL_SUBJECTS {
            entry.tool_subjects.pop_front();
        }
    }
}

/// MC-333: the bot's run left work running in the background at `now` (a background task the agent reported).
fn record_background_work(bot_key: &str, now: Now) {
    let mut map = super::lock(bot_runs());
    let Some(entry) = map.get_mut(bot_key) else { return };
    if entry.active_runs > 0 {
        entry.mark(now);
        entry.background_since = Some(entry.background_since.map_or(now.at, |since| since.min(now.at)));
    }
}

/// MC-333: keeps at most [`MAX_TOOL_WINDOWS`] by merging the oldest two into one that spans both, so a file of an early tool call
/// stays the run's however many calls follow (the merged window also covers the gap between them: the run's side, as before MC-323).
fn keep_tool_windows(windows: &mut VecDeque<(Instant, Instant)>) {
    while windows.len() > MAX_TOOL_WINDOWS {
        let Some((start, end)) = windows.pop_front() else { return };
        if let Some(next) = windows.front_mut() {
            *next = (start.min(next.0), end.max(next.1));
        }
    }
}

/// MC-333: whether the shell command `subject` leaves a process running after it returns: `nohup`, `setsid`, `disown`, or a `&`
/// that ends a command (not `&&`, a redirection such as `2>&1` or `&>file`, or a `&` inside a path).
fn starts_background(subject: &str) -> bool {
    let words = subject.split(|c: char| c.is_whitespace() || matches!(c, ';' | '(' | ')' | '|'));
    if words.into_iter().any(|word| matches!(word, "nohup" | "setsid" | "disown")) {
        return true;
    }
    let bytes = subject.as_bytes();
    bytes.iter().enumerate().any(|(at, &b)| {
        let before = at.checked_sub(1).map(|i| bytes[i]);
        let after = bytes.get(at + 1).copied();
        b == b'&' && !matches!(before, Some(b'&' | b'>' | b'<')) && after.is_none_or(|c| c.is_ascii_whitespace() || c == b')')
    })
}

/// MC-323: whether one of the bot's tool calls ran (with [`TOOL_LEAD`] and [`TOOL_SETTLE`] of slack) between `from` and `to`.
fn tool_ran_between(bot_key: &str, from: Instant, to: Instant) -> bool {
    super::lock(bot_runs()).get(bot_key).is_some_and(|entry| entry.tool_ran_between(from, to))
}

/// MC-323: whether a tool call of the bot's seen since `since` names the file `file_name`.
fn tool_named(bot_key: &str, since: Instant, file_name: &str) -> bool {
    let map = super::lock(bot_runs());
    let Some(entry) = map.get(bot_key) else { return false };
    entry.tool_subjects.iter().any(|(at, subject)| *at >= since && names_file(subject, file_name))
}

/// Whether `subject` (a tool call's command or path) names the file `file_name`: the name stands on its own there (not inside a
/// longer name), in any case, a shell's `\ ` taken as a space.
fn names_file(subject: &str, file_name: &str) -> bool {
    let name = file_name.to_lowercase();
    if name.is_empty() {
        return false;
    }
    let subject = subject.replace("\\ ", " ").to_lowercase();
    let part_of_name = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '.');
    subject.match_indices(&name).any(|(at, _)| {
        let before = subject[..at].chars().next_back();
        let after = subject[at + name.len()..].chars().next();
        !before.is_some_and(part_of_name) && !after.is_some_and(char::is_alphanumeric)
    })
}

fn record_bot_run_finished(bot_key: &str, now: Now, grace: Duration) {
    let mut map = super::lock(bot_runs());
    let entry = map.entry(bot_key.to_string()).or_default();
    entry.mark(now);
    let end = now.at;
    let start = if entry.active_runs > 0 {
        entry.active_runs -= 1;
        if entry.active_runs == 0 { entry.active_since.take().unwrap_or(now) } else { entry.active_since.unwrap_or(now) }
    } else {
        // An end told twice, or a run that fits in the last one's grace period, hides nothing.
        if entry.windows.back().is_none_or(|&(_, until)| end > until) {
            entry.unsure_until = entry.unsure_until.max(Some(end));
        }
        now
    };
    let until = end + grace;
    entry.windows.push_back((start, until));
    while entry.windows.len() > MAX_BOT_RUN_WINDOWS {
        let dropped = entry.windows.pop_front().map(|(_, until)| until);
        entry.unsure_until = entry.unsure_until.max(dropped);
    }
    // The bot is done: a tool call it never reported ended ran until now.
    if entry.active_runs == 0 {
        if entry.background_since.is_some() {
            entry.left_background.get_or_insert(start);
        }
        let open: Vec<Instant> = entry.tools.drain().map(|(_, start)| start).chain(entry.background_since.take()).collect();
        entry.tool_windows.extend(open.into_iter().map(|start| (start, end)));
        keep_tool_windows(&mut entry.tool_windows);
    }
}

fn bot_was_active_at(bot_key: &str, at: Instant) -> bool {
    super::lock(bot_runs()).get(bot_key).is_some_and(|entry| entry.active_at(at))
}

/// When the bot's run that `at` fell in (or its grace period) started.
fn bot_run_start_at(bot_key: &str, at: Instant) -> Option<Now> {
    let map = super::lock(bot_runs());
    let entry = map.get(bot_key)?;
    let windows = entry.windows.iter().filter(|&&(start, end)| at >= start.at && at <= end).map(|&(start, _)| start);
    let active = entry.active_since.filter(|start| entry.active_runs > 0 && at >= start.at);
    windows.chain(active).min_by_key(|start| start.at)
}

/// MC-605: the run whose tool calls tell of a held file that came and changed outside every run: when it started, and whether a
/// command it left in the background may have made the file. That is the next run to start, or an earlier one that left such a
/// command. Without either the file was held only because the watch still counted the bot as busy: no tool call since it came tells
/// of it. None where a run may be missing, or one started within [`CHANGE_TICK`] of the change, which may be its.
fn run_told_by(bot_key: &str, first: Instant, changed: Instant) -> Option<(Now, bool)> {
    let map = super::lock(bot_runs());
    let entry = map.get(bot_key)?;
    if entry.unsure_until.is_some_and(|until| first.min(changed) <= until) {
        return None;
    }
    let starts = || entry.windows.iter().map(|&(start, _)| start).chain(entry.active_since);
    if starts().any(|start| start.at > changed && start.at - changed <= CHANGE_TICK) {
        return None;
    }
    let came = first.max(changed);
    if let Some(start) = entry.left_background.filter(|start| start.at <= came) {
        return Some((start, true));
    }
    // Without a run after it, its modification time tells nothing.
    let next = starts().filter(|start| start.at > came).min_by_key(|start| start.at);
    Some((next.unwrap_or(Now { wall: SystemTime::UNIX_EPOCH, at: came }), false))
}

/// MC-605: notes the files the bot's tools left in its watched folders by the run's `end`: those both modified and put there while a
/// tool ran. One the person puts in later is not among them, whatever modification time it has.
fn note_left_files(bot_key: &str, end: Instant) {
    let watched: Vec<(PathBuf, bool)> = {
        let open = super::lock(open_folders());
        open.iter().filter(|open| open.bot.as_deref() == Some(bot_key)).map(|open| (open.root.clone(), open.carried.recursive)).collect()
    };
    if watched.is_empty() {
        return;
    }
    let now = Now::read();
    let by_a_tool = |time: SystemTime| {
        let at = placed(Some(bot_key), time, now)?;
        (at + CHANGE_TICK <= end && tool_ran_between(bot_key, at, at)).then_some(at)
    };
    let files: Vec<FileIn> =
        watched.iter().flat_map(|(root, recursive)| files_in(root, None, if *recursive { MAX_SEED_DEPTH } else { 0 })).collect();
    let found: Vec<(FileIn, Option<Instant>)> = files
        .into_iter()
        .map(|file| {
            let changed = file.modified.and_then(by_a_tool).and(file.came.and_then(by_a_tool));
            (file, changed)
        })
        .collect();
    let mut map = super::lock(bot_runs());
    let Some(entry) = map.get_mut(bot_key) else { return };
    let mut before = std::mem::take(&mut entry.left);
    entry.left = found
        .into_iter()
        .filter_map(|(file, changed)| {
            let earlier = before.remove(&file.path).filter(|left| file.modified == Some(left.modified) && file.size == left.size);
            let left = match changed {
                Some(changed) => LeftFile { modified: file.modified?, size: file.size, changed },
                // An earlier run's, its attributes changed since.
                None => earlier?,
            };
            Some((file.path, left))
        })
        .collect();
}

/// MC-605: when the file at `path` had last changed as a run of the bot's left it. None for any other file, or one written since.
fn left_by_run(bot_key: &str, path: &Path) -> Option<Instant> {
    let left = super::lock(bot_runs()).get(bot_key)?.left.get(path).copied()?;
    let meta = std::fs::symlink_metadata(path).ok()?;
    (meta.len() == left.size && meta.modified().ok()? == left.modified).then_some(left.changed)
}

/// When a file's first and last event came, and when the file itself last changed.
#[derive(Debug, Clone, Copy)]
struct Times {
    first: Instant,
    last: Instant,
    changed: Instant,
}

impl Times {
    /// From a watch's clock, which counts from `epoch`.
    fn of(epoch: Instant, ms: [u64; 3]) -> Times {
        let [first, last, changed] = ms.map(|ms| epoch + Duration::from_millis(ms));
        Times { first, last, changed }
    }

    /// Whether the bot ran, or had just ended, at one of them.
    fn in_a_run(&self, bot_key: &str) -> bool {
        [self.first, self.last, self.changed].into_iter().any(|at| bot_was_active_at(bot_key, at))
    }

    /// When the run they fell in started.
    fn run_start(&self, bot_key: &str) -> Option<Now> {
        [self.first, self.changed].into_iter().filter_map(|at| bot_run_start_at(bot_key, at)).min_by_key(|start| start.at)
    }

    fn during_tool(&self, bot_key: &str) -> bool {
        tool_ran_between(bot_key, self.first, self.last) || tool_ran_between(bot_key, self.changed, self.changed)
    }
}

/// When the file or folder at `path` last changed, a move here with its own modification time kept included. None where it is not
/// told; a file system without such a time (FAT, exFAT) tells the modification time.
#[cfg(unix)]
fn changed_at(_path: &Path, meta: &std::fs::Metadata) -> Option<SystemTime> {
    use std::os::unix::fs::MetadataExt as _;
    let since = Duration::new(u64::try_from(meta.ctime()).ok()?, u32::try_from(meta.ctime_nsec()).ok()?);
    SystemTime::UNIX_EPOCH.checked_add(since)
}

#[cfg(windows)]
fn changed_at(path: &Path, _meta: &std::fs::Metadata) -> Option<SystemTime> {
    mighty_platform_windows::files::changed_at(path)
}

/// Now, on the clock files are stamped by and on the one runs are. The two do not run alike: [`Instant`] may stand still while the
/// computer sleeps, and the wall clock is adjusted (MC-610).
#[derive(Debug, Clone, Copy)]
struct Now {
    wall: SystemTime,
    at: Instant,
}

impl Now {
    fn read() -> Now {
        Now { wall: SystemTime::now(), at: Instant::now() }
    }

    /// How long ago `time` was (one ahead of the clock is now).
    fn since(&self, time: SystemTime) -> Duration {
        self.wall.duration_since(time).unwrap_or_default()
    }

    /// How far apart the two clocks ran from here to `later`.
    fn drift(&self, later: Now) -> Duration {
        let alike = self.wall + (later.at - self.at);
        later.wall.duration_since(alike).unwrap_or_else(|error| error.duration())
    }
}

/// What the run tells of the held file at `path` in the watched folder `root`: the run its times fall in, else [`run_told_by`]'s.
/// None without one known: the file is left the bot's.
fn run_facts(bot_key: &str, path: &Path, root: &Path, times: Times, now: Now) -> Option<RunFacts> {
    let (start, during_tool) = match times.run_start(bot_key) {
        Some(start) => (start, times.during_tool(bot_key)),
        // From outside the runs: none of their tools made it, however close one ran.
        None => run_told_by(bot_key, times.first, times.changed)?,
    };
    let started_at = start.at;
    // On its own: `tool_named` takes the same lock.
    let run_started = super::lock(bot_runs()).get(bot_key)?.earliest_since(start, now);
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    // A folder moved in whole is named by its own name, not its files'.
    let folders = path.strip_prefix(root).ok().and_then(Path::parent).unwrap_or(Path::new(""));
    let folder_named = || folders.components().any(|folder| tool_named(bot_key, started_at, &folder.as_os_str().to_string_lossy()));
    Some(RunFacts { run_started, named_by_run: tool_named(bot_key, started_at, &name) || (during_tool && folder_named()), during_tool })
}

/// What the run tells of a held file (see [`HeldEvidence`]), but its modification time and marks, read off the disk by
/// [`dropped_by_person`].
#[derive(Debug, Clone, Copy)]
struct RunFacts {
    /// On the wall clock, as read at the start itself (or earlier: [`BotRunTracker::earliest_since`]).
    run_started: SystemTime,
    named_by_run: bool,
    during_tool: bool,
}

/// Whether the person put the held file at `path` there while the bot ran: it still has the held content, and
/// [`HeldEvidence::persons`] says so from `facts`, its modification time and its marks. Its size when so.
fn dropped_by_person(path: &Path, held: &HeldFile, facts: RunFacts) -> Option<u64> {
    let modified = std::fs::symlink_metadata(path).ok().filter(|m| m.is_file())?.modified().ok()?;
    let evidence = HeldEvidence {
        // One the run made as it began may be stamped a tick early: the same doubt as in `run_told_by`, on the bot's side.
        predates_run: modified + CHANGE_TICK < facts.run_started,
        named_by_run: facts.named_by_run,
        during_tool: facts.during_tool,
        outside_mark: facts.during_tool && mighty_files::origin::has_outside_origin_mark(path),
    };
    if !evidence.persons() {
        return None;
    }
    let (size, hash) = fingerprint_file(path).ok()?;
    (hash == held.hash).then_some(size)
}

fn bot_is_in_grace_or_active(bot_key: &str, now: Instant) -> bool {
    let map = super::lock(bot_runs());
    let Some(entry) = map.get(bot_key) else {
        return false;
    };
    entry.active_runs > 0 || entry.windows.iter().any(|&(_, end)| now <= end)
}

/// Called from `runs.rs` when a run starts so folder triggers targeting that bot suppress self-writes regardless of debounce timing.
pub(crate) fn on_bot_run_started(host: &Host, session_id: &str) {
    if let Some(key) = bot_key_for_session(host, session_id) {
        record_bot_run_started(&key, Now::read());
        super::lock(run_sessions()).insert(session_id.to_string(), key);
    }
}

/// Called from `runs.rs` when a run finishes, extending the suppression window through `end + SELF_WRITE_GRACE_MS`.
pub(crate) fn on_bot_run_finished(host: &Host, session_id: &str) {
    let running = super::lock(run_sessions()).remove(session_id);
    if let Some(key) = running.or_else(|| bot_key_for_session(host, session_id)) {
        let now = Now::read();
        let end = now.at;
        record_bot_run_finished(&key, now, Duration::from_millis(SELF_WRITE_GRACE_MS));
        // Off the runs' one event task (MC-127): it reads the disk.
        drop(tauri::async_runtime::spawn_blocking(move || note_left_files(&key, end)));
    }
}

/// MC-323: called from `runs.rs` for each activity of a run: a bot's tool call starting or ending, for telling the files it made
/// from the person's ([`HeldEvidence`]). A session that runs no bot's turn returns at once.
pub(crate) fn on_run_activity(session_id: &str, activity: &AgentActivity) {
    if activity.kind == "turn" {
        return;
    }
    let Some(key) = super::lock(run_sessions()).get(session_id).cloned() else { return };
    let running = matches!(activity.state.as_str(), "running" | "waiting");
    record_tool_activity(&key, &activity.id, running, &activity.summary, Now::read());
}

/// MC-333: called from `runs.rs` for a run's background work: while a task of it runs, the run's files come from it.
pub(crate) fn on_run_background(session_id: &str, work: &BackgroundWork) {
    let running = work.tasks.iter().flatten().any(|task| task.status.as_deref() == Some("running"));
    if !running {
        return;
    }
    let Some(key) = super::lock(run_sessions()).get(session_id).cloned() else { return };
    record_background_work(&key, Now::read());
}

/// Resolves the watched root directory for `job`.
/// For a bot trigger, prefers the bot pane's own `working_folder` (independent bots keep their files there),
/// falling back to `job.workspace_path`.
pub(crate) fn target_folder(host: &Host, job: &Job, path: Option<&str>) -> Option<PathBuf> {
    let base = job
        .action()
        .bot()
        .and_then(|handle| {
            let view = host.view();
            view.snapshot.bot_pane(&handle).and_then(|pane| {
                pane.working_folder
                    .as_deref()
                    .filter(|f| !f.trim().is_empty())
                    .map(PathBuf::from)
                    .or_else(|| view.snapshot.workspace(pane.workspace_id()).map(|w| PathBuf::from(w.path())))
            })
        })
        .filter(|p| !p.as_os_str().is_empty())
        .or_else(|| (!job.workspace_path.trim().is_empty()).then(|| PathBuf::from(&job.workspace_path)))?;
    Some(resolve_folder(path, &base, std::env::home_dir().as_deref()))
}

/// Whether the bot targeted by `job` is currently running a turn.
fn bot_is_running(host: &Host, job: &Job) -> bool {
    let Some(handle) = job.action().bot() else {
        return false;
    };
    let pane_id = {
        let view = host.view();
        view.snapshot.bot_pane(&handle).map(|p| p.id().to_string())
    };
    let Some(pane_id) = pane_id else {
        return false;
    };
    host.runs().is_some_and(|runs| runs.service.is_session_running(&pane_id))
}

/// Whether `job`'s bot (if any) is still present and awake. MC-447: a one-time request's watch goes on without its chat, so what it
/// finds is still kept in the bot's report box.
pub(crate) fn bot_watch_active(host: &Host, job: &Job) -> bool {
    let Some(handle) = job.action().bot() else {
        return true;
    };
    let asleep = {
        let view = host.view();
        view.snapshot.bot_pane(&handle).map(|pane| pane.bot.as_ref().is_some_and(mighty_core::model::PaneBot::is_asleep))
    };
    watch_goes_on(asleep, crate::bot_once::waits(&job.key))
}

/// Whether `job`'s bot is there and asleep.
pub(crate) fn bot_asleep(host: &Host, job: &Job) -> bool {
    let Some(handle) = job.action().bot() else { return false };
    let view = host.view();
    view.snapshot.bot_pane(&handle).is_some_and(|pane| pane.bot.as_ref().is_some_and(PaneBot::is_asleep))
}

/// Whether a bot's watch goes on: `asleep` is its pane's (None: the pane is gone); `waiting_request` when the watch is a one-time
/// request still waiting, which goes on without its chat.
fn watch_goes_on(asleep: Option<bool>, waiting_request: bool) -> bool {
    match asleep {
        Some(asleep) => !asleep,
        None => waiting_request,
    }
}

/// MC-103: a folder being watched, for [`keep_baselines`].
struct Open {
    key: String,
    /// The key of the bot it wakes.
    bot: Option<String>,
    root: PathBuf,
    guard: Arc<Mutex<LoopGuard>>,
    /// The files whose events are not settled yet, their times counted from `epoch`.
    queue: Arc<Mutex<DebounceQueue>>,
    epoch: Instant,
    /// What the start could not read, as far as it was known before.
    carried: FolderBaseline,
}

impl Open {
    /// What the folder holds, as the next start is to compare it.
    fn baseline(&self, bot_key: Option<&str>) -> FolderBaseline {
        let mut kept = self.carried.clone();
        kept.files.extend(super::lock(&self.guard).known_under(&self.root));
        // Written while the bot ran and not settled yet: whose it is was not told, so it is not told as the person's either.
        let Some(bot_key) = bot_key else { return kept };
        let rel = |path: &Path| path.strip_prefix(&self.root).ok().map(|rel| rel.to_string_lossy().replace('\\', "/"));
        for (path, times) in super::lock(&self.queue).waiting() {
            if Times::of(self.epoch, times).in_a_run(bot_key) {
                kept.unread.extend(rel(&std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())));
            }
        }
        // MC-602: nor what the bot's time changed whose event has not come yet, its attributes changed since or not (MC-605).
        let now = Now::read();
        let in_a_run = |time: SystemTime| placed(Some(bot_key), time, now).is_some_and(|at| bot_was_active_at(bot_key, at));
        for file in files_in(&self.root, None, if kept.recursive { MAX_SEED_DEPTH } else { 0 }) {
            let left_by_a_run = || left_by_run(bot_key, &file.path).is_some_and(|at| bot_was_active_at(bot_key, at));
            let of_a_run = file.changed.is_some_and(in_a_run) || file.came.is_some_and(in_a_run) || left_by_a_run();
            if !of_a_run {
                continue;
            }
            let Some(rel) = rel(&file.path).filter(|rel| !kept.unread.contains(rel)) else { continue };
            let told = fingerprint_file(&file.path).is_ok_and(|(_, hash)| kept.files.get(&rel) == Some(&hash));
            if !told {
                kept.unread.push(rel);
            }
        }
        kept
    }
}

fn open_folders() -> &'static Mutex<Vec<Open>> {
    static OPEN: OnceLock<Mutex<Vec<Open>>> = OnceLock::new();
    OPEN.get_or_init(Mutex::default)
}

/// Takes a watch out of [`open_folders`] when it ends.
struct Opened(Arc<Mutex<LoopGuard>>);

impl Drop for Opened {
    fn drop(&mut self) {
        super::lock(open_folders()).retain(|open| !Arc::ptr_eq(&open.guard, &self.0));
    }
}

fn baselines_path(data_dir: &Path) -> PathBuf {
    super::store::folder(data_dir).join("folders.json")
}

/// The triggers whose bot was running when the quit began ([`note_running_bots`]).
static RUNNING_AT_QUIT: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Whether `job`'s bot runs or ended a moment ago, so what appears in its folder may be its own.
fn bot_is_writing(host: &Host, job: &Job) -> bool {
    bot_is_running(host, job) || job.action().bot().is_some_and(|handle| bot_is_in_grace_or_active(&PaneBot::key(&handle), Instant::now()))
}

/// Whether `job`'s bot ran since the app started.
fn bot_ran(job: &Job) -> bool {
    job.action().bot().is_some_and(|handle| super::lock(bot_runs()).contains_key(&PaneBot::key(&handle)))
}

/// The quit began: the bots running now, before their runs are let go of. One the daemon keeps goes on writing after the app is gone.
pub(crate) fn note_running_bots(host: &Host) {
    let running = super::jobs().iter().filter(|job| bot_is_writing(host, job)).map(|job| job.key.clone()).collect();
    *super::lock(&RUNNING_AT_QUIT) = running;
}

/// The quit: what each watched folder holds, by its trigger's key, while the app is to be woken for its triggers. Before the watches
/// stop.
pub(crate) fn keep_baselines(host: &Host) {
    if !host.writes() {
        return;
    }
    // Held to the end: a watch hands its list over to its open folder under this lock.
    let open = super::lock(open_folders());
    let waiting = super::lock(waiting_baselines(host)).clone();
    let mut kept: BTreeMap<String, FolderBaseline> = BTreeMap::new();
    if super::wake::enabled() {
        let jobs = super::jobs();
        let read = super::jobs_read();
        let running = super::lock(&RUNNING_AT_QUIT).clone();
        // Lists nothing was compared with yet: the folder was away, or the quit came first.
        for (key, baseline) in waiting {
            let job = jobs.iter().find(|job| job.key == key);
            if !read || job.is_some_and(|job| job.runnable() && !bot_ran(job) && !running.contains(&key)) {
                kept.insert(key, baseline);
            }
        }
        for open in open.iter() {
            let Some(job) = jobs.iter().find(|job| job.key == open.key && job.runnable()) else { continue };
            // What a running bot writes from here on could not be told from the person's files.
            if running.contains(&open.key) || bot_is_writing(host, job) {
                continue;
            }
            let baseline = open.baseline(job.action().bot().map(|handle| PaneBot::key(&handle)).as_deref());
            if baseline.files.len() < MAX_SEED_FILES {
                kept.insert(open.key.clone(), baseline);
            }
        }
    }
    let path = baselines_path(&host.data_dir);
    if kept.is_empty() {
        let _ = std::fs::remove_file(path);
    } else if let Ok(bytes) = serde_json::to_vec(&kept)
        && let Err(error) = mighty_core::automation::write_atomic(&path, &bytes)
    {
        host.log.line(&format!("automation: the watched folders' files were not kept: {error}"));
    }
}

/// What the last quit kept, by trigger, until a watch has compared its folder with it. The file is read and removed once, so a crash
/// later never compares with an old one; the quit writes on what was not compared.
fn waiting_baselines(host: &Host) -> &'static Mutex<BTreeMap<String, FolderBaseline>> {
    static KEPT: OnceLock<Mutex<BTreeMap<String, FolderBaseline>>> = OnceLock::new();
    KEPT.get_or_init(|| {
        let path = baselines_path(&host.data_dir);
        let read = std::fs::read(&path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
        if host.writes() {
            let _ = std::fs::remove_file(&path);
        }
        Mutex::new(read)
    })
}

/// The jobs were read: only the lists of the triggers `keys` still wait (one turned off or asleep learns its folder anew).
pub(crate) fn keep_waiting(host: &Host, keys: &[&str]) {
    super::lock(waiting_baselines(host)).retain(|key, _| keys.contains(&key.as_str()));
}

/// The files that came or changed while the app was closed: `guard` (seeded with the folder as it is) forgets them, so they fire
/// through the usual way.
pub(super) fn arrived_while_closed(
    kept: &FolderBaseline,
    root: &Path,
    recursive: bool,
    guard: &mut LoopGuard,
) -> Vec<(PathBuf, FolderEventKind)> {
    if kept.root != root || kept.recursive != recursive {
        return vec![];
    }
    let now = guard.known_under(root);
    if now.len() >= MAX_SEED_FILES {
        return vec![];
    }
    let arrived: Vec<(PathBuf, FolderEventKind)> = kept.arrived(&now).into_iter().map(|(rel, kind)| (root.join(rel), kind)).collect();
    for (path, kind) in &arrived {
        match kind {
            FolderEventKind::Added => guard.unseed(path),
            // Known by its old content, so it fires as a change.
            FolderEventKind::Changed => {
                let rel = path.strip_prefix(root).map(|rel| rel.to_string_lossy().replace('\\', "/")).unwrap_or_default();
                if let Some(hash) = kept.files.get(&rel) {
                    guard.seed(path.clone(), hash.clone());
                }
            }
        }
    }
    arrived
}

/// Seeds `guard` with the current files under `root` so pre-existing files do not trigger on startup. The places under it (`""`:
/// itself) that could not be read: they are not empty, only unknown.
pub(super) fn seed_baseline(root: &Path, recursive: bool, guard: &mut LoopGuard) -> Vec<String> {
    let mut unread: Vec<String> = vec![];
    let mut missed = |path: &Path, error: &std::io::Error| {
        // Gone meanwhile is not unread.
        if error.kind() != std::io::ErrorKind::NotFound {
            let rel = path.strip_prefix(root).map(|rel| rel.to_string_lossy().replace('\\', "/")).unwrap_or_default();
            // Too many to name: the whole folder.
            if unread.len() < MAX_UNREAD { unread.push(rel) } else { unread = vec![String::new()] }
        }
    };
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    let mut count = 0usize;
    while let Some((dir, depth)) = stack.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) => {
                missed(&dir, &error);
                continue;
            }
        };
        for entry in entries {
            if count >= MAX_SEED_FILES {
                return unread;
            }
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    missed(&dir, &error);
                    continue;
                }
            };
            let path = entry.path();
            if is_ignored_path(&path) {
                continue;
            }
            let meta = match std::fs::symlink_metadata(&path) {
                Ok(meta) => meta,
                Err(error) => {
                    missed(&path, &error);
                    continue;
                }
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                if recursive && depth < MAX_SEED_DEPTH {
                    stack.push((path, depth + 1));
                }
                continue;
            }
            if meta.is_file() && is_within_root(root, &path) {
                match fingerprint_file(&path) {
                    Ok((_, hash)) => {
                        let canon = std::fs::canonicalize(&path).unwrap_or(path);
                        guard.seed(canon, hash);
                        count += 1;
                    }
                    Err(error) => missed(&path, &error),
                }
            }
        }
    }
    unread
}

/// MC-445: what a folder watch's start comes to in its check log: one that could not watch (no folder, the OS refused) could not
/// look; one that started notes nothing (an event-driven watch has no looks of its own; what it sees fires and is noted as a run).
fn watch_check(problem: Option<&str>) -> Option<CheckKind> {
    problem.map(|_| CheckKind::Unreachable)
}

/// The folder watch's state: its problem kept for its row and the event inbox, and (MC-445) a watch that could not start noted in
/// its check log, so the bot home tells it from a quiet folder.
fn watch_state(host: &Arc<Host>, job: &Job, source: &str, event_type: &str, problem: Option<String>) {
    if let Some(kind) = watch_check(problem.as_deref()) {
        super::checks::note_job(host, job, kind, None, false);
    }
    super::triggers::set_problem_for(host, job, source, event_type, problem);
}

/// Runs the OS-event folder watcher task for `job` until aborted or the host closes.
/// `looking` (MC-103) keeps a server the OS started until what arrived while the app was closed is dealt with.
pub(crate) async fn watch(
    weak: Weak<Host>,
    job: Job,
    path: Option<String>,
    patterns: Vec<String>,
    debounce_secs: u32,
    recursive: bool,
    mut looking: Option<super::triggers::Looking>,
) {
    let Some(host) = weak.upgrade() else { return };
    let Some(root) = target_folder(&host, &job, path.as_deref()) else {
        watch_state(&host, &job, "folder", "folder.watch.failed", Some(host.locale.get("automation.folder.missing")));
        return;
    };

    // Create default `inbox/` automatically when `path` is unset and the parent bot/workspace folder exists.
    if path.as_deref().map(str::trim).unwrap_or("").is_empty() && host.writes() && root.parent().is_some_and(Path::is_dir) && !root.exists()
    {
        let _ = std::fs::create_dir_all(&root);
    }

    if !root.is_dir() {
        let reason = host.locale.get_with("automation.folder.notFound", &[("path", &root.display().to_string())]);
        watch_state(&host, &job, "folder", "folder.watch.failed", Some(reason));
        return;
    }

    let canon_root = std::fs::canonicalize(&root).unwrap_or_else(|_| root.clone());
    let root_display = root.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| root.display().to_string());
    let source_name = format!("folder:{root_display}");

    // Seed baseline off the async reactor.
    let seed_root = canon_root.clone();
    let kept = super::lock(waiting_baselines(&host)).get(&job.key).filter(|_| super::wake::enabled()).cloned();
    let seeded = tauri::async_runtime::spawn_blocking(move || {
        let mut guard = LoopGuard::default();
        let unread = seed_baseline(&seed_root, recursive, &mut guard);
        let carried = FolderBaseline::carried(kept.as_ref(), &seed_root, recursive, &unread);
        let arrived = kept.map(|kept| arrived_while_closed(&kept, &seed_root, recursive, &mut guard)).unwrap_or_default();
        (guard, arrived, carried)
    })
    .await;
    // The host shuts down: its list waits for the next start.
    let Ok((guard, arrived, carried)) = seeded else { return };
    let guard = Arc::new(Mutex::new(guard));

    let (tx, mut rx) = mpsc::channel::<notify::Result<Event>>(RAW_EVENT_CAPACITY);
    let watcher_res = notify::recommended_watcher(move |res| {
        #[cfg(test)]
        let Some(res) = notices::pass(res, &tx) else { return };
        let _ = tx.try_send(res);
    });
    let mut watcher = match watcher_res {
        Ok(w) => w,
        Err(error) => {
            watch_state(&host, &job, &source_name, "folder.watch.failed", Some(error.to_string()));
            return;
        }
    };
    let mode = if recursive { RecursiveMode::Recursive } else { RecursiveMode::NonRecursive };
    if let Err(error) = watcher.watch(&canon_root, mode) {
        watch_state(&host, &job, &source_name, "folder.watch.failed", Some(error.to_string()));
        return;
    }
    watch_state(&host, &job, &source_name, "folder.watch.failed", None);
    host.log.line(&format!("automation: folder trigger '{}' watching {}", job.name(), canon_root.display()));
    if !carried.files.is_empty() || !carried.unread.is_empty() {
        host.log.line(&format!("automation: folder trigger '{}': part of the folder could not be read", job.name()));
    }
    let bot_key = job.action().bot().map(|h| PaneBot::key(&h));
    let epoch = Instant::now();
    let queue = Arc::new(Mutex::new(DebounceQueue::default()));
    {
        let mut open = super::lock(open_folders());
        let (key, root) = (job.key.clone(), canon_root.clone());
        open.push(Open { key, bot: bot_key.clone(), root, guard: guard.clone(), queue: queue.clone(), epoch, carried });
        // Compared: from here on the open folder's own list is the one to keep.
        super::lock(waiting_baselines(&host)).remove(&job.key);
    }
    let _opened = Opened(guard.clone());
    if !arrived.is_empty() {
        host.log.line(&format!("automation: folder trigger '{}': {} files came while the app was closed", job.name(), arrived.len()));
    }
    drop(host);

    let debounce_ms = u64::from(debounce_secs.clamp(folder_watch::MIN_DEBOUNCE_SECS, folder_watch::MAX_DEBOUNCE_SECS)) * 1_000;
    for (path, kind) in arrived {
        let size = std::fs::metadata(&path).ok().map(|m| m.len());
        super::lock(&queue).record(path, kind, 0, size);
    }

    // Keep `_watcher` alive until this task is aborted or returns.
    let _watcher = watcher;

    loop {
        if super::lock(&queue).is_empty() && !super::lock(&guard).has_held() {
            // Completely idle: park on OS events with zero timers / zero wakeups.
            drop(looking.take());
            let Some(msg) = rx.recv().await else { return };
            looking = Some(super::triggers::Looking::begin());
            ingest_notify_event(&canon_root, recursive, msg, &mut super::lock(&queue), &mut super::lock(&guard), epoch, bot_key.as_deref());
            continue;
        }

        // Wait either for the next OS event or a short debounce tick (250ms) until queued files settle.
        tokio::select! {
            maybe = rx.recv() => {
                let Some(msg) = maybe else { return };
                ingest_notify_event(&canon_root, recursive, msg, &mut super::lock(&queue), &mut super::lock(&guard), epoch, bot_key.as_deref());
            }
            _ = tokio::time::sleep(Duration::from_millis(250)) => {}
        }

        let now_ms = epoch.elapsed().as_millis() as u64;
        let ready =
            super::lock(&queue).drain_ready(now_ms, debounce_ms, |p| std::fs::metadata(p).ok().filter(|m| m.is_file()).map(|m| m.len()));
        if ready.is_empty() && !super::lock(&guard).has_held() {
            continue;
        }

        let Some(host) = weak.upgrade() else { return };
        if host.closing() || !bot_watch_active(&host, &job) {
            return;
        }
        if super::paused() || super::policy::over(&job).is_some() {
            // Let go: known as they are now, so the next start does not take them for new.
            let let_go: Vec<PathBuf> = ready.into_iter().filter_map(|file| std::fs::canonicalize(file.path).ok()).collect();
            let hashed = tauri::async_runtime::spawn_blocking(move || {
                let_go.into_iter().filter_map(|path| fingerprint_file(&path).ok().map(|(_, hash)| (path, hash))).collect::<Vec<_>>()
            });
            for (path, hash) in hashed.await.unwrap_or_default() {
                super::lock(&guard).seed(path, hash);
            }
            continue;
        }

        let now_instant = epoch + Duration::from_millis(now_ms);
        let bot_running = bot_is_running(&host, &job) || bot_key.as_deref().is_some_and(|k| bot_is_in_grace_or_active(k, now_instant));
        if bot_running {
            super::lock(&guard).mark_bot_active(now_ms.saturating_add(SELF_WRITE_GRACE_MS));
        }

        let mut passed = 0usize;
        // The bot is done: the files the person dropped while it ran are delivered now; the bot's own never are.
        let held = super::lock(&guard).take_held(now_ms, bot_running);
        if !held.is_empty() {
            let now = Now::read();
            // A run whose start is unknown leaves its files the bot's, as before.
            let checks: Vec<(PathBuf, HeldFile, Option<RunFacts>)> = held
                .into_iter()
                .map(|(path, file)| {
                    let times = Times::of(epoch, [file.first_event_ms, file.last_event_ms, file.changed_ms]);
                    let facts = bot_key.as_deref().and_then(|key| run_facts(key, &path, &canon_root, times, now));
                    (path, file, facts)
                })
                .collect();
            let Ok(sizes) = tauri::async_runtime::spawn_blocking(move || {
                checks
                    .into_iter()
                    .map(|(path, file, facts)| {
                        let size = facts.and_then(|facts| dropped_by_person(&path, &file, facts));
                        (path, file, size)
                    })
                    .collect::<Vec<_>>()
            })
            .await
            else {
                continue;
            };
            for (path, file, size) in sizes {
                let Some(kind) = super::lock(&guard).settle_held(&path, &file, size.is_some()) else { continue };
                let Ok(rel) = path.strip_prefix(&canon_root) else { continue };
                let rel_path = rel.to_string_lossy().replace('\\', "/");
                let abs_str = path.to_string_lossy().to_string();
                let event = folder_watch::event_of(&root_display, kind, &rel_path, &abs_str, size.unwrap_or_default(), &file.hash);
                let held_back = passed >= super::triggers::MAX_FIRES_A_LOOK;
                passed += super::triggers::deliver(&host, std::slice::from_ref(&job), event, held_back, |_, _| {});
            }
        }
        for ready_file in ready {
            let raw_path = ready_file.path;
            if is_ignored_path(&raw_path) || !is_within_root(&canon_root, &raw_path) {
                continue;
            }
            let canon_file = match std::fs::canonicalize(&raw_path) {
                Ok(p) if p.is_file() => p,
                _ => continue,
            };
            let rel_path = match canon_file.strip_prefix(&canon_root) {
                Ok(rel) => rel.to_string_lossy().replace('\\', "/"),
                Err(_) => continue,
            };
            if !recursive && rel_path.contains('/') {
                continue;
            }
            let file_name = canon_file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            if !matches_patterns(&rel_path, &file_name, &patterns) {
                continue;
            }

            let fp_path = canon_file.clone();
            let Ok(Ok((size, hash))) = tauri::async_runtime::spawn_blocking(move || fingerprint_file(&fp_path)).await else {
                continue;
            };
            let left = bot_key.as_deref().and_then(|key| left_by_run(key, &canon_file));
            let changed_ms = left.map_or(ready_file.changed_ms, |at| at.saturating_duration_since(epoch).as_millis() as u64);
            let times = [ready_file.first_event_ms, ready_file.last_event_ms, changed_ms];
            let of_a_run = bot_running || bot_key.as_deref().is_some_and(|key| Times::of(epoch, times).in_a_run(key));
            let Some(kind) = super::lock(&guard).observe_changed(&canon_file, &hash, times, now_ms, of_a_run) else {
                continue;
            };

            let abs_str = canon_file.to_string_lossy().to_string();
            let event = folder_watch::event_of(&root_display, kind, &rel_path, &abs_str, size, &hash);
            let held = passed >= super::triggers::MAX_FIRES_A_LOOK;
            passed += super::triggers::deliver(&host, std::slice::from_ref(&job), event, held, |_, _| {});
        }
    }
}

fn ingest_notify_event(
    canon_root: &Path,
    recursive: bool,
    res: notify::Result<Event>,
    queue: &mut DebounceQueue,
    guard: &mut LoopGuard,
    epoch: Instant,
    bot_key: Option<&str>,
) {
    let Ok(event) = res else { return };
    let now = Now::read();
    let now_ms = now.at.saturating_duration_since(epoch).as_millis() as u64;
    // Rounded once: a change just before a run's end is not taken for one after it.
    let changed_ms = |time: Option<SystemTime>| {
        time.map_or(now_ms, |time| placed(bot_key, time, now).map_or(0, |at| at.saturating_duration_since(epoch).as_millis() as u64))
    };
    let came = matches!(event.kind, EventKind::Create(_) | EventKind::Modify(ModifyKind::Name(_)));
    let kind = match event.kind {
        EventKind::Create(_) => Some(FolderEventKind::Added),
        EventKind::Modify(_) => Some(FolderEventKind::Changed),
        EventKind::Remove(_) => {
            for path in event.paths {
                queue.remove(&path);
                guard.forget_path(&path);
            }
            return;
        }
        _ => None,
    };
    let Some(kind) = kind else { return };
    for path in event.paths {
        if is_ignored_path(&path) {
            continue;
        }
        if !recursive && path.parent().is_some_and(|parent| parent != canon_root) {
            // Check canonical parent in case macOS FSEvents reports `/var` vs `/private/var`.
            let parent_matches = path.parent().and_then(|p| std::fs::canonicalize(p).ok()).is_some_and(|p| p == canon_root);
            if !parent_matches {
                continue;
            }
        }
        let Ok(meta) = std::fs::symlink_metadata(&path) else { continue };
        // A folder moved in is one event of its own: what is in it came with it.
        if meta.is_dir() {
            if recursive && came && path != canon_root {
                for file in files_in(&path, changed_at(&path, &meta), MAX_SEED_DEPTH) {
                    queue.record_changed(file.path, kind, now_ms, changed_ms(file.came), Some(file.size));
                }
            }
            continue;
        }
        let size = std::fs::metadata(&path).ok().filter(|m| m.is_file()).map(|m| m.len());
        if size.is_some() {
            let changed = changed_at(&path, &meta);
            queue.record_changed(path, kind, now_ms, changed_ms(changed), size);
        }
    }
}

/// A file found by [`files_in`].
struct FileIn {
    path: PathBuf,
    size: u64,
    modified: Option<SystemTime>,
    /// When it last changed itself.
    changed: Option<SystemTime>,
    /// When it or a folder it lies in did, whichever is later: the files of a folder moved in keep their own times.
    came: Option<SystemTime>,
}

/// The files in the folder `dir`, which last changed at `came`, and in those under it down to `depth`, as far as a watch's start would
/// read them.
fn files_in(dir: &Path, came: Option<SystemTime>, depth: usize) -> Vec<FileIn> {
    let mut files = vec![];
    let mut stack = vec![(dir.to_path_buf(), came, depth)];
    while let Some((dir, came, depth)) = stack.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            // A symlink is neither here: its own type, not its target's.
            let Ok(meta) = entry.metadata() else { continue };
            if is_ignored_path(&path) {
                continue;
            }
            let changed = changed_at(&path, &meta);
            let came = changed.max(came);
            if meta.is_dir() && depth > 0 {
                stack.push((path, came, depth - 1));
            } else if meta.is_file() {
                files.push(FileIn { path, size: meta.len(), modified: meta.modified().ok(), changed, came });
                if files.len() >= MAX_SEED_FILES {
                    return files;
                }
            }
        }
    }
    files
}

/// MC-602: a busy computer's late file notices, on purpose: held back until the test lets them go.
#[cfg(test)]
pub(super) mod notices {
    use super::*;

    type Notice = notify::Result<Event>;
    type Held = Vec<(Notice, mpsc::Sender<Notice>)>;
    static HELD: Mutex<Option<Held>> = Mutex::new(None);

    /// The notice to send now; none while they are held back.
    pub(super) fn pass(notice: Notice, to: &mpsc::Sender<Notice>) -> Option<Notice> {
        match super::super::lock(&HELD).as_mut() {
            Some(held) => {
                held.push((notice, to.clone()));
                None
            }
            None => Some(notice),
        }
    }

    pub fn hold() {
        *super::super::lock(&HELD) = Some(vec![]);
    }

    /// Whether a notice about the file `name` is held back.
    pub fn held(name: &str) -> bool {
        let held = super::super::lock(&HELD);
        held.iter().flatten().any(|(notice, _)| notice.as_ref().is_ok_and(|event| event.paths.iter().any(|path| path.ends_with(name))))
    }

    pub fn let_go() {
        let held = super::super::lock(&HELD).take();
        for (notice, to) in held.into_iter().flatten() {
            let _ = to.try_send(notice);
        }
    }

    /// Whether a notice about the file `name` came and the file has not settled yet.
    pub fn came(name: &str) -> bool {
        super::super::lock(open_folders())
            .iter()
            .any(|open| super::super::lock(&open.queue).waiting().any(|(path, _)| path.ends_with(name)))
    }

    /// Whether every file settled, `held` of them held for after the bot's run.
    pub fn settled(held: usize) -> bool {
        let open = super::super::lock(open_folders());
        open.iter().all(|open| super::super::lock(&open.queue).is_empty() && super::super::lock(&open.guard).held_count() == held)
    }

    /// The run of `session_id`'s bot ends, and its grace period with it.
    pub fn end_run(session_id: &str) {
        let key = super::super::lock(run_sessions()).remove(session_id).expect("a bot's run");
        let now = Now::read();
        record_bot_run_finished(&key, now, Duration::ZERO);
        note_left_files(&key, now.at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `at` on both clocks, which run alike here.
    fn on_both(at: Instant) -> Now {
        static READ: OnceLock<Now> = OnceLock::new();
        let read = READ.get_or_init(Now::read);
        let wall = match at.checked_duration_since(read.at) {
            Some(after) => read.wall + after,
            None => read.wall - (read.at - at),
        };
        Now { wall, at }
    }

    fn record_bot_run_started(bot_key: &str, at: Instant) {
        super::record_bot_run_started(bot_key, on_both(at));
    }

    fn record_tool_activity(bot_key: &str, id: &str, running: bool, subject: &str, at: Instant) {
        super::record_tool_activity(bot_key, id, running, subject, on_both(at));
    }

    fn record_background_work(bot_key: &str, at: Instant) {
        super::record_background_work(bot_key, on_both(at));
    }

    fn record_bot_run_finished(bot_key: &str, end: Instant, grace: Duration) {
        super::record_bot_run_finished(bot_key, on_both(end), grace);
    }

    /// MC-103: what came or changed while the app was closed fires at the next start, once; what was there, a move inside the folder
    /// and another folder's list do not.
    #[test]
    fn files_that_came_while_the_app_was_closed_are_found() {
        let made = std::env::temp_dir().join(format!("mc-folder-closed-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&made).unwrap();
        let root = std::fs::canonicalize(&made).unwrap();
        for (name, text) in [("old.md", "old"), ("edited.md", "before"), ("moved.md", "moved")] {
            std::fs::write(root.join(name), text).unwrap();
        }
        let mut open = LoopGuard::default();
        seed_baseline(&root, false, &mut open);
        let kept = FolderBaseline { root: root.clone(), recursive: false, files: open.known_under(&root), unread: vec![] };
        assert_eq!(kept.files.len(), 3);
        // Closed: one new, one edited, one renamed.
        std::fs::write(root.join("new.pdf"), "new").unwrap();
        std::fs::write(root.join("edited.md"), "after").unwrap();
        std::fs::rename(root.join("moved.md"), root.join("renamed.md")).unwrap();
        let start = || {
            let mut guard = LoopGuard::default();
            seed_baseline(&root, false, &mut guard);
            guard
        };
        let mut guard = start();
        let arrived = arrived_while_closed(&kept, &root, false, &mut guard);
        assert_eq!(
            arrived,
            [(root.join("edited.md"), FolderEventKind::Changed), (root.join("new.pdf"), FolderEventKind::Added)],
            "not the one that was there nor the renamed one"
        );
        for (path, kind) in &arrived {
            let (_, hash) = fingerprint_file(path).unwrap();
            assert_eq!(guard.observe_event(path, &hash, 0, 0, 4_000, false), Some(*kind), "{path:?} fires");
            assert_eq!(guard.observe_event(path, &hash, 0, 0, 8_000, false), None, "once");
        }
        // The next quit's list holds them: nothing new after that.
        let next = FolderBaseline { files: guard.known_under(&root), ..kept.clone() };
        assert!(arrived_while_closed(&next, &root, false, &mut start()).is_empty());
        // Another folder or depth than the kept one is not compared.
        assert!(arrived_while_closed(&kept, &root, true, &mut start()).is_empty());
        assert!(arrived_while_closed(&FolderBaseline { root: root.join("x"), ..kept }, &root, false, &mut start()).is_empty());
        let _ = std::fs::remove_dir_all(&made);
    }

    fn held(path: &Path) -> HeldFile {
        HeldFile {
            hash: fingerprint_file(path).unwrap().1,
            kind: FolderEventKind::Added,
            first_event_ms: 0,
            last_event_ms: 0,
            changed_ms: 0,
        }
    }

    fn write_at(path: &Path, bytes: &[u8], modified: SystemTime) {
        std::fs::write(path, bytes).unwrap();
        std::fs::File::options().write(true).open(path).unwrap().set_modified(modified).unwrap();
    }

    /// MC-178: of the files held while the bot ran, one the person copied in (its modification time from before the run) is theirs;
    /// one that changed since it was held is not.
    #[test]
    fn a_held_file_from_before_the_run_is_the_persons() {
        let base = std::env::temp_dir().join(format!("mc-folder-held-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&base).unwrap();
        let run_started = SystemTime::now() - Duration::from_secs(30);
        let facts = RunFacts { run_started, named_by_run: false, during_tool: true };
        let dropped = base.join("second.pdf");
        write_at(&dropped, b"%PDF the person's file", run_started - Duration::from_secs(3_600));
        let dropped_held = held(&dropped);
        assert_eq!(dropped_by_person(&dropped, &dropped_held, facts), Some(22));
        write_at(&dropped, b"%PDF changed since", run_started - Duration::from_secs(3_600));
        assert_eq!(dropped_by_person(&dropped, &dropped_held, facts), None, "not the content that was held");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// MC-323: a bot's run, as the host sees its tool calls: a `cp -p` of an old file, its summary written by a tool, a script's
    /// output; meanwhile the person downloads a file and copies an old one in. After the run, the download and the person's copy
    /// are delivered; whatever the run made is not, the `cp -p` copy with its old time included.
    #[test]
    fn after_the_run_what_the_person_put_there_is_delivered_and_what_the_run_made_is_not() {
        let base = std::env::temp_dir().join(format!("mc-folder-run-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&base).unwrap();
        let key = format!("mc-323-{}", uuid::Uuid::new_v4().simple());
        let t0 = Instant::now();
        let at = |secs: u64| t0 + Duration::from_secs(secs);
        let run_started = SystemTime::now() - Duration::from_secs(60);
        let inside_run = SystemTime::now() - Duration::from_secs(20);
        let long_ago = run_started - Duration::from_secs(86_400);

        record_bot_run_started(&key, t0);
        record_tool_activity(&key, "copy", true, "cp -p ~/archive/old-report.pdf inbox/", at(10));
        record_tool_activity(&key, "copy", false, "cp -p ~/archive/old-report.pdf inbox/", at(12));
        // A patch reported only once ended (Codex's file changes): it may have run since the activity before it.
        record_tool_activity(&key, "patch", false, "add inbox/notes.txt", at(18));
        record_tool_activity(&key, "write", true, "/w/inbox/summary.md", at(20));
        record_tool_activity(&key, "write", false, "/w/inbox/summary.md", at(21));
        record_tool_activity(&key, "script", true, "python3 make_table.py", at(25));
        record_tool_activity(&key, "script", false, "python3 make_table.py", at(28));
        record_bot_run_finished(&key, at(40), Duration::from_millis(SELF_WRITE_GRACE_MS));

        // (file, its events, its modification time, delivered)
        let cases = [
            ("download.pdf", (at(33), at(34)), inside_run, true),
            ("Screenshot 2026-12-11.png", (at(42), at(42)), inside_run, true),
            ("person-old.pdf", (at(11), at(11)), long_ago, true),
            ("old-report.pdf", (at(11), at(11)), long_ago, false),
            ("summary.md", (at(21), at(22)), inside_run, false),
            ("table.csv", (at(27), at(27)), inside_run, false),
        ];
        for (name, (first, last), modified, delivered) in cases {
            let path = base.join(name);
            write_at(&path, name.as_bytes(), modified);
            let started_at = bot_run_start_at(&key, first).expect("inside the run's window").at;
            assert_eq!(started_at, t0);
            let facts = RunFacts {
                run_started,
                named_by_run: tool_named(&key, started_at, name),
                during_tool: tool_ran_between(&key, first, last),
            };
            assert_eq!(dropped_by_person(&path, &held(&path), facts).is_some(), delivered, "{name}: {facts:?}");
        }
        // What appeared during the patch nobody saw start is taken for the run's.
        assert!(tool_ran_between(&key, at(15), at(15)));
        let _ = std::fs::remove_dir_all(&base);
        super::super::lock(bot_runs()).remove(&key);
    }

    /// MC-333: the run starts a command in the background (the tool call returns at once) and that command writes a file into the
    /// watched folder later in the same run. The run made it, so it is not delivered.
    #[test]
    fn a_file_written_by_the_runs_background_command_is_not_delivered() {
        let base = std::env::temp_dir().join(format!("mc-folder-bg-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&base).unwrap();
        let key = format!("mc-333-bg-{}", uuid::Uuid::new_v4().simple());
        let t0 = Instant::now();
        let at = |secs: u64| t0 + Duration::from_secs(secs);
        let run_started = SystemTime::now() - Duration::from_secs(60);
        let inside_run = SystemTime::now() - Duration::from_secs(20);
        record_bot_run_started(&key, t0);
        // Claude's Bash with run_in_background, or `nohup python3 make_report.py &`: the tool call ends in a second.
        record_tool_activity(&key, "bg", true, "nohup python3 make_report.py &", at(5));
        record_tool_activity(&key, "bg", false, "nohup python3 make_report.py &", at(6));
        record_bot_run_finished(&key, at(40), Duration::from_millis(SELF_WRITE_GRACE_MS));
        // The script finishes 14 s after the tool call returned and writes its output.
        let name = "report.csv";
        let path = base.join(name);
        write_at(&path, b"made by the run's own script", inside_run);
        let (first, last) = (at(20), at(20));
        let started_at = bot_run_start_at(&key, first).expect("inside the run's window").at;
        let facts =
            RunFacts { run_started, named_by_run: tool_named(&key, started_at, name), during_tool: tool_ran_between(&key, first, last) };
        let delivered = dropped_by_person(&path, &held(&path), facts);
        let _ = std::fs::remove_dir_all(&base);
        super::super::lock(bot_runs()).remove(&key);
        assert_eq!(delivered, None, "the run's own file is delivered to the bot as the person's: {facts:?}");
    }

    /// MC-333: a long run. Its first tool writes a file (not named in the command); `later` more tool calls follow. Whether the file
    /// is delivered to the bot as the person's.
    fn delivered_after_later_calls(later: u64) -> Option<u64> {
        let base = std::env::temp_dir().join(format!("mc-folder-later-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&base).unwrap();
        let key = format!("mc-333-later-{}", uuid::Uuid::new_v4().simple());
        let t0 = Instant::now();
        let at = |secs: u64| t0 + Duration::from_secs(secs);
        let run_started = SystemTime::now() - Duration::from_secs(4_000);
        let inside_run = SystemTime::now() - Duration::from_secs(3_900);
        record_bot_run_started(&key, t0);
        record_tool_activity(&key, "script", true, "python3 make_table.py", at(10));
        record_tool_activity(&key, "script", false, "python3 make_table.py", at(13));
        for n in 0..later {
            let id = format!("read-{n}");
            record_tool_activity(&key, &id, true, &format!("src/file{n}.rs"), at(20 + n * 5));
            record_tool_activity(&key, &id, false, &format!("src/file{n}.rs"), at(21 + n * 5));
        }
        record_bot_run_finished(&key, at(3_100), Duration::from_millis(SELF_WRITE_GRACE_MS));
        let name = "table.csv";
        let path = base.join(name);
        write_at(&path, b"made by the run's script", inside_run);
        let (first, last) = (at(12), at(12));
        let started_at = bot_run_start_at(&key, first).expect("inside the run's window").at;
        let facts =
            RunFacts { run_started, named_by_run: tool_named(&key, started_at, name), during_tool: tool_ran_between(&key, first, last) };
        let delivered = dropped_by_person(&path, &held(&path), facts);
        let _ = std::fs::remove_dir_all(&base);
        super::super::lock(bot_runs()).remove(&key);
        delivered
    }

    /// MC-333: the run made the file, so it is not delivered, however many tool calls came after it.
    #[test]
    fn a_file_written_early_in_a_long_run_is_not_delivered() {
        assert_eq!(delivered_after_later_calls(400), None, "400 later tool calls");
        assert_eq!(
            delivered_after_later_calls(600),
            None,
            "600 later tool calls: the run's own file is delivered to the bot as the person's"
        );
    }

    /// MC-602: the notices of a run's files come half a minute late, after the run and its grace period. What its tool made is still
    /// the run's; what the person saved while no tool ran, before the run or after it is theirs.
    #[test]
    fn a_late_notice_is_judged_by_when_the_file_changed() {
        let root = std::env::temp_dir().join(format!("mc-folder-late-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&root).unwrap();
        let key = format!("mc-602-{}", uuid::Uuid::new_v4().simple());
        let t0 = Instant::now();
        let at = |secs: u64| t0 + Duration::from_secs(secs);
        let now = on_both(at(60));
        record_bot_run_started(&key, at(10));
        record_tool_activity(&key, "script", true, "python3 make_table.py", at(12));
        record_tool_activity(&key, "script", false, "python3 make_table.py", at(14));
        record_bot_run_finished(&key, at(30), Duration::from_millis(SELF_WRITE_GRACE_MS));
        // (file, when it changed, one of the run's time, the person's)
        let cases = [
            ("table.csv", at(13), true, false),
            ("while-it-thought.md", at(22), true, true),
            ("just-after.md", at(32), true, true),
            ("later.md", at(40), false, true),
            ("before.md", at(5), false, true),
        ];
        for (name, changed, in_a_run, persons) in cases {
            let path = root.join(name);
            write_at(&path, name.as_bytes(), now.wall - (now.at - changed));
            let times = Times { first: at(50), last: at(50), changed };
            assert_eq!(times.in_a_run(&key), in_a_run, "{name}");
            // One outside the run is not held at all: it fires.
            let delivered =
                !in_a_run || dropped_by_person(&path, &held(&path), run_facts(&key, &path, &root, times, now).unwrap()).is_some();
            assert_eq!(delivered, persons, "{name}");
        }
        let _ = std::fs::remove_dir_all(&root);
        super::super::lock(bot_runs()).remove(&key);
    }

    /// MC-605: a bot's runs and the files held for them, all times in seconds from `t0`.
    struct BotRuns {
        key: String,
        root: PathBuf,
        t0: Instant,
        now: Now,
        /// MC-610: from when on the wall clock is how many seconds off: the computer slept, or the clock was adjusted.
        jumps: Vec<(f64, f64)>,
    }

    impl BotRuns {
        fn new() -> BotRuns {
            BotRuns::with_jumps(&[])
        }

        fn with_jumps(jumps: &[(f64, f64)]) -> BotRuns {
            let root = std::env::temp_dir().join(format!("mc-folder-before-{}", uuid::Uuid::new_v4().simple()));
            std::fs::create_dir_all(&root).unwrap();
            let t0 = Instant::now();
            let key = format!("mc-605-{}", uuid::Uuid::new_v4().simple());
            let mut bot = BotRuns { key, root, t0, now: on_both(t0), jumps: jumps.to_vec() };
            bot.now = bot.both(1_000.0);
            bot
        }

        fn wall(&self, secs: f64) -> SystemTime {
            let off: f64 = self.jumps.iter().filter(|(from, _)| secs >= *from).map(|(_, by)| by).sum();
            on_both(self.t0).wall + Duration::from_secs_f64(secs + off)
        }

        fn both(&self, secs: f64) -> Now {
            Now { wall: self.wall(secs), at: self.at(secs) }
        }

        fn at(&self, secs: f64) -> Instant {
            self.t0 + Duration::from_secs_f64(secs)
        }

        fn run(&self, from: f64, to: f64, tools: &[(f64, f64, &str)]) {
            super::record_bot_run_started(&self.key, self.both(from));
            for (start, end, subject) in tools {
                super::record_tool_activity(&self.key, subject, true, subject, self.both(*start));
                super::record_tool_activity(&self.key, subject, false, subject, self.both(*end));
            }
            super::record_bot_run_finished(&self.key, self.both(to), Duration::from_millis(SELF_WRITE_GRACE_MS));
        }

        /// Whether the file `name`, written at `written` and its notice read at `noticed`, is told as the person's, held or not.
        fn told(&self, name: &str, written: f64, noticed: f64) -> bool {
            let changed = placed(Some(&self.key), self.wall(written), self.both(noticed)).unwrap();
            let times = Times { first: self.at(noticed), last: self.at(noticed), changed };
            !times.in_a_run(&self.key) || self.judged(name, times, self.wall(written))
        }

        /// Whether the held file `name` is told as the person's, from when its first and last event came, when it changed and its
        /// modification time.
        fn persons(&self, name: &str, [first, last, changed]: [f64; 3], modified: f64) -> bool {
            let times = Times { first: self.at(first), last: self.at(last), changed: self.at(changed) };
            self.judged(name, times, self.wall(modified))
        }

        fn judged(&self, name: &str, times: Times, modified: SystemTime) -> bool {
            let path = self.root.join(name);
            write_at(&path, name.as_bytes(), modified);
            run_facts(&self.key, &path, &self.root, times, self.now)
                .is_some_and(|facts| dropped_by_person(&path, &held(&path), facts).is_some())
        }
    }

    impl Drop for BotRuns {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
            super::super::lock(bot_runs()).remove(&self.key);
        }
    }

    /// MC-605: a file that came and changed before the run it was held for is the person's, unless that run names it or changed it.
    #[test]
    fn a_file_from_just_before_the_run_is_the_persons() {
        let bot = BotRuns::new();
        bot.run(100.0, 130.0, &[(100.5, 103.0, "python3 make.py"), (110.0, 111.0, "cat inbox/read.md")]);
        assert!(bot.persons("mine.md", [99.7, 99.7, 99.7], 99.7), "though a tool ran at once");
        assert!(bot.persons("late-last.md", [99.7, 101.0, 99.7], 99.7), "its last notice came in the run");
        assert!(bot.persons("moved.md", [99.7, 99.7, 99.7], 5.0), "moved in with an old modification time");
        assert!(bot.persons("ahead.md", [99.7, 99.7, 99.7], 900.0), "or one ahead of the clock");
        // Where only the modification time is told, that is when it changed.
        assert!(bot.persons("moved-fat.md", [99.7, 99.7, 5.0], 5.0));
        assert!(!bot.persons("read.md", [99.7, 99.7, 99.7], 99.7), "the run names it");
        assert!(!bot.persons("rewritten.md", [99.7, 102.0, 102.0], 102.0), "a tool changed it");
        assert!(!bot.persons("tick.md", [90.0, 99.995, 99.995], 99.995), "changed as the run began, its time rounded down");
        assert!(bot.persons("after.md", [135.0, 135.0, 135.0], 135.0), "no run followed: held only as the watch was busy");
        assert!(bot.persons("before-late.md", [135.0, 135.0, 99.0], 99.0), "nor for one whose notice came after the run");
    }

    /// MC-605: what a run wrote at its very end is its own, whether the next one starts in its grace period or just after; what the
    /// person puts in between the two is theirs, also when more runs follow.
    #[test]
    fn a_file_from_the_end_of_one_run_is_not_told_after_the_next() {
        for next in [131.0, 134.1] {
            let bot = BotRuns::new();
            bot.run(100.0, 130.0, &[(128.0, 129.9, "python3 make.py")]);
            bot.run(next, 160.0, &[]);
            bot.run(161.0, 170.0, &[(162.0, 163.0, "cat inbox/later.md")]);
            assert!(!bot.persons("own.md", [129.9, 129.9, 129.9], 129.9), "{next}");
            assert!(!bot.persons("own-late.md", [134.05, 134.05, 129.9], 129.9), "{next}: its notice came late");
            assert!(bot.persons("waited.md", [99.0, 99.0, 99.0], 99.0), "{next}: from before them all");
            assert!(!bot.persons("later.md", [99.0, 99.0, 99.0], 99.0), "{next}: named by a run it waited through");
        }
        let bot = BotRuns::new();
        bot.run(100.0, 130.0, &[(128.0, 129.9, "cat inbox/between.md")]);
        bot.run(140.0, 160.0, &[]);
        assert!(bot.persons("between.md", [139.0, 139.0, 139.0], 139.0), "the earlier run read it; the person changed it since");
    }

    /// MC-605: a run left a command in the background; what comes after it, before the next run, may be that command's.
    #[test]
    fn a_file_after_a_run_that_left_a_command_is_not_told_after_the_next() {
        let bot = BotRuns::new();
        bot.run(100.0, 130.0, &[(110.0, 111.0, "nohup python3 make.py &")]);
        bot.run(150.0, 160.0, &[]);
        bot.run(200.0, 210.0, &[]);
        assert!(!bot.persons("report.csv", [149.0, 149.0, 149.0], 149.0));
        assert!(!bot.persons("much-later.csv", [199.0, 199.0, 199.0], 199.0), "it may still run");
        assert!(!bot.persons("after-all.csv", [215.0, 215.0, 215.0], 215.0), "also with no run after it");
        assert!(bot.persons("moved.md", [149.0, 149.0, 149.0], 5.0), "older than the run that left it");
        assert!(bot.persons("before.md", [99.0, 99.0, 99.0], 99.0), "from before that run");
    }

    /// MC-605: of what is in the folder as a run ends, only what was both modified and put there while a tool ran is noted as left by
    /// it; it stays so through later runs until it is written again.
    #[test]
    fn only_what_the_tools_made_is_noted_as_left() {
        let made = BotRuns::new();
        let (key, root) = (made.key.clone(), std::fs::canonicalize(&made.root).unwrap());
        let guard = Arc::new(Mutex::new(LoopGuard::default()));
        super::super::lock(open_folders()).push(Open {
            key: key.clone(),
            bot: Some(key.clone()),
            root: root.clone(),
            guard: guard.clone(),
            queue: Arc::default(),
            epoch: made.t0,
            carried: FolderBaseline::default(),
        });
        let _opened = Opened(guard);
        let start = Instant::now();
        let ago = |secs: u64| (start.checked_sub(Duration::from_secs(secs)).unwrap(), SystemTime::now() - Duration::from_secs(secs));
        // A tool ran twenty seconds ago; the person put two files in just now, one with a time of that tool's.
        record_bot_run_started(&key, ago(30).0);
        record_tool_activity(&key, "early", true, "python3 make.py", ago(21).0);
        record_tool_activity(&key, "early", false, "python3 make.py", ago(19).0);
        write_at(&root.join("moved.md"), b"the person's", ago(20).1);
        std::fs::write(root.join("saved.md"), b"the person's").unwrap();
        let end = Instant::now() + Duration::from_secs(1);
        record_bot_run_finished(&key, end, Duration::ZERO);
        note_left_files(&key, end);
        assert_eq!(left_by_run(&key, &root.join("moved.md")), None, "put there while no tool ran");
        assert_eq!(left_by_run(&key, &root.join("saved.md")), None);

        // A tool runs now and makes two files.
        record_bot_run_started(&key, Instant::now());
        record_tool_activity(&key, "now", true, "python3 make.py", Instant::now());
        for name in ["own.md", "edited.md"] {
            std::fs::write(root.join(name), b"the bot's").unwrap();
        }
        record_tool_activity(&key, "now", false, "python3 make.py", Instant::now());
        let end = Instant::now() + Duration::from_secs(1);
        record_bot_run_finished(&key, end, Duration::ZERO);
        note_left_files(&key, end);
        let own = left_by_run(&key, &root.join("own.md"));
        assert!(own.is_some());
        write_at(&root.join("edited.md"), b"the person's", SystemTime::now());
        assert_eq!(left_by_run(&key, &root.join("edited.md")), None, "written since");
        // A later run in which nothing was made.
        super::super::lock(bot_runs()).get_mut(&key).unwrap().tool_windows.clear();
        note_left_files(&key, end);
        assert_eq!(left_by_run(&key, &root.join("own.md")), own);
        assert_eq!(left_by_run(&key, &root.join("edited.md")), None);
    }

    /// MC-605: where a run may be missing from what is known, a file from that time stays the bot's.
    #[test]
    fn a_file_from_a_time_not_known_stays_the_bots() {
        let bot = BotRuns::new();
        // Its start was not seen (one the daemon kept through the app's restart).
        record_bot_run_finished(&bot.key, bot.at(130.0), Duration::from_millis(SELF_WRITE_GRACE_MS));
        bot.run(140.0, 150.0, &[]);
        assert!(!bot.persons("in-it.md", [120.0, 120.0, 120.0], 120.0));
        assert!(bot.persons("after-it.md", [139.0, 139.0, 139.0], 139.0));
        // A known run's end told twice is no run missed.
        let bot = BotRuns::new();
        bot.run(100.0, 130.0, &[]);
        record_bot_run_finished(&bot.key, bot.at(130.1), Duration::from_millis(SELF_WRITE_GRACE_MS));
        assert!(bot.persons("before.md", [99.0, 99.0, 99.0], 99.0));
        // More runs than are kept.
        let bot = BotRuns::new();
        for n in 0..=MAX_BOT_RUN_WINDOWS {
            let from = 100.0 + n as f64 * 10.0;
            bot.run(from, from + 5.0, &[]);
        }
        assert!(!bot.persons("in-the-first.md", [104.0, 104.0, 104.0], 104.0));
        assert!(bot.persons("since.md", [109.5, 109.5, 109.5], 109.5));
    }

    /// MC-610: the computer sleeps for an hour in the middle of a run, while a tool runs or between two, or after the run.
    #[test]
    fn a_sleep_does_not_change_whose_a_file_is() {
        for slept in [102.5, 107.0, 111.0, 125.0, 132.0, 140.0] {
            let bot = BotRuns::with_jumps(&[(slept, 3_600.0)]);
            bot.run(100.0, 130.0, &[(100.5, 103.0, "python3 make.py"), (110.0, 112.0, "python3 more.py")]);
            // Read at once, or only long after the run.
            for late in [0.0, 200.0] {
                for written in [100.6, 102.0, 102.9, 110.5, 111.5] {
                    assert!(!bot.told("own.md", written, written + late), "{slept}: the bot's of {written}, {late} late");
                }
                for written in [50.0, 99.7, 135.0, 150.0] {
                    assert!(bot.told("mine.md", written, written + late), "{slept}: the person's of {written}, {late} late");
                }
            }
            assert!(bot.persons("before.md", [99.7, 99.7, 99.7], 99.7), "{slept}: held through the run");
            assert!(bot.persons("copied.md", [102.0, 102.0, 102.0], 50.0), "{slept}: put in during a tool, with its own time");
            assert!(bot.told("while-it-thought.md", 120.0, 120.0), "{slept}");
        }
    }

    /// MC-610: the clock is set forward or back by a few seconds in a run. What it showed twice is left the bot's.
    #[test]
    fn a_clock_set_in_a_run_does_not_tell_the_bots_file_as_the_persons() {
        for by in [-5.0, -0.5, 0.5, 5.0] {
            for set in [100.2, 101.0, 107.0, 125.0] {
                let bot = BotRuns::with_jumps(&[(set, by)]);
                bot.run(100.0, 130.0, &[(100.5, 103.0, "python3 make.py"), (110.0, 112.0, "python3 more.py")]);
                for late in [0.0, 200.0] {
                    for written in [100.6, 101.5, 102.9, 110.5, 111.5] {
                        assert!(!bot.told("own.md", written, written + late), "{by} at {set}: the bot's of {written}, {late} late");
                    }
                    for written in [50.0, 90.0, 145.0] {
                        assert!(bot.told("mine.md", written, written + late), "{by} at {set}: the person's of {written}, {late} late");
                    }
                }
                assert!(bot.persons("before.md", [99.7, 99.7, 99.7], 99.7), "{by} at {set}: held through the run");
            }
        }
    }

    /// MC-610: what the bot writes as its run starts is its own, its time rounded down to the clock's tick or the two clocks a little
    /// apart by the time it is judged.
    #[test]
    fn a_file_written_as_the_run_starts_is_the_bots() {
        for drift in [-0.000_4, 0.0, 0.000_4] {
            let bot = BotRuns::with_jumps(&[(105.0, drift)]);
            bot.run(100.0, 130.0, &[(100.0, 103.0, "python3 make.py")]);
            for written in [100.0, 100.000_05] {
                for late in [0.0, 200.0] {
                    assert!(!bot.told("own.md", written, written + late), "{drift}: {written}, {late} late");
                }
                assert!(!bot.persons("own.md", [100.1, 100.1, written], written - 0.016), "{drift}: a tick early");
            }
            assert!(!bot.told("tick.md", 99.984, 200.0), "{drift}: a tick early and its notice late");
            assert!(bot.told("mine.md", 99.95, 99.96), "{drift}: the person's, just before");
            assert!(bot.persons("mine.md", [99.95, 100.1, 99.95], 99.95), "{drift}: its last notice in the run");
        }
    }

    /// MC-610: only the moments around which the clocks ran apart are kept, however many calls a run makes.
    #[test]
    fn a_long_run_keeps_few_clock_marks() {
        let bot = BotRuns::with_jumps(&[(500.0, 3_600.0)]);
        let calls: Vec<(f64, f64, &str)> = (0..800).map(|n| (101.0 + f64::from(n), 101.5 + f64::from(n), "make")).collect();
        bot.run(100.0, 950.0, &calls);
        assert!(super::super::lock(bot_runs())[&bot.key].marks.len() <= 5);
        for written in [101.2, 499.2, 500.2, 900.2] {
            let at = placed(Some(&bot.key), bot.wall(written), bot.now).unwrap();
            let off = at.max(bot.at(written)) - at.min(bot.at(written));
            assert!(off <= Duration::from_secs(1), "{written}: {off:?} off");
        }
    }

    /// MC-602: a file's change time tells when it was put there, whatever modification time it kept; one in a folder moved in came with
    /// the folder.
    #[test]
    fn a_moved_file_changed_when_it_was_moved() {
        let base = std::env::temp_dir().join(format!("mc-folder-moved-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(base.join("out/deep")).unwrap();
        std::fs::create_dir_all(base.join("in")).unwrap();
        for name in ["out/a.md", "out/deep/b.md"] {
            write_at(&base.join(name), b"old", SystemTime::now() - Duration::from_secs(3_600));
        }
        std::thread::sleep(Duration::from_millis(1_100));
        let moved = SystemTime::now() - Duration::from_millis(100);
        std::fs::rename(base.join("out/a.md"), base.join("in/a.md")).unwrap();
        std::fs::rename(base.join("out"), base.join("in/out")).unwrap();
        let mut files = files_in(&base.join("in"), None, MAX_SEED_DEPTH);
        files.sort_by(|a, b| a.path.cmp(&b.path));
        let came: Vec<(bool, bool)> = files.iter().map(|file| (file.changed >= Some(moved), file.came >= Some(moved))).collect();
        let _ = std::fs::remove_dir_all(&base);
        assert_eq!(came, [(true, true), (false, true)]);
    }

    /// MC-333: a command that leaves a process running after it returns, and the `&` that do not.
    #[test]
    fn background_commands_are_told_from_the_rest() {
        for command in ["nohup python3 make_report.py &", "python3 serve.py & sleep 1", "setsid ./watch.sh", "./job.sh; disown", "a &"] {
            assert!(starts_background(command), "{command}");
        }
        for command in ["cargo test && echo ok", "make 2>&1 | tee log", "ls &>/dev/null", "cat a >&2", "src/notes&co.md", ""] {
            assert!(!starts_background(command), "{command}");
        }
    }

    /// MC-333: a background task the agent reported (Claude's `run_in_background`) makes the rest of the run a tool call's time; the
    /// run's end closes it.
    #[test]
    fn a_background_task_counts_until_the_run_ends() {
        let key = format!("mc-333-task-{}", uuid::Uuid::new_v4().simple());
        let t0 = Instant::now();
        let at = |secs: u64| t0 + Duration::from_secs(secs);
        record_bot_run_started(&key, t0);
        record_tool_activity(&key, "bash", true, "python3 make_report.py", at(5));
        record_tool_activity(&key, "bash", false, "python3 make_report.py", at(6));
        assert!(!tool_ran_between(&key, at(20), at(20)), "no background work yet");
        record_background_work(&key, at(6));
        assert!(tool_ran_between(&key, at(20), at(20)));
        record_bot_run_finished(&key, at(40), Duration::from_millis(SELF_WRITE_GRACE_MS));
        assert!(tool_ran_between(&key, at(30), at(30)));
        assert!(!tool_ran_between(&key, at(60), at(60)), "the window closes at the run's end");
        super::super::lock(bot_runs()).remove(&key);
    }

    /// MC-323: a download made while one of the run's tools ran is the person's when it carries the browser's quarantine mark.
    #[test]
    #[cfg(target_os = "macos")]
    #[allow(clippy::disallowed_methods)] // the system's `xattr` marks the file as a browser would; no child process of the app's
    fn a_download_while_a_tool_ran_is_the_persons_by_its_mark() {
        let base = std::env::temp_dir().join(format!("mc-folder-mark-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&base).unwrap();
        let facts = RunFacts { run_started: SystemTime::now() - Duration::from_secs(60), named_by_run: false, during_tool: true };
        let path = base.join("invoice.pdf");
        std::fs::write(&path, b"%PDF downloaded").unwrap();
        assert_eq!(dropped_by_person(&path, &held(&path), facts), None, "no mark: the tool's");
        let status =
            std::process::Command::new("xattr").args(["-w", "com.apple.quarantine", "0083;675a1b2c;Safari;"]).arg(&path).status().unwrap();
        assert!(status.success());
        assert_eq!(dropped_by_person(&path, &held(&path), facts), Some(15));
        let _ = std::fs::remove_dir_all(&base);
    }

    /// MC-323: a tool call names a file when the name stands on its own in its command or path, in any case.
    #[test]
    fn a_tool_call_names_a_file_only_on_its_own() {
        assert!(names_file("cp -p ~/archive/old-report.pdf inbox/", "old-report.pdf"));
        assert!(names_file("/w/inbox/Summary.MD", "summary.md"));
        assert!(names_file("mv \"My File.pdf\" done/", "My File.pdf"));
        assert!(names_file("mv My\\ File.pdf done/", "My File.pdf"));
        assert!(names_file("add inbox/보고서.pdf · update notes.md", "보고서.pdf"));
        assert!(names_file("cat report.pdf.", "report.pdf"));
        assert!(!names_file("cat data.md", "a.md"));
        assert!(!names_file("cat my-report.pdf", "report.pdf"));
        assert!(!names_file("cat report.pdfx", "report.pdf"));
        assert!(!names_file("ls", ""));
    }

    /// MC-323: a tool call running when the bot's run ends counts as running until then; tool calls before a run's start do not
    /// name its files.
    #[test]
    fn an_open_tool_call_ends_with_the_run_and_older_subjects_do_not_count() {
        let key = format!("mc-323-open-{}", uuid::Uuid::new_v4().simple());
        let t0 = Instant::now();
        let at = |secs: u64| t0 + Duration::from_secs(secs);
        record_bot_run_started(&key, t0);
        record_tool_activity(&key, "early", false, "touch first.md", at(1));
        record_tool_activity(&key, "long", true, "npm run build", at(5));
        assert!(tool_ran_between(&key, at(100), at(100)), "still running");
        record_bot_run_finished(&key, at(30), Duration::ZERO);
        assert!(tool_ran_between(&key, at(29), at(29)));
        assert!(!tool_ran_between(&key, at(40), at(40)), "past the run and the slack");
        assert!(tool_named(&key, t0, "first.md"));
        assert!(!tool_named(&key, at(2), "first.md"), "named before that run started");
        super::super::lock(bot_runs()).remove(&key);
    }

    /// End-to-end OS watcher test using `notify` on a temporary directory:
    /// - ignores `.crdownload` and `.DS_Store`
    /// - debounces a real created file
    /// - rejects symlinks escaping the watched directory
    /// - stops cleanly when dropped
    #[tokio::test]
    async fn os_folder_watcher_detects_new_file_ignores_temps_and_blocks_symlink_escape() {
        let base = std::env::temp_dir().join(format!("mc-folder-watch-test-{}", uuid::Uuid::new_v4().simple()));
        let watched = base.join("inbox");
        let outside = base.join("outside");
        std::fs::create_dir_all(&watched).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        let canon_root = std::fs::canonicalize(&watched).unwrap();

        let (tx, mut rx) = mpsc::channel::<notify::Result<Event>>(64);
        let mut watcher = notify::recommended_watcher(move |res| {
            let _ = tx.try_send(res);
        })
        .unwrap();
        watcher.watch(&canon_root, RecursiveMode::NonRecursive).unwrap();

        let mut queue = DebounceQueue::default();
        let mut guard = LoopGuard::default();
        let epoch = Instant::now();

        // Write temp files (ignored) and a real PDF (accepted) plus a symlink escape (blocked).
        std::fs::write(watched.join(".DS_Store"), b"junk").unwrap();
        std::fs::write(watched.join("partial.crdownload"), b"downloading").unwrap();
        std::fs::write(outside.join("secret.pdf"), b"secret").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(outside.join("secret.pdf"), watched.join("escape.pdf")).unwrap();
        std::fs::write(watched.join("receipt.pdf"), b"%PDF-1.4 receipt content").unwrap();

        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        let mut found = Vec::new();
        while tokio::time::Instant::now() < deadline && found.is_empty() {
            tokio::select! {
                Some(ev) = rx.recv() => {
                    ingest_notify_event(&canon_root, false, ev, &mut queue, &mut guard, epoch, None);
                }
                _ = tokio::time::sleep(Duration::from_millis(80)) => {
                    let now_ms = epoch.elapsed().as_millis() as u64;
                    let ready = queue.drain_ready(now_ms, 200, |p| std::fs::metadata(p).ok().filter(|m| m.is_file()).map(|m| m.len()));
                    for ready_file in ready {
                        let path = ready_file.path;
                        if !is_within_root(&canon_root, &path) {
                            continue;
                        }
                        if let Ok((size, hash)) = fingerprint_file(&path)
                            && let Some(kind) = guard.observe_event(
                                &path,
                                &hash,
                                ready_file.first_event_ms,
                                ready_file.last_event_ms,
                                now_ms,
                                false,
                            )
                        {
                            found.push((path.file_name().unwrap().to_string_lossy().to_string(), kind, size));
                        }
                    }
                }
            }
        }
        drop(watcher);
        let _ = std::fs::remove_dir_all(&base);

        assert_eq!(found.len(), 1, "expected only receipt.pdf, got {found:?}");
        assert_eq!(found[0].0, "receipt.pdf");
        assert_eq!(found[0].1, FolderEventKind::Added);
        assert!(found[0].2 > 0);
    }

    #[test]
    fn bot_run_lifecycle_hooks_suppress_write_drained_after_bot_stops() {
        let bot_key = format!("test-bot-{}", uuid::Uuid::new_v4().simple());
        let epoch = Instant::now();
        let mut queue = DebounceQueue::default();
        let mut guard = LoopGuard::default();

        // Bot starts at +100ms, writes a file at +200ms, finishes at +300ms (with 4s grace -> busy through +4300ms).
        record_bot_run_started(&bot_key, epoch + Duration::from_millis(100));
        let bot_file = PathBuf::from("/inbox/bot-result.csv");
        queue.record(bot_file.clone(), FolderEventKind::Added, 200, Some(64));
        record_bot_run_finished(&bot_key, epoch + Duration::from_millis(300), Duration::from_millis(SELF_WRITE_GRACE_MS));

        // Drain happens at +5500ms (5s debounce): bot is already stopped AND grace has expired!
        let now_ms = 5_500;
        let ready = queue.drain_ready(now_ms, 5_000, |_| Some(64));
        assert_eq!(ready.len(), 1);
        let rf = &ready[0];
        let first_at = epoch + Duration::from_millis(rf.first_event_ms);
        let last_at = epoch + Duration::from_millis(rf.last_event_ms);
        let now_at = epoch + Duration::from_millis(now_ms);
        assert!(!bot_is_in_grace_or_active(&bot_key, now_at), "bot is no longer running or in grace at drain time");
        assert!(bot_was_active_at(&bot_key, first_at), "file arrival overlapped bot run");

        let suppressed =
            bot_is_in_grace_or_active(&bot_key, now_at) || bot_was_active_at(&bot_key, first_at) || bot_was_active_at(&bot_key, last_at);
        assert_eq!(
            guard.observe_event(&rf.path, "hash-bot", rf.first_event_ms, rf.last_event_ms, now_ms, suppressed),
            None,
            "file written during bot run must not re-trigger when drained after bot stopped"
        );

        // A user file dropped at +6000ms (after grace ended) and drained at +11500ms fires normally.
        let user_file = PathBuf::from("/inbox/user-drop.pdf");
        queue.record(user_file.clone(), FolderEventKind::Added, 6_000, Some(128));
        let ready = queue.drain_ready(11_500, 5_000, |_| Some(128));
        assert_eq!(ready.len(), 1);
        let rf = &ready[0];
        let first_at = epoch + Duration::from_millis(rf.first_event_ms);
        let last_at = epoch + Duration::from_millis(rf.last_event_ms);
        let now_at = epoch + Duration::from_millis(11_500);
        let suppressed =
            bot_is_in_grace_or_active(&bot_key, now_at) || bot_was_active_at(&bot_key, first_at) || bot_was_active_at(&bot_key, last_at);
        assert!(!suppressed);
        assert_eq!(
            guard.observe_event(&rf.path, "hash-user", rf.first_event_ms, rf.last_event_ms, 11_500, suppressed),
            Some(FolderEventKind::Added)
        );
    }
}

#[cfg(test)]
mod watch_goes_on_tests {
    /// MC-447: a bot's watch stops while it sleeps and once its chat is gone, but a one-time request still waiting watches on
    /// without its chat (what it finds goes to the report box).
    #[test]
    fn a_waiting_request_watches_on_without_its_chat() {
        assert!(super::watch_goes_on(Some(false), false));
        assert!(!super::watch_goes_on(Some(true), true), "asleep: no look");
        assert!(!super::watch_goes_on(None, false), "an ordinary watch ends with its bot");
        assert!(super::watch_goes_on(None, true), "a request waits on");
    }
}

#[cfg(test)]
mod watch_check_tests {
    use mighty_core::automation::checks::CheckKind;

    /// MC-445: a folder watch that could not start (no folder, the OS refused) reaches the check log as one that could not look; one
    /// that started notes nothing of its own.
    #[test]
    fn a_folder_watch_that_could_not_start_is_noted_as_unreachable() {
        assert_eq!(super::watch_check(Some("폴더가 없어요")), Some(CheckKind::Unreachable));
        assert_eq!(super::watch_check(None), None);
    }
}
