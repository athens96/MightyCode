//! MC-594: the computer kept from falling asleep by itself while an agent works on it (설정 › 일반 › 백그라운드 작업, on unless switched
//! off; only on mains power). When to hold is `mighty_platform::keep_awake`'s rule; this is what it reads and when it looks.
//!
//! - **Working**: an agent pane's run on this computer (bots, loops' turns, delegated children and compared runs are such panes; one
//!   that waits for an approval or an answer still runs), a loop between its turns (its checks and its judge), a finished run's checks,
//!   and another computer's runs on this one. Not a terminal pane, nor a remote workspace's pane, whose run is on its own computer.
//! - **When it looks**: where one of these starts or ends, the setting changes or the power source does ([`changed`]). Nothing wakes the
//!   app while nothing is held. While something is, it also looks every [`LOOK`], so an end nobody told of cannot keep the computer up.
//! - The headless server (`--server`) is this same app and does the same. The background daemon (`--daemon`) that keeps runs after the
//!   app quits does not: it sees processes, not turns, and a CLI whose turn ended stays there until the app is back, so it would keep
//!   the computer up with nothing to do.

use std::sync::Arc;
use std::time::Duration;

use mighty_platform::{AwakeFacts, KeepAwake, KeepAwakeRule, Platform, PrefValue, PrefsStore, Subscription};
use tauri::Manager as _;
use tokio::sync::Notify;
use tokio::time::Instant;

use crate::host::Host;

/// The setting (a preference, on unless switched off).
pub const SETTING: &str = "power.keepAwakeWhileWorking";
/// What the OS's list of holds says beside the app.
const REASON: &str = "Mighty Code: an agent is working";
/// How often the facts are read again while the computer is held awake.
const LOOK: Duration = Duration::from_secs(30);

static CHANGED: Notify = Notify::const_new();

/// Something the rule reads may have changed: it is looked at soon, on the watch's own task (never blocks).
pub fn changed() {
    CHANGED.notify_one();
}

fn prefs(host: &Host) -> Option<Arc<dyn PrefsStore>> {
    host.app.try_state::<Arc<dyn PrefsStore>>().map(|prefs| prefs.inner().clone())
}

pub fn enabled(host: &Host) -> bool {
    prefs(host).is_none_or(|prefs| mighty_platform::prefs::switch_on(prefs.as_ref(), SETTING))
}

pub fn set_enabled(host: &Host, on: bool) {
    if let Some(prefs) = prefs(host).filter(|_| host.may_change_machine())
        && let Err(error) = prefs.set(SETTING, PrefValue::Bool(on))
    {
        host.log.line(&format!("keep awake: the setting was not saved: {error}"));
    }
    changed();
    crate::native::touch(host, crate::settings::SURFACE);
}

fn working(host: &Host) -> bool {
    host.runs().is_some_and(|runs| runs.service.has_active_run())
        || crate::loops::any_driven()
        || crate::verify::any_running()
        || crate::remote::host_runs(host) > 0
}

/// Watches from here until the app closes; not in a smoke.
pub fn start(host: &Arc<Host>, platform: &Platform) {
    if host.smoke.is_some() {
        return;
    }
    let port = platform.keep_awake.clone();
    let host = Arc::downgrade(host);
    tauri::async_runtime::spawn(async move {
        let read = || host.upgrade().filter(|host| !host.closing()).map(|host| (enabled(&host), working(&host)));
        let log = |line: &str| {
            if let Some(host) = host.upgrade() {
                host.log.line(&format!("keep awake: {line}"));
            }
        };
        watch(port.as_ref(), &CHANGED, read, log).await;
    });
}

/// Holds and lets go as the rule says until `read` (the setting, whether something works) gives None: the app closes.
async fn watch(port: &dyn KeepAwake, changed: &'static Notify, read: impl Fn() -> Option<(bool, bool)>, log: impl Fn(&str)) {
    let _power = port
        .on_power_change(Arc::new(|| changed.notify_one()))
        .inspect_err(|error| log(&format!("no power source notices, read every {} s while held: {error}", LOOK.as_secs())));
    let mut rule = KeepAwakeRule::default();
    let mut hold: Option<Subscription> = None;
    let mut refused = false;
    while let Some((enabled, working)) = read() {
        // The power source is asked only when the answer matters; one that cannot be read holds nothing.
        let on_mains = enabled && (working || rule.held()) && port.on_mains().unwrap_or(false);
        let now = Instant::now();
        if rule.look(AwakeFacts { enabled, on_mains, working }, now.into_std()) {
            if hold.is_none() {
                match port.hold(REASON) {
                    Ok(taken) => {
                        hold = Some(taken);
                        refused = false;
                        log("held, an agent is working on mains power");
                    }
                    Err(error) if !refused => {
                        refused = true;
                        log(&format!("the system refused: {error}"));
                    }
                    Err(_) => {}
                }
            }
            let next = now + LOOK;
            let next = rule.linger_ends().map_or(next, |end| next.min(Instant::from_std(end)));
            tokio::select! {
                () = changed.notified() => {}
                () = tokio::time::sleep_until(next) => {}
            }
        } else {
            if hold.take().is_some() {
                log("let go");
            }
            changed.notified().await;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use mighty_platform::fake::FakeKeepAwake;
    use mighty_platform::keep_awake::LINGER;

    use super::*;

    struct Desk {
        port: Arc<FakeKeepAwake>,
        changed: &'static Notify,
        facts: Arc<Mutex<Option<(bool, bool)>>>,
        looks: Arc<Mutex<usize>>,
        watching: tokio::task::JoinHandle<()>,
    }

    impl Desk {
        fn new() -> Desk {
            let port = Arc::new(FakeKeepAwake::default());
            let changed: &'static Notify = Box::leak(Box::new(Notify::new()));
            let facts = Arc::new(Mutex::new(Some((true, false))));
            let looks = Arc::new(Mutex::new(0));
            let (its_port, its_facts, its_looks) = (port.clone(), facts.clone(), looks.clone());
            let watching = tokio::spawn(async move {
                let read = || {
                    *its_looks.lock().unwrap() += 1;
                    *its_facts.lock().unwrap()
                };
                watch(its_port.as_ref(), changed, read, |_| {}).await;
            });
            Desk { port, changed, facts, looks, watching }
        }

        /// The facts change without a word (`told` false) or with one; the watch gets its turn.
        async fn now(&self, facts: Option<(bool, bool)>, told: bool) {
            *self.facts.lock().unwrap() = facts;
            if told {
                self.changed.notify_one();
            }
            self.settle().await;
        }

        async fn settle(&self) {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }

        fn held(&self) -> bool {
            self.port.held() == [REASON]
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_run_holds_and_its_end_lets_go_after_the_linger() {
        let desk = Desk::new();
        desk.settle().await;
        assert!(!desk.held());
        desk.now(Some((true, true)), true).await;
        assert!(desk.held());
        desk.now(Some((true, false)), true).await;
        assert!(desk.held(), "the gap before a next run");
        tokio::time::sleep(LINGER).await;
        assert!(desk.port.held().is_empty());
        let looks = *desk.looks.lock().unwrap();
        tokio::time::sleep(Duration::from_secs(24 * 3600)).await;
        assert_eq!(*desk.looks.lock().unwrap(), looks, "nothing held: nothing wakes the app");
    }

    #[tokio::test(start_paused = true)]
    async fn unplugging_the_switch_and_the_quit_let_go_at_once() {
        let desk = Desk::new();
        desk.now(Some((true, true)), true).await;
        assert!(desk.held());
        desk.port.set_mains(false);
        desk.settle().await;
        assert!(desk.port.held().is_empty(), "on battery");
        desk.port.set_mains(true);
        desk.settle().await;
        assert!(desk.held(), "plugged in again while the run goes on");
        desk.now(Some((false, true)), true).await;
        assert!(desk.port.held().is_empty(), "switched off");
        desk.now(Some((true, true)), true).await;
        assert!(desk.held());
        desk.now(None, true).await;
        assert!(desk.port.held().is_empty() && desk.watching.is_finished(), "the app closes");
    }

    #[tokio::test(start_paused = true)]
    async fn an_end_nobody_told_of_is_found() {
        let desk = Desk::new();
        desk.now(Some((true, true)), true).await;
        desk.now(Some((true, false)), false).await;
        assert!(desk.held());
        tokio::time::sleep(LOOK + LINGER).await;
        assert!(desk.port.held().is_empty());
    }
}
