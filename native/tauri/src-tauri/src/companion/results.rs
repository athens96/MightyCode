//! Read-only, in-memory MC-420 thumbnails. All disk access and rasterization runs off the pet's clock.
//! Cache entries are bound to one local pane, root and final answer. A late worker cannot restore a
//! picture after close, a new answer, a privacy change or a lock.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use mighty_companion::preview::{Page, Preview};
use mighty_core::{
    locale::Locale,
    model::{AppSnapshot, MessagePhase, RunSession},
    workspace_files,
};
use mighty_files::{classify::file_extension, frames, preview, reference};
use mighty_graph::result_files::{self, StdFiles};
use mighty_platform::pet::PetBitmap;
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::{files, host::Host};

use super::{CompanionApp, lock};

const LIMIT: usize = 6;
static READ: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);

#[derive(Clone, PartialEq, Eq, Hash)]
struct Origin {
    pane: String,
    workspace: String,
    root: String,
    run: String,
    digest: [u8; 32],
}

impl Origin {
    fn token(&self, path: &str) -> String {
        let mut hash = Sha256::new();
        for field in [&self.pane, &self.workspace, &self.root, &self.run] {
            hash.update(field.len().to_le_bytes());
            hash.update(field.as_bytes());
        }
        hash.update(self.digest);
        hash.update(path.as_bytes());
        format!("{:x}", hash.finalize())
    }
}

/// The reference bubble may open one tick after the original click. A new worktree or run invalidates it.
pub(crate) fn still_current(snapshot: &AppSnapshot, pane: &str, path: &str, token: &str) -> bool {
    input(snapshot, Some(pane)).is_some_and(|i| i.origin.token(path) == token)
}

pub(super) struct Input {
    origin: Origin,
    texts: Vec<String>,
}

fn answer(pane: &RunSession) -> Option<(String, Vec<String>)> {
    if let Some(run) = pane.graph_runs().iter().rev().find(|run| !run.is_notice()) {
        // Never walk backwards to a completed sibling turn when the newest has no attachments.
        if run.status() != "completed" {
            return None;
        }
        let texts = mighty_graph::view_model::result_texts(run);
        return (!texts.is_empty()).then(|| (run.id().into(), texts));
    }
    // Imported conversations can lack a graph. Stay inside this turn and skip commentary.
    if pane.status() != "completed" {
        return None;
    }
    let last = pane
        .logs()
        .iter()
        .rev()
        .take_while(|e| e.kind() != "user")
        .find(|e| e.kind() == "assistant" && matches!(e.phase, None | Some(MessagePhase::FinalAnswer)))?;
    Some((String::new(), vec![last.text().into()]))
}

pub(super) fn input(snapshot: &AppSnapshot, id: Option<&str>) -> Option<Input> {
    let pane = snapshot.session(id?)?;
    if pane.kind() != "claude" || pane.mirror.is_some() || matches!(pane.status(), "running" | "waiting" | "starting" | "queued") {
        return None;
    }
    let root = files::reference_root_in_snapshot(snapshot, &json!({"paneId":pane.id()})).filter(|p| !p.trim().is_empty())?;
    let (run, texts) = answer(pane)?;
    let mut digest = Sha256::new();
    for text in &texts {
        digest.update(text.len().to_le_bytes());
        digest.update(text.as_bytes());
    }
    let origin = Origin { pane: pane.id().into(), workspace: pane.workspace_id().into(), root, run, digest: digest.finalize().into() };
    Some(Input { origin, texts })
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct File {
    path: String,
    size: u64,
    modified: SystemTime,
    html: bool,
}

fn checked(root: &str, path: &str) -> Option<File> {
    let path = reference::resolve_exact(path, root)?.relative_path;
    let html = match file_extension(&path).as_str() {
        "html" | "htm" => true,
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg" | "bmp" | "ico" => false,
        _ => return None,
    };
    let meta = std::fs::metadata(workspace_files::resolve(&path, Path::new(root))?).ok()?;
    if !meta.is_file() || (html && meta.len() > frames::MAXIMUM_ASSET_BYTES as u64) {
        return None;
    }
    Some(File { path, html, size: meta.len(), modified: meta.modified().ok()? })
}

fn files_of(input: &Input) -> Vec<File> {
    let root = &input.origin.root;
    result_files::files_in(&input.texts, Some(root), &StdFiles { ignores_case: cfg!(windows) })
        .iter()
        .filter_map(|result| checked(root, &result.path))
        .take(LIMIT)
        .collect()
}

#[derive(Clone, Default)]
struct Batch {
    files: Vec<File>,
    picture: Option<PetBitmap>,
    index: usize,
}

impl Batch {
    fn load(input: &Input, handles: &dyn mighty_platform::FileHandles, locale: &Locale, previous: Self, index: usize) -> Self {
        let root = &input.origin.root;
        let entries = files_of(input);
        let mut picture = None;
        if let Some(file) = entries.get(index).filter(|f| !f.html) {
            if previous.files.get(previous.index) == Some(file) {
                picture = previous.picture;
            } else {
                let data = preview::load(Path::new(root), &file.path, handles, locale);
                picture = data
                    .image_bytes
                    .as_deref()
                    .and_then(|bytes| files::answer_thumbnail(bytes, file_extension(&file.path) == "svg"))
                    .and_then(|png| mighty_companion::pet::thumbnail_png(&png));
            }
        }
        Self { files: entries, picture, index }
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct Selection {
    origin: Origin,
    file: File,
}

#[derive(Default)]
pub(super) struct Cache {
    origin: Option<Origin>,
    pending: Option<Arc<usize>>,
    read_at: Option<Instant>,
    ready: Batch,
}

impl Cache {
    pub(super) fn count(&self) -> usize {
        self.ready.files.len()
    }

    pub(super) fn selected(&self, page: Page) -> Option<Selection> {
        let index = match page {
            Page::Results { index, .. } => index,
            Page::Summary => 0,
            _ => return None,
        };
        Some(Selection { origin: self.origin.clone()?, file: self.ready.files.get(index)?.clone() })
    }

    /// The pet's ordinary one-second tick takes the result. At most one worker owns the decode slot.
    fn schedule(&mut self, host: &Host, app: &Arc<CompanionApp>, input: Input, index: usize) {
        if self.pending.is_some() || (self.ready.index == index && self.read_at.is_some_and(|t| t.elapsed() < Duration::from_millis(900))) {
            return;
        }
        let Ok(files) = files::state(host) else { return };
        let Ok(permit) = READ.try_acquire() else { return };
        let ticket = Arc::new(index);
        self.pending = Some(ticket.clone());
        let previous = self.ready.clone();
        let locale = host.locale;
        let app = Arc::downgrade(app);
        tauri::async_runtime::spawn(async move {
            let batch = files::bounded(move || {
                let _permit = permit;
                Batch::load(&input, files.ports.handles.as_ref(), &locale, previous, index)
            })
            .await;
            let Some(app) = app.upgrade() else { return };
            let mut state = lock(&app.state);
            let cache = &mut state.results;
            if cache.pending.as_ref().is_some_and(|t| Arc::ptr_eq(t, &ticket)) {
                cache.ready = batch.unwrap_or_default();
                cache.pending = None;
                cache.read_at = Some(Instant::now());
            }
        });
    }

    pub(super) fn show(&mut self, host: &Host, app: &Arc<CompanionApp>, input: Option<Input>, data: &mut Preview, details: bool) {
        let locale = &host.locale;
        let Some(input) = input.filter(|_| details) else {
            *self = Self::default();
            if matches!(data.page, Page::Results { .. }) {
                data.page = Page::Summary;
            }
            data.result_note = locale.get(if details { "companion.preview.none" } else { "companion.preview.hidden" });
            return;
        };
        if self.origin.as_ref() != Some(&input.origin) {
            *self = Self { origin: Some(input.origin.clone()), ..Self::default() };
            if matches!(data.page, Page::Results { .. }) {
                data.page = Page::Summary;
            }
        }
        let index = match data.page {
            Page::Results { index, .. } if index < self.count() => index,
            Page::Results { .. } => {
                data.page = Page::Summary;
                0
            }
            Page::Summary => 0,
            _ => return,
        };
        self.schedule(host, app, input, index);
        data.results = self
            .ready
            .files
            .iter()
            .map(|f| {
                let name = f.path.rsplit('/').next().unwrap_or_default();
                super::summary::short(name).unwrap_or_else(|| locale.get("companion.preview.recent"))
            })
            .collect();
        if self.ready.index == index {
            data.picture = self.ready.picture.clone();
        }
        data.result_note = locale.get(if self.read_at.is_none() || self.ready.index != index {
            "companion.preview.loading"
        } else if self.count() == 0 {
            "companion.preview.none"
        } else if self.ready.files[index].html {
            "companion.preview.html"
        } else {
            "companion.preview.failed"
        });
    }
}

/// An explicit press can open the rendered page inside its original reference bubble. Worktrees
/// retain their own roots. Never hand an HTML path to the OS, search a tree by suffix or run it here.
pub(super) async fn open(host: &Arc<Host>, companion: &CompanionApp, key: &str, selected: Selection) -> bool {
    let check = selected.clone();
    if files::bounded(move || checked(&check.origin.root, &check.file.path).as_ref() == Some(&check.file)).await != Some(true)
        || !companion.visible()
    {
        return false;
    }
    let still_visible = || {
        let state = lock(&companion.state);
        state.prefs.enabled
            && state.prefs.preview_details
            && state.card_key.as_deref() == Some(key)
            && state.results.selected(state.page).as_ref() == Some(&selected)
    };
    if !still_visible() {
        return false;
    }
    let origin = &selected.origin;
    crate::server::bring_forward(host);
    // A background launch can be creating its first webview. Never drop the user's click before ready.
    for _ in 0..80 {
        if host.closing() {
            return false;
        }
        if host.view().ready {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    if !companion.visible() {
        return false;
    }
    let mut view = host.view();
    if !view.ready
        || view.dialog_open
        || !input(&view.snapshot, Some(&origin.pane)).is_some_and(|i| i.origin == *origin)
        || !still_visible()
    {
        return false;
    }
    if crate::frame::select_session(&mut view, &origin.pane).is_err() {
        return false;
    }
    let event = json!({"kind":"select", "paneId":origin.pane, "result":{"path":selected.file.path, "workspaceId":origin.workspace, "origin":origin.token(&selected.file.path)}});
    host.push(&view, "select", event.to_string());
    true
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::*;
    use mighty_core::{
        graph::MightyGraphRun,
        model::{LogEntry, Workspace},
    };
    use mighty_platform::fake::FakeFileHandles;

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target").join(mighty_core::wire::new_id());
            fs::create_dir_all(dir.join("work/output")).unwrap();
            let bytes = mighty_companion::pet::png(2, 1, 8, &[0, 115, 185, 255, 0, 0, 0, 0]).unwrap();
            fs::write(dir.join("work/output/shot.png"), &bytes).unwrap();
            fs::write(dir.join("work/output/card.html"), "<script>throw 1</script>").unwrap();
            fs::write(dir.join("external.png"), &bytes).unwrap();
            #[cfg(unix)]
            std::os::unix::fs::symlink(dir.join("external.png"), dir.join("work/output/escape.png")).unwrap();
            Self(dir)
        }

        fn snapshot(&self, provider: &str) -> AppSnapshot {
            let run = MightyGraphRun {
                id:Some("r".into()),provider:Some(provider.into()),status:Some("completed".into()),
                final_output:Some("[image](output/shot.png) [page](output/card.html) [escape](output/escape.png) [other](../external.png) [url](https://example.invalid/output/shot.png) [missing](shot.png)".into()),
                ..Default::default()
            };
            AppSnapshot {
                workspaces: Some(vec![Workspace {
                    id: Some("ws".into()),
                    path: Some(self.0.join("work").display().to_string()),
                    ..Default::default()
                }]),
                sessions: Some(vec![Arc::new(RunSession {
                    id: Some("pane".into()),
                    workspace_id: Some("ws".into()),
                    status: Some("completed".into()),
                    provider: Some(provider.into()),
                    graph_runs: Some(vec![run]),
                    ..Default::default()
                })]),
                ..Default::default()
            }
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn all_three_agents_reuse_exact_local_references_and_only_images_are_rasterized() {
        let fixture = Fixture::new();
        let handles = FakeFileHandles::default();
        let l = Locale::new("en");
        for provider in ["claude", "codex", "gemini"] {
            let snapshot = fixture.snapshot(provider);
            let source = input(&snapshot, Some("pane")).unwrap();
            assert!(input(&snapshot, Some("other")).is_none());
            let files = files_of(&source);
            assert_eq!(files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["output/shot.png", "output/card.html"]);
            let image = Batch::load(&source, &handles, &l, Batch::default(), 0);
            assert!(image.picture.as_ref().is_some_and(|p| p.width == 2 && p.height == 1 && !p.key.contains("shot")));
            let html = Batch::load(&source, &handles, &l, image, 1);
            assert!(html.files[1].html && html.picture.is_none());
        }
    }

    #[test]
    fn a_missing_file_different_root_new_answer_or_revocation_clears_the_old_selection() {
        let fixture = Fixture::new();
        let mut snapshot = fixture.snapshot("codex");
        let source = input(&snapshot, Some("pane")).unwrap();
        let token = source.origin.token("output/shot.png");
        assert!(still_current(&snapshot, "pane", "output/shot.png", &token));
        fs::remove_file(fixture.0.join("work/output/shot.png")).unwrap();
        assert!(checked(&source.origin.root, "output/shot.png").is_none());
        assert!(files_of(&source).iter().all(|f| f.html));
        let pane = Arc::make_mut(&mut snapshot.sessions_mut()[0]);
        pane.working_folder = Some(fixture.0.join("work/output").display().to_string());
        assert!(!still_current(&snapshot, "pane", "output/shot.png", &token));
        let pane = Arc::make_mut(&mut snapshot.sessions_mut()[0]);
        pane.working_folder = None;
        pane.graph_runs.as_mut().unwrap().push(MightyGraphRun { status: Some("completed".into()), ..Default::default() });
        assert!(input(&snapshot, Some("pane")).is_none());
        let mut snapshot = fixture.snapshot("codex");
        snapshot.workspaces_mut()[0].remote = Some(mighty_core::model::RemoteWorkspaceReference {
            connection_id: Some("client".into()),
            workspace_id: Some("work".into()),
            host_name: None,
            version: 1,
            mirror: true,
        });
        assert!(input(&snapshot, Some("pane")).is_none());
        snapshot.workspaces_mut().clear();
        assert!(input(&snapshot, Some("pane")).is_none());
    }

    #[test]
    fn an_html_frame_can_only_follow_its_own_preview_in_the_original_worktree() {
        let fixture = Fixture::new();
        let mut snapshot = fixture.snapshot("claude");
        let source = input(&snapshot, Some("pane")).unwrap();
        let path = "output/card.html";
        let token = source.origin.token(path);
        let mut args = json!({"paneId":"pane","path":path,"petOrigin":token});
        assert_eq!(files::verified_reference_root(&snapshot, &args).as_deref(), Some(source.origin.root.as_str()));
        args["reference"] = json!(true);
        assert!(files::verified_reference_root(&snapshot, &args).is_some());
        args["path"] = json!("output/other.html");
        assert!(files::verified_reference_root(&snapshot, &args).is_none());
        args["path"] = json!(path);
        Arc::make_mut(&mut snapshot.sessions_mut()[0]).working_folder = Some(fixture.0.display().to_string());
        assert!(files::verified_reference_root(&snapshot, &args).is_none());
        let mut pane_changed = fixture.snapshot("claude");
        Arc::make_mut(&mut pane_changed.sessions_mut()[0]).graph_runs.as_mut().unwrap()[0].id = Some("next".into());
        assert!(files::verified_reference_root(&pane_changed, &args).is_none());
        args["petOrigin"] = json!(null);
        assert!(files::verified_reference_root(&snapshot, &args).is_none());
    }

    #[test]
    fn transcript_fallback_never_uses_an_earlier_turn_or_commentary() {
        let log = |kind: &str, phase| LogEntry {
            kind: Some(kind.to_string()),
            phase,
            text: Some("output/shot.png".into()),
            ..Default::default()
        };
        let mut pane = RunSession {
            status: Some("completed".into()),
            logs: Some(vec![
                log("assistant", None),
                log("user", None),
                log("assistant", Some(MessagePhase::Commentary)),
                log("assistant", Some(MessagePhase::PartialAnswer)),
            ]),
            ..Default::default()
        };
        assert!(answer(&pane).is_none());
        pane.logs.as_mut().unwrap().push(log("assistant", Some(MessagePhase::FinalAnswer)));
        assert!(answer(&pane).is_some());
    }
}
