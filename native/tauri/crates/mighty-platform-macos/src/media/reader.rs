//! Local Mac builds only. Ask the active media session a question without registering for changes.
//! The system may omit any field or refuse access. No fallback to browser, screen or history data.

use std::ffi::c_void;
use std::sync::{OnceLock, mpsc};
use std::time::{Duration, Instant};

use block2::{Block, RcBlock};
use core_foundation::base::{CFRange, CFType, TCFType};
use core_foundation::date::CFDate;
use core_foundation::dictionary::CFDictionary;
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

    fn item(self, playing: bool, app_name: Option<String>, now: f64) -> Playback {
        let age = self.timestamp.map(|stamp| now - stamp);
        let elapsed_seconds = self.elapsed.and_then(|elapsed| fields::position(playing, elapsed, self.rate, age, self.duration));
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
    let data = query(api.metadata, deadline, |ptr| {
        if ptr.is_null() {
            return None;
        }
        // SAFETY: GetNowPlayingInfo lends this dictionary for the callback only. Extract the allow-listed values here.
        let info = unsafe { CFDictionary::wrap_under_get_rule(ptr.cast()) };
        Some(Metadata::from_dictionary(&info))
    })?;
    let Some(data) = data else { return Some(Playback::default()) };
    let playing = query(api.playing, deadline, Bool::as_bool)?;
    // Never pair one app's title with a newly active app's state. A following question starts from scratch.
    if query(api.pid, deadline, std::convert::identity)? != pid {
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
        let paused = Metadata::from_dictionary(&data).item(false, None, 45.0);
        assert_eq!(paused.elapsed_seconds, Some(123.0));
    }

    #[test]
    fn empty_metadata_does_not_claim_a_pause() {
        let data = CFDictionary::from_CFType_pairs(&[]);
        let item = Metadata::from_dictionary(&data).item(false, Some("Browser".into()), 0.0);
        assert!(item.playing.is_none() && item.app_name.is_none());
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
