#![cfg(target_os = "macos")]

use mighty_platform_macos::is_valid_editor_uri;

#[test]
fn editor_uri_rejects_non_ssh_remote_providers_and_injections() {
    // Valid Remote-SSH URIs emitted by Target::vscode_authority + editor::remote_uri
    assert!(is_valid_editor_uri("vscode://vscode-remote/ssh-remote+dev@example.com/home/dev/app"));
    assert!(is_valid_editor_uri("cursor://vscode-remote/ssh-remote+7b22686f73744e616d65223a22626f78227d/srv/app:12:1"));
    assert!(is_valid_editor_uri("vscode://vscode-remote/ssh-remote+box/"));

    // Non-SSH remote providers must be rejected
    assert!(!is_valid_editor_uri("vscode://vscode-remote/dev-container+7b22/workspace"));
    assert!(!is_valid_editor_uri("vscode://vscode-remote/tunnel+attacker/workspace"));
    assert!(!is_valid_editor_uri("vscode://vscode-remote/wsl+Ubuntu/home/user"));
    assert!(!is_valid_editor_uri("cursor://vscode-remote/attached-container+abc/app"));

    // Query, fragment, backslash, and quote injections must be rejected
    assert!(!is_valid_editor_uri("vscode://vscode-remote/ssh-remote+box/app?windowId=_blank"));
    assert!(!is_valid_editor_uri("vscode://vscode-remote/ssh-remote+box/app#frag"));
    assert!(!is_valid_editor_uri("vscode://vscode-remote/ssh-remote+box/app\\evil"));
    assert!(!is_valid_editor_uri("vscode://vscode-remote/ssh-remote+box/app\"--arg"));
    assert!(!is_valid_editor_uri("vscode://vscode-remote/ssh-remote+box/app'evil"));

    // Empty authority, missing path slash, or leading dash (SSH option injection) must be rejected
    assert!(!is_valid_editor_uri("vscode://vscode-remote/ssh-remote+"));
    assert!(!is_valid_editor_uri("vscode://vscode-remote/ssh-remote+box"));
    assert!(!is_valid_editor_uri("vscode://vscode-remote/ssh-remote+/app"));
    assert!(!is_valid_editor_uri("vscode://vscode-remote/ssh-remote+-oProxyCommand=id/app"));
}
