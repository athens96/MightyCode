//! MC-444: one send runs once. A phone that lost its connection while sending does not know whether the send arrived; it sends again
//! with the same send id (`sendId`, the client's own key for that one transmission), and the host answers the first send's receipt
//! instead of running it again. A new request (a new send id, or none from an older phone) is always its own, even with the same words.
//!
//! Three ids stay apart: the send id (the phone's, one per transmission), the receipt the host answered (its outcome, user entry and
//! run), and the queue item a request waits as. [`Sends`] keys receipts by send id; [`ItemEntries`] remembers which user entry a queue
//! item became when it started, so what asked for that item reads its own answer, never the next request's.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use tokio::sync::oneshot;

/// How long a finished send's answer is kept for a late retransmission.
pub const KEEP_FOR: Duration = Duration::from_secs(60 * 60);
/// The most sends remembered at once; the oldest finished ones go first.
pub const MAXIMUM_SENDS: usize = 512;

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

/// The sends seen lately, by pane and send id.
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

/// MC-444: the capability that says `submit` takes a `sendId` and answers a resend with the first send's answer.
pub const CAPABILITY: &str = "sendOnce";

/// A send id the host takes: the wire's identifier (letters, digits, `.`, `_`, `:`, `-`; at most 128 bytes).
pub fn valid_send_id(id: &str) -> bool {
    mighty_core::wire::identifier(id)
}

impl<T: Clone> Sends<T> {
    /// What the send `send_id` to `pane` with words of `fingerprint` should do now.
    pub fn claim(&mut self, pane: &str, send_id: &str, words: u64, now: Instant) -> Claim<T> {
        self.prune(now);
        let key = (pane.to_string(), send_id.to_string());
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
    /// was not taken, such as a refusal, is forgotten so the phone may send it again).
    pub fn finish(&mut self, pane: &str, send_id: &str, answer: T, keep: bool, now: Instant) {
        let key = (pane.to_string(), send_id.to_string());
        let Some(Slot::Running { words, waiters }) = self.slots.remove(&key) else { return };
        for waiter in waiters {
            let _ = waiter.send(answer.clone());
        }
        if keep {
            self.slots.insert(key, Slot::Done { words, at: now, answer });
        }
    }

    /// The first send went away without an answer: those waiting are let go (their channel closes) and the send may come again.
    pub fn abandon(&mut self, pane: &str, send_id: &str) {
        let key = (pane.to_string(), send_id.to_string());
        if matches!(self.slots.get(&key), Some(Slot::Running { .. })) {
            self.slots.remove(&key);
        }
    }

    /// How many sends are remembered.
    #[cfg(test)]
    fn len(&self) -> usize {
        self.slots.len()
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

/// The user entry each queue item became when it started, by pane and item (a queue item id is never reused). An item that started as
/// an entry the app could not tell is kept too, without one: an item that left the queue and is not here never started (taken out).
#[derive(Debug, Default)]
pub struct ItemEntries {
    started: Vec<(String, String, Option<String>)>,
}

/// The most queue items remembered; the oldest go first.
pub const MAXIMUM_ITEMS: usize = 1024;

impl ItemEntries {
    /// The queue item `item` of `pane` started as the user entry `entry`.
    pub fn started(&mut self, pane: &str, item: &str, entry: &str) {
        self.keep(pane, item, Some(entry.to_string()));
    }

    /// The queue item `item` of `pane` started (steered into a run, moved to a new worktree, or as an entry not known): an entry noted
    /// for it stays.
    pub fn began(&mut self, pane: &str, item: &str) {
        if !self.has_started(pane, item) {
            self.keep(pane, item, None);
        }
    }

    fn keep(&mut self, pane: &str, item: &str, entry: Option<String>) {
        self.started.retain(|(p, i, _)| !(p == pane && i == item));
        self.started.push((pane.to_string(), item.to_string(), entry));
        if self.started.len() > MAXIMUM_ITEMS {
            self.started.remove(0);
        }
    }

    /// The user entry the queue item `item` of `pane` became, once it started (None too when it started as an entry not known).
    pub fn entry_of(&self, pane: &str, item: &str) -> Option<&str> {
        self.started.iter().rev().find(|(p, i, _)| p == pane && i == item).and_then(|(_, _, e)| e.as_deref())
    }

    /// Whether the queue item `item` of `pane` started at all.
    pub fn has_started(&self, pane: &str, item: &str) -> bool {
        self.started.iter().any(|(p, i, _)| p == pane && i == item)
    }
}

static ITEMS: std::sync::LazyLock<std::sync::Mutex<ItemEntries>> = std::sync::LazyLock::new(Default::default);

fn items() -> std::sync::MutexGuard<'static, ItemEntries> {
    ITEMS.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The queue item `item` of `pane` started as the user entry `entry` (the phone's and the queue's starts say so).
pub(crate) fn item_started(pane: &str, item: &str, entry: &str) {
    items().started(pane, item, entry);
}

/// The queue item `item` of `pane` started, as an entry not known (steered into the running turn, moved to a worktree child, or a
/// start that named no entry).
pub(crate) fn item_began(pane: &str, item: &str) {
    items().began(pane, item);
}

/// The user entry the queue item `item` of `pane` became, once it started.
pub(crate) fn entry_of_item(pane: &str, item: &str) -> Option<String> {
    items().entry_of(pane, item).map(str::to_string)
}

/// Whether the queue item `item` of `pane` started at all: one that left the queue without starting was taken out.
pub(crate) fn item_has_started(pane: &str, item: &str) -> bool {
    items().has_started(pane, item)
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

    /// A send that was refused is not kept: the phone may send it again and it runs. One that went away lets its waiters go.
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

    /// A queue item started as one user entry; another pane's item of the same id is not it.
    #[test]
    fn a_queue_item_knows_the_entry_it_became() {
        let mut items = ItemEntries::default();
        assert_eq!(items.entry_of("p", "i1"), None);
        items.started("p", "i1", "e1");
        items.started("q", "i1", "e9");
        assert_eq!(items.entry_of("p", "i1"), Some("e1"));
        assert_eq!(items.entry_of("q", "i1"), Some("e9"));
        for n in 0..MAXIMUM_ITEMS + 1 {
            items.started("r", &format!("i{n}"), "e");
        }
        assert_eq!(items.entry_of("p", "i1"), None, "the oldest went");
    }

    /// MC-444: an item that started as an entry not known is kept as started (an entry noted later for it stays); one never started
    /// is not, so a request whose item was taken out of the queue is never matched to a later request of the same words.
    #[test]
    fn an_item_that_began_is_told_from_one_taken_out() {
        let mut items = ItemEntries::default();
        assert!(!items.has_started("p", "taken-out"));
        items.began("p", "steered");
        assert!(items.has_started("p", "steered"));
        assert_eq!(items.entry_of("p", "steered"), None);
        items.started("p", "known", "e1");
        items.began("p", "known");
        assert_eq!(items.entry_of("p", "known"), Some("e1"), "began never forgets the entry");
        assert!(!items.has_started("q", "steered"), "another pane's item");
    }
}

#[cfg(test)]
mod capability_tests {
    /// MC-444: the phone sends a `sendId` only to a host that says it takes one.
    #[test]
    fn the_host_says_it_takes_a_send_id() {
        assert!(crate::phone::host_capabilities().iter().any(|c| c == super::CAPABILITY));
    }
}
