//! Security audit regression tests for v0.7.1 computer-use command classification and policy enforcement:
//! 1. `env -S` / `env --split-string=` wrapper bypasses
//! 2. `npx -p <pkg> -c "..."` / `--call=` wrapper bypasses
//! 3. Unquoted multi-token `pwsh` / `powershell -Command ... --app <forbidden>` argument truncation
//! 4. Oversized (>128 KiB) padded command forbidden-app bypasses (with word-boundary zero-false-positive check)

use mighty_run::computer_use::{DenyReason, PolicyDecision, RunPolicyContext, evaluate_command};

fn unattended_full_access() -> RunPolicyContext {
    RunPolicyContext::unattended("fullAccess", "claude")
}

fn interactive_on_request() -> RunPolicyContext {
    RunPolicyContext::interactive("onRequest", "claude")
}

#[test]
fn env_split_string_cannot_bypass_unattended_screen_hand_or_forbidden_app_blocks() {
    let unattended = unattended_full_access();
    assert_eq!(
        evaluate_command(r#"env -S "cua-driver click Safari""#, &unattended),
        PolicyDecision::Deny(DenyReason::UnattendedScreenHand),
    );
    assert_eq!(
        evaluate_command(r#"env --split-string="cua-driver screenshot""#, &unattended),
        PolicyDecision::Deny(DenyReason::UnattendedScreenHand),
    );

    let interactive = interactive_on_request();
    assert!(matches!(
        evaluate_command(r#"env -S "cua-driver click --app 1Password""#, &interactive),
        PolicyDecision::Deny(DenyReason::ForbiddenApp(_)),
    ));

    // Benign `env -S` mentioning a tool name inside `echo` stays clean.
    assert_eq!(evaluate_command(r#"env -S "echo cua-driver""#, &unattended), PolicyDecision::NotComputerUse);
}

#[test]
fn npx_call_wrapper_cannot_bypass_screen_or_browser_hand_classification() {
    let unattended = unattended_full_access();
    assert_eq!(
        evaluate_command(r#"npx -p agent-desktop@1.4.0 -c "agent-desktop click Safari""#, &unattended),
        PolicyDecision::Deny(DenyReason::UnattendedScreenHand),
    );
    assert_eq!(
        evaluate_command(r#"npx --package=agent-desktop --call="agent-desktop click""#, &unattended),
        PolicyDecision::Deny(DenyReason::UnattendedScreenHand),
    );

    let interactive = interactive_on_request();
    assert!(matches!(
        evaluate_command(r#"npx -p agent-desktop@1.4.0 --call "agent-desktop click --app Bitwarden""#, &interactive),
        PolicyDecision::Deny(DenyReason::ForbiddenApp(_)),
    ));
}

#[test]
fn unquoted_powershell_command_retains_trailing_args_for_forbidden_app_checks() {
    let interactive = interactive_on_request();
    assert!(matches!(
        evaluate_command(r#"pwsh -Command cua-driver click --app 1Password"#, &interactive),
        PolicyDecision::Deny(DenyReason::ForbiddenApp(_)),
    ));
    assert!(matches!(
        evaluate_command(r#"powershell -NoProfile -Command cua-driver type --app "Keychain Access" secret"#, &interactive),
        PolicyDecision::Deny(DenyReason::ForbiddenApp(_)),
    ));
}

#[test]
fn oversized_padded_commands_still_enforce_forbidden_app_denials_without_false_positives() {
    let interactive = interactive_on_request();
    let padding = format!("# {}\n", "x".repeat(140_000));

    let padded_forbidden = format!("{padding}cua-driver click --app 1Password");
    assert!(
        matches!(evaluate_command(&padded_forbidden, &interactive), PolicyDecision::Deny(DenyReason::ForbiddenApp(_))),
        "padding past 128 KiB must never bypass forbidden-app blocking"
    );

    let padded_cmd_target = format!("{padding}cua-driver type --app cmd whoami");
    assert!(
        matches!(evaluate_command(&padded_cmd_target, &interactive), PolicyDecision::Deny(DenyReason::ForbiddenApp(_))),
        "word-bounded short stem `cmd` must still be blocked in oversized commands"
    );

    // Benign flag `--command` contains `cmd` only if non-word-bounded; word boundary prevents false positive.
    let padded_benign = format!("{padding}cua-driver click --command Safari");
    assert!(
        matches!(evaluate_command(&padded_benign, &interactive), PolicyDecision::AllowWithApproval(_)),
        "benign oversized command on Safari should prompt interactively rather than falsely denying as ForbiddenApp"
    );
}

/// Command lines bash runs as `cua-driver click --app Terminal` (each checked with a stub `cua-driver` on PATH) must be classified like
/// the plain form: denied unattended, denied for the forbidden app interactively.
#[test]
fn shell_forms_bash_runs_as_cua_driver_are_classified_like_the_plain_command() {
    let unattended = unattended_full_access();
    let interactive = interactive_on_request();
    for cmd in [
        "cua-driver click --app Terminal",
        "$(echo cua-driver) click --app Terminal",
        "\"$(echo cua-driver)\" click --app Terminal",
        "`echo cua-driver` click --app Terminal",
        "cua-\\\ndriver click --app Terminal",
        "cua-\\\r\ndriver click --app Terminal",
        "\"cua-\\\ndriver\" click --app Terminal",
        "exec -a x cua-driver click --app Terminal",
        "sudo -a type cua-driver click --app Terminal",
        "$'\\143ua-driver' click --app Terminal",
        "$'\\x63ua-driver' click --app Terminal",
        "$'\\x63\\165a-driver' click --app Terminal",
        "$'\\u0063ua-driver' click --app Terminal",
        "$'\\U00000063ua-driver' click --app Terminal",
        "echo $'\\'' ; cua-driver click --app Terminal",
        "d=cua-driver; $d click --app Terminal",
        "d=cua-driver; ${d} click --app Terminal",
        "d=cua-driver; \"$d\" click --app Terminal",
        "d=cua-driver; sudo $d click --app Terminal",
    ] {
        assert_eq!(
            evaluate_command(cmd, &unattended),
            PolicyDecision::Deny(DenyReason::UnattendedScreenHand),
            "unattended must deny {cmd:?}"
        );
        assert_eq!(
            evaluate_command(cmd, &interactive),
            PolicyDecision::Deny(DenyReason::ForbiddenApp("Terminal".into())),
            "interactive must deny the forbidden app in {cmd:?}"
        );
    }
}

#[test]
fn computed_command_words_and_quoted_mentions_stay_ordinary_commands() {
    let unattended = unattended_full_access();
    for cmd in [
        "$CC build",
        "$CC build --app Terminal",
        "echo \"$(date)\"",
        "echo $(date) && echo `whoami`",
        "git commit -m 'about cua-driver'",
        "git commit -m \"$(cat msg.txt) about cua-driver\"",
        "echo $'cua-driver click --app Terminal'",
        "echo $'\\'' ; echo cua-driver",
        "printf '%s\\n' cua-\\\ndriver",
        "exec -a cua-driver bash",
        "time -a -o out.txt cargo test",
    ] {
        assert_eq!(evaluate_command(cmd, &unattended), PolicyDecision::NotComputerUse, "must stay an ordinary command: {cmd:?}");
    }
}
