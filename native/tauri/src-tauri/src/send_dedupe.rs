//! MC-444: one send runs once. A phone that lost its connection while sending does not know whether the send arrived; it sends again
//! with the same send id (`sendId`, the client's own key for that one transmission), and the host answers the first send's receipt
//! instead of running it again. A new request (a new send id, or none from an older phone) is always its own, even with the same words.
//!
//! Three ids stay apart: the send id (the phone's, one per transmission), the receipt the host answered (its outcome, user entry and
//! run), and the queue item a request waits as. [`Sends`] keys receipts by send id; [`ItemEntries`] remembers which user entry a queue
//! item became when it started, so what asked for that item reads its own answer, never the next request's.

pub use mighty_remote::send_once::{CAPABILITY, Claim, Sends, fingerprint, valid_send_id};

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
