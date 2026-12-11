//! MC-324: the main thread's hang watch. A thread of its own queues a ping on the main thread every second (the main dispatch queue,
//! `platform::post_to_main_queue`); a ping not answered within [`STALL`] is a hang: one line in host.log, then `/usr/bin/sample` of
//! this process for [`SAMPLE_SECONDS`] into `<logs>/hangs/hang-<local time>.txt` (the newest [`KEEP`] reports are kept), once per
//! hang. When the main thread answers again a second line gives how long it was stuck.
//!
//! - The watch arms only once the main thread has answered its first ping, so a slow start-up is not a hang.
//! - A watch thread that itself woke late (the Mac asleep, App Nap) starts the count again instead of calling it a hang.
//! - Not in a smoke (its profile is compared file by file) and not while the app quits; Windows has no watch
//!   (`post_to_main_queue` answers false there).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::host::Host;

/// How often the main thread is pinged.
const INTERVAL: Duration = Duration::from_secs(1);
/// A ping unanswered for longer than this is a hang (ms).
const STALL_MS: u64 = 5_000;
/// The watch thread's own tick later than this means it did not run on time itself (ms).
const LATE_MS: u64 = 3_000;
/// How long the sampler records the stuck process.
const SAMPLE_SECONDS: u32 = 3;
/// The longest the sampler is waited for (its symbols take a while after the recording); then it is stopped.
const SAMPLE_WAIT: Duration = Duration::from_secs(60);
/// The hang reports kept in the folder, the newest.
const KEEP: usize = 10;
/// The folder under the host's log folder.
pub const FOLDER: &str = "hangs";

/// What one tick of the watch found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// The ping posted `silent_ms` ago has no answer yet: the main thread is stuck (once per hang).
    Stalled { silent_ms: u64 },
    /// The main thread answered again, `stalled_ms` after the unanswered ping was posted.
    Recovered { stalled_ms: u64 },
}

/// One tick's outcome: the ping to post now (its id), and what the watch found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Tick {
    pub post: Option<u64>,
    pub event: Option<Event>,
}

#[derive(Debug, Clone, Copy)]
struct Ping {
    id: u64,
    posted: u64,
}

/// The watch's state over a clock of milliseconds: pure, so the tests drive it with made-up times. One ping is out at a time.
#[derive(Debug, Default)]
pub struct Watch {
    outstanding: Option<Ping>,
    armed: bool,
    reported: bool,
    last_tick: Option<u64>,
    next_id: u64,
}

impl Watch {
    /// A tick at `now`; `answered` is the id of the last ping the main thread answered (0 before any) and `answered_at` when.
    pub fn tick(&mut self, now: u64, answered: u64, answered_at: u64) -> Tick {
        let late = self.last_tick.is_some_and(|last| now.saturating_sub(last) > LATE_MS);
        self.last_tick = Some(now);
        let mut event = None;
        if let Some(ping) = self.outstanding {
            if answered >= ping.id {
                self.outstanding = None;
                self.armed = true;
                if self.reported {
                    self.reported = false;
                    event = Some(Event::Recovered { stalled_ms: answered_at.saturating_sub(ping.posted) });
                }
            } else if self.reported {
                // Reported already: wait for the answer.
            } else if late {
                // This thread did not run on time: the ping's time is not the main thread's to answer for.
                self.outstanding = Some(Ping { posted: now, ..ping });
            } else if self.armed && now.saturating_sub(ping.posted) > STALL_MS {
                self.reported = true;
                event = Some(Event::Stalled { silent_ms: now - ping.posted });
            }
        }
        let mut post = None;
        if self.outstanding.is_none() {
            self.next_id += 1;
            self.outstanding = Some(Ping { id: self.next_id, posted: now });
            post = Some(self.next_id);
        }
        Tick { post, event }
    }
}

/// The report's name for a hang seen at `now` (local time, sorting by time).
pub fn report_name(now: chrono::DateTime<chrono::Local>) -> String {
    format!("hang-{}.txt", now.format("%Y%m%d-%H%M%S"))
}

/// The reports among `names` to remove so that the newest `keep` stay (the names sort by time); other files are left alone.
pub fn to_remove(mut names: Vec<String>, keep: usize) -> Vec<String> {
    names.retain(|name| name.starts_with("hang-") && name.ends_with(".txt"));
    names.sort();
    let extra = names.len().saturating_sub(keep);
    names.truncate(extra);
    names
}

/// The hang reports in `folder`, the newest last (the diagnostics bundle takes them).
pub fn reports(folder: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(folder) else { return Vec::new() };
    let mut names: Vec<String> = entries.filter_map(|entry| entry.ok()?.file_name().into_string().ok()).collect();
    names.retain(|name| name.starts_with("hang-") && name.ends_with(".txt"));
    names.sort();
    names.into_iter().map(|name| folder.join(name)).collect()
}

/// What the main thread's answer writes: the ping's id, and when (ms since the watch began).
struct Answers {
    began: Instant,
    id: AtomicU64,
    at: AtomicU64,
}

impl Answers {
    fn now(&self) -> u64 {
        u64::try_from(self.began.elapsed().as_millis()).unwrap_or(u64::MAX)
    }
}

/// Starts the watch (once, from the app's setup); nothing in a smoke or where the main thread is not watched.
pub fn start(host: &Arc<Host>) {
    if host.smoke.is_some() {
        return;
    }
    let answers = Arc::new(Answers { began: Instant::now(), id: AtomicU64::new(0), at: AtomicU64::new(0) });
    // The first ping, which arms the watch once answered; also the check that this OS has the queue.
    let first = answers.clone();
    if !crate::platform::post_to_main_queue(move || answer(&first, 1)) {
        return;
    }
    let host = host.clone();
    let _ = std::thread::Builder::new().name("main-watchdog".into()).spawn(move || {
        let mut watch = Watch::default();
        // The first ping is the watch's own first.
        let _ = watch.tick(answers.now(), 0, 0);
        while host.wait_or_close(INTERVAL) {
            let id = answers.id.load(Ordering::Acquire);
            let at = answers.at.load(Ordering::Relaxed);
            let tick = watch.tick(answers.now(), id, at);
            if let Some(ping) = tick.post {
                let answers = answers.clone();
                crate::platform::post_to_main_queue(move || answer(&answers, ping));
            }
            match tick.event {
                Some(Event::Stalled { silent_ms }) if !host.closing() => stalled(&host, silent_ms),
                Some(Event::Recovered { stalled_ms }) => {
                    host.log.line(&format!("main thread: answered again after {:.1} s", stalled_ms as f64 / 1000.0));
                }
                _ => {}
            }
        }
    });
}

/// The main thread's side of a ping: when, then which (the watch reads the id first).
fn answer(answers: &Answers, ping: u64) {
    answers.at.store(answers.now(), Ordering::Relaxed);
    answers.id.store(ping, Ordering::Release);
}

/// A hang: the sampler started first (a log stuck behind the main thread must not stop it), the line written, the sampler waited
/// for, and the oldest reports past [`KEEP`] removed.
fn stalled(host: &Host, silent_ms: u64) {
    let folder = host.log.dir().join(FOLDER);
    let name = report_name(chrono::Local::now());
    let file = folder.join(&name);
    let sampler = std::fs::create_dir_all(&folder).and_then(|()| crate::platform::sample_self(SAMPLE_SECONDS, &file));
    let seconds = silent_ms as f64 / 1000.0;
    match sampler {
        Ok(mut child) => {
            host.log.line(&format!("main thread: no answer for {seconds:.1} s; sampling it to {FOLDER}/{name}"));
            let deadline = Instant::now() + SAMPLE_WAIT;
            let status = loop {
                match child.try_wait() {
                    Ok(Some(status)) => break Some(status),
                    Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(100)),
                    _ => {
                        let _ = child.kill();
                        let _ = child.wait();
                        break None;
                    }
                }
            };
            if !status.is_some_and(|status| status.success()) {
                host.log.line(&format!("main thread: the sample did not finish ({status:?})"));
            }
        }
        Err(error) => host.log.line(&format!("main thread: no answer for {seconds:.1} s; not sampled: {error}")),
    }
    prune(&folder);
}

fn prune(folder: &Path) {
    let names = reports(folder).iter().filter_map(|path| path.file_name()?.to_str().map(str::to_string)).collect();
    for name in to_remove(names, KEEP) {
        let _ = std::fs::remove_file(folder.join(name));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Drives a watch: each step is (now, answered id, answered at) and gives the tick.
    fn run(watch: &mut Watch, steps: &[(u64, u64, u64)]) -> Vec<Tick> {
        steps.iter().map(|&(now, id, at)| watch.tick(now, id, at)).collect()
    }

    /// Ticks once a second over `from..=to` (ms) with the main thread's last answer unchanged.
    fn seconds(watch: &mut Watch, from: u64, to: u64, id: u64, at: u64) -> Vec<Tick> {
        (from..=to).step_by(1000).map(|now| watch.tick(now, id, at)).collect()
    }

    #[test]
    fn an_answering_main_thread_gets_one_ping_a_tick_and_no_events() {
        let mut watch = Watch::default();
        let ticks = run(&mut watch, &[(0, 0, 0), (1000, 1, 5), (2000, 2, 1003), (3000, 3, 2001)]);
        assert_eq!(ticks.iter().map(|t| t.post).collect::<Vec<_>>(), [Some(1), Some(2), Some(3), Some(4)]);
        assert!(ticks.iter().all(|t| t.event.is_none()));
    }

    #[test]
    fn a_ping_unanswered_past_five_seconds_is_one_hang_then_its_length_on_the_answer() {
        let mut watch = Watch::default();
        // Armed by the first answer; ping 2 posted at 1000 goes unanswered.
        run(&mut watch, &[(0, 0, 0), (1000, 1, 2)]);
        let waiting = seconds(&mut watch, 2000, 6000, 1, 2);
        assert!(waiting.iter().all(|t| t.event.is_none()), "5 s exactly is not yet a hang");
        assert!(waiting.iter().all(|t| t.post.is_none()), "no second ping while one is out");
        assert_eq!(watch.tick(6001, 1, 2), Tick { post: None, event: Some(Event::Stalled { silent_ms: 5001 }) });
        // Reported once, however long it lasts (even past a late tick of this thread).
        assert!(seconds(&mut watch, 7000, 30_000, 1, 2).iter().all(|t| t.event.is_none()));
        assert_eq!(watch.tick(36_000, 1, 2), Tick::default());
        // Answered at 36 200: stuck 35.2 s from the ping; the next ping goes out.
        assert_eq!(watch.tick(37_000, 2, 36_200), Tick { post: Some(3), event: Some(Event::Recovered { stalled_ms: 35_200 }) });
        // Re-armed: a later hang is reported again.
        assert_eq!(watch.tick(38_000, 3, 37_001), Tick { post: Some(4), event: None });
        assert!(seconds(&mut watch, 39_000, 43_000, 3, 37_001).iter().all(|t| t.event.is_none()));
        assert_eq!(watch.tick(43_002, 3, 37_001).event, Some(Event::Stalled { silent_ms: 5002 }));
    }

    #[test]
    fn a_slow_start_before_the_first_answer_is_not_a_hang() {
        let mut watch = Watch::default();
        let ticks = seconds(&mut watch, 0, 9000, 0, 0);
        assert!(ticks.iter().all(|t| t.event.is_none()), "not armed until the main thread first answers");
        // The first answer arms it, and says nothing.
        assert_eq!(watch.tick(10_000, 1, 9_500), Tick { post: Some(2), event: None });
        assert!(seconds(&mut watch, 11_000, 15_000, 1, 9_500).iter().all(|t| t.event.is_none()));
        assert_eq!(watch.tick(15_001, 1, 9_500).event, Some(Event::Stalled { silent_ms: 5001 }));
    }

    #[test]
    fn a_watch_thread_that_woke_late_starts_the_count_again() {
        let mut watch = Watch::default();
        run(&mut watch, &[(0, 0, 0), (1000, 1, 1)]);
        // The Mac slept (or App Nap held this thread) for 20 s: ping 2 is not counted from 1000.
        assert_eq!(watch.tick(21_000, 1, 1), Tick::default());
        assert!(seconds(&mut watch, 22_000, 26_000, 1, 1).iter().all(|t| t.event.is_none()));
        assert_eq!(watch.tick(26_001, 1, 1).event, Some(Event::Stalled { silent_ms: 5001 }));
    }

    #[test]
    fn reports_are_named_by_local_time_and_only_the_newest_ten_kept() {
        use chrono::TimeZone as _;
        let at = chrono::Local.with_ymd_and_hms(2026, 12, 11, 15, 37, 59).unwrap();
        assert_eq!(report_name(at), "hang-20261211-153759.txt");
        let mut names: Vec<String> = (0..12).map(|i| format!("hang-20261211-1537{i:02}.txt")).collect();
        names.push("notes.txt".into());
        names.reverse();
        assert_eq!(to_remove(names, 10), ["hang-20261211-153700.txt", "hang-20261211-153701.txt"]);
        assert!(to_remove(vec!["hang-1.txt".into()], 10).is_empty());
    }

    #[test]
    fn the_folder_keeps_its_newest_reports() {
        let folder = std::env::temp_dir().join(format!("mighty-hangs-{}-{}", std::process::id(), uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&folder).unwrap();
        for i in 0..12 {
            std::fs::write(folder.join(format!("hang-20261211-1537{i:02}.txt")), "sample").unwrap();
        }
        std::fs::write(folder.join("other.log"), "kept").unwrap();
        prune(&folder);
        let left = reports(&folder);
        assert_eq!(left.len(), KEEP);
        assert!(left[0].ends_with("hang-20261211-153702.txt"));
        assert!(folder.join("other.log").exists(), "only hang reports are removed");
        let _ = std::fs::remove_dir_all(&folder);
    }
}
