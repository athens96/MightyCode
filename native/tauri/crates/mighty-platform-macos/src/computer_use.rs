//! MC-170: Passive macOS Accessibility & Screen Recording permission checks and user-initiated
//! System Settings deep-links.
//!
//! Security & UX rule (MC-170):
//! - NEVER trigger macOS TCC prompts automatically from an agent turn or background poll.
//!   `AXIsProcessTrusted()` and `CGPreflightScreenCaptureAccess()` are strictly read-only passive queries.
//! - System Settings URLs are fixed constants (`Privacy_Accessibility`, `Privacy_ScreenCapture`) opened
//!   only when the user explicitly clicks a button (never widening `open_url`).

use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSString, NSURL};

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    /// Passive check: returns whether this process is trusted for Accessibility without prompting.
    fn AXIsProcessTrusted() -> bool;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    /// Passive check (macOS 10.15+): returns whether Screen Recording access is granted without prompting.
    fn CGPreflightScreenCaptureAccess() -> bool;
}

/// Passive macOS permission snapshot for screen-hand computer-use tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MacComputerUsePermissions {
    pub accessibility: bool,
    pub screen_recording: bool,
}

/// Reads Accessibility & Screen Recording status passively without ever displaying a macOS TCC prompt.
pub fn passive_permissions() -> MacComputerUsePermissions {
    // SAFETY: Both C APIs take no pointers/arguments and perform read-only TCC status lookups.
    let accessibility = unsafe { AXIsProcessTrusted() };
    let screen_recording = unsafe { CGPreflightScreenCaptureAccess() };
    MacComputerUsePermissions { accessibility, screen_recording }
}

const ACCESSIBILITY_SETTINGS_URL: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";
const SCREEN_RECORDING_SETTINGS_URL: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture";

fn open_fixed_settings(url: &str) -> Result<(), String> {
    objc2::rc::autoreleasepool(|_| {
        let address = NSURL::URLWithString(&NSString::from_str(url)).ok_or("not an address")?;
        if NSWorkspace::sharedWorkspace().openURL(&address) {
            Ok(())
        } else {
            Err("System Settings did not open".into())
        }
    })
}

/// Opens macOS System Settings › Privacy & Security › Accessibility (user-initiated only).
pub fn open_accessibility_settings() -> Result<(), String> {
    open_fixed_settings(ACCESSIBILITY_SETTINGS_URL)
}

/// Opens macOS System Settings › Privacy & Security › Screen & System Audio Recording (user-initiated only).
pub fn open_screen_recording_settings() -> Result<(), String> {
    open_fixed_settings(SCREEN_RECORDING_SETTINGS_URL)
}
