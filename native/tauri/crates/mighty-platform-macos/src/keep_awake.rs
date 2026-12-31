//! MC-594: idle sleep held back with an IOKit power assertion (`PreventUserIdleSystemSleep`: the display may still sleep, and a closed
//! lid or the Apple menu's Sleep goes ahead), and the power source. powerd takes a process's assertions back when it ends, a crash
//! included. `pmset -g assertions` lists it under the app with its reason.

use std::ffi::{CStr, c_char, c_int, c_void};
use std::sync::Arc;

use block2::{Block, RcBlock};
use core_foundation::base::{CFType, CFTypeRef, TCFType};
use core_foundation::string::{CFString, CFStringRef};
use mighty_platform::{KeepAwake, PlatformError, PowerCallback, Result, Subscription};

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOPMAssertionCreateWithName(kind: CFStringRef, level: u32, name: CFStringRef, id: *mut u32) -> c_int;
    fn IOPMAssertionRelease(id: u32) -> c_int;
    fn IOPSCopyPowerSourcesInfo() -> CFTypeRef;
    fn IOPSGetProvidingPowerSourceType(info: CFTypeRef) -> CFStringRef;
}

#[link(name = "System", kind = "dylib")]
unsafe extern "C" {
    fn notify_register_dispatch(name: *const c_char, token: *mut c_int, queue: *const c_void, handler: &Block<dyn Fn(c_int)>) -> u32;
    fn notify_cancel(token: c_int) -> u32;
    fn dispatch_get_global_queue(identifier: isize, flags: usize) -> *const c_void;
}

/// `kIOPMAssertPreventUserIdleSystemSleep`.
const PREVENT_IDLE_SLEEP: &str = "PreventUserIdleSystemSleep";
/// `kIOPMAssertionLevelOn`.
const LEVEL_ON: u32 = 255;
/// `kIOPMACPowerKey`.
const MAINS: &str = "AC Power";
/// `kIOPSNotifyPowerSource`: posted when the source changes, not with every percent of the battery.
const SOURCE_CHANGED: &CStr = c"com.apple.system.powersources.source";

/// The Mac's `KeepAwake`.
pub fn keep_awake() -> Arc<dyn KeepAwake> {
    Arc::new(MacKeepAwake)
}

struct MacKeepAwake;

impl KeepAwake for MacKeepAwake {
    fn hold(&self, reason: &str) -> Result<Subscription> {
        let (kind, name) = (CFString::new(PREVENT_IDLE_SLEEP), CFString::new(reason));
        let mut id = 0;
        // SAFETY: two live strings (IOKit copies them) and a place for the id.
        let result = unsafe { IOPMAssertionCreateWithName(kind.as_concrete_TypeRef(), LEVEL_ON, name.as_concrete_TypeRef(), &mut id) };
        if result != 0 {
            return Err(PlatformError::Refused(format!("IOPMAssertionCreateWithName: {result:#x}")));
        }
        Ok(Subscription::new(move || {
            // SAFETY: the assertion made above, released once; any thread may.
            unsafe { IOPMAssertionRelease(id) };
        }))
    }

    fn on_mains(&self) -> Result<bool> {
        // SAFETY: a +1 snapshot or null; the type is a constant string read (not kept) while the snapshot lives.
        unsafe {
            let info = IOPSCopyPowerSourcesInfo();
            if info.is_null() {
                return Err(PlatformError::Refused("IOPSCopyPowerSourcesInfo gave nothing".into()));
            }
            let info = CFType::wrap_under_create_rule(info);
            let source = IOPSGetProvidingPowerSourceType(info.as_CFTypeRef());
            if source.is_null() {
                return Err(PlatformError::Refused("IOPSGetProvidingPowerSourceType gave nothing".into()));
            }
            Ok(CFString::wrap_under_get_rule(source) == CFString::new(MAINS))
        }
    }

    fn on_power_change(&self, callback: PowerCallback) -> Result<Subscription> {
        let block = RcBlock::new(move |_token: c_int| {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| callback()));
        });
        let mut token = 0;
        // SAFETY: the default global queue lives as long as the process; libnotify copies the block, which only calls a Send + Sync
        // callback, and frees it once the token is cancelled.
        let status = unsafe { notify_register_dispatch(SOURCE_CHANGED.as_ptr(), &mut token, dispatch_get_global_queue(0, 0), &block) };
        if status != 0 {
            return Err(PlatformError::Refused(format!("notify_register_dispatch: {status}")));
        }
        Ok(Subscription::new(move || {
            // SAFETY: the token registered above, cancelled once.
            unsafe { notify_cancel(token) };
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// powerd's own list of this process's assertions, as `pmset -g assertions` prints them.
    #[allow(clippy::disallowed_methods, reason = "a check that only reads: the system's own list, no window, no inherited handles")]
    fn listed(reason: &str) -> Vec<String> {
        let output = std::process::Command::new("/usr/bin/pmset").args(["-g", "assertions"]).output().unwrap();
        let mine = format!("pid {}(", std::process::id());
        let text = String::from_utf8_lossy(&output.stdout).into_owned();
        text.lines().filter(|line| line.contains(&mine) && line.contains(reason)).map(|line| line.trim().to_string()).collect()
    }

    /// A hold is in the system's list with its kind and reason, and gone once dropped.
    #[test]
    fn a_hold_shows_in_pmset_and_goes_with_its_subscription() {
        let reason = "Mighty Code test: an agent is working";
        assert!(listed(reason).is_empty());
        let hold = MacKeepAwake.hold(reason).unwrap();
        let lines = listed(reason);
        println!("held: {lines:?}");
        assert!(lines.len() == 1 && lines[0].contains(PREVENT_IDLE_SLEEP), "{lines:?}");
        drop(hold);
        let lines = listed(reason);
        println!("dropped: {lines:?}");
        assert!(lines.is_empty(), "{lines:?}");
    }

    #[test]
    fn the_power_source_reads_and_its_watch_starts_and_ends() {
        MacKeepAwake.on_mains().unwrap();
        drop(MacKeepAwake.on_power_change(Arc::new(|| {})).unwrap());
    }
}
