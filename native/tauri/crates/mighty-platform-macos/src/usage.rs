//! MC-299, MC-311: the host's and its WebKit helpers' memory, CPU time and wakeups ([`mighty_platform::usage`]), from `proc_pid_rusage`.
//!
//! WKWebView's WebContent, Networking and GPU processes are XPC services launchd starts (their parent is 1), so they are found by the
//! process the system holds responsible for them (`responsibility_get_pid_responsible_for_pid`, libSystem's, what Activity Monitor
//! groups by), among the processes named `com.apple.WebKit.*`. The CLIs the app starts are its responsibility too, which is why the name
//! (and executable path basename, in case `proc_name` is empty or truncated) is checked.
//!
//! When the app runs as a LaunchServices `.app` bundle, `responsible(own) == own`, and its WebKit helpers report `responsible(pid) == own`.
//! When the bare binary is spawned from a shell or CI runner (e.g. `pwsh` on GitHub Actions `macos-latest`), macOS does not disclaim
//! responsibility for the child, so both the app and its WebKit XPC helpers report the same ancestor responsible pid `responsible(own)`
//! (`> 1`). A launcher can have its own WebKit processes, so also check that each candidate started after this host.
//!
//! That call is not in the SDK, so it is looked up when first needed (`dlsym`) rather than linked: a macOS without it still starts the
//! app, and the sample then says the web processes are unknown (`web_known: false`) instead of guessing. Their parent is launchd, so the
//! process tree cannot stand in. Blocking but quick (one pass over the process table): call it off the UI thread.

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
/// Maximum hops when walking a responsibility chain to its root (guards against cycles or broken answers).
const MAX_RESPONSIBLE_HOPS: usize = 8;

/// The app's processes now.
pub fn sample() -> ProcessUsage {
    sample_with(responsible_lookup())
}

/// [`sample`] with the responsibility call it found, or none.
fn sample_with(responsible: Option<Responsible>) -> ProcessUsage {
    // SAFETY: plain call.
    let own = unsafe { libc::getpid() };
    let Some((start, host)) = usage(own) else { return ProcessUsage::default() };
    let Some(responsible) = responsible.filter(|_| start != 0) else {
        return ProcessUsage { host, web: Usage::default(), web_processes: 0, web_known: false };
    };
    let pids = all_pids();
    let matched = webkit_pids(
        own,
        &pids,
        name,
        path,
        // SAFETY: plain call on a pid; a gone process answers -1.
        |pid| unsafe { responsible(pid) },
    );
    let (web, count) = sum_helpers(&matched, start, usage);
    ProcessUsage { host, web, web_processes: count, web_known: true }
}

/// Whether a process's short name or executable path names one of WKWebView's `com.apple.WebKit.*` XPC helpers.
fn is_webkit_process(proc_name: &str, proc_path: &str) -> bool {
    if proc_name.starts_with(WEBKIT) {
        return true;
    }
    proc_path.rsplit('/').next().is_some_and(|base| base.starts_with(WEBKIT))
}

/// Follows `responsible` from `pid` up to its root responsible pid (> 1), stopping on a fixed point, cycle, or `<= 1`.
/// Returns `None` when the lookup fails (`<= 1`).
fn responsible_root(pid: libc::pid_t, responsible: &mut impl FnMut(libc::pid_t) -> libc::pid_t) -> Option<libc::pid_t> {
    let mut cur = responsible(pid);
    if cur <= 1 {
        return None;
    }
    for _ in 0..MAX_RESPONSIBLE_HOPS {
        let next = responsible(cur);
        if next <= 1 || next == cur {
            break;
        }
        cur = next;
    }
    Some(cur)
}

/// Whether `pid`'s responsibility chain belongs to `own` or shares `own_owner` (the root responsible pid of `own` when `> 1`,
/// e.g. a CI runner or shell that spawned the bare binary without disclaiming responsibility).
fn attributed_to_app(
    pid: libc::pid_t,
    own: libc::pid_t,
    own_owner: Option<libc::pid_t>,
    responsible: &mut impl FnMut(libc::pid_t) -> libc::pid_t,
) -> bool {
    let mut cur = responsible(pid);
    if cur <= 1 {
        return false;
    }
    for _ in 0..=MAX_RESPONSIBLE_HOPS {
        if cur == own || own_owner == Some(cur) {
            return true;
        }
        let next = responsible(cur);
        if next <= 1 || next == cur {
            break;
        }
        cur = next;
    }
    false
}

/// Pure selection of `own`'s WebKit helper pids from a process list.
fn webkit_pids(
    own: libc::pid_t,
    pids: &[libc::pid_t],
    mut name_of: impl FnMut(libc::pid_t) -> String,
    mut path_of: impl FnMut(libc::pid_t) -> String,
    mut responsible: impl FnMut(libc::pid_t) -> libc::pid_t,
) -> Vec<libc::pid_t> {
    let own_owner = responsible_root(own, &mut responsible);
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for &pid in pids {
        if pid == own || pid <= 0 || !seen.insert(pid) {
            continue;
        }
        let proc_name = name_of(pid);
        let is_webkit = proc_name.starts_with(WEBKIT) || is_webkit_process(&proc_name, &path_of(pid));
        if !is_webkit {
            continue;
        }
        if attributed_to_app(pid, own, own_owner, &mut responsible) {
            out.push(pid);
        }
    }
    out
}

/// Adds up `usage_of` across `pids`, skipping any process that exited before its usage could be read.
fn sum_usage(pids: &[libc::pid_t], mut usage_of: impl FnMut(libc::pid_t) -> Option<Usage>) -> (Usage, u32) {
    let (mut web, mut count) = (Usage::default(), 0u32);
    for &pid in pids {
        if let Some(one) = usage_of(pid) {
            web = web.plus(one);
            count += 1;
        }
    }
    (web, count)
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

/// The process's executable path (`proc_pidpath`), empty when it is gone or unreadable.
fn path(pid: libc::pid_t) -> String {
    let mut buffer = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: a buffer of `PROC_PIDPATHINFO_MAXSIZE` bytes.
    let length = unsafe { libc::proc_pidpath(pid, buffer.as_mut_ptr().cast(), buffer.len() as u32) };
    if length <= 0 {
        return String::new();
    }
    String::from_utf8_lossy(&buffer[..length as usize]).into_owned()
}

/// A helper cannot predate its host. Both times are absolute Mach ticks from the same boot.
fn sum_helpers(pids: &[libc::pid_t], host_start: u64, mut read: impl FnMut(libc::pid_t) -> Option<(u64, Usage)>) -> (Usage, u32) {
    sum_usage(pids, |pid| {
        let (start, counters) = read(pid)?;
        (start > host_start).then_some(counters)
    })
}

/// Read the start time and counters together so they refer to the same process.
fn usage(pid: libc::pid_t) -> Option<(u64, Usage)> {
    // SAFETY: a zeroed plain struct proc_pid_rusage fills.
    let mut info: libc::rusage_info_v2 = unsafe { std::mem::zeroed() };
    // SAFETY: RUSAGE_INFO_V2 fills a rusage_info_v2.
    let read = unsafe { libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V2, (&raw mut info).cast()) };
    if read != 0 {
        return None;
    }
    let counters = Usage {
        rss_bytes: info.ri_resident_size,
        cpu_ns: ticks_to_ns(info.ri_user_time.saturating_add(info.ri_system_time)),
        wakeups: Some(info.ri_interrupt_wkups),
        idle_wakeups: Some(info.ri_pkg_idle_wkups),
    };
    Some((info.ri_proc_start_abstime, counters))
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

#[test]
fn shared_launcher_helpers_that_predate_the_host_do_not_count() {
    let pids = webkit_pids(100, &[10, 20, 30, 40], |_| "com.apple.WebKit.WebContent".into(), |_| String::new(), |_| 5);
    let expected = Usage { rss_bytes: 42, cpu_ns: 7, ..Usage::default() };
    let result = sum_helpers(&pids, 1000, |pid| match pid {
        10 | 20 | 30 => Some((900, Usage { rss_bytes: 100, ..Usage::default() })),
        40 => Some((1001, expected)),
        _ => None,
    });
    assert_eq!(result, (expected, 1));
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

    #[test]
    fn app_bundle_launch_finds_only_its_own_webkit_helpers() {
        use std::collections::HashMap;
        // LaunchServices .app: responsible(own) == own; own's WebKit helpers report responsible == own.
        let own = 100;
        let names = HashMap::from([
            (100, "MightyCode"),
            (101, "com.apple.WebKit.WebContent"),
            (102, "com.apple.WebKit.GPU"),
            (103, "com.apple.WebKit.Networking"),
            (104, "claude"),
            (201, "com.apple.WebKit.WebContent"),
        ]);
        let resp = HashMap::from([(100, 100), (101, 100), (102, 100), (103, 100), (104, 100), (201, 200), (200, 200)]);
        let pids = [0, -1, 100, 101, 102, 103, 103, 104, 201];
        let found = webkit_pids(
            own,
            &pids,
            |p| names.get(&p).copied().unwrap_or("").into(),
            |_| String::new(),
            |p| resp.get(&p).copied().unwrap_or(-1),
        );
        assert_eq!(found, [101, 102, 103]);
    }

    #[test]
    fn runner_or_shell_launch_matches_shared_responsible_ancestor() {
        use std::collections::HashMap;
        // Bare binary under GitHub Actions Runner.Listener (50) -> pwsh (60) -> MightyCode (100):
        // responsible(100) == 50 and MightyCode's WKWebView XPC helpers also report responsible == 50.
        let own = 100;
        let names = HashMap::from([
            (100, "MightyCode"),
            (101, "com.apple.WebKit.WebContent"),
            (102, "com.apple.WebKit.GPU"),
            (103, "com.apple.WebKit.Networking"),
            (104, "pwsh"),
            (201, "com.apple.WebKit.WebContent"),
            (301, "com.apple.WebKit.WebContent"),
        ]);
        let resp = HashMap::from([(50, 50), (100, 50), (101, 50), (102, 50), (103, 50), (104, 50), (200, 200), (201, 200), (301, 1)]);
        let pids = [50, 100, 101, 102, 103, 104, 201, 301];
        let found = webkit_pids(
            own,
            &pids,
            |p| names.get(&p).copied().unwrap_or("").into(),
            |_| String::new(),
            |p| resp.get(&p).copied().unwrap_or(-1),
        );
        assert_eq!(found, [101, 102, 103]);
    }

    #[test]
    fn multi_hop_chain_and_path_fallback_work_while_launchd_and_cycles_do_not_match() {
        use std::collections::HashMap;
        let own = 100;
        // pid 101 has a truncated proc_name ("com.apple.WebKit") but full executable path basename;
        // pid 102 has a two-hop responsibility chain (102 -> 150 -> 100);
        // pid 103 has a cycle (103 -> 104 -> 103); pid 105 has responsible == 1 (launchd).
        let names = HashMap::from([
            (101, "com.apple.WebKit"),
            (102, "com.apple.WebKit.GPU"),
            (103, "com.apple.WebKit.Networking"),
            (105, "com.apple.WebKit.WebContent"),
        ]);
        let paths = HashMap::from([(
            101,
            "/System/Library/Frameworks/WebKit.framework/Versions/A/XPCServices/com.apple.WebKit.WebContent.xpc/Contents/MacOS/com.apple.WebKit.WebContent",
        )]);
        let resp = HashMap::from([(100, 1), (101, 100), (102, 150), (150, 100), (103, 104), (104, 103), (105, 1)]);
        let found = webkit_pids(
            own,
            &[101, 102, 103, 105],
            |p| names.get(&p).copied().unwrap_or("").into(),
            |p| paths.get(&p).copied().unwrap_or("").into(),
            |p| resp.get(&p).copied().unwrap_or(-1),
        );
        // Even though responsible(own) == 1 (launchd), pid 105 (responsible == 1) must not match.
        assert_eq!(found, [101, 102]);
    }

    #[test]
    fn sum_usage_adds_readable_processes_and_skips_gone_ones() {
        let a = Usage { rss_bytes: 100, cpu_ns: 50, wakeups: Some(3), idle_wakeups: Some(1) };
        let b = Usage { rss_bytes: 250, cpu_ns: 70, wakeups: Some(4), idle_wakeups: Some(2) };
        let (sum, count) = sum_usage(&[1, 2, 3], |pid| match pid {
            1 => Some(a),
            3 => Some(b),
            _ => None,
        });
        assert_eq!(count, 2);
        assert_eq!(sum, Usage { rss_bytes: 350, cpu_ns: 120, wakeups: Some(7), idle_wakeups: Some(3) });
    }
}
