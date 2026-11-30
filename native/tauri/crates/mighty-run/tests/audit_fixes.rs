use std::sync::Arc;

use mighty_core::model::{AppSnapshot, PhaseModelsSnapshot, RunSession, SshWorkspaceRef, Workspace};
use mighty_run::checkpoints;
use mighty_run::model::{ModelCatalog, ModelOption};
use mighty_run::phase_models;
use mighty_run::phase_routing::Phase;
use mighty_run::providers;

fn empty_phase_models() -> PhaseModelsSnapshot {
    PhaseModelsSnapshot {
        claude_main: None,
        claude_opus_alias: None,
        claude_sonnet_alias: None,
        claude_haiku_alias: None,
        claude_subagent_default: None,
        codex_review_model: None,
        codex_subagent_default: None,
        codex_plan_mode_reasoning_effort: None,
        claude_main_effort: None,
        codex_main_effort: None,
        codex_subagent_effort: None,
    }
}

#[test]
fn checkpoints_folder_of_returns_none_for_ssh_workspaces_even_with_working_folder() {
    let ws = Workspace {
        id: Some("ws-ssh".into()),
        name: Some("ssh".into()),
        path: Some("/tmp".into()),
        ssh: Some(SshWorkspaceRef { machine: "m1".into(), dir: "/tmp".into(), host: "dev.example".into() }),
        ..Workspace::default()
    };
    let pane = RunSession {
        id: Some("pane-ssh".into()),
        workspace_id: Some("ws-ssh".into()),
        working_folder: Some("/tmp".into()),
        ..RunSession::default()
    };
    let snapshot = AppSnapshot { workspaces: Some(vec![ws]), sessions: Some(vec![Arc::new(pane)]), ..AppSnapshot::default() };
    assert_eq!(checkpoints::folder_of(&snapshot, "pane-ssh"), None);
}

#[test]
fn codex_ultra_effort_supported_in_registered_models_and_phase_settings() {
    let reg = phase_models::registration_for("codex", "gpt-5.4-codex", &[], true, &["high", "ultra"]).unwrap();
    let catalog = ModelCatalog::new("codex", vec![], "");
    let efforts = providers::efforts("codex", "gpt-5.4-codex", &catalog, Some(&[reg]));
    assert!(efforts.iter().any(|e| e == "ultra"));

    assert!(phase_models::registration_for("claude", "claude-custom", &[], true, &["ultra"]).is_err());

    let updated = phase_models::set_effort(&empty_phase_models(), "codex", Phase::Execution, "ultra").unwrap();
    assert_eq!(updated.codex_main_effort.as_deref(), Some("ultra"));
    assert!(phase_models::set_effort(&empty_phase_models(), "claude", Phase::Execution, "ultra").is_err());

    let mut opt = ModelOption::new("gpt-5.4", "GPT 5.4", "");
    opt.supports_effort = Some(true);
    opt.supported_effort_levels = Some(vec!["medium".into(), "high".into(), "ultra".into()]);
    let advertised = ModelCatalog::new("codex", vec![opt], "");
    let picker = phase_models::efforts("codex", &advertised, "default");
    assert!(picker.iter().any(|e| e == "ultra"));
}

#[test]
fn plan_mode_apply_retains_todos_for_antigravity_opencode_and_hermes() {
    use mighty_core::model::{TodoItem, TodoProgress};
    use mighty_run::{RunEvent, plan_mode};

    for provider in ["gemini", "opencode", "hermes"] {
        let session = RunSession {
            id: Some(format!("pane-{provider}")),
            kind: Some("claude".into()),
            provider: Some(provider.into()),
            ..RunSession::default()
        };
        let todos = TodoProgress {
            run_id: Some("run-1".into()),
            items: Some(vec![TodoItem {
                id: Some("t1".into()),
                content: Some("Verify audit".into()),
                active_form: None,
                status: Some("in_progress".into()),
            }]),
        };
        let mut event = RunEvent::new(&format!("pane-{provider}"), "todos");
        event.todos = Some(todos);

        let updated = plan_mode::apply(session, &event);
        assert!(
            updated.todo_progress.is_some(),
            "plan_mode::apply must preserve todo_progress for {provider}"
        );
        assert_eq!(updated.todo_progress.unwrap().items.unwrap().len(), 1);
    }
}

#[test]
fn antigravity_lease_rollback_clears_newly_created_markers_on_save_failure() {
    use std::path::Path;
    use mighty_run::antigravity::leases::AntigravityRuleLeases;
    use mighty_run::antigravity::permissions::AllowGrant;

    fn failing_replace(_from: &Path, _to: &Path) -> std::io::Result<()> {
        Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "injected save failure"))
    }

    let dir = std::env::temp_dir().join(format!("mighty-agy-lease-rollback-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let settings = dir.join("settings.json");
    let ledger = dir.join("leases.json");
    // Start with empty JSON object so apply() records `created: ["permissions", "allow"]`, then save() fails.
    std::fs::write(&settings, "{}").unwrap();

    let probe: Arc<dyn mighty_platform::PathProbe> = Arc::new(mighty_platform::unsupported::Unsupported);
    let leases = AntigravityRuleLeases::with_ports(&settings, Some(&ledger), None, None, failing_replace, probe);
    let grant = AllowGrant { request_id: "r1".into(), rules: vec!["Bash(git status)".into()], temporary: true };

    let result = leases.apply(&grant);
    assert!(result.is_err(), "injected replace failure must fail apply()");

    // Suppose agy subsequently creates its own `{"permissions":{"allow":[]}}`.
    std::fs::write(&settings, r#"{"permissions":{"allow":[]}}"#).unwrap();

    // Ledger must NOT retain orphaned `created: ["permissions", "allow"]` markers that would strip agy's own sections!
    let cleaner = AntigravityRuleLeases::new(&settings, Some(&ledger), None, None);
    let _ = cleaner.remove_leftovers_checked();
    assert_eq!(
        std::fs::read_to_string(&settings).unwrap(),
        r#"{"permissions":{"allow":[]}}"#,
        "rollback must clear newly recorded created markers so cleanup never strips agy's own permissions/allow"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn phase_section_codex_registration_form_includes_ultra_effort() {
    use mighty_run::phase_section::{self, PhaseModelTools};

    let config = empty_phase_models();
    let tools = PhaseModelTools::default();
    let form = phase_section::form(
        &config,
        &tools,
        &|provider| ModelCatalog::new(provider, vec![], ""),
        &|_| vec![],
    );
    let codex_form = form.providers.iter().find(|p| p.provider == "codex").expect("codex provider form");
    assert!(
        codex_form.effort_levels.iter().any(|e| e == "ultra"),
        "Codex model registration UI must include ultra effort level"
    );
    let claude_form = form.providers.iter().find(|p| p.provider == "claude").expect("claude provider form");
    assert!(!claude_form.effort_levels.iter().any(|e| e == "ultra"));
}
