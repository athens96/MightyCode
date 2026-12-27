//! MC-544: a retention pass over a real profile: what goes, what stays, and that nothing outside the data folder is touched.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use mighty_core::model::{AgentImageRef, LogEntry};
use serde_json::{Value, json};

use super::*;
use crate::test_host::{World, host_test, write};

const MINUTE: Duration = Duration::from_secs(60);
const DAY: Duration = Duration::from_secs(24 * 3600);

/// `file` written, as last changed `age` ago.
fn aged(file: &Path, text: &str, age: Duration) -> PathBuf {
    write(file, text);
    let then = SystemTime::now().checked_sub(age).expect("a time in the past");
    std::fs::File::options().write(true).open(file).expect("the file").set_modified(then).expect("an older file");
    file.to_path_buf()
}

/// One pass with `policy`, off the async threads as the app runs it.
async fn pass(world: &World, policy: RetentionPolicy) -> GcReport {
    let host = world.host.clone();
    tauri::async_runtime::spawn_blocking(move || run_gc_pass(&host, &policy)).await.expect("the pass ends")
}

/// An entry that shows the cached image `hash`.
fn with_image(id: &str, hash: &str) -> LogEntry {
    let mut entry = LogEntry::new(id.into(), "image", "look".into(), "2026-01-01T00:00:00Z".into(), None);
    let image = AgentImageRef {
        hash: Some(hash.into()),
        media_type: Some("image/png".into()),
        width: 1,
        height: 1,
        bytes: 1,
        source: None,
        path: None,
    };
    entry.images = Some(vec![Some(image)]);
    entry
}

fn gone(files: &[PathBuf]) {
    for file in files {
        assert!(!file.exists(), "{} stays", file.display());
    }
}

fn kept(files: &[PathBuf]) {
    for file in files {
        assert!(file.exists(), "{} is gone", file.display());
    }
}

host_test!(a_pass_removes_only_what_is_past_its_keeping, |world| {
    let data = world.host.data_dir.clone();
    let text = "{}";
    let remove = [
        aged(&data.join("half-written.tmp"), text, 11 * MINUTE),
        aged(&data.join("sessions").join("half-written.tmp"), text, 11 * MINUTE),
        aged(&data.join("workspace-state.json.unreadable-1"), text, 60 * DAY),
        aged(&data.join("mobile-remote").join("uploads").join("left.part"), text, 16 * MINUTE),
    ];
    let unused = aged(&data.join("snapshots").join("0ld").join("used"), text, 15 * DAY);
    let keep = [
        aged(&data.join("being-written.tmp"), text, MINUTE),
        // The person's own data and the one copy from before the split, whatever their age.
        aged(&data.join("saved-prompts.json"), text, 900 * DAY),
        aged(&data.join("sessions").join("closed-pane.json"), text, 900 * DAY),
        aged(&data.join("workspace-state.json.before-session-files-1"), text, 900 * DAY),
        aged(&data.join("something-else.json"), text, 900 * DAY),
        // Unreadable state moved aside: the newest three, and all of the last 30 days.
        aged(&data.join("workspace-state.json.unreadable-2"), text, 50 * DAY),
        aged(&data.join("workspace-state.json.unreadable-3"), text, 40 * DAY),
        aged(&data.join("workspace-state.json.unreadable-4"), text, 35 * DAY),
        aged(&data.join("workspace-state.json.unreadable-5"), text, 5 * DAY),
        aged(&data.join("mobile-remote").join("uploads").join("coming.part"), text, MINUTE),
        aged(&data.join("snapshots").join("used-lately").join("used"), text, DAY),
    ];
    let report = pass(&world, RetentionPolicy::default()).await;
    gone(&remove);
    kept(&keep);
    // The snapshots' own sweep at the start may take the store first, so the pass does not always count it.
    crate::test_host::until("the unused store gone", || !unused.exists()).await;
    assert_eq!((report.temp_files_removed, report.quarantine_removed, report.upload_parts_removed), (2, 1, 1));
    let status = world.page.call("memoryPolicyStatus", Value::Null).await.unwrap();
    assert_eq!(status["lastReport"], serde_json::to_value(&report).unwrap());
});

host_test!(an_image_a_pane_still_shows_is_kept, |world| {
    let images = world.host.data_dir.join("image-cache");
    let old = |hash: &str| aged(&images.join(format!("{hash}.png")), "image", 60 * DAY);
    let (shown, saved, unused) = ("a".repeat(64), "b".repeat(64), "c".repeat(64));
    let (in_memory, on_disk, nobodys) = (old(&shown), old(&saved), old(&unused));
    let recent = aged(&images.join(format!("{}.png", "d".repeat(64))), "image", DAY);

    // One pane in a workspace nobody looks at (this pass leaves its body on disk alone), one in the active workspace.
    for (folder, id, hash) in [("other", "cold", &saved), ("repo", "open", &shown)] {
        let workspace = world.workspace(&world.repository(folder).await);
        let mut pane = world.pane(&workspace, id);
        pane.logs = Some(vec![with_image("one", hash)]);
        world.add_pane(pane);
    }
    // Once saved, the open pane's file goes: only the pane in memory says its image is in use.
    let own = world.host.data_dir.join("sessions").join("open.json");
    crate::test_host::until("the pane is saved", || std::fs::read_to_string(&own).is_ok_and(|text| text.contains(&shown))).await;
    std::fs::remove_file(&own).unwrap();
    let report = pass(&world, RetentionPolicy { idle_body_ttl_secs: 0, max_hot_inactive_panes: 0, ..RetentionPolicy::default() }).await;
    assert_eq!((report.evicted_panes, world.session("cold").unwrap().body_on_disk), (1, true));
    kept(&[in_memory, on_disk, recent]);
    gone(&[nobodys]);
});

host_test!(an_open_panes_snapshots_are_kept_and_the_closed_ones_go_first, |world| {
    let (open, closed) = (world.repository("open").await, world.repository("closed").await);
    let workspace = world.workspace(&open);
    world.add_pane(world.pane(&workspace, "open"));
    let names = crate::runs::SNAPSHOTS.get().unwrap();
    let store = async |repo: &Path| {
        let name = names.store_names(&[repo.to_path_buf()]).await.into_iter().next().expect("the repository's store");
        world.host.data_dir.join("snapshots").join(name)
    };
    let (live, dead) = (store(&open).await, store(&closed).await);
    for folder in [&live, &dead] {
        aged(&folder.join("objects").join("pack"), &"x".repeat(4000), DAY);
        aged(&folder.join("used"), "", DAY);
    }
    // The profile's own cap is 256 MB a repository; a smaller one meets the same rule.
    pass(&world, RetentionPolicy { snapshot_max_repo_bytes: 1000, snapshot_max_total_bytes: 1000, ..RetentionPolicy::default() }).await;
    kept(&[live]);
    gone(&[dead]);
});

host_test!(the_archive_of_an_open_pane_is_kept, |world| {
    let workspace = world.workspace(&world.repository("repo").await);
    world.add_pane(world.pane(&workspace, "open"));
    let dir = world.host.data_dir.clone();
    for pane in ["open", "closed"] {
        let entry = LogEntry::new("older".into(), "tool", "said long ago".into(), "2026-01-01T00:00:00Z".into(), None);
        crate::log_window::archive::append(&world.host, pane.into(), "next".into(), entry);
    }
    let archived = |pane: &str| {
        rusqlite::Connection::open_with_flags(dir.join("older-log.sqlite"), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .and_then(|db| db.query_row("SELECT count(*) FROM blocks WHERE pane=?1", [pane], |row| row.get::<_, i64>(0)))
            .unwrap_or_default()
    };
    crate::test_host::until("both archived", || archived("open") == 1 && archived("closed") == 1).await;
    pass(&world, RetentionPolicy::default()).await;
    assert_eq!((archived("open"), archived("closed")), (1, 0));
});

host_test!(a_file_a_phone_is_sending_is_not_swept_under_it, |world| {
    let workspace = world.workspace(&world.repository("repo").await);
    world.add_pane(world.pane(&workspace, "open"));
    let sent = json!({ "name": "photo.png", "size": 10 });
    let begun = crate::phone::route(&world.host, "POST", "/m1/sessions/open/uploads", Some(sent)).await;
    assert_eq!(begun.status, 201);
    let left = aged(&world.host.data_dir.join("mobile-remote").join("uploads").join("left.part"), "x", DAY);
    pass(&world, RetentionPolicy::default()).await;
    kept(std::slice::from_ref(&left));
    crate::phone::router(&world.host).reset_uploads();
    pass(&world, RetentionPolicy::default()).await;
    gone(&[left]);
});

#[cfg(unix)]
host_test!(a_link_out_of_the_data_folder_is_not_followed, |world| {
    let data = world.host.data_dir.clone();
    let outside = world.root.join("home").join("documents");
    let old = 900 * DAY;
    let theirs = [
        aged(&outside.join("letter.tmp"), "mine", old),
        aged(&outside.join("letter.unreadable-1"), "mine", old),
        aged(&outside.join("letter.part"), "mine", old),
        aged(&outside.join("used"), "mine", old),
        aged(&outside.join("photo.png"), "mine", old),
    ];
    std::fs::create_dir_all(data.join("snapshots")).unwrap();
    std::fs::create_dir_all(data.join("mobile-remote")).unwrap();
    for name in ["image-cache", "work-map", "remote-cache", "sessions", "mobile-remote/uploads", "snapshots/linked"] {
        let link = data.join(name);
        // An empty folder of the profile's own; it goes only when it is empty.
        let _ = std::fs::remove_dir(&link);
        std::os::unix::fs::symlink(&outside, link).unwrap();
    }
    std::os::unix::fs::symlink(outside.join("letter.tmp"), data.join("linked.tmp")).unwrap();
    pass(&world, RetentionPolicy { quarantine_max_files: 0, ..RetentionPolicy::default() }).await;
    kept(&theirs);
});

host_test!(a_host_that_does_not_write_or_is_closing_deletes_nothing, |world| {
    let left = aged(&world.host.data_dir.join("half-written.tmp"), "x", DAY);
    let reader = Host::new(
        world.host.app.clone(),
        world.host.data_dir.clone(),
        world.platform.processes.clone(),
        mighty_core::store::Store::new(world.host.data_dir.clone(), None, false),
        mighty_core::locale::Locale::new("en"),
        "0.0.0-test".into(),
        None,
        crate::logfile::LogFile::new(world.root.join("reader-logs")),
        None,
        Registry::default(),
    );
    assert!(!reader.writes());
    tauri::async_runtime::spawn_blocking(move || run_gc_pass(&reader, &RetentionPolicy::default())).await.unwrap();
    kept(std::slice::from_ref(&left));

    world.host.begin_closing();
    pass(&world, RetentionPolicy::default()).await;
    kept(&[left]);
});
