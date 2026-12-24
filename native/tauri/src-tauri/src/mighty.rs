//! The Mighty views' page methods and push (C# MainWindow.WebShell.Mighty.cs): `mightyVisible` starts and stops a pane's pushes,
//! [`flush`] projects each shown pane at most once per 120 ms tick (a pane whose record changed, one a page method marked, and every
//! one each eighth tick) with mighty-graph's `view::project` and sends only what changed (`MightyPushes`); the page's methods change
//! the pane's record or its view's state (`MightyPane`) and mark it. The result files a projection names are looked through off the
//! page's thread and handed back (`LookThroughResultFiles`); a step's pictures are read from the picture cache, the workspace or the
//! inline data (`mightyImages`). A log picture is served on page_logs.rs's protocol (MC-330).
//!
//! The session record's older requests and the history block's words come from history.rs (`mightyLoadOlder` reads the next chunk); the
//! background runs' last output lines from tails.rs (`BackgroundOutputFor`); the background Ouroboros executions' blocks from
//! ouroboros.rs (`WatchOuroboros`, `mightyOpenDashboard`); the custom agents the blocks name are read off the page's thread
//! ([`definitions_for`], C# `FlowDefinitions`). The guided style comes in empty (W9-D's).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};

use mighty_composer::images as pictures;
use mighty_core::graph::{GraphBlockSize, MightyGraphRun};
use mighty_core::model::RunSession;
use mighty_graph::agent_definitions::{self, AgentDefinition, DiskFiles};
use mighty_graph::images::AgentImageLocation;
use mighty_graph::result_files::{self, StdFiles};
use mighty_graph::view::{MightyPane, MightyProjection, Sources, project};
use mighty_graph::{layout, ouroboros_execution, view_model};
use serde_json::{Value, json};

use crate::composer::{change, session};
use crate::host::{Host, Registry, View, lock};
use crate::methods::{flag, number, text};
use crate::panes::{self, ensure};

/// The largest picture the page is sent (`mightyImages`, C#'s 8 MB).
const IMAGE_LIMIT: usize = 8 * 1024 * 1024;

/// The image path rule (`AgentImagePaths.Locate`) as mighty-graph reads it: mighty-composer's reading of the file system.
pub fn locate(source: &str, root: Option<&str>) -> AgentImageLocation {
    let temporary = pictures::temporary_roots();
    match pictures::locate(source, root.map(Path::new), Some(&temporary)) {
        pictures::AgentImageLocation::File { path, root } => {
            AgentImageLocation::File { path: path.to_string_lossy().into_owned(), root: root.to_string_lossy().into_owned() }
        }
        pictures::AgentImageLocation::Inline { media_type, base64 } => AgentImageLocation::Inline { media_type, base64 },
        pictures::AgentImageLocation::Remote { url, .. } => AgentImageLocation::Remote { url },
        pictures::AgentImageLocation::Refused => AgentImageLocation::Refused,
    }
}

/// `LocalPath(DelegationPanes.RunWorkspace(pane, Workspace))`: the pane's run folder on this computer (a worktree/delegated
/// child's working folder when set, else the workspace's); none for a remote workspace's pane.
fn root_of(view: &View, pane: &RunSession) -> Option<String> {
    run_root_of(view, pane)
}

/// C# `WebImageUrl`: a picture as a data URL the page's policy allows (an SVG drawn to PNG, files.rs), or none (nothing read, more
/// than 8 MB, a kind the page does not draw).
fn image_url(data: Option<Vec<u8>>, media_type: &str) -> Option<String> {
    crate::files::web_image_url(data.filter(|d| !d.is_empty() && d.len() <= IMAGE_LIMIT), media_type)
}

/// The custom agents read for each pane's blocks, kept until their types or folder change (C# `flowDefinitions`, `flowDefinitionsKey`).
/// The definitions found, by agent type.
pub type Definitions = Arc<HashMap<String, AgentDefinition>>;

/// By pane: the key the definitions were read for (the folder and the sorted types) and what was found.
pub struct DefinitionsCache(Mutex<HashMap<String, (String, Definitions)>>);

/// The page's (C# `FlowDefinitions`); the phone keeps its own (phone.rs, `MobileFlowDefinitions`), whose runs may lack the older requests
/// the page draws: one cache for both would read again on every turn of either.
pub static PAGE_DEFINITIONS: LazyLock<DefinitionsCache> = LazyLock::new(DefinitionsCache::new);

impl DefinitionsCache {
    pub fn new() -> DefinitionsCache {
        DefinitionsCache(Mutex::new(HashMap::new()))
    }

    /// The pane's definitions as last read, without asking for a read.
    pub fn peek(&self, pane: &str) -> Definitions {
        lock(&self.0).get(pane).map(|(_, found)| found.clone()).unwrap_or_default()
    }
}

/// `FlowDefinitions(runs, root)`: the custom agents the blocks' types name (the working folder's `.claude/agents`, the user's, a
/// plugin's; read only, bounded, never through a link out — mighty-graph's `agent_definitions`), read off the caller's thread when the
/// types or the folder change; until then the last ones read. `loaded` hears when a read for the pane's current key landed; `alive`
/// keeps only the panes still open. Another computer's agents are not on this one: no root, no definitions.
pub fn definitions_for(
    cache: &'static DefinitionsCache,
    host: &Arc<Host>,
    pane: &str,
    runs: &[MightyGraphRun],
    root: Option<&str>,
    alive: impl Fn(&str) -> bool,
    loaded: fn(&Arc<Host>, &str),
) -> Definitions {
    let types = mighty_graph::flow::roles::types(runs);
    let mut sorted: Vec<&str> = types.iter().map(String::as_str).collect();
    sorted.sort_unstable();
    let key = format!("{}\n{}", root.unwrap_or(""), sorted.join("\n"));
    let mut panes = lock(&cache.0);
    panes.retain(|id, _| alive(id));
    // Nothing read yet: no key matches.
    let entry = panes.entry(pane.to_string()).or_insert_with(|| (String::from("\0"), Arc::default()));
    if entry.0 == key {
        return entry.1.clone();
    }
    entry.0 = key.clone();
    let Some(root) = root.filter(|_| !types.is_empty()).map(PathBuf::from) else {
        entry.1 = Arc::default();
        return entry.1.clone();
    };
    let held = entry.1.clone();
    drop(panes);
    let (host, pane) = (host.clone(), pane.to_string());
    tauri::async_runtime::spawn_blocking(move || {
        let home = PathBuf::from(crate::accounts::home());
        let config = agent_definitions::config_directory(&home, None);
        let found = agent_definitions::load(&types, Some(&root), &config, agent_definitions::Cache::shared(), &DiskFiles);
        {
            let mut panes = lock(&cache.0);
            let Some(entry) = panes.get_mut(&pane).filter(|(held, _)| *held == key) else { return };
            entry.1 = Arc::new(found);
        }
        loaded(&host, &pane);
    });
    held
}

/// The pane's run folder on this computer (`LocalPath(DelegationPanes.RunWorkspace(pane, Workspace))`): a delegated child's worktree,
/// else the workspace's; none for a remote workspace's pane.
fn run_root_of(view: &View, pane: &RunSession) -> Option<String> {
    let workspace = view.snapshot.workspace(pane.workspace_id())?;
    let run = mighty_delegation::app_host::run_workspace(pane, workspace);
    run.remote.is_none().then(|| run.path().to_string())
}

/// Who a projection is for. The desktop page's push follows the session record's older requests, starts the Ouroboros reads and asks
/// for the custom agents; the browser's copy of the diagram (MC-503) only reads what those last gave the page, never moves the page's
/// state, leaves out `skip` more of the oldest runs than the page's window does and never draws the desktop's draft.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reader {
    Page,
    Web { skip: usize },
}

/// A projection and what it drew: the pane as projected (its window; for the browser, without its draft) and how many runs the
/// browser's copy left out beyond the page's window.
struct Projected {
    model: MightyProjection,
    pane: Arc<RunSession>,
    trimmed: usize,
}

/// `WebMightyModel(session)`: the pane's projection with what this host has of its sources.
fn projection(host: &Arc<Host>, view: &mut View, pane: &Arc<RunSession>) -> Option<MightyProjection> {
    let id = pane.id().to_string();
    // The pane view's state is lent to the projection, which reads the rest of the view, and put back.
    let mut state = std::mem::take(&mut view.panes.get_mut(&id)?.mighty);
    let projected = project_for(host, view, pane, &mut state, Reader::Page);
    if let Some(ui) = view.panes.get_mut(&id) {
        ui.mighty = state;
    }
    Some(projected.model)
}

/// MC-503: an agent pane's diagram for the browser, `{session, mighty, trimmed}` (mighty-remote's `flow_model`), projected from a copy
/// of the desktop's view state (a pane the desktop never showed: a fresh one), so the browser sees the blocks the desktop opened and
/// the desktop's state never moves. `shown`: the presentation the browser shows, else the pane's own. None: no such agent pane.
pub fn web_flow(host: &Arc<Host>, id: &str, skip: usize, shown: Option<&str>) -> Option<Value> {
    // A pane whose body is still on disk is read first, as the phone's routes read it.
    crate::bodies::ensure(host, &[id]);
    let projected = {
        let view = host.view();
        let pane = view.snapshot.session(id).filter(|p| p.kind() == "claude").cloned()?;
        let pane = presented(pane, shown);
        let mut state = view.panes.get(id).map(|ui| ui.mighty.clone()).unwrap_or_default();
        project_for(host, &view, &pane, &mut state, Reader::Web { skip })
    };
    Some(mighty_remote::phone::router::flow_model(&projected.pane, &projected.model, projected.trimmed))
}

/// MC-538: the pane as the browser presents it: a copy, so the desktop keeps the view it shows.
fn presented(pane: Arc<RunSession>, shown: Option<&str>) -> Arc<RunSession> {
    match shown {
        Some(mode) if mighty_graph::timeline::mode(&pane) != mode => Arc::new(MightyPane::set_presentation(&pane, mode)),
        _ => pane,
    }
}

/// The projection of `pane` over `state` for `reader`, with the view locked by the caller.
fn project_for(host: &Arc<Host>, view: &View, pane: &Arc<RunSession>, state: &mut MightyPane, reader: Reader) -> Projected {
    let id = pane.id().to_string();
    let web = reader != Reader::Page;
    let root = root_of(view, pane);
    let requests = panes::requests(host, &id);
    let styled_cards = crate::styles::card_flags(pane).0;
    let pending_plan =
        mighty_composer::cards::card_requests(&requests, styled_cards).first().is_some_and(|r| r.can_answer_plan && r.plan().is_some());
    let catalog: Vec<_> =
        host.runs().map(|r| r.catalog_of(pane.provider()).models.iter().map(|m| m.label_option()).collect()).unwrap_or_default();
    // `owner.BackgroundOutputFor(pane.Id)`: the background runs' last output lines (tails.rs).
    let tails = crate::tails::output_for(&id);
    let locator = locate;
    // The session record's older requests and the history block's words (history.rs, C# `GraphHistoryRuns`).
    let page_start = view.bridge.graph_start(pane);
    let start = match reader {
        Reader::Page => page_start,
        Reader::Web { skip } => web_start(page_start, skip, pane.graph_runs().len()),
    };
    let window;
    // The requests the window leaves out still count: the first one shown keeps its number in the whole pane.
    let earlier_requests = pane.graph_runs()[..start].iter().filter(|r| !r.is_notice()).count();
    let (pane, older, history) = if start > 0 || web {
        let mut shown = pane.with_windows(0, start);
        if web {
            shown.draft = None;
        }
        window = Arc::new(shown);
        if start > 0 {
            // The browser cannot load the older requests: its history block only says they are there.
            let history =
                mighty_graph::view::WebMightyHistory { text: host.locale.get("graph.history.load"), acts: !web, phase: "window".into() };
            (&window, Arc::default(), Some(history))
        } else {
            let (older, history) = crate::history::peek(host, pane);
            (&window, older, history)
        }
    } else {
        let (older, history) = crate::history::older(host, view, pane);
        (pane, older, history)
    };
    let runs: Vec<MightyGraphRun> = older.iter().chain(pane.graph_runs()).cloned().collect();
    let shown = mighty_graph::support::shown_runs(&runs, &host.locale);
    let run_root = run_root_of(view, pane);
    let alive = |pane: &str| view.snapshot.session(pane).is_some();
    let definitions = if web {
        PAGE_DEFINITIONS.peek(&id)
    } else {
        definitions_for(&PAGE_DEFINITIONS, host, &id, &shown, run_root.as_deref(), alive, |host, pane| {
            host.view().mighty.dirty(pane);
        })
    };
    // `OuroborosExecutionLinks.Extract(retained)`: read only in the diagram presentation, the AC lists of the opened blocks (ouroboros.rs).
    let links = ouroboros_execution::extract(pane.graph_runs());
    let executions: Vec<(String, String)> = links.iter().map(|l| (l.run_id.clone(), l.key())).collect();
    let lists: HashSet<String> = links
        .iter()
        .filter(|l| state.expanded.contains(&mighty_core::graph::node_id(&l.run_id, &format!("{}{}", layout::EXECUTION_SUFFIX, l.key()))))
        .map(|l| l.key())
        .collect();
    let diagram = mighty_graph::timeline::mode(pane) == "diagram";
    let dashboard = if web { crate::ouroboros::peek(host, &id, links) } else { crate::ouroboros::watch(host, &id, links, lists, diagram) };
    // The pane's guided style (styles.rs, W9-D: C# `activeStyle`, `GuidedPhase`, `EffectivePhase`, `RequestPrefix`).
    let styled = crate::styles::source(host, pane);
    let prefix = |input: &str| styled.as_ref().and_then(|s| s.request_prefix(input));
    let style = styled.as_ref().map(|s| mighty_graph::view::StyleSource {
        name: s.style.manifest.name(),
        phase_title: s.phase.as_ref().map(|p| p.title.as_str()),
        request_prefix: &prefix,
    });
    let sources = Sources {
        older: &older,
        history,
        pending_plan,
        executions: &executions,
        dashboard: &dashboard,
        root: root.as_deref(),
        images: &locator,
        tails: &tails,
        definitions: &definitions,
        catalog: Some(&catalog),
        style,
        animations: true,
        zone: None,
        earlier_requests,
    };
    let model = project(pane, state, &sources, &host.locale);
    Projected { model, pane: pane.clone(), trimmed: start - page_start }
}

/// The first of `runs` runs the browser's copy draws: `skip` past the page's window, never before it, and the newest run always.
fn web_start(page_start: usize, skip: usize, runs: usize) -> usize {
    page_start.max(page_start.saturating_add(skip).min(runs.saturating_sub(1)))
}

/// One 120 ms tick of the Mighty pushes (C# `FlushWebMighty`).
pub fn flush(host: &Arc<Host>) {
    if !host.is_ready() {
        return;
    }
    let mut view = host.view();
    if !view.ready || view.mighty.shown().next().is_none() {
        return;
    }
    let sessions = view.snapshot.sessions().to_vec();
    for pane in view.mighty.due(&sessions) {
        let id = pane.id().to_string();
        if !view.panes.contains_key(&id) {
            continue;
        }
        let Some(model) = projection(host, &mut view, &pane) else { continue };
        if let Some(message) = view.mighty.message(&id, &model) {
            host.push(&view, "mighty", message.to_string());
        }
        // LookThroughResultFiles: the files a finished result names, read off the page's thread.
        let lookups = view.panes.get_mut(&id).map(|u| u.mighty.take_result_file_lookups()).unwrap_or_default();
        let root = root_of(&view, &pane);
        for lookup in lookups {
            let (host, id, root) = (host.clone(), id.clone(), root.clone());
            tauri::async_runtime::spawn_blocking(move || {
                let texts = view_model::result_texts(&lookup.run);
                // Case follows the folder's volume (APFS ignores it as installed, a case-sensitive volume does not).
                let ignores_case = root.as_deref().is_some_and(|r| crate::platform::names_ignore_case(std::path::Path::new(r)));
                let files = result_files::files_in(&texts, root.as_deref(), &StdFiles { ignores_case });
                let mut view = host.view();
                if let Some(ui) = view.panes.get_mut(&id) {
                    ui.mighty.found_result_files(lookup.run.id(), lookup.key, files);
                }
                view.mighty.dirty(&id);
            });
        }
    }
}

/// A page method changed what the pane's projection reads (`MightyDirty`).
fn dirty(view: &mut View, id: &str) {
    view.mighty.dirty(id);
}

pub fn register(methods: &mut Registry) {
    methods.add("mightyVisible", |host: Arc<Host>, args| async move {
        let mut view = host.view();
        if flag(&args, "visible") {
            let id = ensure(&mut view, text(&args, "paneId"))?;
            view.mighty.visible(&id, true);
            panes::ui(&mut view, &id)?.mighty.set_shown(true);
        } else if let Some(id) = text(&args, "paneId") {
            view.mighty.visible(id, false);
            if let Some(ui) = view.panes.get_mut(id) {
                ui.mighty.set_shown(false);
            }
            // `WebMightyShown(false)`: the dashboard's reads of its executions stop.
            crate::ouroboros::hidden(id);
        }
        Ok(Value::Null)
    });
    methods.add("mightySetPresentation", |host: Arc<Host>, args| async move {
        let mut view = host.view();
        let id = ensure(&mut view, text(&args, "paneId"))?;
        let mode = text(&args, "mode").unwrap_or("diagram").to_string();
        change(&mut view, &id, |p| MightyPane::set_presentation(p, &mode))?;
        dirty(&mut view, &id);
        Ok(Value::Null)
    });
    methods.add("mightySaveSize", |host: Arc<Host>, args| async move {
        let mut view = host.view();
        let id = ensure(&mut view, text(&args, "paneId"))?;
        let pane = session(&view, &id)?;
        let size = match (number(&args, "width"), number(&args, "height")) {
            (Some(width), Some(height)) => Some(GraphBlockSize { width, height }),
            _ => None,
        };
        let node = text(&args, "nodeId").unwrap_or("").to_string();
        let target = text(&args, "target").unwrap_or("block").to_string();
        let older = crate::history::loaded(&host, &pane);
        let next = panes::ui(&mut view, &id)?.mighty.save_size(&pane, &node, &target, size, &older);
        if let Some(next) = next {
            change(&mut view, &id, |_| next)?;
        }
        dirty(&mut view, &id);
        Ok(Value::Null)
    });
    methods.add("mightyExpand", |host: Arc<Host>, args| async move {
        let mut view = host.view();
        let id = ensure(&mut view, text(&args, "paneId"))?;
        let pane = session(&view, &id)?;
        let next = panes::ui(&mut view, &id)?.mighty.expand(&pane, text(&args, "nodeId").unwrap_or(""), flag(&args, "expanded"));
        change(&mut view, &id, |_| next)?;
        dirty(&mut view, &id);
        Ok(Value::Null)
    });
    methods.add("mightyResultFiles", |host: Arc<Host>, args| async move {
        let mut view = host.view();
        let id = ensure(&mut view, text(&args, "paneId"))?;
        panes::ui(&mut view, &id)?.mighty.result_files(text(&args, "runId"));
        dirty(&mut view, &id);
        Ok(Value::Null)
    });
    // A file's change in one step of a request, as its result's list shows it: a unified diff between the step's two snapshots
    // (mighty-run checkpoints.rs), read from the app's own store; null when it cannot be read.
    methods.add("mightyCheckpointDiff", |host: Arc<Host>, args| async move {
        let folder = {
            let view = host.view();
            let id = text(&args, "paneId").unwrap_or_default().to_string();
            mighty_run::checkpoints::folder_of(&view.snapshot, &id)
        };
        let (Some(folder), Some(snapshots)) = (folder, crate::runs::SNAPSHOTS.get()) else { return Ok(Value::Null) };
        let (base, tree, path) = (text(&args, "base").unwrap_or(""), text(&args, "tree").unwrap_or(""), text(&args, "path").unwrap_or(""));
        let diff = snapshots.file_diff(&folder, base, tree, path, text(&args, "oldPath")).await;
        Ok(diff.map(Value::String).unwrap_or(Value::Null))
    });
    // LoadOlderGraphHistory: the next older chunk of the session record, read off the page's thread (history.rs).
    methods.add("mightyLoadOlder", |host: Arc<Host>, args| async move {
        let mut view = host.view();
        let id = ensure(&mut view, text(&args, "paneId"))?;
        let pane = session(&view, &id)?;
        if !view.bridge.extend_graph(&pane) {
            crate::history::load_older(&host, &mut view, &id);
        }
        dirty(&mut view, &id);
        Ok(Value::Null)
    });
    methods.add("mightyImages", |host: Arc<Host>, args| async move {
        let (pane, root) = {
            let mut view = host.view();
            let id = ensure(&mut view, text(&args, "paneId"))?;
            let pane = session(&view, &id)?;
            let root = root_of(&view, &pane);
            (pane, root)
        };
        let locator = locate;
        let older = crate::history::loaded(&host, &pane);
        let Some(page) = MightyPane::images(
            &pane,
            &older,
            text(&args, "runId").unwrap_or(""),
            text(&args, "step").unwrap_or(""),
            flag(&args, "expanded"),
            root.as_deref(),
            &locator,
        ) else {
            return Ok(Value::Null);
        };
        let cache = host.engine()?.images.clone();
        // The tiles' SVGs are drawn here: bounded as any untrusted drawing (past it, no tile).
        let tiles = crate::files::bounded(move || {
            page.shown
                .iter()
                .map(|item| {
                    let (data, kind) = match (&item.stored, &item.located) {
                        (Some(stored), _) => (cache.data(stored), stored.media_type.clone()),
                        (None, Some(AgentImageLocation::File { path, root })) => (
                            pictures::read_located(&PathBuf::from(path), &PathBuf::from(root)).ok(),
                            pictures::media_type_for_file_name(path).map(str::to_string),
                        ),
                        (None, Some(AgentImageLocation::Inline { media_type, base64 })) => {
                            (pictures::decode_base64(base64).ok(), Some(media_type.clone()))
                        }
                        _ => (None, None),
                    };
                    let url = image_url(data, kind.as_deref().unwrap_or("image/png"));
                    let mut tile = json!({"id": item.id, "alt": item.alt});
                    if let Some(url) = url {
                        tile["url"] = Value::from(url);
                    }
                    tile
                })
                .collect::<Vec<_>>()
        })
        .await
        .unwrap_or_default();
        Ok(json!({"count": page.count, "tiles": tiles}))
    });
    methods.add("mightyTimelineFlip", |host: Arc<Host>, args| async move {
        let mut view = host.view();
        let id = ensure(&mut view, text(&args, "paneId"))?;
        panes::ui(&mut view, &id)?.mighty.timeline_flip(text(&args, "runId").unwrap_or(""));
        dirty(&mut view, &id);
        Ok(Value::Null)
    });
    methods.add("mightyLogCollapsed", |host: Arc<Host>, args| async move {
        let mut view = host.view();
        let id = ensure(&mut view, text(&args, "paneId"))?;
        let collapsed = flag(&args, "collapsed");
        change(&mut view, &id, |p| MightyPane::log_collapsed(p, collapsed))?;
        dirty(&mut view, &id);
        Ok(Value::Null)
    });
    // `WebOpenDashboard(key)`: the run's page on the loopback dashboard, started first when nothing answers, in the system's browser
    // (ouroboros.rs; never in a smoke run).
    methods.add("mightyOpenDashboard", |host: Arc<Host>, args| async move {
        let (id, key) = {
            let mut view = host.view();
            let id = ensure(&mut view, text(&args, "paneId"))?;
            let key = panes::ui(&mut view, &id)?.mighty.open_dashboard(text(&args, "key").unwrap_or("")).map(|(_, key)| key.clone());
            dirty(&mut view, &id);
            (id, key)
        };
        if let Some(key) = key {
            crate::ouroboros::open(&host, &id, &key).await;
        }
        Ok(Value::Null)
    });
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use mighty_core::model::RunSession;

    use super::{presented, web_start};

    #[test]
    fn the_browsers_view_is_a_copy_of_the_pane() {
        let pane = Arc::new(RunSession { kind: Some("claude".into()), provider: Some("claude".into()), ..RunSession::default() });
        let mode = |pane: &RunSession| mighty_graph::timeline::mode(pane).to_owned();
        assert_eq!(mode(&presented(pane.clone(), Some("timeline"))), "timeline");
        assert_eq!(mode(&pane), "diagram", "the desktop's pane keeps its own");
        assert!(Arc::ptr_eq(&presented(pane.clone(), None), &pane), "without a view, the pane as it is");
        let timeline = Arc::new(RunSession { graph_view_mode: Some("timeline".into()), ..(*pane).clone() });
        assert_eq!(mode(&presented(timeline, Some("diagram"))), "diagram");
    }

    #[test]
    fn the_browsers_window_starts_past_the_pages_and_keeps_the_newest_run() {
        assert_eq!(web_start(0, 0, 5), 0, "the page's window as it is");
        assert_eq!(web_start(2, 0, 40), 2, "never more than the page draws");
        assert_eq!(web_start(2, 3, 40), 5);
        assert_eq!(web_start(2, 100, 40), 39, "the newest run stays");
        assert_eq!(web_start(0, 4, 0), 0, "a pane without runs");
    }
}
