//! Local Mac builds only. Ask the active media session a question without registering for changes.
//! The system may omit any field or refuse access. No fallback to browser, screen or history data.

use std::ffi::c_void;
use std::sync::{OnceLock, mpsc};
use std::time::{Duration, Instant};

use block2::{Block, RcBlock};
use core_foundation::base::{CFGetTypeID, CFRange, CFType, TCFType};
use core_foundation::date::CFDate;
use core_foundation::dictionary::{CFDictionary, CFDictionaryGetTypeID};
use core_foundation::number::CFNumber;
use core_foundation::string::{CFString, CFStringGetCharacters};
use objc2::encode::EncodeArgument;
use objc2::runtime::Bool;
use objc2_app_kit::NSRunningApplication;

use super::{Playback, fields};

type Queue = *const c_void;
type Get<T> = unsafe extern "C" fn(Queue, &Block<dyn Fn(T)>);

unsafe extern "C" {
    fn dispatch_get_global_queue(identifier: isize, flags: usize) -> Queue;
}

struct Reader {
    pid: Get<libc::pid_t>,
    playing: Get<Bool>,
    metadata: Get<*const c_void>,
}

fn reader() -> Option<&'static Reader> {
    // Retain just the symbol table for the process, never a player, song or callback.
    static API: OnceLock<Option<Reader>> = OnceLock::new();
    API.get_or_init(|| {
        // SAFETY: this path and the three symbol names are fixed. The handle stays open while callbacks can still be in flight.
        let library = unsafe {
            libc::dlopen(
                c"/System/Library/PrivateFrameworks/MediaRemote.framework/MediaRemote".as_ptr(),
                libc::RTLD_LOCAL | libc::RTLD_LAZY,
            )
        };
        if library.is_null() {
            return None;
        }
        // SAFETY: each takes a dispatch queue and an asynchronous block with a single argument of the indicated ABI.
        unsafe {
            let pid = libc::dlsym(library, c"MRMediaRemoteGetNowPlayingApplicationPID".as_ptr());
            let playing = libc::dlsym(library, c"MRMediaRemoteGetNowPlayingApplicationIsPlaying".as_ptr());
            let metadata = libc::dlsym(library, c"MRMediaRemoteGetNowPlayingInfo".as_ptr());
            if pid.is_null() || playing.is_null() || metadata.is_null() {
                return None;
            }
            Some(Reader {
                pid: std::mem::transmute::<*mut c_void, Get<libc::pid_t>>(pid),
                playing: std::mem::transmute::<*mut c_void, Get<Bool>>(playing),
                metadata: std::mem::transmute::<*mut c_void, Get<*const c_void>>(metadata),
            })
        }
    })
    .as_ref()
}

/// The system copies the block. A late callback only sees a closed channel. Never hand an Objective-C object to a different thread.
fn query<T: EncodeArgument + 'static, R: Send + 'static>(read: Get<T>, deadline: Instant, decode: fn(T) -> R) -> Option<R> {
    if Instant::now() >= deadline {
        return None;
    }
    let (send, receive) = mpsc::sync_channel(1);
    let callback = RcBlock::new(move |arg: T| {
        if let Ok(value) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| decode(arg))) {
            let _ = send.try_send(value);
        }
    });
    // SAFETY: priority 0 and flags 0 select the default global queue. The block matches the getter's argument.
    unsafe { read(dispatch_get_global_queue(0, 0), &callback) };
    receive.recv_timeout(deadline.saturating_duration_since(Instant::now())).ok()
}

fn label(value: &CFString) -> Option<String> {
    let mut chars = [0; fields::MAX_LABEL];
    let length = value.char_len();
    if !(1..=chars.len() as isize).contains(&length) {
        return None;
    }
    // SAFETY: exactly the length of this immutable CFString and within our fixed-size UTF-16 buffer.
    unsafe { CFStringGetCharacters(value.as_concrete_TypeRef(), CFRange { location: 0, length }, chars.as_mut_ptr()) };
    fields::label(&String::from_utf16(&chars[..length as usize]).ok()?)
}

struct Metadata {
    title: Option<String>,
    artist: Option<String>,
    duration: Option<f64>,
    elapsed: Option<f64>,
    rate: Option<f64>,
    timestamp: Option<f64>,
}

impl Metadata {
    fn from_dictionary(info: &CFDictionary<CFString, CFType>) -> Self {
        let text = |key| label(&info.find(CFString::new(key))?.downcast::<CFString>()?);
        let number = |key| info.find(CFString::new(key))?.downcast::<CFNumber>()?.to_f64();
        Self {
            title: text("kMRMediaRemoteNowPlayingInfoTitle"),
            artist: text("kMRMediaRemoteNowPlayingInfoArtist"),
            duration: number("kMRMediaRemoteNowPlayingInfoDuration").and_then(fields::duration),
            elapsed: number("kMRMediaRemoteNowPlayingInfoElapsedTime"),
            rate: number("kMRMediaRemoteNowPlayingInfoPlaybackRate"),
            timestamp: info
                .find(CFString::new("kMRMediaRemoteNowPlayingInfoTimestamp"))
                .and_then(|v| v.downcast::<CFDate>())
                .map(|t| t.abs_time()),
        }
    }

    fn position(&self, playing: bool, now: f64) -> Option<f64> {
        let age = self.timestamp.map(|stamp| now - stamp);
        fields::position(playing, self.elapsed?, self.rate, age, self.duration)
    }

    /// One browser process can change tabs or seek between callbacks. Compare public fields only,
    /// allowing a player to refresh its position if the clock still agrees at a common instant.
    fn continues(&self, earlier: &Self, playing: bool, now: f64) -> bool {
        if self.title != earlier.title || self.artist != earlier.artist || self.duration != earlier.duration || self.rate != earlier.rate {
            return false;
        }
        if self.rate.is_some_and(|r| !r.is_finite() || r < 0.0 || (r > 0.0) != playing) {
            return false;
        }
        (self.elapsed == earlier.elapsed && self.timestamp == earlier.timestamp)
            || self.position(playing, now).zip(earlier.position(playing, now)).is_some_and(|(a, b)| (a - b).abs() < 1.0)
    }

    fn item(self, playing: bool, app_name: Option<String>, now: f64) -> Playback {
        let elapsed_seconds = self.position(playing, now);
        if self.title.is_none() && self.artist.is_none() && self.duration.is_none() && elapsed_seconds.is_none() {
            return Playback::default();
        }
        Playback {
            playing: Some(playing),
            title: self.title,
            artist: self.artist,
            app_name,
            elapsed_seconds,
            duration_seconds: self.duration,
        }
    }
}

pub(super) fn read() -> Option<Playback> {
    read_with(reader()?, Instant::now() + Duration::from_secs(2))
}

fn read_with(api: &Reader, deadline: Instant) -> Option<Playback> {
    let pid = query(api.pid, deadline, std::convert::identity)?;
    if pid <= 0 {
        return Some(Playback::default());
    }
    let playing = query(api.playing, deadline, Bool::as_bool)?;
    let metadata = || {
        query(api.metadata, deadline, |ptr| {
            // SAFETY: GetNowPlayingInfo lends a nullable CF object for this callback. Check its type before reading it.
            if ptr.is_null() || unsafe { CFGetTypeID(ptr) != CFDictionaryGetTypeID() } {
                return None;
            }
            // SAFETY: a non-null dictionary checked above, borrowed only to copy the allow-listed values.
            let info = unsafe { CFDictionary::wrap_under_get_rule(ptr.cast()) };
            Some(Metadata::from_dictionary(&info))
        })
    };
    let Some(first) = metadata()? else { return Some(Playback::default()) };
    let Some(data) = metadata()? else { return Some(Playback::default()) };
    if query(api.playing, deadline, Bool::as_bool)? != playing
        || query(api.pid, deadline, std::convert::identity)? != pid
        || !data.continues(&first, playing, CFDate::now().abs_time())
    {
        return Some(Playback::default());
    }
    let app_name = objc2::rc::autoreleasepool(|_| {
        let name = NSRunningApplication::runningApplicationWithProcessIdentifier(pid)?.localizedName()?;
        if name.length() > fields::MAX_LABEL {
            return None;
        }
        fields::label(&name.to_string())
    });
    Some(data.item(playing, app_name, CFDate::now().abs_time()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_is_an_allow_list_with_typed_values() {
        let data = CFDictionary::from_CFType_pairs(&[
            (CFString::new("kMRMediaRemoteNowPlayingInfoTitle"), CFString::new("쿠팡플레이").as_CFType()),
            (CFString::new("kMRMediaRemoteNowPlayingInfoArtist"), CFNumber::from(1).as_CFType()),
            (CFString::new("kMRMediaRemoteNowPlayingInfoDuration"), CFNumber::from(1_000).as_CFType()),
            (CFString::new("kMRMediaRemoteNowPlayingInfoElapsedTime"), CFNumber::from(123).as_CFType()),
            (CFString::new("kMRMediaRemoteNowPlayingInfoTimestamp"), CFDate::new(25.0).as_CFType()),
            (CFString::new("kMRMediaRemoteNowPlayingInfoPlaybackRate"), CFNumber::from(1.25).as_CFType()),
        ]);
        let item = Metadata::from_dictionary(&data).item(true, None, 45.0);
        assert_eq!(item.title.as_deref(), Some("쿠팡플레이"));
        assert_eq!(item.artist, None);
        assert_eq!(item.playing, Some(true));
        assert_eq!(item.duration_seconds, Some(1_000.0));
        assert_eq!(item.elapsed_seconds, Some(148.0));
        let mut changed = Metadata::from_dictionary(&data);
        changed.rate = Some(0.0);
        let paused = changed.item(false, None, 45.0);
        assert_eq!(paused.elapsed_seconds, Some(123.0));
    }

    #[test]
    fn empty_metadata_does_not_claim_a_pause() {
        let data = CFDictionary::from_CFType_pairs(&[]);
        let item = Metadata::from_dictionary(&data).item(false, Some("Browser".into()), 0.0);
        assert!(item.playing.is_none() && item.app_name.is_none());
    }

    #[test]
    fn comparing_the_same_browser_rejects_inconsistent_rates_and_seeks() {
        let info = |elapsed, stamp| Metadata {
            title: Some("Browser".into()),
            artist: None,
            duration: Some(1_000.0),
            elapsed: Some(elapsed),
            rate: Some(1.0),
            timestamp: Some(stamp),
        };
        let first = info(25.0, 10.0);
        assert!(info(26.0, 11.0).continues(&first, true, 12.0));
        assert!(!info(265.0, 11.0).continues(&first, true, 12.0));
        assert!(!first.continues(&first, false, 12.0));
    }

    #[test]
    fn same_browser_switching_tabs_or_pausing_drops_the_reading() {
        use std::sync::atomic::{AtomicBool, Ordering};
        unsafe extern "C" fn browser(_: Queue, callback: &Block<dyn Fn(i32)>) {
            callback.call((42,));
        }
        unsafe extern "C" fn different_tabs(_: Queue, callback: &Block<dyn Fn(*const c_void)>) {
            static FIRST: AtomicBool = AtomicBool::new(true);
            let title = if FIRST.swap(false, Ordering::SeqCst) { "One" } else { "Two" };
            let info = CFDictionary::from_CFType_pairs(&[(CFString::new("kMRMediaRemoteNowPlayingInfoTitle"), CFString::new(title))]);
            callback.call((info.as_CFTypeRef(),));
        }
        unsafe extern "C" fn playing(_: Queue, callback: &Block<dyn Fn(Bool)>) {
            callback.call((Bool::YES,));
        }
        unsafe extern "C" fn pausing(_: Queue, callback: &Block<dyn Fn(Bool)>) {
            static FIRST: AtomicBool = AtomicBool::new(true);
            callback.call((Bool::new(FIRST.swap(false, Ordering::SeqCst)),));
        }
        unsafe extern "C" fn wrong_type(_: Queue, callback: &Block<dyn Fn(*const c_void)>) {
            callback.call((CFString::new("invalid").as_CFTypeRef(),));
        }

        let mut api = Reader { pid: browser, metadata: different_tabs, playing };
        let deadline = Instant::now() + Duration::from_secs(2);
        assert!(read_with(&api, deadline).unwrap().title.is_none());
        api.playing = pausing;
        assert!(read_with(&api, deadline).unwrap().title.is_none());
        api.metadata = wrong_type;
        assert!(read_with(&api, deadline).unwrap().playing.is_none());
    }

    #[test]
    fn changed_or_absent_players_never_get_paired_with_the_last_title() {
        use std::sync::atomic::{AtomicI32, Ordering};

        unsafe extern "C" fn player(_: Queue, callback: &Block<dyn Fn(i32)>) {
            static NEXT: AtomicI32 = AtomicI32::new(42);
            callback.call((NEXT.fetch_add(1, Ordering::SeqCst),));
        }
        unsafe extern "C" fn no_player(_: Queue, callback: &Block<dyn Fn(i32)>) {
            callback.call((0,));
        }
        unsafe extern "C" fn metadata(_: Queue, callback: &Block<dyn Fn(*const c_void)>) {
            let title = CFDictionary::from_CFType_pairs(&[(CFString::new("kMRMediaRemoteNowPlayingInfoTitle"), CFString::new("One"))]);
            callback.call((title.as_CFTypeRef(),));
        }
        unsafe extern "C" fn playing(_: Queue, callback: &Block<dyn Fn(Bool)>) {
            callback.call((Bool::YES,));
        }
        let mut api = Reader { pid: player, metadata, playing };
        let deadline = Instant::now() + Duration::from_secs(2);
        let item = read_with(&api, deadline).unwrap();
        assert!(item.playing.is_none() && item.title.is_none());
        api.pid = no_player;
        assert!(read_with(&api, deadline).unwrap().playing.is_none());
        assert!(read_with(&api, Instant::now()).is_none());
    }

    #[test]
    #[ignore = "explicitly requested local check only"]
    fn local_player_returns_without_a_window() {
        let item = read().expect("system reader responded");
        assert!(item.elapsed_seconds.is_none_or(|n| n >= 0.0 && n.is_finite()));
        assert!(item.duration_seconds.is_none_or(|n| n > 0.0 && n.is_finite()));
    }
}
