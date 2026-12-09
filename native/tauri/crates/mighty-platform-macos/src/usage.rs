//! MC-299: the host's and its WebKit helpers' memory, CPU time and wakeups ([`mighty_platform::usage`]), from `proc_pid_rusage`.
//!
//! WKWebView's WebContent, Networking and GPU processes are XPC services launchd starts (their parent is 1), so they are found by the
//! process the system holds responsible for them (`responsibility_get_pid_responsible_for_pid`, libSystem's, what Activity Monitor
//! groups by), among the processes named `com.apple.WebKit.*`. The CLIs the app starts are its responsibility too, which is why the name
//! is checked. That call is not in the SDK, so it is looked up when first needed (`dlsym`) rather than linked: a macOS without it still
//! starts the app, and the sample then says the web processes are unknown (`web_known: false`) instead of guessing. Their parent is
//! launchd, so the process tree cannot stand in. Blocking but quick (one pass over the process table): call it off the UI thread.

use mighty_platform::usage::{ProcessUsage, Usage};

/// `mach_timebase_info_data_t` (libc's binding is deprecated in favour of the mach2 crate, which nothing else here needs).
#[repr(C)]
struct Timebase {
    numer: u32,
    denom: u32,
}

unsafe extern "C" {
    fn mach_timebase_info(info: *mut Timebase) -> libc::c_int;
}

/// libSystem's `responsibility_get_pid_responsible_for_pid` (not in the SDK's headers): the pid the system holds responsible for
/// `pid`, or -1.
type Responsible = unsafe extern "C" fn(libc::pid_t) -> libc::pid_t;

/// The call, looked up once; None on a macOS that does not have it.
fn responsible_lookup() -> Option<Responsible> {
    static FOUND: std::sync::OnceLock<Option<Responsible>> = std::sync::OnceLock::new();
    *FOUND.get_or_init(|| {
        // SAFETY: dlsym over every image the process loaded, with a NUL-terminated name.
        let symbol = unsafe { libc::dlsym(libc::RTLD_DEFAULT, c"responsibility_get_pid_responsible_for_pid".as_ptr()) };
        // SAFETY: a non-null address of that function, whose C signature is `pid_t (pid_t)`.
        (!symbol.is_null()).then(|| unsafe { std::mem::transmute::<*mut libc::c_void, Responsible>(symbol) })
    })
}

/// The page engine's helpers' names start so (`com.apple.WebKit.WebContent`, `.Networking`, `.GPU`).
const WEBKIT: &str = "com.apple.WebKit.";

/// The app's processes now.
pub fn sample() -> ProcessUsage {
    sample_with(responsible_lookup())
}

/// [`sample`] with the responsibility call it found, or none.
fn sample_with(responsible: Option<Responsible>) -> ProcessUsage {
    // SAFETY: plain call.
    let own = unsafe { libc::getpid() };
    let host = usage(own).unwrap_or_default();
    let Some(responsible) = responsible else {
        return ProcessUsage { host, web: Usage::default(), web_processes: 0, web_known: false };
    };
    let (mut web, mut count) = (Usage::default(), 0u32);
    for pid in all_pids() {
        if pid == own || pid <= 0 || !name(pid).starts_with(WEBKIT) {
            continue;
        }
        // SAFETY: plain call on a pid; a gone process answers -1.
        if unsafe { responsible(pid) } != own {
            continue;
        }
        if let Some(one) = usage(pid) {
            web = web.plus(one);
            count += 1;
        }
    }
    ProcessUsage { host, web, web_processes: count, web_known: true }
}

/// Every pid now (`proc_listallpids`, with room for the processes that start while it is read).
fn all_pids() -> Vec<libc::pid_t> {
    // SAFETY: a null buffer asks for the count.
    let count = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    if count <= 0 {
        return vec![];
    }
    let mut pids: Vec<libc::pid_t> = vec![0; count as usize + 64];
    let bytes = (pids.len() * size_of::<libc::pid_t>()) as libc::c_int;
    // SAFETY: a buffer of `bytes` bytes.
    let filled = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), bytes) };
    pids.truncate(filled.max(0) as usize);
    pids
}

/// The process's short name, empty when it is gone or unreadable.
fn name(pid: libc::pid_t) -> String {
    let mut buffer = [0u8; 256];
    // SAFETY: a buffer of its length.
    let length = unsafe { libc::proc_name(pid, buffer.as_mut_ptr().cast(), buffer.len() as u32) };
    if length <= 0 {
        return String::new();
    }
    String::from_utf8_lossy(&buffer[..length as usize]).into_owned()
}

/// `proc_pid_rusage`'s resident size, CPU time and wakeups; None when the process is gone or is not this user's.
fn usage(pid: libc::pid_t) -> Option<Usage> {
    // SAFETY: a zeroed plain struct proc_pid_rusage fills.
    let mut info: libc::rusage_info_v2 = unsafe { std::mem::zeroed() };
    // SAFETY: RUSAGE_INFO_V2 fills a rusage_info_v2.
    let read = unsafe { libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V2, (&raw mut info).cast()) };
    if read != 0 {
        return None;
    }
    Some(Usage {
        rss_bytes: info.ri_resident_size,
        cpu_ns: ticks_to_ns(info.ri_user_time.saturating_add(info.ri_system_time)),
        wakeups: Some(info.ri_interrupt_wkups),
        idle_wakeups: Some(info.ri_pkg_idle_wkups),
    })
}

/// The CPU times are in Mach time units: nanoseconds on Intel, 125/3 ns ticks on Apple silicon.
fn ticks_to_ns(ticks: u64) -> u64 {
    static TIMEBASE: std::sync::OnceLock<(u32, u32)> = std::sync::OnceLock::new();
    let (numer, denom) = *TIMEBASE.get_or_init(|| {
        let mut info = Timebase { numer: 0, denom: 0 };
        // SAFETY: fills a plain struct.
        let ok = unsafe { mach_timebase_info(&raw mut info) } == 0 && info.denom != 0;
        if ok { (info.numer, info.denom) } else { (1, 1) }
    });
    (u128::from(ticks) * u128::from(numer) / u128::from(denom)) as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_process_reads_its_own_memory_and_cpu_time() {
        // Some work, so the CPU time is above nothing.
        let mut x = 0u64;
        for i in 0..2_000_000u64 {
            x = x.wrapping_mul(31).wrapping_add(i);
        }
        assert_ne!(x, 1);
        let now = sample();
        assert!(now.host.rss_bytes > 1_000_000, "{now:?}");
        assert!(now.host.cpu_ns > 0, "{now:?}");
        assert!(now.host.wakeups.is_some());
        // A test binary has no WebKit helpers of its own.
        assert_eq!(now.web_processes, 0);
        assert_eq!(now.web_known, responsible_lookup().is_some());
    }

    #[test]
    fn without_the_responsibility_call_the_web_processes_are_unknown_not_none() {
        let now = sample_with(None);
        assert!(!now.web_known);
        assert_eq!((now.web, now.web_processes), (Usage::default(), 0));
        assert!(now.host.rss_bytes > 0, "the host is still read");
    }

    #[test]
    fn cpu_ticks_read_as_nanoseconds() {
        // Whatever the timebase, a second of ticks is a second within the rounding of one tick.
        let (numer, denom) = {
            let mut info = Timebase { numer: 0, denom: 0 };
            // SAFETY: fills a plain struct.
            unsafe { mach_timebase_info(&raw mut info) };
            (info.numer, info.denom)
        };
        let ticks = 1_000_000_000u64 * u64::from(denom) / u64::from(numer);
        assert!(ticks_to_ns(ticks).abs_diff(1_000_000_000) < 100);
    }
}
