//! Regression tests for audit fixes in mighty-platform-windows (compiled and run on Windows targets).
#![cfg(windows)]

use mighty_platform_windows::console::launch_plan;

#[test]
fn console_launch_plan_preserves_resolved_exe_under_windows_terminal() {
    let argv = vec!["agy".to_string(), "login".to_string()];
    let (program, args) = launch_plan(
        &argv,
        Some(r"C:\Windows\System32\wt.exe"),
        None,
        Some(r"C:\Users\dev\AppData\Local\agy\bin\agy.exe"),
        None,
        r"C:\Windows\System32\cmd.exe",
        r"C:\Windows\System32\conhost.exe",
    )
    .expect("launch plan");
    assert_eq!(program, r"C:\Windows\System32\wt.exe");
    assert!(
        args.iter().any(|a| a == r"C:\Users\dev\AppData\Local\agy\bin\agy.exe"),
        "resolved non-batch .exe path must not be dropped under Windows Terminal"
    );
}
