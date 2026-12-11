//! MC-328: whether a window can be seen at all. AppKit's occlusion state (`NSWindowOcclusionStateVisible`) is off while the window is
//! covered whole, minimised, on another Space, the app hidden or the screen locked; the displays asleep are followed as well
//! (`NSWorkspaceScreensDidSleepNotification`). WebKit keeps `document.hidden` false in most of these, and slows the page's timers.
//!
//! The observers live as long as the app (the main window lives as long); one for a window that is gone does nothing.

use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use objc2::MainThreadMarker;
use objc2::rc::{Retained, Weak};
use objc2_app_kit::{
    NSWindow, NSWindowDidChangeOcclusionStateNotification, NSWindowOcclusionState, NSWorkspace, NSWorkspaceScreensDidSleepNotification,
    NSWorkspaceScreensDidWakeNotification, NSWorkspaceSessionDidBecomeActiveNotification, NSWorkspaceSessionDidResignActiveNotification,
};
use objc2_foundation::{NSNotification, NSNotificationCenter};

use mighty_platform::{PlatformError, Result};

/// A visibility callback: `true` when the window can be seen again, `false` when it cannot; called on the main thread, on changes only.
pub type VisibilityCallback = Arc<dyn Fn(bool) + Send + Sync>;

/// What the observers share: the window's occlusion, the displays' sleep and the last answer given.
pub struct Seen {
    occluded: AtomicBool,
    asleep: AtomicBool,
    /// 0 not seen, 1 seen, 2 not told yet.
    told: AtomicU8,
    callback: VisibilityCallback,
}

impl Seen {
    pub fn new(callback: VisibilityCallback) -> Seen {
        Seen { occluded: AtomicBool::new(false), asleep: AtomicBool::new(false), told: AtomicU8::new(2), callback }
    }

    pub fn visible(&self) -> bool {
        !self.occluded.load(Ordering::SeqCst) && !self.asleep.load(Ordering::SeqCst)
    }

    pub fn set_occluded(&self, occluded: bool) {
        self.occluded.store(occluded, Ordering::SeqCst);
        self.tell();
    }

    pub fn set_asleep(&self, asleep: bool) {
        self.asleep.store(asleep, Ordering::SeqCst);
        self.tell();
    }

    /// The callback once per change.
    fn tell(&self) {
        let visible = self.visible();
        if self.told.swap(u8::from(visible), Ordering::SeqCst) != u8::from(visible) {
            (self.callback)(visible);
        }
    }
}

/// Whether AppKit counts `window` as at least partly on screen.
pub fn on_screen(window: &NSWindow) -> bool {
    window.occlusionState().contains(NSWindowOcclusionState::Visible)
}

/// Follows `window`'s visibility on its main thread, telling `callback` at once and on every change.
pub fn watch(window: &tauri::Window, callback: VisibilityCallback) -> Result<()> {
    let ns_window = window.ns_window().map_err(|e| PlatformError::Refused(e.to_string()))? as usize;
    window
        .run_on_main_thread(move || {
            let Some(_mtm) = MainThreadMarker::new() else { return };
            // SAFETY: Tauri's live NSWindow of this window, read on the main thread; retained here.
            let Some(window) = (unsafe { Retained::retain(ns_window as *mut NSWindow) }) else { return };
            observe(&window, Arc::new(Seen::new(callback)));
        })
        .map_err(|e| PlatformError::Refused(e.to_string()))
}

/// The observers of `window` and of the workspace's sleep and session, on the main thread.
pub fn observe(window: &NSWindow, seen: Arc<Seen>) {
    let weak = Weak::new(window);
    let occlusion_seen = seen.clone();
    let occlusion = block2::RcBlock::new(move |_note: NonNull<NSNotification>| {
        if let Some(window) = weak.load() {
            occlusion_seen.set_occluded(!on_screen(&window));
        }
    });
    // SAFETY: AppKit's own name; the window as the object; no queue (AppKit posts it on the main thread); the block reads the window
    // through a weak reference.
    let _ = unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(NSWindowDidChangeOcclusionStateNotification),
            Some(window),
            None,
            &occlusion,
        )
    };
    let center = NSWorkspace::sharedWorkspace().notificationCenter();
    for (name, asleep) in [
        // SAFETY: AppKit's constants.
        (unsafe { NSWorkspaceScreensDidSleepNotification }, true),
        (unsafe { NSWorkspaceScreensDidWakeNotification }, false),
        (unsafe { NSWorkspaceSessionDidResignActiveNotification }, true),
        (unsafe { NSWorkspaceSessionDidBecomeActiveNotification }, false),
    ] {
        let told = seen.clone();
        let block = block2::RcBlock::new(move |_note: NonNull<NSNotification>| told.set_asleep(asleep));
        // SAFETY: as above; the block only stores a flag and calls the callback.
        let _ = unsafe { center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block) };
    }
    seen.set_occluded(!on_screen(window));
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    #[test]
    fn the_callback_hears_each_change_once_and_sleep_hides_a_visible_window() {
        let heard = Arc::new(Mutex::new(Vec::new()));
        let into = heard.clone();
        let seen = Seen::new(Arc::new(move |visible| into.lock().unwrap().push(visible)));
        seen.set_occluded(false);
        seen.set_occluded(false);
        seen.set_asleep(true);
        seen.set_occluded(true);
        seen.set_asleep(false);
        seen.set_occluded(false);
        assert_eq!(*heard.lock().unwrap(), vec![true, false, true]);
        assert!(seen.visible());
    }
}
