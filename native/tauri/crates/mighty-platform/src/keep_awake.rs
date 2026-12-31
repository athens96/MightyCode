//! MC-594: the computer kept from falling asleep by itself while an agent works. The port each OS writes ([`KeepAwake`]) and the rule
//! that says when to hold it ([`KeepAwakeRule`]), which knows no OS, no clock and no app.
//!
//! Only the sleep that comes from nobody using the computer is held back: the screen may turn off, and a closed lid or a sleep the
//! person asks for goes ahead. Only on mains power: on battery nothing is held.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::{Result, Subscription};

/// Told when the computer may have moved between mains and battery. Called on an OS thread: it must return quickly and never block.
pub type PowerCallback = Arc<dyn Fn() + Send + Sync>;

/// Contract: a hold lasts until its subscription is dropped, and never past this process, a crash included (the OS takes it back with
/// the process). Holds may be made and dropped on any thread.
pub trait KeepAwake: Send + Sync {
    /// Keeps the system from idle sleep; `reason` is what the OS's own list of holds shows beside the app (`pmset -g assertions`,
    /// `powercfg /requests`).
    fn hold(&self, reason: &str) -> Result<Subscription>;
    /// Whether the computer runs on mains power now (a computer without a battery does; one on a UPS does not).
    fn on_mains(&self) -> Result<bool>;
    /// Calls `callback` when the power source changes, until the subscription is dropped. It may also be called without a change.
    fn on_power_change(&self, callback: PowerCallback) -> Result<Subscription>;
}

/// How long a hold outlives the last run, so the gap between two runs does not drop and take it again.
pub const LINGER: Duration = Duration::from_secs(30);

/// What the rule reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AwakeFacts {
    /// The setting.
    pub enabled: bool,
    pub on_mains: bool,
    /// An agent's run is under way, one that waits for an approval or an answer included.
    pub working: bool,
}

/// Whether to hold now. `idle_for`: how long nothing has worked. Work starts a hold; the linger only keeps one.
pub fn should_hold(facts: AwakeFacts, held: bool, idle_for: Duration) -> bool {
    facts.enabled && facts.on_mains && (facts.working || (held && idle_for < LINGER))
}

/// [`should_hold`] over time: what it said last and since when nothing works.
#[derive(Debug, Default)]
pub struct KeepAwakeRule {
    held: bool,
    idle_since: Option<Instant>,
}

impl KeepAwakeRule {
    /// The facts at `now`: whether to hold.
    pub fn look(&mut self, facts: AwakeFacts, now: Instant) -> bool {
        self.idle_since = if facts.working { None } else { self.idle_since.or(Some(now)) };
        let idle_for = self.idle_since.map_or(Duration::ZERO, |since| now.saturating_duration_since(since));
        self.held = should_hold(facts, self.held, idle_for);
        self.held
    }

    pub fn held(&self) -> bool {
        self.held
    }

    /// When a linger under way ends (none while something works or nothing is held).
    pub fn linger_ends(&self) -> Option<Instant> {
        self.idle_since.filter(|_| self.held).map(|since| since + LINGER)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::FakeKeepAwake;

    const WORKING: AwakeFacts = AwakeFacts { enabled: true, on_mains: true, working: true };
    const IDLE: AwakeFacts = AwakeFacts { working: false, ..WORKING };

    /// Every combination: held only with the switch on, on mains, and a run under way or the linger of a hold.
    #[test]
    fn only_work_on_mains_with_the_switch_on_holds() {
        for bits in 0..16u8 {
            let bit = |n: u8| bits & (1 << n) != 0;
            let (facts, held) = (AwakeFacts { enabled: bit(0), on_mains: bit(1), working: bit(2) }, bit(3));
            let ready = bit(0) && bit(1);
            assert_eq!(should_hold(facts, held, Duration::ZERO), ready && (bit(2) || held), "{facts:?} held {held}");
            assert_eq!(should_hold(facts, held, LINGER), ready && bit(2), "{facts:?} held {held}, the linger over");
        }
    }

    #[test]
    fn a_short_gap_between_runs_keeps_the_hold_and_a_long_one_lets_go() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let mut rule = KeepAwakeRule::default();
        assert!(!rule.look(IDLE, at(0)), "nothing works: nothing to linger");
        assert!(rule.look(WORKING, at(100)));
        assert_eq!(rule.linger_ends(), None);
        assert!(rule.look(IDLE, at(200)), "the linger counts from the run's end, not from the look before it");
        assert_eq!(rule.linger_ends(), Some(at(230)));
        assert!(rule.look(IDLE, at(229)));
        assert!(rule.look(WORKING, at(229)), "the next run");
        assert!(rule.look(IDLE, at(240)) && rule.look(IDLE, at(269)), "a new gap counts from its own start");
        assert!(!rule.look(IDLE, at(270)));
        assert!(!rule.held() && rule.linger_ends().is_none());
    }

    #[test]
    fn unplugging_and_the_switch_let_go_at_once_and_only_work_holds_again() {
        let now = Instant::now();
        for off in [AwakeFacts { on_mains: false, ..WORKING }, AwakeFacts { enabled: false, ..WORKING }] {
            let mut rule = KeepAwakeRule::default();
            assert!(rule.look(WORKING, now));
            assert!(!rule.look(off, now));
            assert!(rule.look(WORKING, now), "back while the run goes on");
            assert!(!rule.look(AwakeFacts { working: false, ..off }, now), "no linger either");
            assert!(!rule.look(IDLE, now), "a linger never takes a hold");
        }
    }

    #[test]
    fn the_fake_counts_its_holds_and_tells_a_change() {
        let awake = FakeKeepAwake::default();
        assert!(awake.on_mains().unwrap());
        let told = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = told.clone();
        let watch = awake.on_power_change(Arc::new(move || _ = counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst))).unwrap();
        let hold = awake.hold("a run").unwrap();
        assert_eq!(awake.held(), ["a run"]);
        awake.set_mains(false);
        assert!(!awake.on_mains().unwrap());
        drop((hold, watch));
        assert!(awake.held().is_empty());
        awake.set_mains(true);
        assert_eq!(told.load(std::sync::atomic::Ordering::SeqCst), 1, "an ended watch hears nothing");
    }
}
