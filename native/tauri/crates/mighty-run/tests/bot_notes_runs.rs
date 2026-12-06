//! MC-140: a bot's new conversation is told the notes it kept, after the request and before its instructions; the transcript keeps
//! the request as sent, a slash command goes as typed, and a pane that is no bot is told nothing. MC-186: a bot's new conversation is
//! told the skill list of its workspace's folder, and any pane's `@skill:<slug>` gets the skill's body after the request.

mod common;

use std::path::Path;
use std::sync::Arc;

use mighty_core::model::{AppSnapshot, PaneBot, RunSession, Workspace};
use mighty_run::bot::{BotMemory, NOTES_START, SKILL_NOTE_START, SKILLS_START, SkillSource, USER_NOTES_START};
use mighty_run::model::StartRunRequest;
use mighty_run::service::{RunService, RunServiceOptions};

/// MC-186: skills only for the workspace's folder.
struct FolderSkills(String);

impl SkillSource for FolderSkills {
    fn list(&self, folder: Option<&str>) -> Option<String> {
        (folder == Some(self.0.as_str())).then(|| "- release: Write the notes. (Release)".to_string())
    }
    fn body(&self, folder: Option<&str>, slug: &str) -> Option<(String, String)> {
        (folder == Some(self.0.as_str()) && slug == "release").then(|| ("Release".to_string(), "1. Read git log.".to_string()))
    }
}

fn prompt(record: &Path) -> String {
    std::fs::read_to_string(format!("{}.prompt", record.display())).unwrap_or_default()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bots_new_conversation_is_told_its_notes() {
    common::korean();
    let directory = common::temp("bot-notes-runs");
    let folder = directory.join("workspace");
    std::fs::create_dir_all(&folder).unwrap();
    let record = directory.join("fake");
    let catalog = common::fake_catalog(&["--fake-cli", "codex", &record.to_string_lossy()]);
    let skills_folder = folder.to_string_lossy().into_owned();
    let (service, _events) = RunService::new(
        AppSnapshot::default(),
        catalog,
        RunServiceOptions {
            plugin_directory: String::new(),
            permission_card: true,
            remote: None,
            configure: Some(Box::new(move |options| {
                options.bot_skills = Some(Arc::new(FolderSkills(skills_folder)));
                options.bot_notes = Some(Arc::new(|pane| BotMemory {
                    notes: Some(format!("- a note of {pane}")),
                    user: Some("I read Korean".into()),
                    skills: None,
                }));
            })),
            admitting: None,
            binding: None,
            delegation: None,
        },
    );
    let workspace = Workspace { path: Some(folder.to_string_lossy().into_owned()), ..Workspace::default() };
    let pane = |id: &str, bot: Option<PaneBot>| {
        Arc::new(RunSession {
            id: Some(id.into()),
            workspace_id: workspace.id.clone(),
            provider: Some("codex".into()),
            bot,
            ..RunSession::default()
        })
    };
    let bot = PaneBot { handle: "reviewer".into(), instructions: Some("Review diffs.".into()), ..PaneBot::default() };
    service
        .update(|s| AppSnapshot {
            workspaces: Some(vec![workspace.clone()]),
            sessions: Some(vec![pane("bot", Some(bot.clone())), pane("plain", None)]),
            active_workspace_id: workspace.id.clone(),
            ..s.clone()
        })
        .unwrap();
    let workspace_id = workspace.id.clone().unwrap();
    for (id, input) in [("bot", "look at PR 12"), ("plain", "fix it @skill:release")] {
        service.start(StartRunRequest::new(id, &workspace_id, "claude", input).with_provider("codex")).await.unwrap();
        let ended = || {
            !service.is_session_running(id) && service.snapshot().session(id).and_then(|s| s.status.clone()).as_deref() != Some("running")
        };
        common::until(ended, 30000, "the run ends").await;
        let sent = prompt(&record);
        if id == "bot" {
            assert!(sent.starts_with("look at PR 12\n\n[Mighty Code] You are the bot @reviewer"), "{sent}");
            assert!(sent.contains(&format!("{NOTES_START}\n- a note of bot\n")), "{sent}");
            assert!(sent.contains(&format!("{USER_NOTES_START}\nI read Korean\n")), "{sent}");
            assert!(sent.contains("Review diffs."), "{sent}");
            assert!(sent.contains(&format!("{SKILLS_START}\n- release: Write the notes. (Release)\n(End of skills.)")), "{sent}");
            assert!(!sent.contains("1. Read git log."), "only the list, never the body: {sent}");
        } else {
            assert!(!sent.contains("a note of") && !sent.contains("I read Korean"), "{sent}");
            assert!(!sent.contains(SKILLS_START), "no list for a pane that is no bot: {sent}");
            assert!(sent.starts_with(&format!("fix it @skill:release\n\n{SKILL_NOTE_START}release (Release;")), "{sent}");
            assert!(sent.contains("1. Read git log.\n(End of skill release.)"), "{sent}");
        }
        let asked: Vec<String> =
            service.snapshot().session(id).unwrap().logs().iter().filter(|l| l.kind() == "user").filter_map(|l| l.text.clone()).collect();
        assert_eq!(asked, vec![input.to_string()], "the transcript keeps the request as sent");
    }
    service.dispose().await;
    common::remove_when_free(&directory).await;
}
