use mighty_core::workspace_files::resolve_no_final_symlink;

#[cfg(unix)]
#[test]
fn resolve_no_final_symlink_refuses_traversal_bouncing_through_external_symlink() {
    let base = std::env::temp_dir().join(format!("mighty-core-sec-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let root = base.join("workspace");
    let sub = root.join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    let secret = root.join("secret.txt");
    std::fs::write(&secret, "ok").unwrap();

    // Create a symlink outside the workspace that points back into the workspace root.
    let external_bounce = base.join("bounce");
    std::os::unix::fs::symlink(&root, &external_bounce).unwrap();

    // Traversing out via `..` and bouncing back through an external symlink must be refused.
    assert_eq!(
        resolve_no_final_symlink("../bounce/secret.txt", &root),
        None,
        "traversal escaping root via '..' must be refused before dereferencing external symlinks"
    );

    // Normal in-root traversal that stays inside `root` continues to resolve.
    assert!(resolve_no_final_symlink("sub/../secret.txt", &root).is_some());

    let _ = std::fs::remove_dir_all(&base);
}
