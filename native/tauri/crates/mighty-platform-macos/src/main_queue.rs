//! MC-324: work queued on the main dispatch queue (the main thread's run loop serves it in every common mode, modal panels and menu
//! tracking included), never run inline; and the app's own main thread sampled with `/usr/bin/sample` when it stops answering.

use std::ffi::c_void;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

#[link(name = "System", kind = "dylib")]
unsafe extern "C" {
    static _dispatch_main_q: u8;
    fn dispatch_async_f(queue: *const c_void, context: *mut c_void, work: unsafe extern "C" fn(*mut c_void));
    fn dispatch_after_f(when: u64, queue: *const c_void, context: *mut c_void, work: unsafe extern "C" fn(*mut c_void));
    fn dispatch_time(when: u64, delta: i64) -> u64;
}

/// `DISPATCH_TIME_NOW`.
const NOW: u64 = 0;

type Work = Box<dyn FnOnce() + Send>;

unsafe extern "C" fn run_boxed(context: *mut c_void) {
    // SAFETY: the box `post` or `post_after` leaked for this one call.
    let work = unsafe { Box::from_raw(context as *mut Work) };
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work));
}

fn main_queue() -> *const c_void {
    (&raw const _dispatch_main_q).cast()
}

/// Queues `f` on the main thread, after everything queued there before it, even when called from the main thread (never inline).
pub fn post(f: impl FnOnce() + Send + 'static) {
    let work: Box<Work> = Box::new(Box::new(f));
    // SAFETY: the main dispatch queue and a context `run_boxed` takes back once.
    unsafe { dispatch_async_f(main_queue(), Box::into_raw(work).cast(), run_boxed) };
}

/// Queues `f` on the main thread once `delay` has passed (the main thread serves everything else meanwhile).
pub fn post_after(delay: Duration, f: impl FnOnce() + Send + 'static) {
    let work: Box<Work> = Box::new(Box::new(f));
    let nanos = i64::try_from(delay.as_nanos()).unwrap_or(i64::MAX);
    // SAFETY: as `post`; `dispatch_time` has no preconditions.
    unsafe { dispatch_after_f(dispatch_time(NOW, nanos), main_queue(), Box::into_raw(work).cast(), run_boxed) };
}

/// Starts `/usr/bin/sample` on this process for `seconds`, writing its report to `file` (no shell; its own output goes nowhere).
pub fn sample_self(seconds: u32, file: &Path) -> std::io::Result<Child> {
    #[allow(
        clippy::disallowed_methods,
        reason = "macOS std::process::Command sets FD_CLOEXEC (the handle inheritance the rule guards against is Windows'); the system's \
                  sampler, started and waited for on the hang watch's own thread, with no async runtime in the way"
    )]
    let mut command = Command::new("/usr/bin/sample");
    command
        .arg(std::process::id().to_string())
        .arg(seconds.to_string())
        .arg("-mayDie")
        .arg("-file")
        .arg(file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sampler writes a report of this process (the app's own call, run against the test binary).
    #[test]
    fn the_sampler_writes_a_report_of_this_process() {
        let file = std::env::temp_dir().join(format!("mighty-sample-test-{}.txt", std::process::id()));
        let status = sample_self(1, &file).expect("sample starts").wait().expect("sample ends");
        let report = std::fs::read_to_string(&file).unwrap_or_default();
        let _ = std::fs::remove_file(&file);
        assert!(status.success(), "sample exited with {status}");
        let head: String = report.chars().take(400).collect();
        assert!(report.contains(&format!("[{}]", std::process::id())), "the report names this process: {head}");
    }
}
