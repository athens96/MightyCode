//! Regression tests for audit fixes in mighty-files.

#[cfg(unix)]
#[test]
fn revert_and_edit_follow_a_link_inside_the_workspace_and_refuse_one_that_leaves_it() {
    use std::os::unix::fs::symlink;

    use mighty_files::edit::{DiskStatus, SaveRefusal, check_disk, save};
    use mighty_files::revert::regular_file;

    let dir = std::env::temp_dir().join(format!("mighty-files-symlink-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let target = dir.join("important.txt");
    std::fs::write(&target, "original").unwrap();
    let link = dir.join("link.txt");
    symlink(&target, &link).unwrap();

    let root = dir.to_string_lossy().into_owned();
    assert!(regular_file("important.txt", &root).is_some());
    assert_eq!(regular_file("link.txt", &root), regular_file("important.txt", &root));
    assert_ne!(check_disk(&dir, "link.txt", "any"), DiskStatus::Missing);
    assert!(save(&dir, "link.txt", "edited", None, true).is_ok());
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "edited");
    assert!(link.is_symlink(), "the link stays one");

    let outside = dir.with_extension("outside.txt");
    std::fs::write(&outside, "original").unwrap();
    symlink(&outside, dir.join("leaves.txt")).unwrap();
    assert!(regular_file("leaves.txt", &root).is_none());
    assert_eq!(check_disk(&dir, "leaves.txt", "any"), DiskStatus::Missing);
    assert_eq!(save(&dir, "leaves.txt", "tampered", None, true), Err(SaveRefusal::Missing));
    assert_eq!(std::fs::read_to_string(&outside).unwrap(), "original");

    let _ = std::fs::remove_file(&outside);
    let _ = std::fs::remove_dir_all(&dir);
}
