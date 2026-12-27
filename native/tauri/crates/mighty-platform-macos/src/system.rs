//! MC-363: read-only, on-demand Mac counters. No process list, device identity, shell commands or background sampler.

use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use core_foundation::array::{CFArray, CFArrayRef};
use core_foundation::base::{CFType, CFTypeRef, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use core_foundation::number::CFNumber;
use core_foundation::string::CFString;
use objc2_foundation::NSProcessInfo;

unsafe extern "C" {
    fn mach_host_self() -> libc::mach_port_t;
}

// mach_host_self returns a send right. Keep one for the process lifetime rather than acquiring a right for each reading.
// SAFETY: no arguments. Both Mach calls below report failure for an invalid port.
static HOST: LazyLock<libc::mach_port_t> = LazyLock::new(|| unsafe { mach_host_self() });

/// Unlike the awake time in NSProcessInfo, CLOCK_MONOTONIC_RAW includes time spent asleep.
pub fn uptime() -> Option<Duration> {
    let mut time = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: time is writable for the duration of the call.
    if unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC_RAW, &mut time) } != 0 {
        return None;
    }
    Some(Duration::new(time.tv_sec.try_into().ok()?, time.tv_nsec.try_into().ok()?))
}

type Ticks = [u32; libc::CPU_STATE_MAX as usize];

fn cpu_ticks() -> Option<Ticks> {
    let mut load = libc::host_cpu_load_info { cpu_ticks: [0; libc::CPU_STATE_MAX as usize] };
    let mut count = libc::HOST_CPU_LOAD_INFO_COUNT;
    // SAFETY: HOST_CPU_LOAD_INFO writes up to count integer_t values into host_cpu_load_info.
    let rc = unsafe { libc::host_statistics(*HOST, libc::HOST_CPU_LOAD_INFO, (&raw mut load).cast(), &mut count) };
    (rc == libc::KERN_SUCCESS && count == libc::HOST_CPU_LOAD_INFO_COUNT).then_some(load.cpu_ticks)
}

/// Average across all CPU cores, with no guess for the first sample, zero progress, or a counter rollover.
fn cpu_delta(before: Ticks, after: Ticks) -> Option<f64> {
    let mut total = 0_u64;
    for (a, b) in before.into_iter().zip(after) {
        total += u64::from(b.checked_sub(a)?);
    }
    let idle = libc::CPU_STATE_IDLE as usize;
    let busy = total - u64::from(after[idle] - before[idle]);
    (total > 0).then_some(100.0 * busy as f64 / total as f64)
}

#[derive(Default)]
struct CpuSample(Option<(Duration, Ticks)>);

impl CpuSample {
    fn update(&mut self, current: Option<(Duration, Ticks)>) -> Option<f64> {
        // The dashboard asks every few seconds. Discard stale history after the user leaves it or sleeps the Mac.
        let (then, before) = std::mem::replace(&mut self.0, current)?;
        let (now, after) = current?;
        if now.checked_sub(then)? > Duration::from_secs(20) {
            return None;
        }
        cpu_delta(before, after)
    }
}

pub fn cpu_percent(at: Option<Duration>) -> Option<f64> {
    static LAST: Mutex<CpuSample> = Mutex::new(CpuSample(None));
    LAST.lock().unwrap_or_else(|e| e.into_inner()).update(at.zip(cpu_ticks()))
}

/// Estimate in-use physical memory as non-purgeable anonymous pages + wired pages + the compressor's actual pages.
/// This excludes file-backed caches and does not use the pre-compression size of compressed pages.
fn used_memory(vm: &libc::vm_statistics64, page_size: u64, total: u64) -> Option<u64> {
    let pages = u64::from(vm.internal_page_count.saturating_sub(vm.purgeable_count))
        + u64::from(vm.wire_count)
        + u64::from(vm.compressor_page_count);
    pages.checked_mul(page_size).filter(|bytes| *bytes > 0 && *bytes <= total)
}

pub fn memory() -> (Option<u64>, Option<u64>) {
    let total = objc2::rc::autoreleasepool(|_| NSProcessInfo::processInfo().physicalMemory());
    if total == 0 {
        return (None, None);
    }
    // SAFETY: this is a plain C struct of integer counts. macOS may return a shorter, earlier version of the struct.
    let mut vm: libc::vm_statistics64 = unsafe { std::mem::zeroed() };
    let mut count = libc::HOST_VM_INFO64_COUNT;
    // SAFETY: vm holds count integer_t values. Only use fields reported by this kernel (through internal_page_count).
    let rc = unsafe { libc::host_statistics64(*HOST, libc::HOST_VM_INFO64, (&raw mut vm).cast(), &mut count) };
    let required = std::mem::offset_of!(libc::vm_statistics64, internal_page_count) + size_of::<libc::natural_t>();
    let used = if rc == libc::KERN_SUCCESS && count as usize * size_of::<libc::integer_t>() >= required {
        // SAFETY: sysconf takes only a numeric selector, -1 for failure.
        u64::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) }).ok().and_then(|size| used_memory(&vm, size, total))
    } else {
        None
    };
    (used, Some(total))
}

/// The data volume's free space available to this user and its capacity. Don't count potentially purgeable files as free.
pub fn disk() -> Option<(u64, u64)> {
    let mut stats = std::mem::MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: statfs writes the entire output on success. Both NUL-terminated paths are fixed local system volumes.
    for volume in [c"/System/Volumes/Data", c"/"] {
        if unsafe { libc::statfs(volume.as_ptr(), stats.as_mut_ptr()) } == 0 {
            // SAFETY: the statfs call above succeeded.
            let stats = unsafe { stats.assume_init() };
            let size = u64::from(stats.f_bsize);
            let total = stats.f_blocks.checked_mul(size)?;
            let free = stats.f_bavail.checked_mul(size)?;
            return (total > 0 && free <= total).then_some((free, total));
        }
    }
    None
}

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOPSCopyPowerSourcesInfo() -> CFTypeRef;
    fn IOPSCopyPowerSourcesList(info: CFTypeRef) -> CFArrayRef;
    fn IOPSGetPowerSourceDescription(info: CFTypeRef, source: CFTypeRef) -> CFDictionaryRef;
}

fn battery_description(source: &CFDictionary<CFString, CFType>) -> Option<(Option<f64>, Option<bool>)> {
    // IOPSKeys.h. Never report a UPS or an external accessory as the Mac's battery.
    let boolean = |key: &str| source.find(CFString::new(key))?.downcast::<CFBoolean>().map(bool::from);
    let number = |key: &str| source.find(CFString::new(key))?.downcast::<CFNumber>()?.to_f64();
    if source.find(CFString::new("Type"))?.downcast::<CFString>()? != CFString::new("InternalBattery")
        || boolean("Is Present") == Some(false)
    {
        return None;
    }
    let percent = match (number("Current Capacity"), number("Max Capacity")) {
        (Some(current), Some(max)) if max > 0.0 && (0.0..=max).contains(&current) => Some(current / max * 100.0),
        _ => None,
    };
    Some((percent, boolean("Is Charging")))
}

/// Each copied object is released on drop. The description borrows from the original power-source snapshot.
pub fn battery() -> Option<(Option<f64>, Option<bool>)> {
    // SAFETY: IOPSCopy... returns +1 objects or null. All IOPSGet... calls below use this snapshot's own sources.
    unsafe {
        let info = IOPSCopyPowerSourcesInfo();
        if info.is_null() {
            return None;
        }
        let info = CFType::wrap_under_create_rule(info);
        let list = IOPSCopyPowerSourcesList(info.as_CFTypeRef());
        if list.is_null() {
            return None;
        }
        let sources = CFArray::<CFType>::wrap_under_create_rule(list);
        sources.iter().find_map(|source| {
            let fields = IOPSGetPowerSourceDescription(info.as_CFTypeRef(), source.as_CFTypeRef());
            if fields.is_null() {
                return None;
            }
            battery_description(&CFDictionary::wrap_under_get_rule(fields))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_accounts_for_idle_and_discards_gaps_and_rollovers() {
        let mut sample = CpuSample::default();
        let reading = |time, ticks| Some((Duration::from_secs(time), ticks));
        assert_eq!(sample.update(reading(0, [10, 20, 100, 0])), None);
        assert_eq!(sample.update(reading(3, [11, 22, 106, 1])), Some(40.0));
        assert_eq!(sample.update(reading(6, [11, 22, 120, 1])), Some(0.0));
        assert_eq!(sample.update(reading(9, [11, 22, 120, 1])), None);
        assert_eq!(sample.update(reading(50, [13, 23, 122, 1])), None);
        assert_eq!(sample.update(reading(53, [13, 24, 122, 1])), Some(100.0));
        assert_eq!(sample.update(reading(56, [1, 24, 124, 1])), None);
        assert_eq!(sample.update(None), None);
        assert_eq!(sample.update(reading(59, [1, 24, 124, 2])), None);
    }

    #[test]
    fn memory_uses_nonpurgeable_pages_and_the_actual_compressor_size() {
        // SAFETY: plain integer fields, unspecified counters zero.
        let vm = libc::vm_statistics64 {
            internal_page_count: 100,
            purgeable_count: 20,
            wire_count: 8,
            compressor_page_count: 10,
            external_page_count: 300,
            total_uncompressed_pages_in_compressor: 200,
            ..unsafe { std::mem::zeroed() }
        };
        assert_eq!(used_memory(&vm, 16384, 2000000), Some(98 * 16384));
        assert_eq!(used_memory(&vm, 4096, 100), None);
        assert_eq!(used_memory(&vm, u64::MAX, u64::MAX), None);
    }

    #[test]
    fn only_the_internal_battery_counts_and_missing_data_is_unknown() {
        let source = |kind: &str, max: i32| {
            CFDictionary::from_CFType_pairs(&[
                (CFString::new("Type"), CFString::new(kind).as_CFType()),
                (CFString::new("Current Capacity"), CFNumber::from(50).as_CFType()),
                (CFString::new("Max Capacity"), CFNumber::from(max).as_CFType()),
                (CFString::new("Is Charging"), CFBoolean::from(false).as_CFType()),
            ])
        };
        assert_eq!(battery_description(&source("UPS", 100)), None);
        assert_eq!(battery_description(&source("InternalBattery", 80)), Some((Some(62.5), Some(false))));
        assert_eq!(battery_description(&source("InternalBattery", 0)), Some((None, Some(false))));
        let missing = CFDictionary::from_CFType_pairs(&[(CFString::new("Type"), CFString::new("InternalBattery").as_CFType())]);
        assert_eq!(battery_description(&missing), Some((None, None)));
    }

    #[test]
    fn system_snapshot_reads_local_counters_without_a_window() {
        assert!(cpu_ticks().is_some());
        assert!(uptime().is_some_and(|d| d > Duration::ZERO));
        let (used, total) = memory();
        assert!(used.zip(total).is_some_and(|(used, total)| used > 0 && used <= total));
        assert!(disk().is_some_and(|(free, total)| free <= total && total > 0));
        if let Some((Some(percent), _)) = battery() {
            assert!((0.0..=100.0).contains(&percent));
        } else {
            mighty_test_skip::left_out!("the battery part: this Mac has none");
        }
    }
}

#[link(name = "SystemConfiguration", kind = "framework")]
unsafe extern "C" {
    fn SCDynamicStoreCopyComputerName(store: *const std::ffi::c_void, encoding: *mut u32) -> core_foundation::string::CFStringRef;
}

/// The Mac's name as System Settings › General › Sharing shows it (MC-502). A GUI app has no `HOSTNAME`, so this is what
/// names this computer to the phone and the web account. Falls back to the network host name, `None` when both are empty.
pub fn computer_name() -> Option<String> {
    // SAFETY: a null store asks the system's own; the encoding out-pointer may be null. The result follows the Create rule.
    let raw = unsafe { SCDynamicStoreCopyComputerName(std::ptr::null(), std::ptr::null_mut()) };
    let name = if raw.is_null() {
        String::new()
    } else {
        // SAFETY: raw is a non-null CFString owned by us (Create rule).
        unsafe { CFString::wrap_under_create_rule(raw) }.to_string()
    };
    let name = if name.trim().is_empty() { host_name() } else { name };
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_string())
}

fn host_name() -> String {
    let mut buffer = [0u8; 256];
    // SAFETY: gethostname writes at most buffer.len() bytes into buffer.
    if unsafe { libc::gethostname(buffer.as_mut_ptr().cast(), buffer.len()) } != 0 {
        return String::new();
    }
    let end = buffer.iter().position(|b| *b == 0).unwrap_or(buffer.len());
    let name = String::from_utf8_lossy(&buffer[..end]);
    name.strip_suffix(".local").unwrap_or(&name).to_string()
}

#[cfg(test)]
mod computer_name_tests {
    #[test]
    fn this_mac_has_a_name() {
        let name = super::computer_name().expect("a Mac always has a computer or host name");
        assert!(!name.trim().is_empty() && !name.chars().any(char::is_control));
    }
}
