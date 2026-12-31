//! MC-594: idle sleep held back with a power request (`PowerCreateRequest`, `PowerRequestSystemRequired`: the display may still turn
//! off, and a closed lid or the Start menu's Sleep goes ahead), and the power source.
//!
//! A power request, not `SetThreadExecutionState`: that state belongs to the thread that set it and ends with it, while the app decides
//! on whichever runtime thread runs the task. A request is a handle any thread may set and close, the OS closes it with the process (a
//! crash included), and `powercfg /requests` lists it with its reason.

use std::ffi::c_void;
use std::sync::{Arc, Mutex};

use mighty_platform::{KeepAwake, PlatformError, PowerCallback, Result, Subscription};
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Power::{
    DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, GetSystemPowerStatus, PowerClearRequest, PowerCreateRequest, PowerRequestSystemRequired,
    PowerSetRequest, PowerSettingRegisterNotification, PowerSettingUnregisterNotification, SYSTEM_POWER_STATUS,
};
use windows_sys::Win32::System::Threading::{POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0};
use windows_sys::Win32::UI::WindowsAndMessaging::DEVICE_NOTIFY_CALLBACK;
use windows_sys::core::GUID;

/// `POWER_REQUEST_CONTEXT_VERSION`.
const CONTEXT_VERSION: u32 = 0;
/// `GUID_ACDC_POWER_SOURCE`: the computer moved between mains, battery and a UPS.
const POWER_SOURCE: GUID = GUID::from_u128(0x5d3e9a59_e9d5_4b00_a6bd_ff34ff516548);

pub fn keep_awake() -> Arc<dyn KeepAwake> {
    Arc::new(WindowsKeepAwake)
}

struct WindowsKeepAwake;

/// A power request's handle, closed with it (kept as a number: raw handles are not `Send`).
struct Request(usize);

impl Drop for Request {
    fn drop(&mut self) {
        // SAFETY: the request `hold` made, cleared and closed once; any thread may.
        unsafe {
            PowerClearRequest(self.0 as HANDLE, PowerRequestSystemRequired);
            CloseHandle(self.0 as HANDLE);
        }
    }
}

/// `SYSTEM_POWER_STATUS`: 1 is mains, 0 is battery or a UPS; a computer that says neither (255) is on mains when it says it has no
/// battery (flag 128; 255 is an unknown state).
fn mains(line: u8, battery: u8) -> bool {
    line == 1 || (line == 255 && battery != 255 && battery & 128 != 0)
}

/// A power watch's context: the callback in a cell its end empties. The OS does not say that a callback already running has returned when
/// the registration ends, so the cell (a few bytes) is never freed and a late call finds it empty (as net.rs' `ResumeCell`).
struct PowerCell(Mutex<Option<PowerCallback>>);

unsafe extern "system" fn source_changed(context: *const c_void, _kind: u32, _setting: *const c_void) -> u32 {
    if !context.is_null() {
        // SAFETY: the context is a `PowerCell`, which is never freed.
        let cell = unsafe { &*(context as *const PowerCell) };
        let held = cell.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(callback) = held.as_ref() {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| callback()));
        }
    }
    ERROR_SUCCESS
}

impl KeepAwake for WindowsKeepAwake {
    fn hold(&self, reason: &str) -> Result<Subscription> {
        let mut words: Vec<u16> = reason.encode_utf16().chain(std::iter::once(0)).collect();
        let context = REASON_CONTEXT {
            Version: CONTEXT_VERSION,
            Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
            Reason: REASON_CONTEXT_0 { SimpleReasonString: words.as_mut_ptr() },
        };
        // SAFETY: the context and its string live across the call, which copies them.
        let handle = unsafe { PowerCreateRequest(&context) };
        if handle.is_null() || handle == INVALID_HANDLE_VALUE {
            return Err(PlatformError::Io(std::io::Error::last_os_error()));
        }
        let request = Request(handle as usize);
        // SAFETY: the live request made above.
        if unsafe { PowerSetRequest(handle, PowerRequestSystemRequired) } == 0 {
            return Err(PlatformError::Io(std::io::Error::last_os_error()));
        }
        Ok(Subscription::new(move || drop(request)))
    }

    fn on_mains(&self) -> Result<bool> {
        let mut status = SYSTEM_POWER_STATUS::default();
        // SAFETY: a writable status of the right size.
        if unsafe { GetSystemPowerStatus(&mut status) } == 0 {
            return Err(PlatformError::Io(std::io::Error::last_os_error()));
        }
        Ok(mains(status.ACLineStatus, status.BatteryFlag))
    }

    /// The OS also calls once as the watch starts.
    fn on_power_change(&self, callback: PowerCallback) -> Result<Subscription> {
        let cell: &'static PowerCell = Box::leak(Box::new(PowerCell(Mutex::new(Some(callback)))));
        let mut parameters =
            DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS { Callback: Some(source_changed), Context: std::ptr::from_ref(cell).cast_mut().cast() };
        let mut registration: *mut c_void = std::ptr::null_mut();
        // SAFETY: the parameters live across the call (the OS copies them); the cell is never freed.
        let result = unsafe {
            PowerSettingRegisterNotification(&POWER_SOURCE, DEVICE_NOTIFY_CALLBACK, (&raw mut parameters).cast(), &mut registration)
        };
        let end = move || drop(cell.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).take());
        if result != ERROR_SUCCESS {
            end();
            return Err(PlatformError::Io(std::io::Error::from_raw_os_error(result as i32)));
        }
        let registration = registration as isize;
        Ok(Subscription::new(move || {
            // SAFETY: the registration made above, ended once.
            unsafe { PowerSettingUnregisterNotification(registration) };
            end();
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_mains_or_a_computer_without_a_battery_counts() {
        assert!(mains(1, 8) && mains(1, 128), "plugged in, with and without a battery");
        assert!(!mains(0, 0) && !mains(0, 128), "on battery, on a UPS");
        assert!(mains(255, 128), "a desktop that does not say");
        assert!(!mains(255, 255) && !mains(255, 1), "unknown");
    }

    /// A hold is taken and given back on another thread; the power source reads and its watch starts and ends.
    #[test]
    fn a_hold_and_a_power_watch_start_and_end() {
        let hold = WindowsKeepAwake.hold("Mighty Code test").unwrap();
        std::thread::spawn(move || drop(hold)).join().unwrap();
        WindowsKeepAwake.on_mains().unwrap();
        drop(WindowsKeepAwake.on_power_change(Arc::new(|| {})).unwrap());
    }
}
