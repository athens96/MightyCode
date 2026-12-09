//! MC-299: what the app's processes use of the machine, read at one moment: the host's own process and the page engine's processes
//! (the Mac's WebKit helpers, Windows' msedgewebview2). Each OS reads its own (`mighty-platform-macos`/`-windows` `usage::sample`); the
//! perf scenario and the everyday perf.log line turn two samples into rates here, so both OSes count them the same way.

/// One process's, or a group's added up, use at one moment. The counters (`cpu_ns`, the wakeups) only grow; two samples make a rate.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Usage {
    /// Resident memory.
    pub rss_bytes: u64,
    /// User and system CPU time since the process started.
    pub cpu_ns: u64,
    /// Times a thread was woken by an interrupt or timer (the Mac's `ri_interrupt_wkups`); None where the OS does not count them cheaply
    /// (Windows).
    pub wakeups: Option<u64>,
    /// Wakeups that took the CPU package out of idle (the Mac's `ri_pkg_idle_wkups`, Activity Monitor's "Idle Wake Ups"); None on Windows.
    pub idle_wakeups: Option<u64>,
}

impl Usage {
    /// `self` with `other` added: a group's use.
    pub fn plus(self, other: Usage) -> Usage {
        let add = |a: Option<u64>, b: Option<u64>| match (a, b) {
            (Some(a), Some(b)) => Some(a.saturating_add(b)),
            (a, b) => a.or(b),
        };
        Usage {
            rss_bytes: self.rss_bytes.saturating_add(other.rss_bytes),
            cpu_ns: self.cpu_ns.saturating_add(other.cpu_ns),
            wakeups: add(self.wakeups, other.wakeups),
            idle_wakeups: add(self.idle_wakeups, other.idle_wakeups),
        }
    }
}

/// The host's process and the page engine's processes at one moment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProcessUsage {
    pub host: Usage,
    /// Every page engine process of this app added up.
    pub web: Usage,
    /// How many there were.
    pub web_processes: u32,
    /// Whether the page engine's processes could be looked for at all: false on a Mac whose libSystem lacks the call that finds them
    /// (`mighty-platform-macos` `usage`); `web` is then empty and means unknown, not none.
    pub web_known: bool,
}

/// The use between two samples of the same process or group, per second of wall time.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Rate {
    /// CPU time used between the samples.
    pub cpu_ms: f64,
    /// CPU time as a share of one core: 100 is one core busy the whole time.
    pub cpu_percent: f64,
    /// Wakeups between the samples, and per second; None where the OS does not count them.
    pub wakeups: Option<u64>,
    pub wakeups_per_second: Option<f64>,
    pub idle_wakeups: Option<u64>,
    /// Resident memory at the second sample.
    pub rss_bytes: u64,
}

/// What `before` to `after` took over `seconds` of wall time. A counter that went down (a web process ended and another began between
/// the samples) counts as nothing rather than wrapping.
pub fn rate(before: Usage, after: Usage, seconds: f64) -> Rate {
    let seconds = if seconds.is_finite() && seconds > 0.0 { seconds } else { 1.0 };
    let cpu_ms = after.cpu_ns.saturating_sub(before.cpu_ns) as f64 / 1e6;
    let wakeups = after.wakeups.zip(before.wakeups).map(|(a, b)| a.saturating_sub(b));
    Rate {
        cpu_ms,
        cpu_percent: cpu_ms / (seconds * 1000.0) * 100.0,
        wakeups,
        wakeups_per_second: wakeups.map(|w| w as f64 / seconds),
        idle_wakeups: after.idle_wakeups.zip(before.idle_wakeups).map(|(a, b)| a.saturating_sub(b)),
        rss_bytes: after.rss_bytes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_group_adds_up_and_keeps_a_count_one_of_them_has() {
        let a = Usage { rss_bytes: 10, cpu_ns: 5, wakeups: Some(2), idle_wakeups: None };
        let b = Usage { rss_bytes: 1, cpu_ns: 1, wakeups: Some(3), idle_wakeups: Some(4) };
        assert_eq!(a.plus(b), Usage { rss_bytes: 11, cpu_ns: 6, wakeups: Some(5), idle_wakeups: Some(4) });
        assert_eq!(Usage::default().plus(Usage::default()).wakeups, None, "no OS count stays none");
    }

    #[test]
    fn a_rate_is_per_second_of_wall_time() {
        let before = Usage { rss_bytes: 0, cpu_ns: 1_000_000_000, wakeups: Some(100), idle_wakeups: Some(10) };
        let after = Usage { rss_bytes: 42, cpu_ns: 1_300_000_000, wakeups: Some(400), idle_wakeups: Some(40) };
        let r = rate(before, after, 30.0);
        assert!((r.cpu_ms - 300.0).abs() < 1e-9);
        assert!((r.cpu_percent - 1.0).abs() < 1e-9, "300 ms over 30 s is 1 % of a core");
        assert_eq!(r.wakeups, Some(300));
        assert_eq!(r.wakeups_per_second, Some(10.0));
        assert_eq!(r.idle_wakeups, Some(30));
        assert_eq!(r.rss_bytes, 42);
    }

    #[test]
    fn a_counter_that_went_down_or_was_never_read_is_not_a_rate() {
        let r =
            rate(Usage { cpu_ns: 10, wakeups: Some(9), ..Usage::default() }, Usage { cpu_ns: 4, wakeups: None, ..Usage::default() }, 0.0);
        assert_eq!(r.cpu_ms, 0.0);
        assert_eq!(r.wakeups, None);
        assert_eq!(r.wakeups_per_second, None);
    }
}
