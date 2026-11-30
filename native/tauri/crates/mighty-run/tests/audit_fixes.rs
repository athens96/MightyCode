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
