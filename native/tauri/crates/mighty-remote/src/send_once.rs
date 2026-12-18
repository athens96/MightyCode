//! MC-444 / MC-492: one send runs once. A client that lost its connection while sending does not know whether the send arrived; it
//! sends again with the same send id (`sendId`, the client's own key for that one transmission), and the host answers the first send's
//! answer instead of running it again. A new request (a new send id, or none from an older client) is always its own, even with the
//! same words.
//!
//! The phone's sends (src-tauri `phone.rs`, through `send_dedupe.rs`) and the remote mirror's sends and bot asks
//! (`remote::mirror::host`) keep their sends in a [`Sends`] each.

use std::collections::HashMap;
use std::future::Future;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tokio::sync::oneshot;

/// How long a finished send's answer is kept for a late retransmission.
pub const KEEP_FOR: Duration = Duration::from_secs(60 * 60);
/// The most sends remembered at once; the oldest finished ones go first.
pub const MAXIMUM_SENDS: usize = 512;

/// MC-444: the capability that says a send takes a `sendId` and answers a resend with the first send's answer.
pub const CAPABILITY: &str = "sendOnce";

/// What a send with a send id should do.
#[derive(Debug)]
pub enum Claim<T> {
    /// The first of this send: run it, then [`Sends::finish`] it.
    First,
    /// The same send is still being handled: wait for its answer.
    Wait(oneshot::Receiver<T>),
    /// The same send already finished: answer what it answered.
    Repeat(T),
    /// The send id came before with other words: a client mistake, never run as either.
    Conflict,
}

#[derive(Debug)]
enum Slot<T> {
    Running { words: u64, waiters: Vec<oneshot::Sender<T>> },
    Done { words: u64, at: Instant, answer: T },
}

/// The sends seen lately, by target (a pane, a bot) and send id.
#[derive(Debug)]
pub struct Sends<T> {
    slots: HashMap<(String, String), Slot<T>>,
}

impl<T> Default for Sends<T> {
    fn default() -> Self {
        Sends { slots: HashMap::new() }
    }
}

/// A stable fingerprint of a send's words (and files), so one send id never stands for two different requests.
pub fn fingerprint(words: &str, files: &[String]) -> u64 {
    // FNV-1a: stable across runs, unlike `DefaultHasher`'s random keys.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut feed = |bytes: &[u8]| {
        for byte in bytes {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    };
    feed(words.trim().as_bytes());
    for file in files {
        feed(&[0]);
        feed(file.as_bytes());
    }
    hash
}

/// A send's words and files, each file by its name, type and contents (two files of the same name and size are two sends).
pub fn with_files(words: &str, files: &[mighty_core::attachment::RunAttachment]) -> u64 {
    let files: Vec<String> =
        files.iter().map(|f| format!("{}\0{}\0{:016x}", f.name, f.media_type, fingerprint(&f.data_base64, &[]))).collect();
    fingerprint(words, &files)
}

/// A send id the host takes: the wire's identifier (letters, digits, `.`, `_`, `:`, `-`; at most 128 bytes).
pub fn valid_send_id(id: &str) -> bool {
    mighty_core::wire::identifier(id)
}

impl<T: Clone> Sends<T> {
    /// What the send `send_id` to `target` with words of `fingerprint` should do now.
    pub fn claim(&mut self, target: &str, send_id: &str, words: u64, now: Instant) -> Claim<T> {
        self.prune(now);
        let key = (target.to_string(), send_id.to_string());
        match self.slots.get_mut(&key) {
            Some(Slot::Running { words: was, .. } | Slot::Done { words: was, .. }) if *was != words => Claim::Conflict,
            Some(Slot::Running { waiters, .. }) => {
                let (tell, told) = oneshot::channel();
                waiters.push(tell);
                Claim::Wait(told)
            }
            Some(Slot::Done { answer, .. }) => Claim::Repeat(answer.clone()),
            None => {
                self.slots.insert(key, Slot::Running { words, waiters: vec![] });
                Claim::First
            }
        }
    }

    /// The first send finished with `answer`: those waiting get it, and a later retransmission repeats it while `keep` (a send that
    /// was not taken, such as a refusal, is forgotten so the client may send it again).
    pub fn finish(&mut self, target: &str, send_id: &str, answer: T, keep: bool, now: Instant) {
        let key = (target.to_string(), send_id.to_string());
        let Some(Slot::Running { words, waiters }) = self.slots.remove(&key) else { return };
        for waiter in waiters {
            let _ = waiter.send(answer.clone());
        }
        if keep {
            self.slots.insert(key, Slot::Done { words, at: now, answer });
        }
    }

    /// The first send went away without an answer: those waiting are let go (their channel closes) and the send may come again.
    pub fn abandon(&mut self, target: &str, send_id: &str) {
        let key = (target.to_string(), send_id.to_string());
        if matches!(self.slots.get(&key), Some(Slot::Running { .. })) {
            self.slots.remove(&key);
        }
    }

    /// How many sends are remembered.
    pub fn len(&self) -> usize {
        self.slots.len()
    }

    /// Whether no send is remembered.
    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    fn prune(&mut self, now: Instant) {
        self.slots.retain(|_, slot| match slot {
            Slot::Running { .. } => true,
            Slot::Done { at, .. } => now.saturating_duration_since(*at) < KEEP_FOR,
        });
        if self.slots.len() < MAXIMUM_SENDS {
            return;
        }
        let mut done: Vec<((String, String), Instant)> = self
            .slots
            .iter()
            .filter_map(|(key, slot)| match slot {
                Slot::Done { at, .. } => Some((key.clone(), *at)),
                Slot::Running { .. } => None,
            })
            .collect();
        done.sort_by_key(|(_, at)| *at);
        let over = self.slots.len() + 1 - MAXIMUM_SENDS;
        for (key, _) in done.into_iter().take(over) {
            self.slots.remove(&key);
        }
    }
}

/// How a send handled through [`once`] came out.
#[derive(Debug, Clone, PartialEq)]
pub enum Once<T> {
    /// This send ran (the first of its send id, or one without a send id).
    Ran(T),
    /// The same send had already come: its first answer, nothing ran again.
    Repeat(T),
    /// The send id came before with other words: nothing ran.
    Conflict,
    /// The first send went away before it was answered: nothing is known of it, and it may be sent again.
    Lost,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// `run` once per send id: without one (an older client) it runs; the first send of an id runs and its answer is kept while `kept`
/// says so (a refusal is not, so sending it again tries again); the same send at once waits for the first's answer; sent again later it
/// is answered the first's answer, marked a repeat.
pub async fn once<T, F>(
    sends: &Mutex<Sends<T>>,
    target: &str,
    send_id: Option<&str>,
    words: u64,
    kept: impl FnOnce(&T) -> bool,
    run: F,
) -> Once<T>
where
    T: Clone,
    F: Future<Output = T>,
{
    let Some(send_id) = send_id else { return Once::Ran(run.await) };
    let claim = lock(sends).claim(target, send_id, words, Instant::now());
    match claim {
        Claim::Repeat(answer) => Once::Repeat(answer),
        Claim::Wait(told) => told.await.map_or(Once::Lost, Once::Repeat),
        Claim::Conflict => Once::Conflict,
        Claim::First => {
            /// A send dropped midway lets those waiting go and may be sent again.
            struct Abandon<'a, T: Clone>(&'a Mutex<Sends<T>>, &'a str, &'a str, bool);
            impl<T: Clone> Drop for Abandon<'_, T> {
                fn drop(&mut self) {
                    if self.3 {
                        lock(self.0).abandon(self.1, self.2);
                    }
                }
            }
            let mut dropped = Abandon(sends, target, send_id, true);
            let answer = run.await;
            dropped.3 = false;
            let keep = kept(&answer);
            lock(sends).finish(target, send_id, answer.clone(), keep, Instant::now());
            Once::Ran(answer)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first<T: std::fmt::Debug>(claim: Claim<T>) -> bool {
        matches!(claim, Claim::First)
    }

    /// A send sent twice at once runs once: the second waits for the first's answer and gets the same one.
    #[test]
    fn the_same_send_twice_at_once_runs_once_and_both_get_its_answer() {
        let now = Instant::now();
        let mut sends: Sends<String> = Sends::default();
        let words = fingerprint("summarise the day", &[]);
        assert!(first(sends.claim("p", "send-1", words, now)));
        let Claim::Wait(mut second) = sends.claim("p", "send-1", words, now) else { panic!("the second must wait") };
        assert!(second.try_recv().is_err(), "nothing yet");
        sends.finish("p", "send-1", "started:e1".to_string(), true, now);
        assert_eq!(second.try_recv().unwrap(), "started:e1");
    }

    /// Sent again late (after a reconnect), the same send repeats its answer; after [`KEEP_FOR`] it is a send of its own again.
    #[test]
    fn a_late_retransmission_repeats_the_answer_until_it_is_forgotten() {
        let now = Instant::now();
        let mut sends: Sends<String> = Sends::default();
        let words = fingerprint("x", &[]);
        assert!(first(sends.claim("p", "s", words, now)));
        sends.finish("p", "s", "queued".to_string(), true, now);
        let later = now + Duration::from_secs(600);
        assert!(matches!(sends.claim("p", "s", words, later), Claim::Repeat(answer) if answer == "queued"));
        assert!(first(sends.claim("p", "s", words, now + KEEP_FOR + Duration::from_secs(1))));
    }

    /// A new request of the same words (a new send id, or one to another pane) is its own.
    #[test]
    fn a_new_send_of_the_same_words_is_its_own() {
        let now = Instant::now();
        let mut sends: Sends<String> = Sends::default();
        let words = fingerprint("same words", &[]);
        assert!(first(sends.claim("p", "a", words, now)));
        assert!(first(sends.claim("p", "b", words, now)), "another send id");
        assert!(first(sends.claim("q", "a", words, now)), "another pane");
    }

    /// One send id with other words is refused, never taken as the first send's repeat.
    #[test]
    fn a_send_id_reused_with_other_words_is_a_conflict() {
        let now = Instant::now();
        let mut sends: Sends<String> = Sends::default();
        assert!(first(sends.claim("p", "s", fingerprint("one", &[]), now)));
        assert!(matches!(sends.claim("p", "s", fingerprint("two", &[]), now), Claim::Conflict));
        assert_ne!(fingerprint("x", &["a".into()]), fingerprint("x", &[]), "files count");
        assert_eq!(fingerprint(" x\n", &[]), fingerprint("x", &[]));
    }

    /// A send that was refused is not kept: the client may send it again and it runs. One that went away lets its waiters go.
    #[test]
    fn a_refused_or_abandoned_send_may_come_again() {
        let now = Instant::now();
        let mut sends: Sends<String> = Sends::default();
        let words = fingerprint("x", &[]);
        assert!(first(sends.claim("p", "s", words, now)));
        let Claim::Wait(mut waiting) = sends.claim("p", "s", words, now) else { panic!() };
        sends.finish("p", "s", "409".to_string(), false, now);
        assert_eq!(waiting.try_recv().unwrap(), "409", "the one waiting hears the refusal");
        assert!(first(sends.claim("p", "s", words, now)), "not kept");
        let Claim::Wait(mut waiting) = sends.claim("p", "s", words, now) else { panic!() };
        sends.abandon("p", "s");
        assert!(matches!(waiting.try_recv(), Err(oneshot::error::TryRecvError::Closed)));
        assert!(first(sends.claim("p", "s", words, now)));
    }

    /// The table never grows past its limit: the oldest finished sends go first, one still running stays.
    #[test]
    fn the_oldest_finished_sends_go_first_past_the_limit() {
        let now = Instant::now();
        let mut sends: Sends<u32> = Sends::default();
        assert!(first(sends.claim("p", "running", 1, now)));
        for n in 0..MAXIMUM_SENDS as u32 + 10 {
            let id = format!("s{n}");
            assert!(first(sends.claim("p", &id, 1, now + Duration::from_millis(u64::from(n)))));
            sends.finish("p", &id, n, true, now + Duration::from_millis(u64::from(n)));
        }
        assert!(sends.len() <= MAXIMUM_SENDS);
        assert!(matches!(sends.claim("p", "running", 1, now), Claim::Wait(_)), "the running one stays");
        assert!(first(sends.claim("p", "s0", 1, now)), "the oldest went");
    }

    #[test]
    fn send_ids_are_identifiers() {
        assert!(valid_send_id("8f14e45f-ceea-467f-a0e6-7c1e6b5f3c2a"));
        for bad in ["", " a", "a b", "-a", &"a".repeat(129)] {
            assert!(!valid_send_id(bad), "{bad}");
        }
    }

    /// MC-492: [`once`] runs the first send, repeats its answer for the same send later, runs a send without an id every time, and
    /// runs a refused send again.
    #[tokio::test]
    async fn once_runs_a_send_once_per_id() {
        let sends: Mutex<Sends<Result<u32, u32>>> = Mutex::default();
        let runs = std::sync::atomic::AtomicU32::new(0);
        let go = || async {
            let n = runs.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
            Ok::<u32, u32>(n)
        };
        let kept = |answer: &Result<u32, u32>| answer.is_ok();
        assert_eq!(once(&sends, "p", Some("s"), 1, kept, go()).await, Once::Ran(Ok(1)));
        assert_eq!(once(&sends, "p", Some("s"), 1, kept, go()).await, Once::Repeat(Ok(1)));
        assert_eq!(once(&sends, "p", Some("s"), 2, kept, go()).await, Once::Conflict);
        assert_eq!(once(&sends, "p", None, 1, kept, go()).await, Once::Ran(Ok(2)));
        assert_eq!(once(&sends, "p", None, 1, kept, go()).await, Once::Ran(Ok(3)));
        assert_eq!(runs.load(std::sync::atomic::Ordering::SeqCst), 3);
        let refuse = || async { Err::<u32, u32>(409) };
        assert_eq!(once(&sends, "p", Some("r"), 1, kept, refuse()).await, Once::Ran(Err(409)));
        assert_eq!(once(&sends, "p", Some("r"), 1, kept, go()).await, Once::Ran(Ok(4)), "a refusal is not kept");
    }
}
