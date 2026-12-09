//! MC-299: the host's and its WebView2 processes' memory and CPU time ([`mighty_platform::usage`]).
//!
//! WebView2's browser process is the app's child and its renderer, GPU and utility processes are the browser's, all named
//! `msedgewebview2.exe`: they are found among the app's descendants (`CreateToolhelp32Snapshot`). Memory is the working set
//! (`GetProcessMemoryInfo`), CPU the kernel and user times (`GetProcessTimes`). Windows has no cheap per-process wakeup count (context
//! switches are per thread, through `NtQuerySystemInformation`), so the wakeups stay None. Blocking but quick: call it off the UI thread.

use std::collections::{HashMap, HashSet};

use mighty_platform::usage::{ProcessUsage, Usage};
use windows_sys::Win32::Foundation::{FILETIME, HANDLE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};

use crate::win::{equal_ignore_case, owned, raw};

const WEBVIEW: &str = "msedgewebview2.exe";

/// The app's processes now.
pub fn sample() -> ProcessUsage {
    // SAFETY: the pseudo handle of this process, which needs no closing.
    let host = usage(unsafe { GetCurrentProcess() }).unwrap_or_default();
    // SAFETY: plain call.
    let own = unsafe { GetCurrentProcessId() };
    let (mut web, mut count) = (Usage::default(), 0u32);
    for pid in webview_descendants(own) {
        // SAFETY: plain call; a gone or refused process gives null.
        let Ok(handle) = owned(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) }) else { continue };
        if let Some(one) = usage(raw(&handle)) {
            web = web.plus(one);
            count += 1;
        }
    }
    ProcessUsage { host, web, web_processes: count, web_known: true }
}

/// The pids under `root` (children, theirs, …) whose image is WebView2's.
fn webview_descendants(root: u32) -> Vec<u32> {
    let mut children: HashMap<u32, Vec<(u32, bool)>> = HashMap::new();
    // SAFETY: a snapshot of every process (the id is ignored for TH32CS_SNAPPROCESS).
    let Ok(snapshot) = owned(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else { return vec![] };
    // SAFETY: a zeroed plain-data struct whose size is set before use.
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
    // SAFETY: a snapshot handle and an entry with its size set.
    let mut more = unsafe { Process32FirstW(raw(&snapshot), &mut entry) } != 0;
    while more {
        let length = entry.szExeFile.iter().position(|unit| *unit == 0).unwrap_or(entry.szExeFile.len());
        let webview = equal_ignore_case(&String::from_utf16_lossy(&entry.szExeFile[..length]), WEBVIEW);
        if entry.th32ProcessID != entry.th32ParentProcessID {
            children.entry(entry.th32ParentProcessID).or_default().push((entry.th32ProcessID, webview));
        }
        // SAFETY: as above.
        more = unsafe { Process32NextW(raw(&snapshot), &mut entry) } != 0;
    }
    descendants(&children, root)
}

/// The WebView2 pids under `root` in a parent → children table; each pid is visited once, so a reused parent id cannot loop.
fn descendants(children: &HashMap<u32, Vec<(u32, bool)>>, root: u32) -> Vec<u32> {
    let (mut found, mut seen, mut queue) = (vec![], HashSet::from([root]), vec![root]);
    while let Some(parent) = queue.pop() {
        for &(pid, webview) in children.get(&parent).into_iter().flatten() {
            if seen.insert(pid) {
                if webview {
                    found.push(pid);
                }
                queue.push(pid);
            }
        }
    }
    found
}

fn usage(process: HANDLE) -> Option<Usage> {
    let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
    // SAFETY: a process handle with query rights and four FILETIMEs.
    if unsafe { GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user) } == 0 {
        return None;
    }
    // SAFETY: a zeroed plain-data struct whose size is passed.
    let mut memory: PROCESS_MEMORY_COUNTERS = unsafe { std::mem::zeroed() };
    // SAFETY: as above.
    let rss = if unsafe { GetProcessMemoryInfo(process, &mut memory, size_of::<PROCESS_MEMORY_COUNTERS>() as u32) } != 0 {
        memory.WorkingSetSize as u64
    } else {
        0
    };
    let hundreds = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
    Some(Usage {
        rss_bytes: rss,
        cpu_ns: hundreds(kernel).saturating_add(hundreds(user)).saturating_mul(100),
        wakeups: None,
        idle_wakeups: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_webview_processes_under_the_app_count_and_a_loop_ends() {
        let mut children: HashMap<u32, Vec<(u32, bool)>> = HashMap::new();
        children.insert(1, vec![(2, true), (3, false)]);
        children.insert(2, vec![(4, true), (1, true)]);
        children.insert(3, vec![(5, true)]);
        children.insert(9, vec![(10, true)]);
        let mut found = descendants(&children, 1);
        found.sort();
        assert_eq!(found, [2, 4, 5], "a grandchild under a CLI counts too; another tree does not; the root is not its own child");
    }

    #[test]
    fn this_process_reads_its_own_memory_and_cpu_time() {
        let now = sample();
        assert!(now.host.rss_bytes > 1_000_000, "{now:?}");
        assert_eq!(now.host.wakeups, None);
        assert_eq!(now.web_processes, 0);
    }
}
