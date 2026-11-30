//! Regression tests for audit fixes in mighty-composer.

use std::path::Path;

#[cfg(unix)]
use mighty_composer::files::{OpenError, file_handles, open_file};
use mighty_composer::images::AgentImageCache;

#[cfg(unix)]
#[test]
fn open_file_follows_a_link_inside_the_workspace_and_refuses_one_that_leaves_it() {
    use std::os::unix::fs::symlink;

    let dir = std::env::temp_dir().join(format!("mighty-composer-symlink-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let target = dir.join("real.png");
    std::fs::write(&target, b"pngbytes").unwrap();
    let link = dir.join("alias.png");
    symlink(&target, &link).unwrap();

    let handles = file_handles();
    // Regular file opens fine.
    assert!(open_file("real.png", &dir, handles.as_ref()).is_ok());
    assert!(open_file("alias.png", &dir, handles.as_ref()).is_ok());
    let outside = dir.with_extension("outside.png");
    std::fs::write(&outside, b"pngbytes").unwrap();
    symlink(&outside, dir.join("leaves.png")).unwrap();
    assert_eq!(open_file("leaves.png", &dir, handles.as_ref()).unwrap_err(), OpenError::Missing);

    let _ = std::fs::remove_file(&outside);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn agent_image_cache_evict_preserves_newly_stored_image_for_relative_directory() {
    let cwd = std::env::current_dir().unwrap();
    let rel_name = format!("target/mighty-img-cache-rel-{}", std::process::id());
    let abs = cwd.join(&rel_name);
    let _ = std::fs::remove_dir_all(&abs);
    std::fs::create_dir_all(&abs).unwrap();

    // Tiny valid 1x1 PNG bytes (> 10 bytes cap so eviction runs).
    let png: Vec<u8> = vec![
        0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, b'I', b'H', b'D', b'R', 0x00, 0x00, 0x00, 0x01, 0x00, 0x00,
        0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53, 0xDE, 0x00, 0x00, 0x00, 0x0C, b'I', b'D', b'A', b'T', 0x08, 0xD7, 0x63,
        0xF8, 0xCF, 0xC0, 0x00, 0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xDD, 0x8D, 0xB4, 0x00, 0x00, 0x00, 0x00, b'I', b'E', b'N', b'D', 0xAE,
        0x42, 0x60, 0x82,
    ];
    let cache = AgentImageCache::new(Path::new(&rel_name), 10);
    let stored = cache.store(&png, "image/png", "test.png", None).expect("store png");
    let kept = cache.path_for(&stored).expect("path_for");
    assert!(kept.exists(), "evict must not delete the newly kept image when cache dir is relative");

    let _ = std::fs::remove_dir_all(&abs);
}
