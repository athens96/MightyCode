//! The files pane, the reference bubble, HTML frames and the picture viewer's actions on the host's side (C#
//! MainWindow.WebShell.Panes.cs's files part, MainWindow.WebShell.cs's `referencePreview`, `referenceChanges`, `referenceOpen`,
//! `referenceReveal`, `referenceSize`, `htmlFrame`, `imageData` and `imageAction`, MainWindow.Files.cs's `OpenFilePane`,
//! MainWindow.TranscriptImages.cs). Every rule is mighty-files' (the C# Core classes); the OS is reached through mighty-platform's
//! files ports ([`FilePorts`]: an open file's handle, a PDF's first page, show in Explorer, open with the default app, the
//! clipboard) and the save dialog (Tauri's dialog plugin).
//!
//! - Files: each workspace's tree (`FilePaneTree`) lives while the app runs, so a closed and reopened pane shows what it showed;
//!   folders and previews are read off the page's thread. `openFiles` opens the workspace's one files pane left of the current pane.
//! - HTML frames: an HTML file's folder is served under a host of its own (`h<random>.html.mighty.invalid`, at most eight) through
//!   the `mightyhtml` custom protocol; the page's frame is sandboxed to scripts and its policy allows only these hosts.
//! - File originals: a Claude run's Edit, Write and MultiEdit results are kept by a [`FileOriginalStore`] (the profile's
//!   `file-originals` with `--allow-state-write`, else this machine's local folder for the profile), pruned at the start to the panes
//!   and runs the state names, a pane's originals dropped when it closes and a run's when its graph lets it go.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mighty_composer::images as pictures;
use mighty_composer::svg;
use mighty_core::AppSnapshot;
use mighty_core::add_pane::{save_layout, save_mode, save_selection};
use mighty_core::graph::MightyGraphRun;
use mighty_core::layout;
use mighty_core::locale::Locale;
use mighty_core::model::{AgentImageRef, RunSession};
use mighty_core::shell::{effective_layout, layout_mode};
use mighty_core::wire;
use mighty_files::changes::{self, FileOriginalStore};
use mighty_files::frames::{self, FrameHosts};
use mighty_files::listing::{self, ListError, Listing};
use mighty_files::model::{self, Formats, Plain};
use mighty_files::patch::FileEdit;
use mighty_files::tree::FilePaneTree;
use mighty_files::{pane, preview, raster, reference};
use mighty_graph::view::MightyPane;
use mighty_platform::{BoxFuture, ClipboardImage, FilePorts, SaveDialog, SaveRequest};
use serde_json::{Value, json};
use tauri::Manager;

use crate::host::{AppHandle, Host, Registry, View, lock};
use crate::methods::{flag, number, text};

/// The custom protocol HTML frames are served on (`http://mightyhtml.<host>/…` on Windows, `mightyhtml://<host>/…` on the Mac).
pub const PROTOCOL: &str = "mightyhtml";
/// C#'s `{ Length: > 0 and <= 4096 }` on a path argument (UTF-16 units).
const MAXIMUM_PATH_UNITS: usize = 4096;
/// C# `WebPictureBytes`, `WebSvgEdge`: the most a picture handed to the page may weigh, and the longest edge an SVG is drawn at.
const WEB_PICTURE_BYTES: usize = 8 * 1024 * 1024;
const WEB_SVG_EDGE: u32 = 2048;
/// The longest an untrusted document (a PDF's first page, an SVG's filters) may take to be drawn before the page hears it failed. The
/// drawing cannot be stopped: it ends on its own thread and its answer is dropped.
const RENDER_TIME: Duration = Duration::from_secs(20);
/// How many frame files are read at once (each up to `frames::MAXIMUM_ASSET_BYTES` in memory): a page asking for hundreds waits.
const FRAME_READS: usize = 8;
static FRAME_PERMITS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(FRAME_READS);
// A viewport can reveal several answers at once. Decode at most two originals at a time.
static ANSWER_PREVIEWS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);

/// The files pane's state for the app's life.
pub struct Files {
    /// Each workspace's tree (opened folders, selection, the file last previewed).
    trees: Mutex<HashMap<String, FilePaneTree>>,
    frames: Mutex<FrameHosts>,
    pub originals: Arc<FileOriginalStore>,
    pub ports: FilePorts,
    pub(crate) save: Arc<dyn SaveDialog>,
    formats: Arc<dyn Formats>,
    /// Each pane's kept runs as last seen (a pane gone takes its originals; a run its graph let go takes its own).
    kept: Mutex<HashMap<String, HashSet<String>>>,
    /// The paths the frames protocol served last (the smoke's check), at most 256.
    pub served: Mutex<Vec<String>>,
    /// 바뀐 부분별 받기·버리기: the worktrees' books of hunks taken and put back (a request's are kept beside its originals).
    pub reviews: PathBuf,
}

/// How long a worktree's book of hunk decisions is kept after it was last written.
const REVIEW_BOOK_DAYS: u64 = 30;

impl Files {
    /// The book of the hunks taken and put back in the worktree of the pane (or delegated child) `id`.
    pub(crate) fn worktree_book(&self, id: &str) -> mighty_files::hunks::ReviewBook {
        mighty_files::hunks::ReviewBook::at(self.reviews.join(mighty_files::hunks::book_name(id)))
    }
}

/// The worktrees' books not written for [`REVIEW_BOOK_DAYS`] go (their worktrees are long merged or discarded).
fn prune_review_books(folder: &Path) {
    let limit = Duration::from_secs(REVIEW_BOOK_DAYS * 24 * 60 * 60);
    for item in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let old = item
            .metadata()
            .ok()
            .filter(|m| m.is_file())
            .and_then(|m| m.modified().ok())
            .and_then(|at| at.elapsed().ok())
            .is_some_and(|age| age > limit);
        if old {
            let _ = std::fs::remove_file(item.path());
        }
    }
}

/// The user's number and date formats, from the OS where it says (C# `CultureInfo.CurrentCulture`).
struct HostFormats;

impl Formats for HostFormats {
    fn n0(&self, value: i64) -> String {
        mighty_run::strings::n0(value)
    }
    fn decimal(&self) -> String {
        crate::platform::decimal_separator().unwrap_or_else(|| ".".into())
    }
    fn date_time(&self, at: std::time::SystemTime) -> String {
        crate::platform::short_date_time(at).unwrap_or_else(|| Plain.date_time(at))
    }
}

/// The OS's save dialog through Tauri's dialog plugin, owned by the app's window (C# `FileSavePicker` initialized with it).
struct TauriSave(AppHandle);

impl SaveDialog for TauriSave {
    fn pick(&self, request: SaveRequest) -> BoxFuture<'_, mighty_platform::Result<Option<PathBuf>>> {
        let app = self.0.clone();
        Box::pin(async move {
            use tauri_plugin_dialog::DialogExt;
            let (sender, receiver) = tokio::sync::oneshot::channel();
            let mut dialog =
                app.dialog().file().set_file_name(&request.suggested_name).add_filter(&request.filter_name, &[&request.extension]);
            if let Some(window) = app.get_webview_window(crate::host::WINDOW) {
                dialog = dialog.set_parent(&window);
            }
            dialog.save_file(move |path| {
                let _ = sender.send(path);
            });
            Ok(receiver.await.ok().flatten().and_then(|path| path.into_path().ok()))
        })
    }
}

/// The files pane's state, made once the host exists (before the run engine, which keeps the originals through it).
pub fn start(host: &Arc<Host>, originals_dir: PathBuf) {
    let ports = crate::platform::file_ports();
    // Every reader of the user's files (pictures, HTML assets, the files pane) asks the open handle where it is.
    mighty_composer::files::use_file_handles(ports.handles.clone());
    let reviews = originals_dir.parent().map_or_else(|| originals_dir.join("hunk-reviews"), |p| p.join("hunk-reviews"));
    let originals = Arc::new(FileOriginalStore::new(originals_dir, changes::MAXIMUM_BYTES, ports.handles.clone()));
    let (snapshot, mut last_revision) = {
        let view = host.view();
        (view.snapshot.clone(), view.revision())
    };
    let kept = FileOriginalStore::kept_runs_of(snapshot.sessions().iter().map(|s| s.as_ref()));
    let files = Arc::new(Files {
        trees: Mutex::new(HashMap::new()),
        frames: Mutex::new(FrameHosts::default()),
        originals: originals.clone(),
        ports,
        save: Arc::new(TauriSave(host.app.clone())),
        formats: Arc::new(HostFormats),
        kept: Mutex::new(kept.clone()),
        served: Mutex::new(Vec::new()),
        reviews: reviews.clone(),
    });
    host.app.manage(files.clone());
    // C# DesktopService.InitializeAsync: what the saved state no longer names goes.
    std::thread::spawn(move || {
        originals.prune(&kept);
        prune_review_books(&reviews);
    });
    let watcher = Arc::downgrade(host);
    std::thread::Builder::new()
        .name("file-originals".into())
        .spawn(move || {
            while let Some(host) = watcher.upgrade() {
                if !host.wait_or_close(Duration::from_secs(2)) {
                    return;
                }
                if host.revision() == last_revision {
                    continue;
                }
                let sessions = {
                    let view = host.view();
                    let rev = view.revision();
                    if rev == last_revision {
                        continue;
                    }
                    last_revision = rev;
                    view.snapshot.sessions().to_vec()
                };
                retain_originals(&files, &sessions);
            }
        })
        .expect("the file originals' watch");
}

/// C# `DesktopService`: a closed pane's originals go (`Forget`), and a run its graph let go takes its own (`Retain`).
fn retain_originals(files: &Files, sessions: &[Arc<RunSession>]) {
    let now = FileOriginalStore::kept_runs_of(sessions.iter().map(|s| s.as_ref()));
    let mut kept = lock(&files.kept);
    for (pane, runs) in kept.iter() {
        match now.get(pane) {
            None => files.originals.forget(pane),
            Some(current) if runs.iter().any(|r| !current.contains(r)) => files.originals.retain(pane, current),
            Some(_) => {}
        }
    }
    *kept = now;
}

/// The run engine's hook (mighty-run `FileOriginals`): an Edit, Write or MultiEdit result of a Claude run, kept as C#
/// `FileOriginalStore.Capture` keeps it (the parser's `EditedOriginal` reading of the result: `FileEdit::from_result`).
///
/// The run's output is read on an async worker: the capture (which reads and writes files) is done on a thread of its own, one
/// result after another in the order they came.
pub fn originals_hook(app: &AppHandle) -> Option<mighty_run::manager::FileOriginals> {
    let store = app.try_state::<Arc<Files>>()?.originals.clone();
    let (sender, captures) = std::sync::mpsc::channel::<(String, String, String, String, FileEdit)>();
    std::thread::Builder::new()
        .name("file-originals-capture".into())
        .spawn(move || {
            for (session, run, root, path, edit) in captures {
                store.capture(&session, &run, &root, &path, &edit);
            }
        })
        .ok()?;
    Some(Arc::new(move |session: &str, run: &str, root: &str, path: &str, tool: &str, result: &Value| {
        let edit = FileEdit::from_result(tool, result);
        let _ = sender.send((session.into(), run.into(), root.into(), path.into(), edit));
    }))
}

/// `work` on a blocking thread, waited for at most `limit` (None past it, or when it panicked).
async fn bounded_by<T: Send + 'static>(limit: Duration, work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    tokio::time::timeout(limit, tauri::async_runtime::spawn_blocking(work)).await.ok()?.ok()
}

/// An untrusted drawing off the page's thread, waited for at most [`RENDER_TIME`].
pub async fn bounded<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    bounded_by(RENDER_TIME, work).await
}

pub(crate) fn state(host: &Host) -> Result<Arc<Files>, String> {
    host.app.try_state::<Arc<Files>>().map(|s| s.inner().clone()).ok_or_else(|| "the files pane is not ready".to_string())
}

/// A path argument C# takes: present, 1–4,096 UTF-16 units.
fn path_arg(args: &Value) -> Option<String> {
    text(args, "path").filter(|p| (1..=MAXIMUM_PATH_UNITS).contains(&p.encode_utf16().count())).map(str::to_string)
}

/// C# `LocalPath(workspace)`.
fn local_path(state: &AppSnapshot, workspace_id: &str) -> Option<String> {
    state.workspace(workspace_id).filter(|w| w.remote.is_none()).map(|w| w.path().to_string())
}

/// C# `WebFiles(args)`: the files pane's workspace and folder; None for a remote workspace (its folder is on its host); "Session not
/// found." for any other pane.
fn files_target(host: &Host, args: &Value) -> Result<Option<(String, String)>, String> {
    let view = host.view();
    let pane = text(args, "paneId")
        .and_then(|id| view.snapshot.session(id))
        .filter(|s| pane::is_file_pane(Some(s.kind())))
        .ok_or_else(|| "Session not found.".to_string())?;
    let workspace = pane.workspace_id().to_string();
    Ok(local_path(&view.snapshot, &workspace).map(|root| (workspace, root)))
}

/// C# `RequireWebFiles`.
fn require_files(host: &Host, args: &Value) -> Result<(String, String), String> {
    files_target(host, args)?.ok_or_else(|| host.locale.get("remote.windows.workspace.paneUnavailable"))
}

/// C# `WebLoadFolder`: one folder's listing, read off the page's thread, applied to the workspace's tree. An SSH workspace's folder
/// is read through ssh (MC-33, read-only).
async fn load_folder(host: &Host, files: &Files, workspace: &str, root: &str, path: &str) {
    let locale = host.locale;
    let listing: Result<Listing, ListError> = match crate::ssh::files::launch(host, workspace) {
        Some(Ok(launch)) => crate::ssh::files::list(host, &launch, path).await,
        Some(Err(_)) => Err(ListError::Unreadable),
        None => {
            let (root, folder) = (PathBuf::from(root), path.to_string());
            tauri::async_runtime::spawn_blocking(move || listing::list(&folder, &root, listing::MAXIMUM_ENUMERATED_NAMES))
                .await
                .unwrap_or(Err(ListError::Unreadable))
        }
    };
    lock(&files.trees).entry(workspace.to_string()).or_default().apply(path, listing, &locale);
}

/// MC-33: the files pane's workspace is an SSH machine's (no default app, no file manager; MC-40 saves it over ssh).
fn is_ssh(host: &Host, workspace: &str) -> bool {
    host.view().snapshot.workspace(workspace).is_some_and(|w| w.is_ssh())
}

fn files_model(files: &Files, locale: &Locale, workspace: &str) -> Value {
    let trees = lock(&files.trees);
    let empty = FilePaneTree::default();
    let mut value = model::files_model(trees.get(workspace).unwrap_or(&empty), locale, files.formats.as_ref());
    // MC-52: an SSH workspace's files pane rooted at one of its worktrees says so first.
    if let Some(folder) = crate::ssh::files::root(workspace)
        && let Some(notes) = value.get_mut("notes").and_then(Value::as_array_mut)
    {
        notes.insert(0, json!(locale.get_with("ssh.files.worktreeRoot", &[("path", &folder)])));
    }
    value
}

/// MC-52: an SSH workspace's files pane opened at `folder` on its machine (a pane worktree there: MC-40's editor reads and saves in
/// it), with `relative` shown and previewed when it names something under it. True when the pane opened.
pub(crate) fn open_ssh_folder(host: &Arc<Host>, workspace: &str, folder: &str, relative: &str) -> bool {
    let Ok(files) = state(host) else { return false };
    if crate::ssh::files::set_root(workspace, Some(folder)) {
        lock(&files.trees).remove(workspace);
    }
    if !relative.is_empty() {
        let normalized = relative.replace('\\', "/");
        with_tree(&files, workspace, |tree| {
            if let Some((parent, _)) = normalized.rsplit_once('/')
                && !parent.is_empty()
            {
                tree.reveal(parent);
            }
            tree.selected_path = Some(normalized.clone());
            tree.preview_path = Some(normalized);
        });
    }
    let mut view = host.view();
    if view.dialog_open {
        return false;
    }
    view.shows_dashboard = false;
    match open_files_pane(&mut view, &host.locale, Some(workspace)) {
        Ok(()) => {
            drop(view);
            host.schedule();
            true
        }
        Err(message) => {
            view.error = Some(message);
            false
        }
    }
}

fn with_tree<T>(files: &Files, workspace: &str, change: impl FnOnce(&mut FilePaneTree) -> T) -> T {
    change(lock(&files.trees).entry(workspace.to_string()).or_default())
}

/// C# `WebFilePreview`: the file read (`FilePreviewLoader`) and drawn for the page, off its thread; a drawing past [`RENDER_TIME`]
/// is a failed preview.
async fn file_preview(files: Arc<Files>, locale: Locale, root: String, path: String) -> Value {
    let worker = path.clone();
    bounded(move || {
        let data = preview::load(Path::new(&root), &worker, files.ports.handles.as_ref(), &locale);
        model::file_preview(&worker, &data, &locale, files.formats.as_ref(), files.ports.pdf.as_ref())
    })
    .await
    .unwrap_or_else(|| model::failed_preview(&path, "", &locale.get("files.preview.failed")))
}

/// Enough for a 240-point tile on a high-density screen. The original stays on disk until the link is opened.
pub(crate) fn answer_thumbnail(bytes: &[u8], vector: bool) -> Option<Vec<u8>> {
    const EDGE: u32 = 480;
    if vector {
        return raster::svg_png(bytes, EDGE, false).ok().map(|drawing| drawing.png);
    }
    let size = raster::bitmap_size(bytes)?;
    let fit = (f64::from(EDGE) / f64::from(size.width.max(size.height))).min(1.0);
    raster::fitted_png(bytes, fit)
}

/// Read only the exact local file named in an answer. HTML stays behind the confined HTML protocol;
/// the inline frame disables scripts. Only the reference bubble can open the interactive page.
fn answer_preview(files: &Files, locale: &Locale, root: &str, path: &str, app: &AppHandle) -> Option<Value> {
    let target = reference::resolve_exact(path, root)?;
    let relative = &target.relative_path;
    let root = Path::new(root);
    let extension = mighty_files::classify::file_extension(relative);
    let (kind, url) = match extension.as_str() {
        "html" | "htm" => {
            let file = mighty_core::workspace_files::resolve(relative, root)?;
            // The frame protocol refuses oversized files. Keep the text link instead of an empty frame.
            if std::fs::metadata(&file).ok()?.len() > frames::MAXIMUM_ASSET_BYTES as u64 {
                return None;
            }
            ("html", html_address(files, root, &file, frame_scheme(app))?)
        }
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg" | "bmp" | "ico" => {
            let data = preview::load(root, relative, files.ports.handles.as_ref(), locale);
            let png = answer_thumbnail(data.image_bytes.as_deref()?, extension == "svg")?;
            ("image", web_image_url(Some(png), "image/png")?)
        }
        _ => return None,
    };
    Some(json!({ "kind": kind, "url": url, "path": relative }))
}

/// C# `WebImageUrl`: a picture's bytes as a data URL the page's policy allows: PNG, JPEG, GIF and WebP as they are, an SVG drawn to
/// PNG no longer than 2,048 (NativeSvgRaster); None for any other kind, more than 8 MB, or an SVG that does not draw.
pub fn web_image_url(data: Option<Vec<u8>>, media_type: &str) -> Option<String> {
    use base64::Engine as _;
    let (data, kind) = web_image_bytes(data, media_type)?;
    Some(format!("data:{kind};base64,{}", base64::engine::general_purpose::STANDARD.encode(&data)))
}

/// [`web_image_url`]'s picture as bytes and their kind (MC-330's `mightyimage` protocol serves them as they are).
pub fn web_image_bytes(data: Option<Vec<u8>>, media_type: &str) -> Option<(Vec<u8>, String)> {
    let mut data = data.filter(|d| d.len() <= WEB_PICTURE_BYTES)?;
    let mut kind = media_type.to_string();
    if kind == "image/svg+xml" || svg::svg_document(&data) {
        data = raster::svg_png(&data, WEB_SVG_EDGE, false).ok()?.png;
        kind = "image/png".into();
    }
    (data.len() <= WEB_PICTURE_BYTES && matches!(kind.as_str(), "image/png" | "image/jpeg" | "image/gif" | "image/webp"))
        .then_some((data, kind))
}

/// C# `WebReferenceRoot`: the folder the pane's runs work in (a delegated child's worktree folder, `DelegationPanes.RunWorkspace`);
/// when the pane is no longer open (for example a merged loop's bot pane cleaned up after merge), falls back to an unmerged kept
/// worktree for `paneId` if present, else the local main workspace named by `workspaceId`. None for a remote pane/workspace or an unknown one.
pub(crate) fn reference_root_in_snapshot(snapshot: &AppSnapshot, args: &Value) -> Option<String> {
    if let Some(pane) = text(args, "paneId").and_then(|id| snapshot.session(id)) {
        let workspace = snapshot.workspace(pane.workspace_id()).filter(|w| w.is_local())?;
        return Some(pane.working_folder.clone().unwrap_or_else(|| workspace.path().to_string()));
    }
    let workspace = text(args, "workspaceId").and_then(|id| snapshot.workspace(id)).filter(|w| w.is_local())?;
    if let Some(pane_id) = text(args, "paneId")
        && let Some(kept) = workspace
            .kept_pane_worktrees
            .as_deref()
            .into_iter()
            .flatten()
            .find(|k| k.session_id() == pane_id)
            .and_then(|k| k.worktree.as_ref())
            .filter(|wt| wt.merged_commit.is_none())
    {
        let folder = kept.run_folder().trim();
        if !folder.is_empty() {
            return Some(folder.to_string());
        }
    }
    let path = workspace.path().trim();
    (!path.is_empty()).then(|| path.to_string())
}

/// The pet opens an exact result of one turn. Recheck its binding independently for each
/// reference operation, including the separate HTML frame load after the initial preview.
pub(crate) fn verified_reference_root(snapshot: &AppSnapshot, args: &Value) -> Option<String> {
    if args.get("petOrigin").is_some()
        && !crate::companion::result_still_current(snapshot, text(args, "paneId")?, text(args, "path")?, text(args, "petOrigin")?)
    {
        return None;
    }
    reference_root_in_snapshot(snapshot, args)
}

fn reference_root(view: &View, args: &Value) -> Option<String> {
    verified_reference_root(&view.snapshot, args)
}

/// Where a reference's file is read: the pane's run folder and the path as the page sent it, or (MC-490) the folder of a file
/// outside it with its name there, the absolute path the pane named (`named`, which the page is answered with and asks again by)
/// and the line its suffix gave.
pub(crate) struct ReferenceScope {
    pub root: String,
    pub path: String,
    pub line: Option<i32>,
    pub named: Option<String>,
}

/// Whether the pane's own transcript (its log, its runs and the older runs it has loaded) names `path`: only a file an agent linked
/// may be read from outside the pane's folder, never one the page made up.
fn transcript_names(host: &Host, view: &View, args: &Value, path: &str) -> bool {
    let Some(pane) = text(args, "paneId").and_then(|id| view.snapshot.session(id)) else { return false };
    session_names(pane, &crate::history::loaded(host, pane), path)
}

fn session_names(pane: &RunSession, older: &[MightyGraphRun], path: &str) -> bool {
    let named = |entries: &[mighty_core::model::LogEntry]| entries.iter().any(|e| reference::mentions(e.text(), path));
    let in_run = |run: &MightyGraphRun| {
        named(run.root_entries())
            || named(run.result_entries())
            || run.agents().iter().any(|agent| named(agent.entries()))
            || run.final_output().is_some_and(|answer| reference::mentions(answer, path))
    };
    named(pane.logs()) || pane.graph_runs().iter().any(in_run) || older.iter().any(in_run)
}

/// The scope a reference bubble, an answer tile or 편집기에서 열기 reads `path` in: [`reference_root`] unless the path is absolute,
/// is not a file there, is named by the pane's transcript and is an existing file outside it ([`reference::outside_file`]). A pet's
/// reference stays exact. None where no bubble is offered (a remote pane) or no path was sent.
pub(crate) async fn reference_scope(host: &Host, args: &Value) -> Option<ReferenceScope> {
    let path = path_arg(args)?;
    let root = reference_root(&host.view(), args)?;
    let plain = ReferenceScope { root: root.clone(), path: path.clone(), line: None, named: None };
    let Some((local, line)) = reference::absolute_named(&path).filter(|_| args.get("petOrigin").is_none()) else { return Some(plain) };
    let (inside_root, wanted) = (root.clone(), local.clone());
    // Some(None): the file is inside the pane's folder; Some(Some(file)): an existing file outside it; None: neither.
    let found = tauri::async_runtime::spawn_blocking(move || {
        if reference::resolve_exact(&wanted, &inside_root).is_some() {
            return Some(None);
        }
        reference::outside_file(&wanted, mighty_core::rename_migration::home().as_deref()).map(Some)
    })
    .await
    .ok()
    .flatten();
    Some(match found {
        Some(None) => ReferenceScope { root, path: local, line, named: None },
        Some(Some(file)) if transcript_names(host, &host.view(), args, &local) => {
            ReferenceScope { root: file.folder, path: file.name, line, named: Some(local) }
        }
        _ => plain,
    })
}

/// The folder 편집기에서 열기 resolves its path under (editor.rs): a pane's run folder ([`reference_root`]) for `reference`, else the
/// files pane's workspace (`files_target`, which answers "Session not found." for any other pane). None for a remote workspace.
pub(crate) fn editor_root(host: &Host, args: &Value, reference: bool) -> Result<Option<String>, String> {
    if reference { Ok(reference_root(&host.view(), args)) } else { files_target(host, args).map(|target| target.map(|(_, root)| root)) }
}

/// The review queue's reading of one request (review.rs): the files the run `run` (as the originals keep it) of the pane changed under
/// `root`, with the lines it added and removed (요청 변경 검토's items, whose counts are the revert's: what it puts back the request
/// removed) and how many of the files are 검토됨 (every hunk taken or put back); None when the store kept nothing for it. Reads the
/// store: off the page's thread.
pub(crate) fn request_changes(host: &Host, pane: &str, run: &str, root: &str) -> Option<RequestCounts> {
    let files = state(host).ok()?;
    counts(&mighty_files::revert::plan(&files.originals, pane, run, root))
}

/// A request's counts from its review items; None when it changed nothing the review can show.
pub(crate) fn counts(items: &[mighty_files::revert::Item]) -> Option<RequestCounts> {
    if items.is_empty() {
        return None;
    }
    Some(RequestCounts {
        files: items.len(),
        added: items.iter().map(|item| item.removed).sum(),
        removed: items.iter().map(|item| item.restored).sum(),
        reviewed: items.iter().filter(|item| item.reviewed()).count(),
    })
}

/// [`request_changes`]' reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RequestCounts {
    pub files: usize,
    pub added: usize,
    pub removed: usize,
    /// Files whose every hunk was taken or put back.
    pub reviewed: usize,
}

/// C# `DesktopService.OriginalsRun`: a graph run's `sourceRunID` (else its id); an id no graph run of the pane has stays as it is.
fn originals_run(view: &View, pane: &str, run: &str) -> String {
    view.snapshot
        .session(pane)
        .and_then(|p| p.graph_runs().iter().find(|r| r.id() == run).map(|r| r.source_run_id.clone().unwrap_or_else(|| r.id().to_string())))
        .unwrap_or_else(|| run.to_string())
}

/// The review's pane: its run folder (a local pane's, [`reference_root`]), its id (the originals' session) and what `pick` reads off the
/// view for it; None for a remote or unknown pane, or when `pick` finds nothing.
fn run_changes_target<T>(host: &Host, args: &Value, pick: impl FnOnce(&View, &str, &Value) -> Option<T>) -> Option<(String, String, T)> {
    let view = host.view();
    let root = reference_root(&view, args)?;
    let pane = text(args, "paneId")?.to_string();
    let picked = pick(&view, &pane, args)?;
    Some((root, pane, picked))
}

/// The run a review is of (`runId`, a graph run's id), as the originals keep it ([`originals_run`]).
fn run_arg(view: &View, pane: &str, args: &Value) -> Option<String> {
    text(args, "runId").filter(|r| wire::identifier(r)).map(|r| originals_run(view, pane, r))
}

/// A list of strings the page sent under `key`, at most `limit` of them.
pub(crate) fn string_list(args: &Value, key: &str, limit: usize) -> Vec<String> {
    args.get(key)
        .and_then(Value::as_array)
        .map(|list| {
            list.iter().filter_map(Value::as_str).filter(|s| s.len() <= MAXIMUM_PATH_UNITS * 3).take(limit).map(str::to_string).collect()
        })
        .unwrap_or_default()
}

/// C# `WorkspaceFiles.Resolve(path, root)` read off the page's thread.
async fn resolve(path: String, root: String) -> Option<PathBuf> {
    tauri::async_runtime::spawn_blocking(move || mighty_core::workspace_files::resolve(&path, Path::new(&root))).await.ok().flatten()
}

/// [`resolve`] for a file: None for a folder (C#'s `Directory.Exists(path)` check), read off the page's thread too.
async fn resolve_file(path: String, root: String) -> Option<PathBuf> {
    tauri::async_runtime::spawn_blocking(move || mighty_core::workspace_files::resolve(&path, Path::new(&root)).filter(|p| !p.is_dir()))
        .await
        .ok()
        .flatten()
}

/// The desktop's open (its default app) or reveal (Explorer), which wait on the shell: off the page's thread.
async fn desktop<T: Send + 'static>(files: &Files, act: impl FnOnce(&dyn mighty_platform::Desktop) -> T + Send + 'static) -> Option<T> {
    let desktop = files.ports.desktop.clone();
    tauri::async_runtime::spawn_blocking(move || act(desktop.as_ref())).await.ok()
}

/// The error banner (C# `error.Text = ex.Message`).
fn banner(host: &Host, message: String) {
    host.view().error = Some(message);
}

// ---- the files pane in the layout (C# OpenFilePane, OpenSlimPane) -------------------------------------------------------------

/// The add menu's files entry (frame.rs's `OPEN_FILES`): [`open_files_pane`] for the workspace the menu was opened for.
pub fn open_files(host: Arc<Host>, workspace: Option<String>) -> crate::frame::Pending {
    Box::pin(async move { open_files_pane(&mut host.view(), &host.locale, workspace.as_deref()) })
}

/// C# `OpenFilePane`: the workspace's one files pane shown: focused when open, otherwise put left of the current pane (or as a tab
/// when there is no room for a split). A refusal is the error banner's words (C# `Act`).
pub fn open_files_pane(view: &mut View, locale: &Locale, workspace_id: Option<&str>) -> Result<(), String> {
    open_slim_pane(view, locale, workspace_id, pane::KIND, "files.pane.title")
}

/// C# `OpenSlimPane`: a workspace's one-per-workspace pane of `kind` (`files`, and the work map's `workmap`), its id `<kind>:<workspace>`
/// and its title the locale's `title_key`: focused when open, otherwise placed as `FilePaneKind.Place` places it.
pub fn open_slim_pane(view: &mut View, locale: &Locale, workspace_id: Option<&str>, kind: &str, title_key: &str) -> Result<(), String> {
    let state = view.snapshot.clone();
    let id = workspace_id.map(str::to_string).or_else(|| state.active_workspace_id.clone()).unwrap_or_default();
    let workspace = state.workspace(&id).ok_or_else(|| locale.get("window.error.addWorkspaceFirst"))?;
    // A remote workspace's folder is on its host: no such pane reads it here.
    if workspace.remote.is_some() {
        return Err(locale.get("remote.windows.workspace.paneUnavailable"));
    }
    let workspace = workspace.id().to_string();
    let pane_id = format!("{kind}:{workspace}");
    if state.session(&pane_id).is_some() {
        return crate::frame::select_session(view, &pane_id);
    }
    // The remote mirror's panes are the host's and never count (W9-J).
    if !pane::has_room(state.own_session_count()) {
        return Err(locale.get("files.error.noRoom"));
    }
    let current = if state.active_workspace_id.as_deref() == Some(workspace.as_str()) {
        state.active_session_id.clone()
    } else {
        state.pane_layout_active_session_ids.as_ref().and_then(|m| m.get(&workspace)).cloned().flatten()
    };
    let pane = RunSession {
        id: Some(pane_id.clone()),
        workspace_id: Some(workspace.clone()),
        kind: Some(kind.into()),
        title: Some(locale.get(title_key)),
        ..RunSession::default()
    };
    // The pane joins the tree before it becomes the active one, as a new pane does (AddToLayout).
    let mut joined = state.clone();
    joined.sessions_mut().push(Arc::new(pane.clone()));
    let tree = effective_layout(&joined, &workspace, &mut view.layout_defaults);
    let placed = tree.map(|tree| layout::select(&pane::place(&tree, &pane_id, current.as_deref()), &pane_id));
    let focus = layout_mode(&joined, &workspace) == "focus";
    view.update(|state| {
        state.sessions_mut().push(Arc::new(pane));
        state.active_workspace_id = Some(workspace.clone());
        state.active_session_id = Some(pane_id.clone());
        if let Some(placed) = placed {
            let mode = if placed.kind() == "split" { "custom" } else { "tabs" };
            save_layout(state, &workspace, Some(placed));
            if !focus {
                save_mode(state, &workspace, mode);
            }
        }
        save_selection(state, &workspace, &pane_id);
    })
}

// ---- the picture viewer's actions (C# PaneView.LoadTranscriptImage, TranscriptImageAction) ------------------------------------

/// A picture as the viewer holds it: the verified bytes, their kind, and what is drawn (an SVG rendered to PNG).
struct ShownImage {
    bytes: Vec<u8>,
    media_type: String,
    display: Vec<u8>,
}

/// C# `TranscriptAction("image", value, image)`.
struct PictureAction {
    value: String,
    image: Option<AgentImageRef>,
}

/// C# `LoadTranscriptImage`: read and checked the way the viewer opens it (stored, a file under the workspace or a temporary root,
/// or inline); an SVG is drawn to PNG no larger than 4,096.
fn load_picture(
    action: &PictureAction,
    root: Option<&str>,
    cache: &pictures::AgentImageCache,
    locale: &Locale,
) -> Result<ShownImage, String> {
    let missing = || locale.get("images.missing");
    let bytes = match &action.image {
        Some(image) => cache.data(image),
        None => {
            let temporary = pictures::temporary_roots();
            match pictures::locate(&action.value, root.map(Path::new), Some(&temporary)) {
                pictures::AgentImageLocation::File { path, root } => pictures::read_located(&path, &root).ok(),
                pictures::AgentImageLocation::Inline { base64, .. } => pictures::decode_base64(&base64).ok(),
                _ => None,
            }
        }
    }
    .ok_or_else(missing)?;
    let declared = action
        .image
        .as_ref()
        .and_then(|i| i.media_type.clone())
        .or_else(|| pictures::media_type_for_file_name(&action.value).map(str::to_string))
        .unwrap_or_else(|| if svg::svg_document(&bytes) { "image/svg+xml".into() } else { "image/png".into() });
    let (media_type, _, _) = pictures::inspect(&bytes, &declared).map_err(|e| pictures::failure_text(e, locale))?;
    let display = if media_type == "image/svg+xml" {
        raster::svg_png(&bytes, 4096, false).map_err(|e| pictures::failure_text(e, locale))?.png
    } else {
        bytes.clone()
    };
    Ok(ShownImage { bytes, media_type: media_type.to_string(), display })
}

/// C# `ImageExternalPath`: the original file (when revealing one the workspace holds), else a verified copy in the picture cache.
fn external_path(
    action: &PictureAction,
    root: Option<&str>,
    (snapshot, media_type): (&[u8], &str),
    reveal_original: bool,
    cache: &pictures::AgentImageCache,
    handles: &dyn mighty_platform::FileHandles,
    locale: &Locale,
) -> Result<PathBuf, String> {
    let missing = || locale.get("images.missing");
    if reveal_original {
        let named = action.image.as_ref().and_then(|i| i.path.clone()).unwrap_or_else(|| action.value.clone());
        let temporary = pictures::temporary_roots();
        if let pictures::AgentImageLocation::File { path, root } = pictures::locate(&named, root.map(Path::new), Some(&temporary)) {
            let relative = mighty_core::workspace_files::relative(&path, &root).ok_or_else(missing)?.replace('\\', "/");
            return mighty_files::open_file(&relative, &root, handles).map(|opened| opened.path).map_err(|_| missing());
        }
    }
    let source = action.image.as_ref().and_then(|i| i.source.clone()).unwrap_or_else(|| "image".into());
    let image = cache.store(snapshot, media_type, &source, None).map_err(|_| missing())?;
    let path = cache.path_for(&image).ok_or_else(missing)?;
    let cache_root = mighty_core::workspace_files::real_path(cache.directory()).ok_or_else(missing)?;
    let relative = mighty_core::workspace_files::relative(&path, &cache_root).ok_or_else(missing)?.replace('\\', "/");
    let opened = mighty_files::open_file(&relative, &cache_root, handles).map_err(|_| missing())?;
    let mut data = Vec::new();
    use std::io::Read as _;
    opened.file.take(pictures::MAXIMUM_IMAGE_BYTES as u64 + 1).read_to_end(&mut data).map_err(|_| missing())?;
    if opened.size != snapshot.len() as u64 || pictures::sha256(&data) != image.hash.unwrap_or_default() {
        return Err(missing());
    }
    Ok(opened.path)
}

/// C# `TranscriptImageAction`: `copy` puts the drawn picture on the clipboard, `save` writes the original through the save dialog,
/// `reveal` selects the original file (else a verified cache copy) in Explorer, `openDefault` hands the default app a verified
/// snapshot (an SVG as its PNG, so a browser association never runs the agent's document).
async fn picture_action(
    host: &Arc<Host>,
    files: &Arc<Files>,
    action: PictureAction,
    root: Option<String>,
    name: &str,
) -> Result<(), String> {
    let cache = host.engine()?.images.clone();
    let locale = host.locale;
    let (worker_files, worker_cache, worker_root) = (files.clone(), cache.clone(), root.clone());
    // An SVG is drawn here: bounded as any untrusted drawing.
    let shown = bounded(move || load_picture(&action, worker_root.as_deref(), &worker_cache, &locale).map(|s| (s, action)))
        .await
        .ok_or_else(|| locale.get("images.missing"))??;
    let (shown, action) = shown;
    match name {
        "copy" => tauri::async_runtime::spawn_blocking(move || {
            let (width, height, rgba, png) = raster::clipboard_pixels(&shown.display).ok_or_else(|| locale.get("images.missing"))?;
            worker_files.ports.desktop.copy_image(&ClipboardImage { width, height, rgba, png }).map_err(|e| e.to_string())
        })
        .await
        .map_err(|e| e.to_string())?,
        "save" => {
            let extension = pictures::EXTENSIONS.iter().find(|(t, _)| *t == shown.media_type).map_or("png", |(_, e)| *e);
            let request =
                SaveRequest { suggested_name: "image".into(), filter_name: shown.media_type.clone(), extension: extension.into() };
            if let Some(path) = files.save.pick(request).await.map_err(|e| e.to_string())? {
                let bytes = shown.bytes;
                tauri::async_runtime::spawn_blocking(move || std::fs::write(&path, &bytes))
                    .await
                    .map_err(|e| e.to_string())?
                    .map_err(|e| e.to_string())?;
            }
            Ok(())
        }
        "reveal" | "openDefault" => {
            let reveal = name == "reveal";
            tauri::async_runtime::spawn_blocking(move || {
                let (snapshot, kind) = if reveal {
                    (&shown.bytes, shown.media_type.as_str())
                } else {
                    (&shown.display, if shown.media_type == "image/svg+xml" { "image/png" } else { shown.media_type.as_str() })
                };
                let path = external_path(
                    &action,
                    root.as_deref(),
                    (snapshot, kind),
                    reveal,
                    &cache,
                    worker_files.ports.handles.as_ref(),
                    &locale,
                )?;
                if reveal {
                    worker_files.ports.desktop.reveal(&path).map_err(|e| e.to_string())
                } else {
                    worker_files.ports.desktop.open(&path).map(|_| ()).map_err(|e| e.to_string())
                }
            })
            .await
            .map_err(|e| e.to_string())?
        }
        _ => Ok(()),
    }
}

// ---- the HTML frames' protocol ----------------------------------------------------------------------------------------------

/// The scheme the custom protocol answers on Windows: the page's own (`http`, or `https` when the window uses
/// `use_https_scheme`, which moves every custom protocol with it).
pub(crate) fn frame_scheme(app: &AppHandle) -> &'static str {
    let page = app.get_webview_window(crate::host::WINDOW).and_then(|window| window.url().ok());
    if page.is_some_and(|url| url.scheme() == "https") { "https" } else { "http" }
}

/// Where a frame host's files start: the protocol as the OS's webview reaches it (`<scheme>://mightyhtml.<host>` on Windows).
fn frame_origin(scheme: &str, host: &str) -> String {
    if cfg!(windows) { format!("{scheme}://{PROTOCOL}.{host}") } else { format!("{PROTOCOL}://{host}") }
}

/// The policy a served file carries: sandboxed to scripts (as its frame is, also when a document such as HTML, SVG or XML is opened
/// some other way), then C#'s `LocalHtmlDocument.ContentPolicy` (mighty-composer's `CONTENT_POLICY`: its own files, inline scripts and
/// styles, data and blob pictures, no connection of its own — Tauri's IPC included, review M-E 1 with the host's nonce — no plugins,
/// base or forms), except that its own files and frames come from this exact host's origin too (`'self'` alone matches nothing in a
/// sandboxed WebKit frame; `frame-src` where C#'s says `'none'`: a previewed page may show a sibling page from its own folder only).
fn frame_policy(scheme: &str, host: &str) -> String {
    let origin = frame_origin(scheme, &host.to_ascii_lowercase());
    // A sandboxed frame's origin is opaque, and WebKit then matches `'self'` to nothing (WebView2 still matches the address's origin):
    // this host's exact origin is named beside it, so the page's own files load on both while other previewed folders' hosts stay cut off.
    let content = mighty_composer::html::CONTENT_POLICY
        .replace("'self'", &format!("'self' {origin}"))
        .replace("frame-src 'none'", &format!("frame-src {origin}"));
    format!("sandbox allow-scripts; {content}")
}

/// Builds a `200` response (`206` for a part of a film, MC-562) for any served `mightyhtml` asset: every response carries
/// `Content-Security-Policy` scoped to the requested host so non-HTML active documents (`.svg`, `.xml`) are sandboxed and cut off from the host and other folders just like HTML.
fn frame_response(served: frames::Served, scheme: &str, host: &str) -> tauri::http::Response<Vec<u8>> {
    let range = served.content_range();
    let mut response = tauri::http::Response::builder().status(if range.is_some() { 206 } else { 200 });
    if served.part.is_some() {
        response = response.header("Accept-Ranges", "bytes").header("Content-Length", served.bytes.len());
    }
    if let Some(range) = range {
        response = response.header("Content-Range", range);
    }
    response
        .header("Content-Type", served.media_type)
        .header("X-Content-Type-Options", "nosniff")
        .header("Cache-Control", "no-store")
        .header("Content-Security-Policy", frame_policy(scheme, host))
        .body(served.bytes)
        .unwrap_or_default()
}

/// C# `WebHtmlAddress`: the file's address under its folder's host (the folder kept with the root it was resolved under), or None.
fn html_address(files: &Files, root: &Path, file: &Path, scheme: &str) -> Option<String> {
    lock(&files.frames).address(root, file, |host| frame_origin(scheme, host))
}

/// The `mightyhtml` protocol: a frame's request answered from the folder its host serves (C#'s virtual host mapping, DenyCors), read
/// through the root it was resolved under again, at most [`FRAME_READS`] at once; 404 for anything else. Only the app's own window
/// asks.
pub fn protocol(
    context: tauri::UriSchemeContext<'_, crate::host::Shell>,
    request: tauri::http::Request<Vec<u8>>,
    responder: tauri::UriSchemeResponder,
) {
    let app = context.app_handle().clone();
    let from_main = context.webview_label() == crate::host::WINDOW;
    tauri::async_runtime::spawn(async move {
        let not_found =
            || tauri::http::Response::builder().status(404).header("Cache-Control", "no-store").body(Vec::new()).unwrap_or_default();
        let Some(files) = app.try_state::<Arc<Files>>().map(|s| s.inner().clone()) else { return responder.respond(not_found()) };
        let host = request.uri().host().unwrap_or("").to_string();
        let Some((root, folder)) = from_main.then(|| lock(&files.frames).folder(&host)).flatten() else {
            return responder.respond(not_found());
        };
        let Ok(_reading) = FRAME_PERMITS.acquire().await else { return responder.respond(not_found()) };
        let (method, path) = (request.method().as_str().to_string(), request.uri().path().to_string());
        let reading = path.clone();
        let range = request.headers().get("range").and_then(|value| value.to_str().ok()).map(str::to_string);
        let served = tauri::async_runtime::spawn_blocking(move || frames::serve(&root, &folder, &method, &reading, range.as_deref()))
            .await
            .ok()
            .flatten();
        let Some(served) = served else { return responder.respond(not_found()) };
        let mut log = lock(&files.served);
        if log.len() == 256 {
            log.remove(0);
        }
        log.push(path);
        drop(log);
        responder.respond(frame_response(served, frame_scheme(&app), &host));
    });
}

// ---- the page's methods -----------------------------------------------------------------------------------------------------

/// `filesSave`'s answer for the page: the saved file's hash, size, time, encoding and line endings, or the refusal and its sentence.
fn save_answer(host: &Host, files: &Files, outcome: Result<mighty_files::edit::SaveOutcome, mighty_files::edit::SaveRefusal>) -> Value {
    match outcome {
        Ok(saved) => {
            host.shell_dirty();
            json!({
                "ok": true,
                "diskHash": saved.disk_hash,
                "size": model::format_bytes(saved.size, files.formats.as_ref()),
                "modified": saved.modified.map(|at| files.formats.date_time(at)),
                "encoding": mighty_files::classify::display_name(saved.encoding),
                "eol": saved.eol,
            })
        }
        Err(mighty_files::edit::SaveRefusal::Conflict { disk_hash }) => json!({
            "ok": false,
            "reason": "conflict",
            "diskHash": disk_hash,
            "message": host.locale.get("files.editor.conflictBanner"),
        }),
        Err(mighty_files::edit::SaveRefusal::Missing) => json!({
            "ok": false,
            "reason": "missing",
            "message": host.locale.get("files.preview.missing"),
        }),
        Err(mighty_files::edit::SaveRefusal::TooLarge) => json!({
            "ok": false,
            "reason": "tooLarge",
            "message": host.locale.get("files.preview.truncated"),
        }),
        Err(mighty_files::edit::SaveRefusal::EncodingUnsupported { encoding }) => json!({
            "ok": false,
            "reason": "encoding",
            "message": host.locale.get_with("files.editor.encodingUnsupported", &[("encoding", encoding)]),
        }),
        Err(mighty_files::edit::SaveRefusal::Io(error)) => json!({
            "ok": false,
            "reason": "io",
            "message": error,
        }),
    }
}

/// MC-40: the pane of a `runChanges*` call when it is a pane of an SSH workspace (its review reads the far side's snapshots).
fn ssh_pane(host: &Host, args: &Value) -> Option<String> {
    text(args, "paneId").filter(|pane| crate::ssh::review::is_ssh_pane(host, pane)).map(str::to_string)
}

/// MC-40: `work` over the SSH pane's review (None when its machine cannot be reached or it kept no snapshots), off the page's thread.
async fn with_remote<T: Send + 'static>(
    host: &Arc<Host>,
    pane: &str,
    work: impl FnOnce(Option<&mighty_files::remote_review::RemoteReview>) -> T + Send + 'static,
) -> Result<T, String> {
    let (host, pane, handle) = (host.clone(), pane.to_string(), tokio::runtime::Handle::current());
    tauri::async_runtime::spawn_blocking(move || {
        let review = crate::ssh::review::load(&host, &pane, handle).flatten();
        work(review.as_ref())
    })
    .await
    .map_err(|e| e.to_string())
}

fn items_json(items: &[mighty_files::revert::Item]) -> Vec<Value> {
    items.iter().map(mighty_files::revert::Item::to_json).collect()
}

fn outcomes_json(outcomes: &[(String, mighty_files::revert::Outcome)]) -> Vec<Value> {
    outcomes
        .iter()
        .map(|(path, outcome)| {
            let mut value = outcome.to_json();
            value["path"] = json!(path);
            value
        })
        .collect()
}

pub fn register(methods: &mut Registry) {
    methods.add("openFiles", |host: Arc<Host>, args| async move {
        // MC-52: the workspace's own files pane shows its folder again (not a worktree the bar opened it at).
        let workspace = text(&args, "workspaceId").map(str::to_string).or_else(|| host.view().snapshot.active_workspace_id.clone());
        if let Some(workspace) = workspace
            && crate::ssh::files::set_root(&workspace, None)
            && let Ok(files) = state(&host)
        {
            lock(&files.trees).remove(&workspace);
        }
        let mut view = host.view();
        if !view.dialog_open {
            view.shows_dashboard = false;
            if let Err(message) = open_files_pane(&mut view, &host.locale, text(&args, "workspaceId")) {
                view.error = Some(message);
            }
        }
        Ok(Value::Null)
    });
    methods.add("filesState", |host: Arc<Host>, args| async move {
        let Some((workspace, root)) = files_target(&host, &args)? else { return Ok(model::unavailable()) };
        let files = state(&host)?;
        let (loaded, wanted) = with_tree(&files, &workspace, |tree| {
            let mut wanted: Vec<String> = tree.expanded.iter().filter(|p| !tree.children.contains_key(*p)).cloned().collect();
            wanted.sort();
            (tree.children.contains_key(""), wanted)
        });
        if !loaded {
            load_folder(&host, &files, &workspace, &root, "").await;
        }
        for path in wanted {
            load_folder(&host, &files, &workspace, &root, &path).await;
        }
        Ok(files_model(&files, &host.locale, &workspace))
    });
    methods.add("filesToggle", |host: Arc<Host>, args| async move {
        let (workspace, root) = require_files(&host, &args)?;
        let files = state(&host)?;
        let path = text(&args, "path").unwrap_or("").to_string();
        // Opening a folder always reads it again; the earlier listing shows while it reads.
        let opened = with_tree(&files, &workspace, |tree| {
            tree.selected_path = Some(path.clone());
            if tree.expanded.remove(&path) {
                false
            } else {
                tree.expanded.insert(path.clone());
                true
            }
        });
        if opened {
            load_folder(&host, &files, &workspace, &root, &path).await;
        }
        Ok(files_model(&files, &host.locale, &workspace))
    });
    methods.add("filesReveal", |host: Arc<Host>, args| async move {
        let (workspace, root) = require_files(&host, &args)?;
        let files = state(&host)?;
        let path = text(&args, "path").unwrap_or("").to_string();
        let mut folders = with_tree(&files, &workspace, |tree| {
            tree.reveal(&path);
            tree.expanded.iter().filter(|p| path == **p || path.starts_with(&format!("{p}/"))).cloned().collect::<Vec<_>>()
        });
        folders.sort_by_key(|p| p.len());
        for folder in folders {
            load_folder(&host, &files, &workspace, &root, &folder).await;
        }
        Ok(files_model(&files, &host.locale, &workspace))
    });
    methods.add("filesFilter", |host: Arc<Host>, args| async move {
        let (workspace, _) = require_files(&host, &args)?;
        let files = state(&host)?;
        with_tree(&files, &workspace, |tree| tree.filter = text(&args, "text").unwrap_or("").to_string());
        Ok(files_model(&files, &host.locale, &workspace))
    });
    methods.add("filesSelect", |host: Arc<Host>, args| async move {
        let (workspace, _) = require_files(&host, &args)?;
        let files = state(&host)?;
        with_tree(&files, &workspace, |tree| tree.selected_path = text(&args, "path").map(str::to_string));
        Ok(files_model(&files, &host.locale, &workspace))
    });
    methods.add("filesRefresh", |host: Arc<Host>, args| async move {
        let (workspace, root) = require_files(&host, &args)?;
        let files = state(&host)?;
        let targets = with_tree(&files, &workspace, FilePaneTree::refresh_targets);
        let loads = targets.iter().map(|path| load_folder(&host, &files, &workspace, &root, path));
        futures_join(loads).await;
        Ok(files_model(&files, &host.locale, &workspace))
    });
    methods.add("filesPreview", |host: Arc<Host>, args| async move {
        let (workspace, root) = require_files(&host, &args)?;
        let files = state(&host)?;
        let path = text(&args, "path").unwrap_or("").to_string();
        with_tree(&files, &workspace, |tree| tree.preview_path = Some(path.clone()));
        if let Some(launch) = crate::ssh::files::launch(&host, &workspace) {
            let locale = host.locale;
            let data = match launch {
                Ok(launch) => crate::ssh::files::preview(&host, &launch, &path, &locale).await,
                Err(message) => mighty_files::preview::PreviewData {
                    failure: Some(message),
                    ..mighty_files::preview::from_bytes(&path, Vec::new(), false, &locale)
                },
            };
            let worker_path = path.clone();
            let mut rendered =
                bounded(move || model::file_preview(&worker_path, &data, &locale, files.formats.as_ref(), files.ports.pdf.as_ref()))
                    .await
                    .unwrap_or_else(|| model::failed_preview(&path, "", &locale.get("files.preview.failed")));
            // No app of this computer opens another machine's file (MC-562).
            if let Some(fields) = rendered.as_object_mut() {
                fields.remove("external");
            }
            return Ok(rendered);
        }
        Ok(file_preview(files, host.locale, root, path).await)
    });
    methods.add("filesSave", |host: Arc<Host>, args| async move {
        let (workspace, root) = require_files(&host, &args)?;
        let remote = crate::ssh::files::launch(&host, &workspace);
        let read_only = match &remote {
            Some(_) => !host.writes(),
            None => !host.writes() && !host.may_touch_repo(Path::new(&root)),
        };
        if read_only {
            return Ok(json!({
                "ok": false,
                "reason": "readOnly",
                "message": host.locale.get("files.editor.readOnly"),
            }));
        }
        let Some(path) = path_arg(&args) else {
            return Ok(json!({"ok": false, "reason": "missing", "message": host.locale.get("files.preview.missing")}));
        };
        let Some(content) = text(&args, "text").map(str::to_string) else {
            return Ok(json!({"ok": false, "reason": "io", "message": host.locale.get("files.preview.failed")}));
        };
        let expected_hash = text(&args, "expectedHash").map(str::to_string);
        let force = flag(&args, "force");
        let files = state(&host)?;
        // MC-40: an SSH workspace's file is saved over ssh, atomically on the far side.
        let outcome = match remote {
            Some(Ok(launch)) => crate::ssh::files::save(&host, &launch, &path, &content, expected_hash.as_deref(), force).await,
            Some(Err(message)) => Err(mighty_files::edit::SaveRefusal::Io(message)),
            None => {
                let saving_root = root.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    mighty_files::edit::save(Path::new(&saving_root), &path, &content, expected_hash.as_deref(), force)
                })
                .await
                .map_err(|e| e.to_string())?
            }
        };
        Ok(save_answer(&host, &files, outcome))
    });
    methods.add("filesCheckDisk", |host: Arc<Host>, args| async move {
        let (workspace, root) = require_files(&host, &args)?;
        let Some(path) = path_arg(&args) else { return Ok(json!({"status": "missing"})) };
        let expected = text(&args, "expectedHash").unwrap_or("").to_string();
        if let Some(remote) = crate::ssh::files::launch(&host, &workspace) {
            let Ok(launch) = remote else { return Ok(json!({"status": "unchanged", "diskHash": expected})) };
            return Ok(match crate::ssh::files::check_disk(&host, &launch, &workspace, &path, &expected).await {
                crate::ssh::files::Check::Unchanged(hash) => json!({"status": "unchanged", "diskHash": hash}),
                crate::ssh::files::Check::Modified(hash) => json!({"status": "modified", "diskHash": hash}),
                crate::ssh::files::Check::Missing => json!({"status": "missing"}),
            });
        }
        let status = tauri::async_runtime::spawn_blocking(move || mighty_files::edit::check_disk(Path::new(&root), &path, &expected))
            .await
            .map_err(|e| e.to_string())?;
        Ok(match status {
            mighty_files::edit::DiskStatus::Unchanged { disk_hash } => json!({"status": "unchanged", "diskHash": disk_hash}),
            mighty_files::edit::DiskStatus::Modified { disk_hash } => json!({"status": "modified", "diskHash": disk_hash}),
            mighty_files::edit::DiskStatus::Missing => json!({"status": "missing"}),
        })
    });
    methods.add("filesChanges", |host: Arc<Host>, args| async move {
        let (workspace, root) = require_files(&host, &args)?;
        if is_ssh(&host, &workspace) {
            return Ok(Value::Null);
        }
        let Some(path) = path_arg(&args) else { return Ok(Value::Null) };
        let resolving = root.clone();
        let Some(target) = tauri::async_runtime::spawn_blocking(move || reference::resolve(&path, &resolving, None)).await.ok().flatten()
        else {
            return Ok(Value::Null);
        };
        let files = state(&host)?;
        let changes =
            changes::read(None, host.processes.as_ref(), files.ports.handles.as_ref(), &root, &target.relative_path, None, None).await;
        Ok(changes.map_or(Value::Null, |c| c.to_json()))
    });
    methods.add("filesShowInExplorer", |host: Arc<Host>, args| async move {
        let (workspace, root) = require_files(&host, &args)?;
        if is_ssh(&host, &workspace) {
            return Ok(Value::Null);
        }
        let files = state(&host)?;
        if let Some(path) = resolve(text(&args, "path").unwrap_or("").to_string(), root).await
            && let Some(Err(error)) = desktop(&files, move |desktop| desktop.reveal(&path)).await
        {
            banner(&host, error.to_string());
        }
        Ok(Value::Null)
    });
    // Its default app, as Windows' launcher opens it (refusing programs), only for a file that still resolves inside the workspace.
    methods.add("filesOpen", |host: Arc<Host>, args| async move {
        let (workspace, root) = require_files(&host, &args)?;
        if is_ssh(&host, &workspace) {
            return Ok(json!(false));
        }
        let files = state(&host)?;
        let Some(path) = resolve_file(text(&args, "path").unwrap_or("").to_string(), root).await else {
            return Ok(json!(false));
        };
        Ok(json!(desktop(&files, move |desktop| desktop.open(&path).unwrap_or(false)).await.unwrap_or(false)))
    });
    methods.add("answerPreview", |host: Arc<Host>, args| async move {
        let Some(scope) = reference_scope(&host, &args).await else { return Ok(Value::Null) };
        let files = state(&host)?;
        let Ok(permit) = ANSWER_PREVIEWS.acquire().await else { return Ok(Value::Null) };
        let answer = bounded(move || {
            let _permit = permit;
            let mut answer = answer_preview(&files, &host.locale, &scope.root, &scope.path, &host.app)?;
            // A tile outside the pane's folder keeps the path the answer named, which its click asks the bubble for again.
            if let Some(named) = scope.named {
                answer["path"] = json!(named);
            }
            Some(answer)
        })
        .await;
        Ok(answer.flatten().unwrap_or(Value::Null))
    });
    methods.add("referencePreview", |host: Arc<Host>, args| async move {
        let exact = args.get("petOrigin").is_some();
        let Some(ReferenceScope { root, path, line: named_line, named }) = reference_scope(&host, &args).await else {
            return Ok(Value::Null);
        };
        let line = number(&args, "line").filter(|n| n.fract() == 0.0 && *n > 0.0 && *n <= i32::MAX as f64).map(|n| n as i32).or(named_line);
        let resolving = root.clone();
        let target = tauri::async_runtime::spawn_blocking(move || {
            if exact { reference::resolve_exact(&path, &resolving) } else { reference::resolve(&path, &resolving, line) }
        })
        .await
        .ok()
        .flatten();
        let Some(target) = target else { return Ok(json!({"found": false})) };
        let files = state(&host)?;
        let preview = file_preview(files, host.locale, root, target.relative_path.clone()).await;
        if exact && reference_root(&host.view(), &args).is_none() {
            return Ok(Value::Null);
        }
        // A file outside the pane's folder is named by its absolute path, which 소스 and the page's frame ask for again.
        let mut answer = json!({"found": true, "relativePath": named.unwrap_or(target.relative_path)});
        if let Some(line) = target.line {
            answer["line"] = json!(line);
        }
        answer["preview"] = preview;
        Ok(answer)
    });
    // The same file's 변경사항: against the original the pane's run (runId, else its newest run that captured one) kept, else git's
    // HEAD; null when there is no diff to show.
    methods.add("referenceChanges", |host: Arc<Host>, args| async move {
        let (root, pane, run) = {
            let view = host.view();
            let Some(root) = reference_root(&view, &args) else { return Ok(Value::Null) };
            let Some(pane) = text(&args, "paneId").map(str::to_string) else { return Ok(Value::Null) };
            let run = text(&args, "runId").filter(|r| wire::identifier(r)).map(|r| originals_run(&view, &pane, r));
            (root, pane, run)
        };
        let Some(path) = path_arg(&args) else { return Ok(Value::Null) };
        let resolving = root.clone();
        let Some(target) = tauri::async_runtime::spawn_blocking(move || reference::resolve(&path, &resolving, None)).await.ok().flatten()
        else {
            return Ok(Value::Null);
        };
        let files = state(&host)?;
        let changes = changes::read(
            Some(&files.originals),
            host.processes.as_ref(),
            files.ports.handles.as_ref(),
            &root,
            &target.relative_path,
            Some(&pane),
            run.as_deref(),
        )
        .await;
        Ok(changes.map_or(Value::Null, |c| c.to_json()))
    });
    // 요청 변경 검토 (M/RunChangesSheet.swift): of the graph runs named, those whose originals the store kept for a file under the pane's
    // run folder; a result block of one gets the review's button.
    methods.add("runChangesRuns", |host: Arc<Host>, args| async move {
        if let Some(pane) = ssh_pane(&host, &args) {
            let runs: Vec<(String, String)> = {
                let view = host.view();
                let ids = args.get("runIds").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
                ids.iter()
                    .filter_map(Value::as_str)
                    .filter(|r| wire::identifier(r))
                    .take(500)
                    .map(|r| (r.to_string(), originals_run(&view, &pane, r)))
                    .collect()
            };
            return with_remote(&host, &pane, move |review| {
                let changed = review.map(|r| r.changed_runs()).unwrap_or_default();
                json!(runs.into_iter().filter(|(_, kept)| changed.contains(kept)).map(|(id, _)| id).collect::<Vec<_>>())
            })
            .await;
        }
        let Some((root, pane, runs)) = run_changes_target(&host, &args, |view, pane, args| {
            let ids = args.get("runIds").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
            Some(
                ids.iter()
                    .filter_map(Value::as_str)
                    .filter(|r| wire::identifier(r))
                    .take(500)
                    .map(|r| (r.to_string(), originals_run(view, pane, r)))
                    .collect::<Vec<_>>(),
            )
        }) else {
            return Ok(json!([]));
        };
        let files = state(&host)?;
        let changed = tauri::async_runtime::spawn_blocking(move || {
            runs.into_iter().filter(|(_, kept)| !files.originals.files(&pane, kept, &root).is_empty()).map(|(id, _)| id).collect::<Vec<_>>()
        })
        .await
        .unwrap_or_default();
        Ok(json!(changed))
    });
    // The files one request changed, as reverting each would go (`RunRevert.plan`); null for a remote or unknown pane.
    methods.add("runChanges", |host: Arc<Host>, args| async move {
        if let Some(pane) = ssh_pane(&host, &args) {
            let Some(run) = run_arg(&host.view(), &pane, &args) else { return Ok(Value::Null) };
            let shown = crate::ssh::review::shown_root(&host, &pane);
            return with_remote(&host, &pane, move |review| {
                let Some(review) = review else { return Value::Null };
                review.prefetch(&run);
                json!({"root": shown, "items": items_json(&mighty_files::revert::plan_on(review, review, &run))})
            })
            .await;
        }
        let Some((root, pane, run)) = run_changes_target(&host, &args, run_arg) else { return Ok(Value::Null) };
        let files = state(&host)?;
        let shown = root.clone();
        let items = tauri::async_runtime::spawn_blocking(move || mighty_files::revert::plan(&files.originals, &pane, &run, &root))
            .await
            .map_err(|e| e.to_string())?;
        Ok(json!({"root": shown, "items": items.iter().map(mighty_files::revert::Item::to_json).collect::<Vec<_>>()}))
    });
    // The chosen paths put back (`RunRevert.apply`), each checked again just before it is written; a file the request made goes to the
    // Trash. Answers each path's outcome and the review as it is now.
    methods.add("runChangesRevert", |host: Arc<Host>, args| async move {
        if let Some(pane) = ssh_pane(&host, &args) {
            let Some(run) = run_arg(&host.view(), &pane, &args) else { return Ok(Value::Null) };
            let paths = string_list(&args, "paths", changes::MAXIMUM_FILES_PER_RUN);
            if paths.is_empty() {
                return Ok(Value::Null);
            }
            let answer = with_remote(&host, &pane, move |review| {
                let Some(review) = review else { return Value::Null };
                review.prefetch(&run);
                let outcomes = mighty_files::revert::apply_on(review, review, &run, Some(&paths));
                let items = mighty_files::revert::plan_on(review, review, &run);
                json!({"outcomes": outcomes_json(&outcomes), "items": items_json(&items)})
            })
            .await?;
            crate::review::changed(&host);
            return Ok(answer);
        }
        let Some((root, pane, run)) = run_changes_target(&host, &args, run_arg) else { return Ok(Value::Null) };
        let paths: Vec<String> = args
            .get("paths")
            .and_then(Value::as_array)
            .map(|list| list.iter().filter_map(Value::as_str).take(changes::MAXIMUM_FILES_PER_RUN).map(str::to_string).collect())
            .unwrap_or_default();
        if paths.is_empty() {
            return Ok(Value::Null);
        }
        let files = state(&host)?;
        let (outcomes, items) = tauri::async_runtime::spawn_blocking(move || {
            let desktop = files.ports.desktop.clone();
            let trash = move |path: &Path| desktop.trash(path).map_err(|e| e.to_string());
            let outcomes = mighty_files::revert::apply(&files.originals, &pane, &run, &root, Some(&paths), &trash);
            (outcomes, mighty_files::revert::plan(&files.originals, &pane, &run, &root))
        })
        .await
        .map_err(|e| e.to_string())?;
        let outcomes: Vec<Value> = outcomes
            .iter()
            .map(|(path, outcome)| {
                let mut value = outcome.to_json();
                value["path"] = json!(path);
                value
            })
            .collect();
        crate::review::changed(&host);
        Ok(json!({"outcomes": outcomes, "items": items.iter().map(mighty_files::revert::Item::to_json).collect::<Vec<_>>()}))
    });
    // 바뀐 부분별 받기·버리기 (MC-30): one file of the request, its diff against the original and each hunk's fingerprint, decision and
    // refusal (`RunRevert.hunk_review`); null when the run kept no original of it.
    methods.add("runChangesHunks", |host: Arc<Host>, args| async move {
        if let Some(pane) = ssh_pane(&host, &args) {
            let Some(run) = run_arg(&host.view(), &pane, &args) else { return Ok(Value::Null) };
            let Some(path) = path_arg(&args) else { return Ok(Value::Null) };
            return with_remote(&host, &pane, move |review| {
                let Some(review) = review else { return Value::Null };
                review.prefetch(&run);
                mighty_files::revert::hunk_review_on(review, review, &run, &path).unwrap_or(Value::Null)
            })
            .await;
        }
        let Some((root, pane, run)) = run_changes_target(&host, &args, run_arg) else { return Ok(Value::Null) };
        let Some(path) = path_arg(&args) else { return Ok(Value::Null) };
        let files = state(&host)?;
        let review =
            tauri::async_runtime::spawn_blocking(move || mighty_files::revert::hunk_review(&files.originals, &pane, &run, &root, &path))
                .await
                .map_err(|e| e.to_string())?;
        Ok(review.unwrap_or(Value::Null))
    });
    // One hunk put back (`discard`: `fingerprint`, and the hunk as shown in case it moved), hunks taken (`accept`: `fingerprints`), or
    // every hunk left in the files taken (`acceptAll`: `paths`, else `path`). Answers the outcome of a discard, the file's review as it
    // is now and the request's items (their progress).
    methods.add("runChangesHunk", |host: Arc<Host>, args| async move {
        if let Some(pane) = ssh_pane(&host, &args) {
            let Some(run) = run_arg(&host.view(), &pane, &args) else { return Ok(Value::Null) };
            let Some(action) = text(&args, "action").filter(|a| matches!(*a, "discard" | "accept" | "acceptAll")).map(str::to_string)
            else {
                return Ok(Value::Null);
            };
            let path = path_arg(&args);
            let fingerprints = string_list(&args, "fingerprints", 1_000);
            let mut paths = string_list(&args, "paths", changes::MAXIMUM_FILES_PER_RUN);
            if paths.is_empty() {
                paths.extend(path.clone());
            }
            let shown = args.get("hunk").and_then(mighty_files::diff::Hunk::from_json);
            let answer = with_remote(&host, &pane, move |review| {
                use mighty_files::revert;
                let Some(review) = review else { return Value::Null };
                review.prefetch(&run);
                let mut answer = json!({});
                match (action.as_str(), &path) {
                    ("discard", Some(path)) => {
                        let Some(fingerprint) = fingerprints.first() else { return Value::Null };
                        answer["outcome"] = revert::discard_hunk_on(review, review, &run, path, fingerprint, shown.as_ref()).to_json();
                    }
                    ("accept", Some(path)) => {
                        answer["saved"] =
                            json!(revert::accept_hunks_on(review, review, &run, std::slice::from_ref(path), Some(&fingerprints)));
                    }
                    ("acceptAll", _) => answer["saved"] = json!(revert::accept_hunks_on(review, review, &run, &paths, None)),
                    _ => return Value::Null,
                }
                if let Some(path) = &path {
                    answer["review"] = revert::hunk_review_on(review, review, &run, path).unwrap_or(Value::Null);
                }
                answer["items"] = json!(items_json(&revert::plan_on(review, review, &run)));
                answer
            })
            .await?;
            crate::review::changed(&host);
            return Ok(answer);
        }
        let Some((root, pane, run)) = run_changes_target(&host, &args, run_arg) else { return Ok(Value::Null) };
        let Some(action) = text(&args, "action").filter(|a| matches!(*a, "discard" | "accept" | "acceptAll")).map(str::to_string) else {
            return Ok(Value::Null);
        };
        let path = path_arg(&args);
        let fingerprints = string_list(&args, "fingerprints", 1_000);
        let mut paths = string_list(&args, "paths", changes::MAXIMUM_FILES_PER_RUN);
        if paths.is_empty() {
            paths.extend(path.clone());
        }
        let shown = args.get("hunk").and_then(mighty_files::diff::Hunk::from_json);
        let files = state(&host)?;
        let answer = tauri::async_runtime::spawn_blocking(move || {
            let originals = &files.originals;
            let mut answer = json!({});
            match (action.as_str(), &path) {
                ("discard", Some(path)) => {
                    let Some(fingerprint) = fingerprints.first() else { return Value::Null };
                    let desktop = files.ports.desktop.clone();
                    let trash = move |file: &Path| desktop.trash(file).map_err(|e| e.to_string());
                    let outcome =
                        mighty_files::revert::discard_hunk(originals, &pane, &run, &root, path, fingerprint, shown.as_ref(), &trash);
                    answer["outcome"] = outcome.to_json();
                }
                ("accept", Some(path)) => {
                    answer["saved"] = json!(mighty_files::revert::accept_hunks(
                        originals,
                        &pane,
                        &run,
                        &root,
                        std::slice::from_ref(path),
                        Some(&fingerprints)
                    ));
                }
                ("acceptAll", _) => {
                    answer["saved"] = json!(mighty_files::revert::accept_hunks(originals, &pane, &run, &root, &paths, None));
                }
                _ => return Value::Null,
            }
            if let Some(path) = &path {
                answer["review"] = mighty_files::revert::hunk_review(originals, &pane, &run, &root, path).unwrap_or(Value::Null);
            }
            answer["items"] = json!(
                mighty_files::revert::plan(originals, &pane, &run, &root)
                    .iter()
                    .map(mighty_files::revert::Item::to_json)
                    .collect::<Vec<_>>()
            );
            answer
        })
        .await
        .map_err(|e| e.to_string())?;
        crate::review::changed(&host);
        Ok(answer)
    });
    // Resolved again at the click: the workspace or the file may have changed while the bubble was open.
    methods.add("referenceOpen", |host: Arc<Host>, args| async move {
        let Some(ReferenceScope { root, path, .. }) = reference_scope(&host, &args).await else { return Ok(json!(false)) };
        let files = state(&host)?;
        let Some(path) = resolve_file(path, root).await else {
            return Ok(json!(false));
        };
        if args.get("petOrigin").is_some() && reference_root(&host.view(), &args).is_none() {
            return Ok(json!(false));
        }
        Ok(json!(desktop(&files, move |desktop| desktop.open(&path).unwrap_or(false)).await.unwrap_or(false)))
    });
    methods.add("referenceReveal", |host: Arc<Host>, args| async move {
        let Some(ReferenceScope { root, path, .. }) = reference_scope(&host, &args).await else { return Ok(Value::Null) };
        let files = state(&host)?;
        if let Some(path) = resolve(path, root).await
            && (args.get("petOrigin").is_none() || reference_root(&host.view(), &args).is_some())
            && let Some(Err(error)) = desktop(&files, move |desktop| desktop.reveal(&path)).await
        {
            banner(&host, error.to_string());
        }
        Ok(Value::Null)
    });
    // The size a drag left, every pane's (none: 420 wide and as tall as the room), kept as ReferencePreview.BubbleSize keeps it.
    methods.add("referenceSize", |host: Arc<Host>, args| async move {
        let (width, height) = reference::bubble_size(number(&args, "width"), number(&args, "height"));
        host.view().update(|state| {
            state.reference_bubble_width = width;
            state.reference_bubble_height = height;
        })?;
        Ok(Value::Null)
    });
    // An HTML file as a page: its folder served under a name of its own for the sandboxed frame the page draws, so its css, scripts
    // and pictures beside it load; or a film's address for the page's player (MC-562). `reference` says the file is a
    // reference bubble's (the pane's run folder), not a files pane's.
    methods.add("htmlFrame", |host: Arc<Host>, args| async move {
        let pet = args.get("petOrigin").is_some();
        if pet && !flag(&args, "reference") {
            return Ok(Value::Null);
        }
        let (root, path) = if flag(&args, "reference") {
            reference_scope(&host, &args).await.map(|scope| (scope.root, scope.path)).unzip()
        } else {
            (files_target(&host, &args)?.map(|(_, root)| root), path_arg(&args))
        };
        let (Some(root), Some(path)) = (root, path) else { return Ok(Value::Null) };
        let Some(file) = resolve_file(path, root.clone()).await else { return Ok(Value::Null) };
        let shown = file
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .is_some_and(|e| if flag(&args, "video") { mighty_files::classify::is_video(&e) } else { e == "html" || e == "htm" });
        if !shown || (pet && reference_root(&host.view(), &args).as_ref() != Some(&root)) {
            return Ok(Value::Null);
        }
        let files = state(&host)?;
        let scheme = frame_scheme(&host.app);
        Ok(html_address(&files, Path::new(&root), &file, scheme).map_or(Value::Null, Value::from))
    });
    // The picture viewer's buttons (src/pictures/PictureViewer.tsx): the picture named as its thumbnail or tile was fetched, read and
    // checked again and handed to the viewer's own actions. Answers null when done, else the failure's words.
    methods.add("imageAction", |host: Arc<Host>, args| async move {
        let Some(name) = text(&args, "action").filter(|a| matches!(*a, "copy" | "save" | "reveal" | "openDefault")).map(str::to_string)
        else {
            return Ok(Value::Null);
        };
        let Some(pane_id) = text(&args, "paneId").map(str::to_string) else { return Ok(Value::Null) };
        let found = {
            let mut view = host.view();
            match crate::panes::ensure(&mut view, Some(&pane_id)) {
                Err(error) => Err(error),
                Ok(_) => {
                    let pane = view.snapshot.session(&pane_id).cloned().ok_or_else(|| "Session not found.".to_string())?;
                    let root = reference_root(&view, &args).or_else(|| local_path(&view.snapshot, pane.workspace_id()));
                    let action = match text(&args, "hash") {
                        Some(hash) => pane
                            .logs()
                            .iter()
                            .flat_map(|e| e.images.iter().flatten().flatten())
                            .find(|i| i.hash.as_deref() == Some(hash))
                            .map(|image| PictureAction { value: image.source.clone().unwrap_or_default(), image: Some(image.clone()) }),
                        None => gallery_image(&pane, &crate::history::loaded(&host, &pane), root.as_deref(), &args),
                    };
                    Ok((action, root))
                }
            }
        };
        let (action, root) = match found {
            Ok(found) => found,
            Err(error) => return Ok(json!(error)),
        };
        let Some(action) = action else { return Ok(json!(host.locale.get("images.missing"))) };
        let files = state(&host)?;
        match picture_action(&host, &files, action, root, &name).await {
            Ok(()) => Ok(Value::Null),
            Err(error) => Ok(json!(error)),
        }
    });
}

/// C# `workMapOpenFile`'s files part (MainWindow.WorkMap.cs:45-56), for the work map's page method: a changed file opened in the
/// workspace's files pane, revealed and selected there and previewed (the page hears `{kind:'files', paneId, path}` and reads the
/// tree again). False when a dialog is open, the path is empty or does not resolve inside the local workspace.
pub async fn open_file_in_pane(host: &Arc<Host>, workspace_id: &str, path: &str) -> Result<bool, String> {
    let path = path.replace('\\', "/");
    let root = {
        let view = host.view();
        if view.dialog_open || path.is_empty() {
            return Ok(false);
        }
        local_path(&view.snapshot, workspace_id)
    };
    let Some(root) = root else { return Ok(false) };
    if resolve(path.clone(), root.clone()).await.is_none() {
        return Ok(false);
    }
    let files = state(host)?;
    let mut folders = with_tree(&files, workspace_id, |tree| {
        if let Some((parent, _)) = path.rsplit_once('/')
            && !parent.is_empty()
        {
            tree.reveal(parent);
        }
        tree.selected_path = Some(path.clone());
        tree.preview_path = Some(path.clone());
        tree.expanded.iter().filter(|p| path.starts_with(&format!("{p}/"))).cloned().collect::<Vec<_>>()
    });
    // The view's guard ends with the statement: `banner` takes the view again.
    let opened = open_files_pane(&mut host.view(), &host.locale, Some(workspace_id));
    if let Err(message) = opened {
        banner(host, message);
    }
    folders.sort_by_key(|p| p.len());
    for folder in folders {
        load_folder(host, &files, workspace_id, &root, &folder).await;
    }
    let message = json!({"kind": "files", "paneId": pane::pane_id(workspace_id), "path": path});
    host.push(&host.view(), "files", message.to_string());
    Ok(true)
}

/// C# `WebGalleryImage`: a diagram tile's picture, its item named by run, step and id; `older` the pane's runs read back from its session
/// record (history.rs), whose tiles the diagram draws too.
fn gallery_image(pane: &RunSession, older: &[MightyGraphRun], root: Option<&str>, args: &Value) -> Option<PictureAction> {
    let locator = crate::mighty::locate;
    let page = MightyPane::images(pane, older, text(args, "runId").unwrap_or(""), text(args, "step").unwrap_or(""), true, root, &locator)?;
    let id = text(args, "id").unwrap_or("");
    page.shown.into_iter().find(|item| item.id == id).map(|item| PictureAction { value: item.source, image: item.stored })
}

/// Every load, one after another (C# `Task.WhenAll` reads them at once; the tree ends the same).
async fn futures_join<F: std::future::Future<Output = ()>>(loads: impl Iterator<Item = F>) {
    for load in loads {
        load.await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// MC-490: only a path the pane's own transcript named (its log, a run's entries or final answer, an older run it loaded) may be
    /// read from outside its folder; a path the transcript names only as part of a longer one does not count.
    #[test]
    fn a_file_outside_the_folder_must_be_named_by_the_panes_own_transcript() {
        use mighty_core::Wire;
        let entry = |text: &str| serde_json::json!({"id": "e", "kind": "assistant", "text": text, "timestamp": "t"});
        let pane = RunSession::read(&serde_json::json!({
            "id": "p", "kind": "codex", "workspaceId": "w", "createdAt": "t",
            "logs": [entry("시안: [index](/tmp/mock/index.html)")],
            "graphRuns": [{"id": "r", "status": "completed", "finalOutput": "결과는 `/tmp/out/report.md:12` 입니다.",
                "rootEntries": [entry("/tmp/root/a.png")]}]
        }))
        .unwrap();
        let older = MightyGraphRun::read(&serde_json::json!({"id": "o", "status": "completed", "finalOutput": "/tmp/old/b.svg"})).unwrap();
        assert!(session_names(&pane, &[], "/tmp/mock/index.html"));
        assert!(session_names(&pane, &[], "/tmp/out/report.md"));
        assert!(session_names(&pane, &[], "/tmp/root/a.png"));
        assert!(!session_names(&pane, &[], "/tmp/old/b.svg"));
        assert!(session_names(&pane, std::slice::from_ref(&older), "/tmp/old/b.svg"));
        assert!(!session_names(&pane, &[], "/tmp/mock/index.htm"), "a prefix of a named path is not named");
        assert!(!session_names(&pane, &[], "/etc/hosts"));
    }

    #[test]
    fn answer_thumbnail_is_a_bounded_png_for_vectors_and_bitmaps() {
        let drawing =
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="600"><rect width="1200" height="600" fill="blue"/></svg>"#;
        let vector = answer_thumbnail(drawing, true).unwrap();
        let original = raster::svg_png(drawing, 1200, false).unwrap().png;
        let bitmap = answer_thumbnail(&original, false).unwrap();
        for png in [vector, bitmap] {
            let size = raster::bitmap_size(&png).unwrap();
            assert_eq!((size.width, size.height), (480, 240));
            assert!(png.starts_with(b"\x89PNG"));
        }
        assert!(answer_thumbnail(b"not a bitmap", false).is_none());
    }

    /// A frame's address and its page's policy follow the page's scheme (`use_https_scheme` moves the custom protocol too) and scope to
    /// the exact requested host rather than wildcarding every previewed folder.
    #[test]
    fn frames_follow_the_page_scheme() {
        let host = format!("h1{}", frames::HOST_SUFFIX);
        let upper = format!("H1{}", frames::HOST_SUFFIX.to_ascii_uppercase());
        if cfg!(windows) {
            assert_eq!(frame_origin("http", &host), "http://mightyhtml.h1.html.mighty.invalid");
            assert_eq!(frame_origin("https", &host), "https://mightyhtml.h1.html.mighty.invalid");
            let http = frame_policy("http", &host);
            let https = frame_policy("https", &host);
            assert!(http.starts_with("sandbox allow-scripts; default-src 'none';"));
            assert!(http.contains("connect-src 'none'; frame-src http://mightyhtml.h1.html.mighty.invalid; object-src 'none'"));
            assert!(https.contains("frame-src https://mightyhtml.h1.html.mighty.invalid;"));
            assert!(http.contains("script-src 'self' http://mightyhtml.h1.html.mighty.invalid 'unsafe-inline'"));
            assert!(!http.contains("*.html.mighty.invalid"), "policy must not wildcard all frame hosts: {http}");
            assert_eq!(frame_policy("http", &upper), http, "host casing is normalized");
        } else {
            assert_eq!(frame_origin("http", &host), "mightyhtml://h1.html.mighty.invalid");
            let policy = frame_policy("http", &host);
            assert!(policy.starts_with("sandbox allow-scripts; default-src 'none';"));
            assert!(policy.contains("connect-src 'none'; frame-src mightyhtml://h1.html.mighty.invalid; object-src 'none'"));
            assert!(policy.contains("script-src 'self' mightyhtml://h1.html.mighty.invalid 'unsafe-inline'"), "{policy}");
            assert!(!policy.contains("mightyhtml: ") && !policy.contains("mightyhtml:;"), "policy must scope to exact host: {policy}");
            assert_eq!(frame_policy("http", &upper), policy, "host casing is normalized");
        }
        let other = format!("h2{}", frames::HOST_SUFFIX);
        assert_ne!(frame_policy("http", &host), frame_policy("http", &other));
        assert!(!frame_policy("http", &host).contains(&other));
    }

    /// P0-SEC-2: every `200` response from `mightyhtml` (including `.svg` and `.xml` active documents) carries the host-scoped CSP.
    #[test]
    fn every_mightyhtml_response_carries_host_scoped_csp() {
        let host = format!("h1{}", frames::HOST_SUFFIX);
        let expected_csp = frame_policy("http", &host);
        for media_type in ["text/html", "image/svg+xml", "application/xml", "text/javascript", "text/css", "image/png"] {
            let response = frame_response(frames::Served { bytes: b"body".to_vec(), media_type, part: None }, "http", &host);
            assert_eq!(response.status(), 200);
            assert_eq!(response.headers().get("Content-Type").and_then(|v| v.to_str().ok()), Some(media_type));
            assert_eq!(response.headers().get("X-Content-Type-Options").and_then(|v| v.to_str().ok()), Some("nosniff"));
            assert_eq!(response.headers().get("Cache-Control").and_then(|v| v.to_str().ok()), Some("no-store"));
            assert_eq!(
                response.headers().get("Content-Security-Policy").and_then(|v| v.to_str().ok()),
                Some(expected_csp.as_str()),
                "{media_type} must receive host-scoped CSP"
            );
        }
    }

    /// MC-562: a part of a film says which bytes it is; a whole film only that parts may be asked for.
    #[test]
    fn a_film_answers_with_its_range() {
        let host = format!("h1{}", frames::HOST_SUFFIX);
        let film = |whole| {
            let part = Some(frames::Part { start: 10, total: 100, whole });
            frame_response(frames::Served { bytes: vec![0; 5], media_type: "video/mp4", part }, "http", &host)
        };
        let header = |response: &tauri::http::Response<Vec<u8>>, name: &str| {
            response.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_string)
        };
        let part = film(false);
        assert_eq!(part.status(), 206);
        assert_eq!(header(&part, "Content-Range").as_deref(), Some("bytes 10-14/100"));
        assert_eq!(header(&part, "Content-Length").as_deref(), Some("5"));
        assert_eq!(header(&part, "Content-Security-Policy"), Some(frame_policy("http", &host)));
        let whole = film(true);
        assert_eq!((whole.status().as_u16(), header(&whole, "Content-Range")), (200, None));
        assert_eq!(header(&whole, "Accept-Ranges").as_deref(), Some("bytes"));
    }

    /// An untrusted drawing that does not end in time is a failure for the page; one that ends answers.
    #[tokio::test]
    async fn untrusted_drawings_are_waited_for_a_bounded_time() {
        let slow = bounded_by(Duration::from_millis(50), || std::thread::sleep(Duration::from_secs(2))).await;
        assert!(slow.is_none(), "past its time");
        assert_eq!(bounded_by(Duration::from_secs(5), || 7).await, Some(7));
        assert_eq!(bounded_by(Duration::from_secs(5), || -> i32 { panic!("a drawing that panics") }).await, None);
    }
}
