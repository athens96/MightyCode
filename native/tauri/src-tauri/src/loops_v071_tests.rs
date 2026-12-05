//! v0.7.1 (MC-246): host-level verification for phone `loopResume` refusal when Loops switch is off
//! and local baseline inline-test rescanning when `#[cfg(test)]` is replaced by `#[cfg(any())]`.

use std::collections::BTreeMap;
use std::path::PathBuf;

use mighty_core::locale::Locale;
use mighty_delegation::loops::{GuardBaseline, GuardFlag, mark_counted};
use mighty_remote::phone::desk::MobileError;

use crate::loops::scan_local_counted_file;
use crate::phone_loops::{LoopAction, check_with_enabled};

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let path = std::env::temp_dir().join(format!("mighty-loop-v071-{name}-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn phone_resume_is_refused_when_loops_switch_is_off_while_pause_and_stop_remain_allowed() {
    let l = Locale::new("en");
    let visible = vec!["loop-1".to_string()];

    // Loops switch OFF: `resume` must be refused with 409 and the localized "loops off" error.
    let err = check_with_enabled(&LoopAction::Resume("loop-1".into()), false, &visible, "dev-1", &l).unwrap_err();
    match err {
        MobileError::Request { status, message, .. } => {
            assert_eq!(status, 409);
            assert_eq!(message, l.get("loop.host.error.off"));
        }
        other => panic!("expected 409 refusal, got {other:?}"),
    }

    // Loops switch OFF: `pause` and `stop` start no agent work and remain allowed.
    assert!(check_with_enabled(&LoopAction::Pause("loop-1".into()), false, &visible, "dev-1", &l).is_ok());
    assert!(check_with_enabled(&LoopAction::Stop("loop-1".into()), false, &visible, "dev-1", &l).is_ok());

    // Loops switch ON: `resume` is allowed for a modern paired device and still refused (403) for a legacy device.
    assert!(check_with_enabled(&LoopAction::Resume("loop-1".into()), true, &visible, "dev-1", &l).is_ok());
    let legacy =
        check_with_enabled(&LoopAction::Resume("loop-1".into()), true, &visible, mighty_platform::pairing::identity_file::LEGACY, &l)
            .unwrap_err();
    assert!(matches!(legacy, MobileError::Request { status: 403, .. }));
}

#[test]
fn local_counted_rescan_catches_cfg_any_replacing_cfg_test_and_rejects_symlinks() {
    let dir = TempDir::new("counted");
    let src_dir = dir.0.join("src");
    std::fs::create_dir_all(&src_dir).unwrap();
    let file = src_dir.join("lib.rs");

    let original =
        b"pub fn ok() -> bool { true }\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn stays_true() { assert!(super::ok()); }\n}\n";
    std::fs::write(&file, original).unwrap();
    let canonical = std::fs::canonicalize(&dir.0).unwrap();

    let mut baseline = GuardBaseline::default();
    baseline.files.insert("src/lib.rs".into(), mark_counted(original));

    // Agent replaces `#[cfg(test)]` with `#[cfg(any())]` to silently disable the module.
    let disabled = format!(
        "pub fn ok() -> bool {{ true }}\n{attr}\nmod tests {{\n    #[test]\n    fn stays_true() {{ assert!(super::ok()); }}\n}}\n",
        attr = concat!("#", "[cfg(any())]"),
    );
    std::fs::write(&file, disabled.as_bytes()).unwrap();

    let rescanned = scan_local_counted_file(&dir.0, &canonical, "src/lib.rs").expect("baseline inline file must still be scanned");
    assert_eq!(rescanned.skips, 1);
    assert!(!rescanned.locked);

    let mut now = BTreeMap::new();
    now.insert("src/lib.rs".into(), rescanned);
    let guard = baseline.compare(&now);
    assert!(
        guard.flags.contains(&GuardFlag::SkipAdded),
        "replacing cfg(test) with cfg(any()) must raise SkipAdded on local rescan: {guard:?}"
    );

    #[cfg(unix)]
    {
        let link = src_dir.join("escape.rs");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        assert!(
            scan_local_counted_file(&dir.0, &canonical, "src/escape.rs").is_none(),
            "symlinks must never be followed during counted rescan"
        );
    }
}

/// MC-249 review: a completed loop (루프 완료) only waits to be deleted; 계속 never takes it up again.
#[test]
fn a_completed_loop_cannot_be_resumed() {
    use mighty_delegation::loops::{LoopRecord, LoopState, LoopStop};
    let mut record = LoopRecord::draft("loop-1".into(), "pane-1", "ws-1", "goal", Vec::new());
    record.state = LoopState::Stopped;
    record.stop_reason = Some(LoopStop::Person);
    record.finished_at = Some("2026-12-05T00:00:00Z".into());
    assert!(crate::loops::resumable_end(&record), "stopped by the person: it may go on");
    record.completed_at = Some("2026-12-06T00:00:00Z".into());
    assert!(!crate::loops::resumable_end(&record), "completed: it may not");
}
