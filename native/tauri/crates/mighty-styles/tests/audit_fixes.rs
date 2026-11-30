//! Regression tests for audit fixes in mighty-styles.

#[cfg(unix)]
use std::path::Path;
use std::time::{Duration, Instant};

use mighty_styles::watcher::StyleChangeWatcher;
#[cfg(unix)]
use mighty_styles::watcher::touches;

#[test]
fn style_change_watcher_drop_returns_promptly_for_missing_directory() {
    let missing = std::env::temp_dir().join(format!("mighty-styles-nonexistent-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&missing);

    let watcher = StyleChangeWatcher::new(&missing, |_| {}, Some(Duration::from_secs(5)));
    let started = Instant::now();
    drop(watcher);
    assert!(
        started.elapsed() < Duration::from_millis(500),
        "StyleChangeWatcher::drop must wake immediately instead of sleeping for the 5s latency"
    );
}

#[test]
fn watcher_touches_handles_filesystem_root() {
    #[cfg(unix)]
    {
        assert!(touches(Path::new("/foo/bar"), Path::new("/")));
        assert!(touches(Path::new("/"), Path::new("/foo/bar")));
    }
}
