//! MC-200: Claude Code's refusal to continue a Code Mode session with Code Mode off reaches the pane in the app's own words.
//!
//! The refusal is Claude Code 2.1.334's own (MC-199): one line on its error stream, then it ends with 1. It tells of `--settings`,
//! which a person cannot set in a pane.

mod common;

use mighty_run::code_mode;

/// What 2.1.334 wrote, with and without a `0` set.
const REFUSAL: &str = "Failed to resume session: This session was started in Code Mode (experimental), which is off in this run, so it \
     can't be resumed. To resume it, set CLAUDE_CODE_EXPERIMENTAL_CODE_MODE to 1 in the env block of --settings (the Agent SDK's \
     settings option).";
const REFUSAL_WITH_ZERO: &str = "Failed to resume session: This session was started in Code Mode (experimental), which is off in this \
     run, so it can't be resumed. To resume it, set CLAUDE_CODE_EXPERIMENTAL_CODE_MODE to 1 in the env block of --settings (the Agent \
     SDK's settings option). Also remove its off value from the environment or your settings.";

#[test]
fn claude_codes_refusal_is_told_apart_from_its_other_words() {
    assert!(code_mode::refused(REFUSAL));
    assert!(code_mode::refused(REFUSAL_WITH_ZERO));
    // A conversation Claude Code does not have is another matter (the pane forgets it: `resume::lost`), and so is the notice of a
    // run that merely could not have Code Mode.
    assert!(!code_mode::refused(&format!("{}bbd103dc-ad9a-4eeb-9986-e5116246a307", mighty_run::resume::MISSING_CONVERSATION)));
    assert!(!code_mode::refused(
        "Warning: Code Mode (experimental) isn't available: claude -p and Agent SDK apps get it only when \
         CLAUDE_CODE_EXPERIMENTAL_CODE_MODE is in the env block of --settings (the SDK's settings option). Starting with the ordinary tools."
    ));
    assert!(!code_mode::refused(""));
}

/// Only the refusal for Code Mode being off is put in the app's words; one for another cause keeps Claude Code's own reason.
#[test]
fn only_the_off_refusal_is_explained_as_code_mode_off() {
    assert!(code_mode::refused_for_off_value(REFUSAL));
    assert!(code_mode::refused_for_off_value(REFUSAL_WITH_ZERO));
    assert!(code_mode::refused_for_off_value(
        "Failed to resume session: This session was started in Code Mode (experimental), which isn't available because \
         CLAUDE_CODE_EXPERIMENTAL_CODE_MODE has an off value in the environment, in ~/.claude/settings.json, or in ~/.claude.json, \
         which overrides --settings, so it can't be resumed."
    ));
    let other = "Failed to resume session: This session was started in Code Mode (experimental), which isn't available because Claude \
                 Code couldn't read your organization's settings or policy (starting Claude Code again may help), so it can't be resumed.";
    assert!(code_mode::refused(other) && !code_mode::refused_for_off_value(other));
}

#[test]
fn the_apps_words_are_in_every_language() {
    let mut seen = std::collections::BTreeSet::new();
    for language in ["ko", "en", "zh", "ja"] {
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../locales").join(format!("{language}.json"));
        let words = common::json(&std::fs::read_to_string(&file).unwrap());
        let text = words["run.error.codeModeResume"].as_str().unwrap_or_else(|| panic!("{language} has no words")).to_string();
        assert!(text.contains("CLAUDE_CODE_EXPERIMENTAL_CODE_MODE=0") && text.contains("~/.claude/settings.json"), "{language}: {text}");
        assert!(text.contains("SSH"), "{language}: the session of an SSH machine is continued there");
        assert!(!text.contains("--settings"), "{language}: not Claude Code's own tell");
        assert!(seen.insert(text), "{language} has words of its own");
    }
}

/// Over a real child: a stand-in CLI (a `/bin/sh` script) refuses as Claude Code does. The pane reads why in the app's words, Claude
/// Code's own line is not shown, and what else the CLI wrote on its error stream still is.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_run_says_why_in_the_apps_words() {
    use std::os::unix::fs::PermissionsExt as _;
    use std::sync::{Arc, Mutex};

    use mighty_core::model::Workspace;
    use mighty_run::manager::ResolveWorkspace;
    use mighty_run::model::{CliCommand, RunEvent, StartRunRequest};
    use mighty_run::providers::{Finder, ProviderCatalog};
    use mighty_run::{RunManager, RunManagerOptions};

    common::korean();
    let directory = common::temp("code-mode-refusal");
    let cli = directory.join("cli");
    // As 2.1.334 in stream-json: the refusal on its error stream, and again in the `errors` of the result it writes on stdout.
    let result = directory.join("result.jsonl");
    std::fs::write(
        &result,
        format!(
            "{}\n",
            serde_json::json!({"type": "result", "subtype": "error_during_execution", "is_error": true, "errors": [REFUSAL_WITH_ZERO]})
        ),
    )
    .unwrap();
    std::fs::write(
        &cli,
        format!(
            "#!/bin/sh\ncat > /dev/null\nprintf '%s\\n' 'another line of the CLI' >&2\nprintf '%s\\n' \"{REFUSAL_WITH_ZERO}\" >&2\ncat '{}'\nexit 1\n",
            result.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o700)).unwrap();

    let command = cli.to_string_lossy().into_owned();
    let finder: Finder = Arc::new(move |_provider: String| {
        let found = CliCommand::new(command.clone(), vec![], Some("2.1.334"));
        Box::pin(async move { Some(found) })
    });
    let catalog = Arc::new(ProviderCatalog::new(common::processes(), common::environment(), Some(finder)));
    let workspace = Workspace { path: Some(directory.to_string_lossy().into_owned()), ..Workspace::default() };
    let resolved = workspace.clone();
    let resolve: ResolveWorkspace = Arc::new(move |_| {
        let workspace = resolved.clone();
        Box::pin(async move { Ok(workspace) })
    });
    let events: Arc<Mutex<Vec<RunEvent>>> = Arc::default();
    let list = events.clone();
    let emit = Arc::new(move |event: RunEvent| list.lock().unwrap().push(event));
    let manager = RunManager::new(catalog, RunManagerOptions::new(&common::plugin(&directory), resolve, emit));

    let request = StartRunRequest {
        resume_id: Some("bbd103dc-ad9a-4eeb-9986-e5116246a307".into()),
        ..StartRunRequest::new("pane", workspace.id.as_deref().unwrap(), "claude", "go on")
    };
    manager.start(request).await.unwrap();
    let ended = || events.lock().unwrap().iter().any(|event| event.kind == "status" && event.status.as_deref() == Some("error"));
    common::until(ended, 20000, "the refused run ends in an error").await;

    let logs: Vec<(String, String)> = events
        .lock()
        .unwrap()
        .iter()
        .filter_map(|event| event.entry.as_ref())
        .map(|entry| (entry.kind().to_string(), entry.text().to_string()))
        .collect();
    let words = mighty_run::strings::get("run.error.codeModeResume");
    assert!(words.starts_with("이 세션은 Claude Code의 코드 모드로"), "{words}");
    assert_eq!(logs.iter().filter(|(kind, text)| kind == "error" && *text == words).count(), 1, "{logs:?}");
    assert!(!logs.iter().any(|(_, text)| text.contains("--settings") || text.contains(code_mode::REFUSAL)), "{logs:?}");
    assert!(logs.iter().any(|(kind, text)| kind == "output" && text == "another line of the CLI"), "{logs:?}");

    manager.dispose().await;
    common::remove_when_free(&directory).await;
}
