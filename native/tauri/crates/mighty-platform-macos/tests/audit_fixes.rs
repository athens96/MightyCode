#![cfg(target_os = "macos")]

use mighty_platform_macos::is_valid_editor_uri;

#[test]
fn editor_uri_validation_allows_only_remote_ssh_uris() {
    assert!(is_valid_editor_uri("vscode://vscode-remote/ssh-remote+dev@example.com/home/dev/app"));
    assert!(is_valid_editor_uri("cursor://vscode-remote/ssh-remote+box/srv/app:12:1"));
    assert!(!is_valid_editor_uri("https://example.com"));
    assert!(!is_valid_editor_uri("file:///etc/passwd"));
    assert!(!is_valid_editor_uri("vscode://other-host/path"));
    assert!(!is_valid_editor_uri("vscode://vscode-remote/host/path with space"));
}
