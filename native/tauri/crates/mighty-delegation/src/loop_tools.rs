//! MC-276: the programs a loop's checks run from folders git does not list. The guard reads git's files, so a `pytest` the agent writes
//! into an ignored `.venv` (or a new `.venv` with a `pyvenv.cfg` beside it), or a `node_modules/.bin/vitest` it rewrites, would make a
//! check pass without a test. Each Python virtual environment and `node_modules` the criteria's folders reach (as
//! [`crate::dependencies::venvs_wanted`] and [`crate::dependencies::wanted`] find them) has its programs (`bin`, Windows `Scripts`,
//! `.bin`), its `pyvenv.cfg` and its packages' startup files (a `.pth` that runs code, `sitecustomize.py`) fingerprinted at the
//! loop's start ([`snapshot`]) and compared before each check ([`changes`]).
//!
//! MC-309: extends the guard to catch six additional bypasses:
//! 1. Package code loaded by a program (`site-packages` distribution files via `*.dist-info/RECORD`, Node package `package.json` +
//!    `dist/`/`lib/`/`build/` runnable files, capped by file count and size with a partial-hash note).
//! 2. Workspace sub-folder `node_modules/.bin` below a criterion's folder (bounded depth, skipping nested `node_modules`).
//! 3. `.bin` shim scripts (pnpm sh shims, npm/pnpm Windows `.cmd` and `.ps1` shims) followed to the target script they run.
//! 4. `*.dist-info/entry_points.txt` (`[pytest11]` and `[console_scripts]`) in every venv's `site-packages`.
//! 5. `.pth` path lines: `sitecustomize.py` / `usercustomize.py` in any folder a `.pth` adds to `sys.path`.
//!
//! MC-278: a venv [`crate::dependencies::link_venvs`] linked shares the person's packages, so `uv sync` or `pip install -e .` in the
//! worktree rewrites the person's editable install (its `.pth`, `direct_url.json`, …) to point at the worktree, which is deleted when
//! the loop's bot goes. Those files are kept at the start and put back when they point at the worktree ([`heal`]).

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::Read as _;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

/// The most bytes of one program read for its fingerprint (past it, its size stands for the rest).
const MAXIMUM_HASHED_BYTES: u64 = 64 * 1024 * 1024;
/// The largest file of the person's environment kept to be put back (a `.pth`, a `direct_url.json`, a script: a few hundred bytes).
const MAXIMUM_KEPT_BYTES: u64 = 256 * 1024;
/// MC-309: current snapshot schema version (`0` for pre-MC-309 baselines, `1` with packages/shims/entry_points/pth-targets/workspaces).
const SNAPSHOT_VERSION: u8 = 1;
/// MC-309: maximum sub-folder depth below a criterion's folder when discovering workspace `node_modules`.
const MAXIMUM_WORKSPACE_DEPTH: usize = 3;
/// MC-309: maximum workspace/package directories (folders holding `package.json` or `node_modules`) counted per base.
const MAXIMUM_WORKSPACE_DIRS: usize = 20_000;
/// MC-309: hard safety cap on raw directories inspected during workspace discovery so pathological trees still terminate quickly.
const MAXIMUM_WORKSPACE_RAW_DIRS: usize = 100_000;
/// MC-309: maximum directory entries visited while walking one package folder.
const MAXIMUM_PACKAGE_DIR_ENTRIES: usize = 4_096;
/// MC-309: maximum package code files hashed per package (Python distribution or Node package).
const MAXIMUM_PACKAGE_FILES: usize = 300;
/// MC-309: maximum package code bytes hashed per package (32 MiB).
const MAXIMUM_PACKAGE_BYTES: u64 = 32 * 1024 * 1024;
/// MC-309: maximum package code files hashed across non-target fallback packages in one snapshot.
const MAXIMUM_TOTAL_PACKAGE_FILES: usize = 2_000;
/// MC-309: maximum package code bytes hashed across non-target fallback packages in one snapshot (128 MiB).
const MAXIMUM_TOTAL_PACKAGE_BYTES: u64 = 128 * 1024 * 1024;

fn is_zero_u8(v: &u8) -> bool {
    *v == 0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PlaceKind {
    Venv,
    NodeModules,
}

/// A folder a check finds programs in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Place {
    /// Relative to the loop's folder, `/` between its parts: `server/.venv`, `node_modules`.
    pub path: String,
    /// The folder whose checks reach it (it and every folder below it): `server`, or "" for the top.
    pub owner: String,
    pub kind: PlaceKind,
    /// A venv's place: it was a virtual environment at the start.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub present: bool,
    /// MC-309: a workspace sub-folder `node_modules` below a criterion's folder (criteria at or above `owner` reach it too).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub below: bool,
}

/// MC-309: a package whose code exceeded the per-package or total cap, so only the first sorted files were hashed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PartialPackage {
    /// Relative to the loop's folder (`node_modules/vitest`, `.venv/lib/python3.12/site-packages/pip-24.0.dist-info`).
    pub path: String,
    /// How many files of this package were hashed before hitting the cap.
    pub hashed_files: usize,
    /// Clear note explaining why hashing stopped early (`"too big, hashed partially (...)"`).
    pub note: String,
    /// True when this package belongs to a criterion's own tool (or a pytest11 plugin / `.pth` startup module).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub criterion_tool: bool,
}

/// MC-309: one command criterion's folder (`None`: the top) and command string, used to focus package-code hashing on the tools the
/// criteria actually run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CriterionInput {
    pub cwd: Option<String>,
    pub command: Option<String>,
}

/// MC-278: a file of the person's own environment that a worktree's linked venv reaches, as it was at the start.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Kept {
    /// A link's target, as written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub executable: bool,
}

/// MC-278: the person's environment a worktree's venv links to, and its files that an install from the worktree rewrites.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Shared {
    /// The worktree's place (`server/.venv`).
    pub place: String,
    /// The person's environment (absolute).
    pub root: String,
    /// Relative to `root`, `/` between its parts.
    pub files: BTreeMap<String, Kept>,
}

/// What the loop's checks could run at its start.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tools {
    #[serde(default)]
    pub places: Vec<Place>,
    /// Each program, `pyvenv.cfg`, startup file, `entry_points.txt`, shim target and package code file found in them and its fingerprint.
    #[serde(default)]
    pub programs: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shared: Vec<Shared>,
    /// Read as on Windows (`Scripts`, `Lib`, names without their case).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub windows: bool,
    /// MC-309: packages that hit the file-count or byte cap and were hashed partially.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub partial: Vec<PartialPackage>,
    /// MC-309: normalized criterion base folders (`""` for the top) used for workspace sub-folder discovery.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bases: Vec<String>,
    /// MC-309: criterion bases that already hit the workspace folder cap at snapshot time (not re-reported unless newly capped).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub capped_bases: Vec<String>,
    /// MC-309: normalized program names extracted from the criteria's commands (empty when no commands were given).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub targets: Vec<String>,
    /// MC-309: true when at least one criterion ran a wrapper/opaque command or matched no bin in any place, falling back to tracking
    /// all bins on the shared budget (with any matched `targets` hashed first).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub track_all: bool,
    /// MC-309: snapshot version (`0` for pre-MC-309 baselines, `1` for MC-309).
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub version: u8,
}

impl Tools {
    pub fn is_empty(&self) -> bool {
        self.places.is_empty()
    }
}

/// MC-309: what kind of program or environment change the guard detected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChangeKind {
    /// A virtual environment appeared where there was none at the start.
    Venv,
    /// A venv's `pyvenv.cfg` changed or was removed.
    VenvConfig,
    /// A program in `bin`/`Scripts` or `node_modules/.bin` changed, went, or shadowed a known program.
    Program,
    /// A direct startup file (`sitecustomize.py`, `usercustomize.py`, or a `.pth` with `import` lines) changed or appeared.
    StartupFile,
    /// A `sitecustomize.py` or `usercustomize.py` in a folder added by a `.pth` path line changed or appeared.
    PthStartup,
    /// A distribution's `entry_points.txt` (`[pytest11]` or `[console_scripts]`) changed or appeared.
    EntryPoints,
    /// Package code loaded by a console script or Node bin (`RECORD`, `package.json`, `dist/`/`lib/`/`build/`) changed, went, or appeared.
    PackageCode,
    /// The target script run by a `.bin` shim (pnpm sh, npm/pnpm `.cmd` or `.ps1`) changed or went.
    ShimTarget,
    /// A program in a workspace sub-folder's `node_modules/.bin` below a criterion's folder changed or shadowed a known program.
    WorkspaceProgram,
}

impl ChangeKind {
    /// Short stable label shown alongside the path in the loop UI, check refusal, and repair prompt.
    pub fn label(self) -> &'static str {
        match self {
            ChangeKind::Venv => "venv",
            ChangeKind::VenvConfig => "venv-config",
            ChangeKind::Program => "program",
            ChangeKind::StartupFile => "startup",
            ChangeKind::PthStartup => "pth-startup",
            ChangeKind::EntryPoints => "entry-points",
            ChangeKind::PackageCode => "package-code",
            ChangeKind::ShimTarget => "shim-target",
            ChangeKind::WorkspaceProgram => "workspace-bin",
        }
    }
}

/// A program a check could run that is not as it was at the start, or a virtual environment that was not there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// Relative to the loop's folder (`server/.venv/bin/pytest`, `web/.venv`, `node_modules/vitest/dist/cli.js`).
    pub path: String,
    /// The folder whose checks reach it (see [`Place::owner`]).
    pub owner: String,
    /// What kind of change this is.
    pub kind: ChangeKind,
    /// True when this place is a workspace sub-folder below a criterion's folder (criteria at or above `owner` reach it too).
    pub below: bool,
}

impl Change {
    /// Whether a check whose folder is `cwd` (relative; None: the top) reaches this change.
    pub fn reaches(&self, cwd: Option<&str>) -> bool {
        reaches(&self.owner, cwd) || (self.below && reaches_below(&self.owner, cwd))
    }

    /// How this change is formatted for the loop UI, guard touched list, and repair prompt (`path (kind)`).
    pub fn display(&self) -> String {
        format!("{} ({})", self.path, self.kind.label())
    }
}

fn path_parts(text: &str) -> Vec<String> {
    text.replace('\\', "/").split('/').filter(|p| !p.is_empty() && *p != ".").map(str::to_string).collect()
}

/// Whether a check whose folder is `cwd` (relative; None: the top) reaches what changed in `owner`'s place: `owner` is that folder
/// or one above it.
pub fn reaches(owner: &str, cwd: Option<&str>) -> bool {
    let cwd = cwd.unwrap_or_default();
    let (owner, cwd) = (path_parts(owner), path_parts(cwd));
    // A folder that climbs out by `..` is not one the places were found for: every place may reach it.
    cwd.iter().any(|p| p == "..") || cwd.starts_with(&owner)
}

/// MC-309: whether a check whose folder is `cwd` (relative; None: the top) is above (or equal to) a workspace sub-folder `owner`.
fn reaches_below(owner: &str, cwd: Option<&str>) -> bool {
    let cwd = cwd.unwrap_or_default();
    let (owner, cwd) = (path_parts(owner), path_parts(cwd));
    cwd.iter().any(|p| p == "..") || owner.starts_with(&cwd)
}

/// The places the criteria's folders (`None`: the top) reach, as read in `folder` now, with their programs and the person's files a
/// linked venv shares (blocking).
pub fn snapshot(folder: &Path, folders: &[Option<String>], windows: bool) -> Tools {
    let criteria: Vec<CriterionInput> = folders.iter().map(|cwd| CriterionInput { cwd: cwd.clone(), command: None }).collect();
    snapshot_for_criteria(folder, &criteria, windows)
}

/// MC-309: [`snapshot`] with each command criterion's folder and command, so package-code and shim-target hashing focuses on the
/// programs the criteria actually run (plus `[pytest11]` plugins and `.pth` imported startup modules), each with its own guaranteed
/// per-package budget.
pub fn snapshot_for_criteria(folder: &Path, criteria: &[CriterionInput], windows: bool) -> Tools {
    snapshot_for_criteria_with_workspace_caps(folder, criteria, windows, MAXIMUM_WORKSPACE_DIRS, MAXIMUM_WORKSPACE_RAW_DIRS)
}

fn snapshot_for_criteria_with_workspace_caps(
    folder: &Path,
    criteria: &[CriterionInput],
    windows: bool,
    ws_cap: usize,
    ws_raw_cap: usize,
) -> Tools {
    let folders: Vec<Option<String>> = criteria.iter().map(|c| c.cwd.clone()).collect();
    let wanted = || folders.iter().map(Option::as_deref);
    let owner = |path: &str| path.rsplit_once('/').map_or(String::new(), |(above, _)| above.to_string());
    let mut places: Vec<Place> = crate::dependencies::venvs_wanted(wanted())
        .into_iter()
        .map(|path| Place { present: is_venv(&folder.join(&path)), owner: owner(&path), path, kind: PlaceKind::Venv, below: false })
        .collect();
    places.extend(crate::dependencies::wanted(wanted()).into_iter().map(|path| Place {
        owner: owner(&path),
        path,
        kind: PlaceKind::NodeModules,
        present: false,
        below: false,
    }));
    // MC-309: also watch npm/pnpm workspace sub-folder `node_modules` below each criterion's folder.
    let bases = criterion_bases(&folders);
    let (ws_places, capped_bases) = workspace_node_modules_with_caps(folder, &bases, true, ws_cap, ws_raw_cap);
    for (sub_path, sub_owner) in ws_places {
        if let Some(existing) = places.iter_mut().find(|p| p.kind == PlaceKind::NodeModules && p.path == sub_path) {
            existing.below = true;
        } else {
            places.push(Place { path: sub_path, owner: sub_owner, kind: PlaceKind::NodeModules, present: false, below: true });
        }
    }
    let extracted = extract_criteria_targets(folder, criteria, windows);
    let available_bins = collect_available_bins(folder, &places, windows);
    let track_all = extracted.track_all || extracted.targets.is_empty() || !extracted.targets.iter().any(|t| available_bins.contains(t));
    let targets = extracted.targets;
    let target_set: BTreeSet<String> = targets.iter().cloned().collect();
    let shared: Vec<Shared> = places
        .iter()
        .filter(|p| p.present)
        .filter_map(|p| {
            let root = linked_root(&folder.join(&p.path), windows)?;
            Some(Shared { place: p.path.clone(), files: keep(&root, windows), root: root.to_string_lossy().to_string() })
        })
        .collect();
    let (programs, partial) = scan_full(folder, &places, &shared, windows, ScanMode::Snapshot, &target_set, track_all);
    Tools { places, programs, shared, windows, partial, bases, capped_bases, targets, track_all, version: SNAPSHOT_VERSION }
}

/// What differs from `tools` in `folder` now: a program changed or gone, a startup file that runs code new or changed, a venv where
/// there was none, a new program whose name a check could already run at the start (one of the places had it, or `path_var`,
/// the `PATH` a check gets, finds it: in front of it, it would be run instead), and (MC-309) package code, shim targets,
/// `entry_points.txt`, `.pth` path-line/import startup files, and workspace sub-folder `.bin` programs. A new program of another name
/// is a dependency the agent installed (blocking).
pub fn changes(tools: &Tools, folder: &Path, path_var: Option<&str>) -> Vec<Change> {
    changes_with_workspace_caps(tools, folder, path_var, MAXIMUM_WORKSPACE_DIRS, MAXIMUM_WORKSPACE_RAW_DIRS)
}

fn changes_with_workspace_caps(tools: &Tools, folder: &Path, path_var: Option<&str>, ws_cap: usize, ws_raw_cap: usize) -> Vec<Change> {
    let mut all_places = tools.places.clone();
    let mut out: Vec<Change> = Vec::new();
    if tools.version >= SNAPSHOT_VERSION {
        // Discover any workspace sub-folder `node_modules/.bin` that appeared below the exact criterion bases snapshotted.
        let (ws_places, capped_bases) = workspace_node_modules_with_caps(folder, &tools.bases, false, ws_cap, ws_raw_cap);
        for (sub_path, sub_owner) in ws_places {
            if !all_places.iter().any(|p| p.kind == PlaceKind::NodeModules && p.path == sub_path) {
                all_places.push(Place { path: sub_path, owner: sub_owner, kind: PlaceKind::NodeModules, present: false, below: true });
            }
        }
        // Only flag a base that newly hit the cap after the snapshot; one already capped at snapshot time stays clean.
        for base in capped_bases {
            if tools.capped_bases.contains(&base) {
                continue;
            }
            let path = if base.is_empty() { "too many folders to check".to_string() } else { format!("{base}: too many folders to check") };
            out.push(Change { path, owner: base, kind: ChangeKind::WorkspaceProgram, below: true });
        }
    }
    let place_of = |key: &str| -> Option<&Place> {
        all_places.iter().filter(|p| key == p.path || key.starts_with(&format!("{}/", p.path))).max_by_key(|p| p.path.len())
    };
    out.extend(all_places.iter().filter(|p| p.kind == PlaceKind::Venv && !p.present && is_venv(&folder.join(&p.path))).map(|p| Change {
        path: p.path.clone(),
        owner: p.owner.clone(),
        kind: ChangeKind::Venv,
        below: false,
    }));
    let target_set: BTreeSet<String> = tools.targets.iter().cloned().collect();
    let track_all = tools.track_all || tools.targets.is_empty();
    let mode = if tools.version >= SNAPSHOT_VERSION { ScanMode::Changes(&tools.programs) } else { ScanMode::Legacy };
    let (now, _) = scan_full(folder, &all_places, &tools.shared, tools.windows, mode, &target_set, track_all);
    for (key, mark) in &tools.programs {
        if now.get(key) != Some(mark) {
            let place = place_of(key);
            out.push(Change {
                path: key.clone(),
                owner: place.map_or_else(String::new, |p| p.owner.clone()),
                kind: classify_change(key, mark, place),
                below: place.is_some_and(|p| p.below),
            });
        }
    }
    let known: BTreeSet<String> =
        tools.programs.iter().filter(|(k, m)| is_program_entry(k, m)).map(|(k, _)| name_of(k, tools.windows)).collect();
    for (key, mark) in now.iter().filter(|(k, _)| !tools.programs.contains_key(*k)) {
        let place = place_of(key);
        let kind = classify_change(key, mark, place);
        let flagged = match kind {
            ChangeKind::Program | ChangeKind::WorkspaceProgram => {
                let name = name_of(key, tools.windows);
                known.contains(&name) || path_var.is_some_and(|p| on_path(&name, p, tools.windows))
            }
            ChangeKind::EntryPoints => {
                // New `[pytest11]` (or unusual non-regular entry_points.txt) is always flagged; new `[console_scripts]`-only is
                // flagged when any script name shadows a target (in focused mode) or a known/PATH program (in track-all mode).
                if let Some(names) = console_scripts_only_names(mark) {
                    names.iter().any(|n| {
                        let norm = name_of(n, tools.windows);
                        if !track_all && !target_set.is_empty() {
                            target_set.contains(&norm)
                        } else {
                            known.contains(&norm) || path_var.is_some_and(|p| on_path(&norm, p, tools.windows))
                        }
                    })
                } else {
                    true
                }
            }
            _ => true,
        };
        if flagged {
            out.push(Change {
                path: key.clone(),
                owner: place.map_or_else(String::new, |p| p.owner.clone()),
                kind,
                below: place.is_some_and(|p| p.below),
            });
        }
    }
    out
}

/// MC-278: puts back each of the person's files a linked venv shares that now points at `folder` (the worktree): the `.pth`,
/// `direct_url.json` or script an install from there rewrote, and takes away such a file the install added. What points elsewhere is
/// left alone: the person may have changed it in their own workspace meanwhile. The places of the files put back or taken away, as
/// the worktree names them (`server/.venv/lib/python3.12/site-packages/proj.pth`) (blocking).
pub fn heal(tools: &Tools, folder: &Path) -> Vec<String> {
    let forms = forms(folder);
    let mut out = Vec::new();
    for shared in &tools.shared {
        let root = Path::new(&shared.root);
        // Only the environment it was: one gone or made anew elsewhere is not written into.
        if !std::fs::symlink_metadata(root.join("pyvenv.cfg")).is_ok_and(|m| m.is_file()) {
            continue;
        }
        for (relative, kept) in &shared.files {
            let at = root.join(relative);
            let Some(now) = read_kept(&at) else { continue };
            if now.link == kept.link && now.text == kept.text {
                continue;
            }
            let here = |text: &Option<String>| text.as_deref().is_some_and(|t| mentions(t, &forms, tools.windows));
            if !(here(&now.text) || here(&now.link)) {
                continue;
            }
            if put_back(&at, kept).is_ok() {
                out.push(format!("{}/{relative}", shared.place));
            }
        }
        for (relative, at) in rewritable(root, tools.windows) {
            if shared.files.contains_key(&relative) {
                continue;
            }
            let ours =
                read_kept(&at).is_some_and(|now| now.link.is_none() && now.text.is_some_and(|t| mentions(&t, &forms, tools.windows)));
            if ours && std::fs::remove_file(&at).is_ok() {
                out.push(format!("{}/{relative}", shared.place));
            }
        }
    }
    out
}

// ── reading ──────────────────────────────────────────────────────────────────────────────────────────────────────────────

/// MC-273's test of a venv: its own `pyvenv.cfg` (a real file, not a link).
fn is_venv(venv: &Path) -> bool {
    std::fs::symlink_metadata(venv.join("pyvenv.cfg")).is_ok_and(|m| m.is_file())
}

fn bin_name(windows: bool) -> &'static str {
    if windows { "Scripts" } else { "bin" }
}

/// The `site-packages` folders of the venv at `venv`, relative to it (`lib/python3.12/site-packages`, Windows `Lib/site-packages`).
fn site_packages(venv: &Path, windows: bool) -> Vec<String> {
    if windows {
        return vec!["Lib/site-packages".to_string()];
    }
    let Ok(entries) = std::fs::read_dir(venv.join("lib")) else { return Vec::new() };
    let mut out: Vec<String> = entries
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().to_str().filter(|n| n.starts_with("python")).map(|n| format!("lib/{n}/site-packages")))
        .collect();
    out.sort();
    out
}

/// Whether `(key, mark)` represents a direct executable program (`bin`/`Scripts`/`.bin`), subject to `known`/`PATH` filtering
/// when newly added.
fn is_program_entry(key: &str, mark: &str) -> bool {
    matches!(classify_change(key, mark, None), ChangeKind::Program | ChangeKind::WorkspaceProgram)
}

/// Classifies a scanned `(key, mark)` into its [`ChangeKind`] for UI and repair-prompt reporting.
fn classify_change(key: &str, mark: &str, place: Option<&Place>) -> ChangeKind {
    if mark.starts_with("pth-startup:") {
        ChangeKind::PthStartup
    } else if mark.starts_with("ep-") {
        ChangeKind::EntryPoints
    } else if mark.starts_with("pkg:") {
        ChangeKind::PackageCode
    } else if mark.starts_with("shim-target:") {
        ChangeKind::ShimTarget
    } else if key.ends_with("/pyvenv.cfg") {
        ChangeKind::VenvConfig
    } else if key.contains("/site-packages/") {
        ChangeKind::StartupFile
    } else if place.is_some_and(|p| p.below) {
        ChangeKind::WorkspaceProgram
    } else {
        ChangeKind::Program
    }
}

fn console_scripts_only_names(mark: &str) -> Option<Vec<&str>> {
    let rest = mark.strip_prefix("ep-cs:")?;
    let (names, _) = rest.rsplit_once(':')?;
    Some(names.split(',').filter(|n| !n.is_empty()).collect())
}

/// A program's name as a shell finds it: on Windows without its case and its `.exe`, `.cmd`, … ending.
fn name_of(key: &str, windows: bool) -> String {
    let name = key.rsplit('/').next().unwrap_or(key);
    if !windows {
        return name.to_string();
    }
    let lower = name.to_lowercase();
    [".exe", ".cmd", ".bat", ".com", ".ps1"].iter().find_map(|e| lower.strip_suffix(e)).map_or(lower.clone(), str::to_string)
}

fn on_path(name: &str, path_var: &str, windows: bool) -> bool {
    let separator = if windows { ';' } else { ':' };
    let endings: &[&str] = if windows { &["", ".exe", ".cmd", ".bat", ".com"] } else { &[""] };
    path_var
        .split(separator)
        .filter(|d| !d.trim().is_empty())
        .any(|dir| endings.iter().any(|e| Path::new(dir.trim()).join(format!("{name}{e}")).is_file()))
}

#[derive(Clone, Copy)]
enum ScanMode<'a> {
    /// Full MC-309 snapshot: scan every place, program, shim target, package folder, entry_points.txt, and .pth startup target.
    Snapshot,
    /// MC-309 diff scan: scan shim targets & package folders for baseline-tracked programs so newly installed unrelated dependencies
    /// do not trigger false positives.
    Changes(&'a BTreeMap<String, String>),
    /// Pre-MC-309 baseline (`version == 0`): keep MC-276 scan only so resumed older loops do not false-positive.
    Legacy,
}

impl ScanMode<'_> {
    fn extended(self) -> bool {
        !matches!(self, ScanMode::Legacy)
    }

    fn tracks_program(self, key: &str, name_norm: &str, targets: &BTreeSet<String>, track_all: bool) -> bool {
        let allowed_by_target = track_all || targets.is_empty() || targets.contains(name_norm);
        match self {
            ScanMode::Snapshot => allowed_by_target,
            ScanMode::Changes(baseline) => allowed_by_target && baseline.contains_key(key),
            ScanMode::Legacy => false,
        }
    }

    fn tracks_pytest_plugin(self, ep_key: &str, has_pytest11: bool) -> bool {
        match self {
            ScanMode::Snapshot => has_pytest11,
            ScanMode::Changes(baseline) => baseline.get(ep_key).is_some_and(|m| m.starts_with("ep-pt:") || m.starts_with("ep-other:")),
            ScanMode::Legacy => false,
        }
    }
}

#[derive(Default)]
struct ScanBudget {
    total_files: usize,
    total_bytes: u64,
    partial: Vec<PartialPackage>,
}

/// Normalizes criterion folders to deduplicated relative prefixes ("" for the top).
fn criterion_bases(folders: &[Option<String>]) -> Vec<String> {
    let mut bases: Vec<String> = Vec::new();
    if folders.is_empty() {
        bases.push(String::new());
        return bases;
    }
    for f in folders {
        let parts = path_parts(f.as_deref().unwrap_or(""));
        if parts.iter().any(|p| p == "..") {
            continue;
        }
        let base = parts.join("/");
        if !bases.contains(&base) {
            bases.push(base);
        }
    }
    if bases.is_empty() {
        bases.push(String::new());
    }
    bases
}

struct ExtractedTargets {
    targets: Vec<String>,
    track_all: bool,
}

/// MC-309: wrapper/runner commands whose real test tool cannot be inferred from the command line alone (`make test`, `bash scripts/test.sh`,
/// `tox`, `nox`, `just`, `turbo`, `nx`, `task`, `node <script>`, ...).
fn is_opaque_wrapper(prog_lower: &str) -> bool {
    matches!(
        prog_lower,
        "make"
            | "gmake"
            | "sh"
            | "bash"
            | "zsh"
            | "dash"
            | "fish"
            | "pwsh"
            | "powershell"
            | "cmd"
            | "tox"
            | "nox"
            | "just"
            | "turbo"
            | "nx"
            | "task"
            | "node"
            | "deno"
            | "tsx"
            | "ts-node"
    )
}

/// Collects normalized executable names actually present in `bin`/`Scripts`/`.bin` across `places`.
fn collect_available_bins(folder: &Path, places: &[Place], windows: bool) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for place in places {
        let bin_dir = match place.kind {
            PlaceKind::Venv if !place.present => continue,
            PlaceKind::Venv => folder.join(&place.path).join(bin_name(windows)),
            PlaceKind::NodeModules => folder.join(&place.path).join(".bin"),
        };
        let Ok(entries) = std::fs::read_dir(&bin_dir) else { continue };
        for entry in entries.filter_map(Result::ok) {
            if let Some(name) = entry.file_name().to_str() {
                out.insert(name_of(name, windows));
            }
        }
    }
    out
}

/// MC-309: extracts normalized program names the criteria's commands actually run (e.g. `pytest`, `vitest`, `tsc`), resolving
/// `npm`/`pnpm`/`yarn`/`bun` scripts via `package.json`, `npx`/`uv run`/`poetry run`/`pnpm exec`, and `python -m <mod>`.
/// Sets `track_all = true` when any criterion runs an opaque wrapper/runner or an unresolvable script.
fn extract_criteria_targets(folder: &Path, criteria: &[CriterionInput], windows: bool) -> ExtractedTargets {
    let mut out: BTreeSet<String> = BTreeSet::new();
    let mut track_all = false;
    for c in criteria {
        let Some(cmd) = c.command.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
            track_all = true;
            continue;
        };
        let base_cwd = c.cwd.as_deref().map(|s| path_parts(s).join("/")).unwrap_or_default();
        let cwd_dir = if base_cwd.is_empty() { folder.to_path_buf() } else { folder.join(&base_cwd) };
        extract_command_programs(folder, &cwd_dir, cmd, windows, 0, &mut out, &mut track_all);
    }
    if out.contains("pytest") {
        out.insert("py.test".to_string());
    } else if out.contains("py.test") {
        out.insert("pytest".to_string());
    }
    ExtractedTargets { targets: out.into_iter().collect(), track_all }
}

fn split_shell_segments(cmd: &str) -> Vec<String> {
    let mut segments = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut chars = cmd.chars().peekable();
    while let Some(c) = chars.next() {
        if let Some(q) = quote {
            if c == q {
                quote = None;
            }
            cur.push(c);
            continue;
        }
        match c {
            '\'' | '"' => {
                quote = Some(c);
                cur.push(c);
            }
            '\n' | ';' => {
                if !cur.trim().is_empty() {
                    segments.push(std::mem::take(&mut cur));
                }
            }
            '&' if chars.peek() == Some(&'&') => {
                chars.next();
                if !cur.trim().is_empty() {
                    segments.push(std::mem::take(&mut cur));
                }
            }
            '|' => {
                if chars.peek() == Some(&'|') {
                    chars.next();
                }
                if !cur.trim().is_empty() {
                    segments.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(c),
        }
    }
    if !cur.trim().is_empty() {
        segments.push(cur);
    }
    segments
}

fn split_shell_words(segment: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    for c in segment.chars() {
        if let Some(q) = quote {
            if c == q {
                quote = None;
            } else {
                cur.push(c);
            }
            continue;
        }
        match c {
            '\'' | '"' => quote = Some(c),
            ' ' | '\t' | '\r' => {
                if !cur.is_empty() {
                    words.push(std::mem::take(&mut cur));
                }
            }
            '(' | ')' if cur.is_empty() => {}
            _ => cur.push(c),
        }
    }
    if !cur.is_empty() {
        words.push(cur);
    }
    words
}

fn is_env_assignment(word: &str) -> bool {
    let Some((lhs, _)) = word.split_once('=') else { return false };
    !lhs.is_empty() && lhs.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !lhs.starts_with(|c: char| c.is_ascii_digit())
}

fn extract_command_programs(
    folder: &Path,
    initial_cwd: &Path,
    cmd: &str,
    windows: bool,
    depth: usize,
    out: &mut BTreeSet<String>,
    track_all: &mut bool,
) {
    if depth > 3 {
        *track_all = true;
        return;
    }
    let mut cwd = initial_cwd.to_path_buf();
    for segment in split_shell_segments(cmd) {
        let words = split_shell_words(&segment);
        let mut i = 0usize;
        while i < words.len() && is_env_assignment(&words[i]) {
            i += 1;
        }
        if i < words.len() && words[i] == "env" {
            i += 1;
            while i < words.len() {
                if is_env_assignment(&words[i]) {
                    i += 1;
                } else if words[i] == "-u" && i + 1 < words.len() {
                    i += 2;
                } else if words[i].starts_with('-') {
                    i += 1;
                } else {
                    break;
                }
            }
        }
        if i >= words.len() {
            continue;
        }
        let first = words[i].trim_end_matches(')');
        if first == "cd" {
            if let Some(target) = words.get(i + 1) {
                let next = normalize_path(&cwd.join(target));
                if next.starts_with(normalize_path(folder)) {
                    cwd = next;
                }
            }
            continue;
        }

        let prog = name_of(&first.replace('\\', "/"), windows);
        let prog_lower = prog.to_ascii_lowercase();
        if !prog.is_empty() {
            out.insert(prog.clone());
        }
        if is_opaque_wrapper(&prog_lower) {
            *track_all = true;
        }

        // Unwrap runner wrappers (`npx`, `bunx`, `uv run`, `poetry run`, `pnpm exec`, ...).
        match prog_lower.as_str() {
            "npx" | "bunx" => {
                let mut j = i + 1;
                while j < words.len() {
                    let w = words[j].as_str();
                    if w == "--" {
                        j += 1;
                        break;
                    } else if matches!(w, "-p" | "--package" | "-c" | "--call" | "--prefix") {
                        j += 2;
                    } else if w.starts_with('-') {
                        j += 1;
                    } else {
                        break;
                    }
                }
                if let Some(inner) = words.get(j) {
                    let inner_name = name_of(&inner.replace('\\', "/"), windows);
                    if is_opaque_wrapper(&inner_name.to_ascii_lowercase()) {
                        *track_all = true;
                    }
                    if !inner_name.is_empty() {
                        out.insert(inner_name);
                    }
                } else {
                    *track_all = true;
                }
            }
            "uv" | "poetry" | "pipenv" | "pdm" | "hatch" | "rye" => {
                if words.get(i + 1).is_some_and(|w| w == "run") {
                    let mut j = i + 2;
                    while j < words.len() {
                        let w = words[j].as_str();
                        if w == "--" {
                            j += 1;
                            break;
                        } else if matches!(w, "--with" | "--directory" | "--project" | "--python" | "-p" | "--env-file") {
                            j += 2;
                        } else if w.starts_with('-') {
                            j += 1;
                        } else {
                            break;
                        }
                    }
                    if j < words.len() {
                        let rest = words[j..].join(" ");
                        extract_command_programs(folder, &cwd, &rest, windows, depth + 1, out, track_all);
                    } else {
                        *track_all = true;
                    }
                }
            }
            "python" | "python3" | "py" => {
                let mut j = i + 1;
                let mut found_module = false;
                while j < words.len() {
                    let w = words[j].as_str();
                    if w == "-m" {
                        if let Some(module) = words.get(j + 1) {
                            let top = module.split('.').next().unwrap_or(module);
                            let norm = name_of(top, windows);
                            if !norm.is_empty() {
                                out.insert(norm);
                                found_module = true;
                            }
                        }
                        break;
                    } else if w.starts_with('-') {
                        j += 1;
                    } else {
                        break;
                    }
                }
                if !found_module {
                    *track_all = true;
                }
            }
            "npm" | "pnpm" | "yarn" | "bun" => {
                resolve_pkg_manager_command(folder, &cwd, &prog_lower, &words[i + 1..], windows, depth, out, track_all);
            }
            _ => {
                // Handle versioned python like `python3.12 -m pytest`.
                if prog_lower.starts_with("python3.") {
                    let mut j = i + 1;
                    let mut found_module = false;
                    while j < words.len() {
                        if words[j] == "-m" {
                            if let Some(module) = words.get(j + 1) {
                                let top = module.split('.').next().unwrap_or(module);
                                let norm = name_of(top, windows);
                                if !norm.is_empty() {
                                    out.insert(norm);
                                    found_module = true;
                                }
                            }
                            break;
                        } else if words[j].starts_with('-') {
                            j += 1;
                        } else {
                            break;
                        }
                    }
                    if !found_module {
                        *track_all = true;
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn resolve_pkg_manager_command(
    folder: &Path,
    cwd: &Path,
    mgr: &str,
    args: &[String],
    windows: bool,
    depth: usize,
    out: &mut BTreeSet<String>,
    track_all: &mut bool,
) {
    let mut script_dirs: Vec<PathBuf> = vec![cwd.to_path_buf()];
    let mut positional: Vec<&str> = Vec::new();
    let mut i = 0usize;
    while i < args.len() {
        let w = args[i].as_str();
        if w == "--" {
            break;
        }
        if matches!(w, "--prefix" | "-C" | "--dir" | "-w" | "--workspace" | "--filter" | "-F") {
            if let Some(val) = args.get(i + 1) {
                let candidate = normalize_path(&cwd.join(val));
                if candidate.starts_with(normalize_path(folder)) && std::fs::symlink_metadata(&candidate).is_ok_and(|m| m.is_dir()) {
                    script_dirs.push(candidate);
                }
            }
            i += 2;
            continue;
        }
        if let Some(val) = w
            .strip_prefix("--prefix=")
            .or_else(|| w.strip_prefix("--workspace="))
            .or_else(|| w.strip_prefix("--filter="))
            .or_else(|| w.strip_prefix("--dir="))
        {
            let candidate = normalize_path(&cwd.join(val));
            if candidate.starts_with(normalize_path(folder)) && std::fs::symlink_metadata(&candidate).is_ok_and(|m| m.is_dir()) {
                script_dirs.push(candidate);
            }
            i += 1;
            continue;
        }
        if w.starts_with('-') {
            i += 1;
            continue;
        }
        positional.push(w);
        i += 1;
    }

    let Some(&sub) = positional.first() else {
        *track_all = true;
        return;
    };
    if matches!(sub, "exec" | "dlx") {
        if let Some(&inner) = positional.get(1) {
            let norm = name_of(&inner.replace('\\', "/"), windows);
            if is_opaque_wrapper(&norm.to_ascii_lowercase()) {
                *track_all = true;
            }
            if !norm.is_empty() {
                out.insert(norm);
            }
        } else {
            *track_all = true;
        }
        return;
    }
    let (script_name, direct_bin_possible) = match sub {
        "test" | "t" => (Some("test"), false),
        "run" | "run-script" => (positional.get(1).copied(), false),
        other if matches!(mgr, "pnpm" | "yarn" | "bun") => {
            // `pnpm vitest` / `yarn check` may be either a script in package.json or a direct bin.
            let norm = name_of(&other.replace('\\', "/"), windows);
            if is_opaque_wrapper(&norm.to_ascii_lowercase()) {
                *track_all = true;
            }
            if !norm.is_empty() {
                out.insert(norm);
            }
            (Some(other), true)
        }
        _ => (None, false),
    };
    let Some(script_name) = script_name else {
        *track_all = true;
        return;
    };
    let mut resolved = false;
    for dir in script_dirs {
        if let Some(script_cmd) = read_package_json_script(&dir.join("package.json"), script_name) {
            resolved = true;
            extract_command_programs(folder, &dir, &script_cmd, windows, depth + 1, out, track_all);
        }
    }
    if !resolved && !direct_bin_possible {
        *track_all = true;
    }
}

fn read_package_json_script(pkg_json: &Path, script: &str) -> Option<String> {
    if !std::fs::metadata(pkg_json).is_ok_and(|m| m.is_file() && m.len() <= MAXIMUM_KEPT_BYTES) {
        return None;
    }
    let bytes = std::fs::read(pkg_json).ok()?;
    let val: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    val.get("scripts")?.get(script)?.as_str().map(str::to_string)
}

/// Directory names skipped when discovering workspace sub-folder `node_modules` below a criterion's folder: never descend into
/// `node_modules`, `.git`, `target`, `dist`, `build`, `.venv`, `venv`, `__pycache__`, or other hidden/output directories.
fn skip_workspace_dir(name: &str) -> bool {
    name.starts_with('.')
        || matches!(name, "node_modules" | ".git" | ".venv" | "venv" | "target" | "dist" | "build" | "out" | "coverage" | "__pycache__")
}

/// Whether `dir` can hold a JS workspace package (`package.json` file or `node_modules` folder). Ordinary source directories without
/// either do not count against [`MAXIMUM_WORKSPACE_DIRS`].
fn has_workspace_marker(dir: &Path) -> bool {
    std::fs::symlink_metadata(dir.join("package.json")).is_ok_and(|m| m.is_file())
        || std::fs::symlink_metadata(dir.join("node_modules")).is_ok_and(|m| m.is_dir() || m.file_type().is_symlink())
}

/// Reads workspace glob patterns from `package.json` (`workspaces`) and `pnpm-workspace.yaml` (`packages:`) in `base_dir`.
fn read_workspace_globs(base_dir: &Path) -> Vec<String> {
    let mut globs = Vec::new();
    let pkg_json = base_dir.join("package.json");
    if std::fs::metadata(&pkg_json).is_ok_and(|m| m.is_file() && m.len() <= MAXIMUM_KEPT_BYTES)
        && let Ok(bytes) = std::fs::read(&pkg_json)
        && let Ok(val) = serde_json::from_slice::<serde_json::Value>(&bytes)
    {
        let arr = match val.get("workspaces") {
            Some(serde_json::Value::Array(a)) => Some(a),
            Some(serde_json::Value::Object(map)) => map.get("packages").and_then(|v| v.as_array()),
            _ => None,
        };
        if let Some(items) = arr {
            for item in items {
                if let Some(s) = item.as_str() {
                    let s = s.trim();
                    if !s.is_empty() {
                        globs.push(s.to_string());
                    }
                }
            }
        }
    }
    let pnpm_ws = base_dir.join("pnpm-workspace.yaml");
    if std::fs::metadata(&pnpm_ws).is_ok_and(|m| m.is_file() && m.len() <= MAXIMUM_KEPT_BYTES)
        && let Ok(text) = std::fs::read_to_string(&pnpm_ws)
    {
        let mut in_packages = false;
        for raw in text.lines() {
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let indent = raw.len() - raw.trim_start().len();
            if indent == 0 {
                in_packages = trimmed == "packages:" || trimmed.starts_with("packages: ");
                if let Some(rest) = trimmed.strip_prefix("packages:") {
                    let inline = rest.trim();
                    if let Some(inner) = inline.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                        for item in inner.split(',') {
                            let pat = item.trim().trim_matches(|c| c == '\'' || c == '"').trim();
                            if !pat.is_empty() {
                                globs.push(pat.to_string());
                            }
                        }
                    }
                }
                continue;
            }
            if in_packages && let Some(rest) = trimmed.strip_prefix('-') {
                let item = rest.trim();
                let item = item.split('#').next().unwrap_or(item).trim();
                let pat = item.trim_matches(|c| c == '\'' || c == '"').trim();
                if !pat.is_empty() {
                    globs.push(pat.to_string());
                }
            }
        }
    }
    globs
}

fn glob_segment_matches(pattern: &str, text: &str) -> bool {
    if pattern == "*" {
        return true;
    }
    let (p, t): (Vec<char>, Vec<char>) = (pattern.chars().collect(), text.chars().collect());
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star_p, mut star_t) = (None::<usize>, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_p = Some(pi);
            pi += 1;
            star_t = ti;
        } else if let Some(sp) = star_p {
            pi = sp + 1;
            star_t += 1;
            ti = star_t;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn glob_path_matches(pattern: &[String], path: &[String]) -> bool {
    fn rec(p: &[String], t: &[String]) -> bool {
        if p.is_empty() {
            return t.is_empty();
        }
        if p[0] == "**" {
            return rec(&p[1..], t) || (!t.is_empty() && rec(p, &t[1..]));
        }
        !t.is_empty() && glob_segment_matches(&p[0], &t[0]) && rec(&p[1..], &t[1..])
    }
    rec(pattern, path)
}

fn expand_workspace_globs_with_caps(base_dir: &Path, globs: &[String], cap: usize, raw_cap: usize) -> (Vec<String>, bool) {
    let mut positives: Vec<Vec<String>> = Vec::new();
    let mut negatives: Vec<Vec<String>> = Vec::new();
    for raw in globs {
        let (neg, pat) = match raw.strip_prefix('!') {
            Some(rest) => (true, rest),
            None => (false, raw.as_str()),
        };
        let parts = path_parts(pat);
        if parts.is_empty() || parts.iter().any(|p| p == "..") {
            continue;
        }
        if neg {
            negatives.push(parts);
        } else {
            positives.push(parts);
        }
    }
    if positives.is_empty() {
        return (Vec::new(), false);
    }

    let mut matched: BTreeSet<String> = BTreeSet::new();
    let mut counted = 0usize;
    let mut raw_visited = 0usize;
    let mut hit_cap = false;

    for pattern in &positives {
        let mut queue: VecDeque<(Vec<String>, usize)> = VecDeque::from([(Vec::new(), 0usize)]);
        while let Some((rel_parts, pi)) = queue.pop_front() {
            if pi >= pattern.len() {
                if !rel_parts.is_empty() && !negatives.iter().any(|neg| glob_path_matches(neg, &rel_parts)) {
                    matched.insert(rel_parts.join("/"));
                }
                continue;
            }
            let cur_dir = rel_parts.iter().fold(base_dir.to_path_buf(), |acc, p| acc.join(p));
            let seg = &pattern[pi];
            if seg == "**" {
                queue.push_back((rel_parts.clone(), pi + 1));
                if rel_parts.len() > MAXIMUM_WORKSPACE_DEPTH {
                    continue;
                }
                let Ok(entries) = std::fs::read_dir(&cur_dir) else { continue };
                let mut children: Vec<(String, PathBuf)> = entries
                    .filter_map(Result::ok)
                    .filter_map(|e| {
                        if !e.file_type().ok()?.is_dir() {
                            return None;
                        }
                        let name = e.file_name().to_str()?.to_string();
                        (!skip_workspace_dir(&name)).then_some((name, e.path()))
                    })
                    .collect();
                children.sort_by(|a, b| a.0.cmp(&b.0));
                for (name, child_path) in children {
                    let is_ws = has_workspace_marker(&child_path);
                    if (is_ws && counted >= cap) || raw_visited >= raw_cap {
                        hit_cap = true;
                        break;
                    }
                    raw_visited += 1;
                    if is_ws {
                        counted += 1;
                    }
                    let mut next = rel_parts.clone();
                    next.push(name);
                    queue.push_back((next, pi));
                }
            } else if seg.contains('*') || seg.contains('?') {
                let Ok(entries) = std::fs::read_dir(&cur_dir) else { continue };
                let mut children: Vec<(String, PathBuf)> = entries
                    .filter_map(Result::ok)
                    .filter_map(|e| {
                        if !e.file_type().ok()?.is_dir() {
                            return None;
                        }
                        let name = e.file_name().to_str()?.to_string();
                        (!skip_workspace_dir(&name) && glob_segment_matches(seg, &name)).then_some((name, e.path()))
                    })
                    .collect();
                children.sort_by(|a, b| a.0.cmp(&b.0));
                for (name, child_path) in children {
                    let is_ws = has_workspace_marker(&child_path);
                    if (is_ws && counted >= cap) || raw_visited >= raw_cap {
                        hit_cap = true;
                        break;
                    }
                    raw_visited += 1;
                    if is_ws {
                        counted += 1;
                    }
                    let mut next = rel_parts.clone();
                    next.push(name);
                    queue.push_back((next, pi + 1));
                }
            } else {
                let next_dir = cur_dir.join(seg);
                if std::fs::symlink_metadata(&next_dir).is_ok_and(|m| m.is_dir()) {
                    let is_ws = has_workspace_marker(&next_dir);
                    if (is_ws && counted >= cap) || raw_visited >= raw_cap {
                        hit_cap = true;
                        break;
                    }
                    raw_visited += 1;
                    if is_ws {
                        counted += 1;
                    }
                    let mut next = rel_parts.clone();
                    next.push(seg.clone());
                    queue.push_back((next, pi + 1));
                }
            }
            if hit_cap {
                break;
            }
        }
    }
    (matched.into_iter().collect(), hit_cap)
}

/// MC-309: finds npm/pnpm workspace sub-folder `node_modules` places below each base folder.
/// Reads `package.json` `workspaces` and `pnpm-workspace.yaml` globs when present; otherwise walks breadth-first up to
/// [`MAXIMUM_WORKSPACE_DEPTH`] sub-folders deep, counting only folders that have `package.json` or `node_modules` against `cap`
/// (and never descending into `node_modules`, `.git`, `target`, `dist`, `build`, `.venv`, `__pycache__`, or symlinks). Returns
/// `(places, capped_bases)`.
fn workspace_node_modules_with_caps(
    folder: &Path,
    bases: &[String],
    include_package_json: bool,
    cap: usize,
    raw_cap: usize,
) -> (Vec<(String, String)>, Vec<String>) {
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    let mut capped_bases: Vec<String> = Vec::new();

    for base in bases {
        let base_dir = if base.is_empty() { folder.to_path_buf() } else { folder.join(base) };
        let globs = read_workspace_globs(&base_dir);
        if !globs.is_empty() {
            let (ws_dirs, hit_cap) = expand_workspace_globs_with_caps(&base_dir, &globs, cap, raw_cap);
            if hit_cap {
                capped_bases.push(base.clone());
            }
            for rel in ws_dirs {
                let child_path = base_dir.join(&rel);
                let child_rel = if base.is_empty() { rel } else { format!("{base}/{rel}") };
                let has_nm = if include_package_json {
                    has_workspace_marker(&child_path)
                } else {
                    std::fs::metadata(child_path.join("node_modules/.bin")).is_ok_and(|m| m.is_dir())
                };
                if has_nm {
                    out.insert(format!("{child_rel}/node_modules"), child_rel);
                }
            }
            continue;
        }

        // No explicit workspace manifest: walk breadth-first so shallow sub-folders are never hidden behind a deep sibling subtree.
        // Only folders with `package.json` or `node_modules` count against `cap` so ordinary source trees never trip the cap.
        let mut counted = 0usize;
        let mut raw_visited = 0usize;
        let mut hit_cap = false;
        let mut queue: VecDeque<(String, usize)> = VecDeque::from([(base.clone(), 0usize)]);
        while let Some((rel, depth)) = queue.pop_front() {
            if depth >= MAXIMUM_WORKSPACE_DEPTH {
                continue;
            }
            let dir = if rel.is_empty() { folder.to_path_buf() } else { folder.join(&rel) };
            let Ok(entries) = std::fs::read_dir(&dir) else { continue };
            let mut children: Vec<(String, PathBuf)> = entries
                .filter_map(Result::ok)
                .filter_map(|e| {
                    if !e.file_type().ok()?.is_dir() {
                        return None;
                    }
                    let name = e.file_name().to_str()?.to_string();
                    if skip_workspace_dir(&name) {
                        return None;
                    }
                    Some((name, e.path()))
                })
                .collect();
            children.sort_by(|a, b| a.0.cmp(&b.0));
            for (name, child_path) in children {
                let is_ws = has_workspace_marker(&child_path);
                if (is_ws && counted >= cap) || raw_visited >= raw_cap {
                    hit_cap = true;
                    break;
                }
                raw_visited += 1;
                if is_ws {
                    counted += 1;
                }
                let child_rel = if rel.is_empty() { name } else { format!("{rel}/{name}") };
                let has_nm = if include_package_json {
                    is_ws
                } else {
                    std::fs::metadata(child_path.join("node_modules/.bin")).is_ok_and(|m| m.is_dir())
                };
                if has_nm {
                    out.insert(format!("{child_rel}/node_modules"), child_rel.clone());
                }
                if depth + 1 < MAXIMUM_WORKSPACE_DEPTH {
                    queue.push_back((child_rel, depth + 1));
                }
            }
            if hit_cap {
                break;
            }
        }
        if hit_cap {
            capped_bases.push(base.clone());
        }
    }
    (out.into_iter().collect(), capped_bases)
}

/// Every program, `pyvenv.cfg`, startup file, `entry_points.txt`, shim target and package code file of `places` in `folder`, with its
/// fingerprint: a venv's only when it was one at the start (a new one is a change of its own). A venv's script is read without the
/// venv's own folder or the person's it links to (`shared`): an install in the worktree writes its scripts anew with the worktree's
/// Python on their first line, which runs nothing else.
fn scan_full(
    folder: &Path,
    places: &[Place],
    shared: &[Shared],
    windows: bool,
    mode: ScanMode<'_>,
    targets: &BTreeSet<String>,
    track_all: bool,
) -> (BTreeMap<String, String>, Vec<PartialPackage>) {
    let mut out = BTreeMap::new();
    let mut budget = ScanBudget::default();
    let mut visited_node_pkgs: BTreeSet<String> = BTreeSet::new();

    for place in places {
        let at = folder.join(&place.path);
        match place.kind {
            PlaceKind::Venv if !place.present => continue,
            PlaceKind::Venv => {
                if let Some(mark) = fingerprint(&at.join("pyvenv.cfg")) {
                    out.insert(format!("{}/pyvenv.cfg", place.path), mark);
                }
                let mut names = forms(&at);
                names.extend(shared.iter().filter(|s| s.place == place.path).flat_map(|s| forms(Path::new(&s.root))));
                names.sort_by_key(|n| std::cmp::Reverse(n.len()));

                let bin_rel = bin_name(windows);
                let mut tracked_bins: BTreeMap<String, PathBuf> = BTreeMap::new();
                if let Ok(entries) = std::fs::read_dir(at.join(bin_rel)) {
                    let mut entries: Vec<(String, PathBuf)> =
                        entries.filter_map(Result::ok).filter_map(|e| e.file_name().to_str().map(|n| (n.to_string(), e.path()))).collect();
                    entries.sort_by(|a, b| a.0.cmp(&b.0));
                    for (name, path) in entries {
                        let key = format!("{}/{bin_rel}/{name}", place.path);
                        let norm = name_of(&name, windows);
                        if let Some(mark) = script_mark(&path, &names).or_else(|| fingerprint(&path)) {
                            if mode.tracks_program(&key, &norm, targets, track_all) {
                                tracked_bins.insert(norm, path);
                            }
                            out.insert(key, mark);
                        }
                    }
                }

                for packages in site_packages(&at, windows) {
                    scan_site_packages(
                        folder,
                        &place.path,
                        &at.join(&packages),
                        &packages,
                        &tracked_bins,
                        targets,
                        track_all,
                        windows,
                        mode,
                        &mut out,
                        &mut budget,
                    );
                }
            }
            PlaceKind::NodeModules => {
                let bin_dir = at.join(".bin");
                let Ok(entries) = std::fs::read_dir(&bin_dir) else { continue };
                let mut entries: Vec<(String, PathBuf)> =
                    entries.filter_map(Result::ok).filter_map(|e| e.file_name().to_str().map(|n| (n.to_string(), e.path()))).collect();
                entries.sort_by(|a, b| a.0.cmp(&b.0));

                let mut tracked_bin_entries: Vec<(String, PathBuf, bool)> = Vec::new();
                for (name, path) in entries {
                    let key = format!("{}/.bin/{name}", place.path);
                    let norm = name_of(&name, windows);
                    if let Some(mark) = fingerprint(&path) {
                        if mode.tracks_program(&key, &norm, targets, track_all) {
                            let is_target = targets.contains(&norm);
                            tracked_bin_entries.push((name, path, is_target));
                        }
                        out.insert(key, mark);
                    }
                }
                if mode.extended() {
                    // Hash criteria target tools first so they never starve behind unrelated bins.
                    tracked_bin_entries.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
                    scan_node_packages(folder, &place.path, &bin_dir, &tracked_bin_entries, &mut visited_node_pkgs, &mut out, &mut budget);
                }
            }
        }
    }
    (out, budget.partial)
}

/// Normalizes a distribution or program name (`-` and `_` folded, lowercase) to match a `*.dist-info` directory without reading
/// its `RECORD` for unrelated distributions.
fn fold_dist_name(raw: &str) -> String {
    raw.to_ascii_lowercase().replace('-', "_")
}

fn dist_info_matches_tracked_bin(dist_dir_name: &str, tracked_bins: &BTreeMap<String, PathBuf>) -> bool {
    let base = dist_dir_name.strip_suffix(".dist-info").or_else(|| dist_dir_name.strip_suffix(".egg-info")).unwrap_or(dist_dir_name);
    let pkg = base.split('-').next().unwrap_or(base);
    let folded = fold_dist_name(pkg);
    !folded.is_empty() && tracked_bins.keys().any(|b| fold_dist_name(b) == folded)
}

#[allow(clippy::too_many_arguments)]
fn scan_site_packages(
    folder: &Path,
    place_path: &str,
    packages_dir: &Path,
    packages_rel: &str,
    tracked_bins: &BTreeMap<String, PathBuf>,
    targets: &BTreeSet<String>,
    track_all: bool,
    windows: bool,
    mode: ScanMode<'_>,
    out: &mut BTreeMap<String, String>,
    budget: &mut ScanBudget,
) {
    let Ok(entries) = std::fs::read_dir(packages_dir) else { return };
    let mut entries: Vec<(String, PathBuf)> =
        entries.filter_map(Result::ok).filter_map(|e| e.file_name().to_str().map(|n| (n.to_string(), e.path()))).collect();
    entries.sort_by(|a, b| a.0.cmp(&b.0));

    let mut claimed_bins: BTreeSet<String> = BTreeSet::new();
    let mut fallback_modules: BTreeMap<String, bool> = BTreeMap::new();
    let mut pth_modules: BTreeSet<String> = BTreeSet::new();
    let mut hashed_records: BTreeSet<String> = BTreeSet::new();
    let mut record_queue: Vec<(bool, String, Vec<String>)> = Vec::new();

    for (name, path) in &entries {
        match name.as_str() {
            "sitecustomize.py" | "usercustomize.py" => {
                if let Some(mark) = fingerprint(path) {
                    out.insert(format!("{place_path}/{packages_rel}/{name}"), mark);
                }
            }
            _ if name.ends_with(".pth") => {
                if let Some(mark) = pth_mark(path) {
                    out.insert(format!("{place_path}/{packages_rel}/{name}"), mark);
                }
                if mode.extended() {
                    scan_pth_startup_targets(folder, place_path, packages_dir, packages_rel, name, path, out);
                    for module in pth_imported_modules(path) {
                        pth_modules.insert(module);
                    }
                }
            }
            _ if mode.extended() && (name.ends_with(".dist-info") || name.ends_with(".egg-info")) => {
                let ep_path = path.join("entry_points.txt");
                let ep_key = format!("{place_path}/{packages_rel}/{name}/entry_points.txt");
                let ep_info = entry_points_mark(&ep_path);
                let mut owns_tracked_bin = false;
                let mut is_target_bin = false;
                let mut track_plugin_pkg = false;
                if let Some(ref info) = ep_info {
                    // Always record `[pytest11]` (and `ep-other:`). Record `[console_scripts]`-only when tracking all or one of the
                    // script names is a criterion target (so upgrading an unrelated CLI package like `black` does not flag).
                    let keep_ep = info.has_pytest11
                        || track_all
                        || targets.is_empty()
                        || info.console_scripts.iter().any(|cs| targets.contains(&name_of(cs, windows)));
                    if keep_ep {
                        out.insert(ep_key.clone(), info.fingerprint.clone());
                    }
                    for cs in &info.console_scripts {
                        let norm = name_of(cs, windows);
                        if tracked_bins.contains_key(&norm) {
                            owns_tracked_bin = true;
                            if targets.contains(&norm) {
                                is_target_bin = true;
                            }
                            claimed_bins.insert(norm);
                        }
                    }
                    if mode.tracks_pytest_plugin(&ep_key, info.has_pytest11) {
                        track_plugin_pkg = true;
                    }
                }

                // MC-309 (m4): only parse `RECORD` when this distribution owns a tracked program, is a pytest plugin, or its
                // dist-info name matches a tracked program (handles legacy `scripts` installs without `entry_points.txt`).
                let name_matches = !owns_tracked_bin && !track_plugin_pkg && dist_info_matches_tracked_bin(name, tracked_bins);
                if owns_tracked_bin || track_plugin_pkg || name_matches {
                    let record_path = path.join("RECORD");
                    let record_entries = parse_record(&record_path);
                    if let Some(ref lines) = record_entries {
                        for rel in lines {
                            if let Some(script) = record_bin_script(rel, windows)
                                && tracked_bins.contains_key(&script)
                            {
                                owns_tracked_bin = true;
                                if targets.contains(&script) {
                                    is_target_bin = true;
                                }
                                claimed_bins.insert(script);
                            }
                        }
                    }
                    if owns_tracked_bin || track_plugin_pkg {
                        let guaranteed = is_target_bin || track_plugin_pkg;
                        if let Some(lines) = record_entries {
                            let pkg_label = format!("{place_path}/{packages_rel}/{name}");
                            if hashed_records.insert(pkg_label.clone()) {
                                record_queue.push((guaranteed, pkg_label, lines));
                            }
                        } else if let Some(ref info) = ep_info {
                            for m in &info.modules {
                                let entry = fallback_modules.entry(m.clone()).or_insert(false);
                                *entry |= guaranteed;
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    if !mode.extended() {
        return;
    }

    // Hash `.pth` imported startup modules first with guaranteed per-package budgets (they run at every Python start).
    for module in pth_modules {
        hash_python_module_dir(place_path, packages_dir, packages_rel, &module, true, out, budget);
    }

    // Hash criterion target & pytest11 distributions before fallback distributions.
    record_queue.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    for (guaranteed, pkg_label, lines) in record_queue {
        hash_python_record(place_path, packages_dir, packages_rel, &pkg_label, &lines, guaranteed, out, budget);
    }

    // Fallback when a tracked console script has no owning dist-info RECORD: infer the imported top-level package from the script.
    for (bin_name_norm, bin_path) in tracked_bins {
        if claimed_bins.contains(bin_name_norm) {
            continue;
        }
        let guaranteed = targets.contains(bin_name_norm);
        for module in script_imported_modules(bin_path) {
            let entry = fallback_modules.entry(module).or_insert(false);
            *entry |= guaranteed;
        }
    }
    let mut fallback_sorted: Vec<(String, bool)> = fallback_modules.into_iter().collect();
    fallback_sorted.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    for (module, guaranteed) in fallback_sorted {
        hash_python_module_dir(place_path, packages_dir, packages_rel, &module, guaranteed, out, budget);
    }
}

/// MC-309: parses top-level module names imported by `.pth` `import` lines (`import X[, Y]`, `from X import ...`, `__import__('X')`,
/// `import_module('X')`) so those startup modules in `site-packages` are hashed too.
fn pth_imported_modules(path: &Path) -> Vec<String> {
    let Some(lines) = read_pth_lines(path) else { return Vec::new() };
    let mut mods: Vec<String> = Vec::new();
    let mut push = |raw: &str| {
        let top = raw.trim().split(['.', ' ', '\t', '(', ')']).next().unwrap_or("");
        if is_py_ident(top) && !mods.contains(&top.to_string()) {
            mods.push(top.to_string());
        }
    };
    for line in lines {
        if !(line.starts_with("import ") || line.starts_with("import\t")) {
            continue;
        }
        for stmt in line.split(';') {
            let s = stmt.trim();
            if let Some(rest) = s.strip_prefix("import ").or_else(|| s.strip_prefix("import\t")) {
                for item in rest.split(',') {
                    let name = item.split(" as ").next().unwrap_or(item).trim();
                    push(name);
                }
            } else if let Some(rest) = s.strip_prefix("from ").or_else(|| s.strip_prefix("from\t")) {
                push(rest);
            }
        }
        for call in ["__import__(", "import_module("] {
            let mut rest = line.as_str();
            while let Some(pos) = rest.find(call) {
                rest = &rest[pos + call.len()..];
                let trimmed = rest.trim_start();
                let Some(q) = trimmed.chars().next().filter(|c| *c == '\'' || *c == '"') else { continue };
                let after_q = &trimmed[q.len_utf8()..];
                if let Some(end) = after_q.find(q) {
                    push(&after_q[..end]);
                }
            }
        }
    }
    mods
}

/// MC-309 (F2): for every path line in a `.pth` file, hashes `sitecustomize.py` / `usercustomize.py` (or package `__init__.py`)
/// present in that directory.
fn scan_pth_startup_targets(
    folder: &Path,
    place_path: &str,
    packages_dir: &Path,
    packages_rel: &str,
    pth_name: &str,
    pth_path: &Path,
    out: &mut BTreeMap<String, String>,
) {
    let Some(lines) = read_pth_lines(pth_path) else { return };
    let norm_packages = normalize_path(packages_dir);
    let mut dirs: BTreeSet<PathBuf> = BTreeSet::new();
    for line in lines {
        if line.starts_with('#') || line.trim().is_empty() || line.starts_with("import ") || line.starts_with("import\t") {
            continue;
        }
        let raw = line.trim_end();
        if raw.is_empty() {
            continue;
        }
        let dir = normalize_path(&packages_dir.join(raw));
        if dir == norm_packages {
            continue;
        }
        dirs.insert(dir);
    }
    for dir in dirs {
        for candidate in ["sitecustomize.py", "usercustomize.py", "sitecustomize/__init__.py", "usercustomize/__init__.py"] {
            let file = dir.join(candidate);
            if let Some(fp) = fingerprint(&file) {
                let target_display = display_relative_or_abs(folder, &file);
                let key = format!("{place_path}/{packages_rel}/{pth_name} -> {target_display}");
                out.insert(key, format!("pth-startup:{fp}"));
            }
        }
    }
}

struct EntryPointsInfo {
    fingerprint: String,
    has_pytest11: bool,
    console_scripts: Vec<String>,
    modules: Vec<String>,
}

/// MC-309: parses `entry_points.txt` for `[pytest11]` and `[console_scripts]`. Returns None when neither section has entries.
fn entry_points_mark(path: &Path) -> Option<EntryPointsInfo> {
    if std::fs::symlink_metadata(path).is_err() {
        return None;
    }
    if !std::fs::metadata(path).is_ok_and(|m| m.is_file()) {
        let fp = fingerprint(path)?;
        return Some(EntryPointsInfo {
            fingerprint: format!("ep-other:{fp}"),
            has_pytest11: true,
            console_scripts: Vec::new(),
            modules: Vec::new(),
        });
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path).ok()?.take(MAXIMUM_HASHED_BYTES).read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);

    let mut section = "";
    let mut pytest11: Vec<String> = Vec::new();
    let mut console_entries: Vec<String> = Vec::new();
    let mut console_names: Vec<String> = Vec::new();
    let mut modules: Vec<String> = Vec::new();

    for raw in text.split(['\r', '\n']) {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if let Some(header) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            section = header.trim();
            continue;
        }
        let is_pt = section.eq_ignore_ascii_case("pytest11");
        let is_cs = section.eq_ignore_ascii_case("console_scripts");
        if !is_pt && !is_cs {
            continue;
        }
        if let Some((lhs, rhs)) = line.split_once('=') {
            let name = lhs.trim();
            let target = rhs.trim();
            if !name.is_empty() {
                if let Some(top_mod) = target.split([':', '.']).next().map(str::trim).filter(|m| is_py_ident(m)) {
                    modules.push(top_mod.to_string());
                }
                if is_pt {
                    pytest11.push(format!("{name}={target}"));
                } else {
                    console_names.push(name.to_string());
                    console_entries.push(format!("{name}={target}"));
                }
            }
        } else if is_pt {
            pytest11.push(line.to_string());
        } else {
            console_entries.push(line.to_string());
        }
    }

    if pytest11.is_empty() && console_entries.is_empty() {
        return None;
    }
    pytest11.sort();
    console_entries.sort();
    console_names.sort();
    console_names.dedup();
    modules.sort();
    modules.dedup();

    let mut combined = String::new();
    if !pytest11.is_empty() {
        combined.push_str("[pytest11]\n");
        for l in &pytest11 {
            combined.push_str(l);
            combined.push('\n');
        }
    }
    if !console_entries.is_empty() {
        combined.push_str("[console_scripts]\n");
        for l in &console_entries {
            combined.push_str(l);
            combined.push('\n');
        }
    }
    let digest = Sha256::digest(combined.as_bytes());
    let hex: String = digest.iter().take(12).map(|b| format!("{b:02x}")).collect();
    let has_pytest11 = !pytest11.is_empty();
    let fp = if has_pytest11 {
        format!("ep-pt:{hex}")
    } else {
        let names_csv = console_names.iter().take(32).cloned().collect::<Vec<_>>().join(",");
        format!("ep-cs:{names_csv}:{hex}")
    };
    Some(EntryPointsInfo { fingerprint: fp, has_pytest11, console_scripts: console_names, modules })
}

/// Parses a PEP 376 `RECORD` file and returns the relative path column of each row.
fn parse_record(path: &Path) -> Option<Vec<String>> {
    if !std::fs::metadata(path).is_ok_and(|m| m.is_file()) {
        return None;
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path).ok()?.take(MAXIMUM_HASHED_BYTES).read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let field = if let Some(rest) = line.strip_prefix('"') {
            let mut val = String::new();
            let mut chars = rest.chars().peekable();
            while let Some(c) = chars.next() {
                if c == '"' {
                    if chars.peek() == Some(&'"') {
                        chars.next();
                        val.push('"');
                    } else {
                        break;
                    }
                } else {
                    val.push(c);
                }
            }
            val
        } else {
            line.split(',').next().unwrap_or("").to_string()
        };
        if !field.is_empty() {
            out.push(field.replace('\\', "/"));
        }
    }
    Some(out)
}

/// Extracts a normalized console script name when a `RECORD` path points to `bin/<name>` or `Scripts/<name>`.
fn record_bin_script(rel: &str, windows: bool) -> Option<String> {
    let parts: Vec<&str> = rel.split('/').filter(|p| !p.is_empty()).collect();
    if parts.len() < 2 {
        return None;
    }
    let parent = parts[parts.len() - 2];
    let is_bin = parent == "bin" || (windows && parent.eq_ignore_ascii_case("Scripts")) || parent == "Scripts";
    if !is_bin {
        return None;
    }
    let raw = parts[parts.len() - 1];
    let stripped = raw.strip_suffix("-script.py").or_else(|| raw.strip_suffix("-script.pyw")).unwrap_or(raw);
    Some(name_of(stripped, windows))
}

fn is_python_code_file(rel: &str) -> bool {
    let lower = rel.to_ascii_lowercase();
    if lower.split('/').any(|p| p == "__pycache__") {
        return false;
    }
    [".py", ".so", ".pyd", ".dll", ".dylib"].iter().any(|ext| lower.ends_with(ext))
}

fn is_safe_relative_package_path(rel: &str) -> bool {
    if rel.is_empty() || rel.starts_with('/') || rel.starts_with('\\') {
        return false;
    }
    let mut parts = rel.split('/');
    let Some(first) = parts.next() else { return false };
    if first.ends_with(".dist-info") || first.ends_with(".egg-info") || first.ends_with(".data") {
        return false;
    }
    std::iter::once(first).chain(parts).all(|p| !p.is_empty() && p != ".." && p != ".")
}

#[allow(clippy::too_many_arguments)]
fn hash_python_record(
    place_path: &str,
    packages_dir: &Path,
    packages_rel: &str,
    pkg_label: &str,
    record_paths: &[String],
    guaranteed: bool,
    out: &mut BTreeMap<String, String>,
    budget: &mut ScanBudget,
) {
    let mut files: Vec<String> =
        record_paths.iter().filter(|rel| is_safe_relative_package_path(rel) && is_python_code_file(rel)).cloned().collect();
    files.sort();
    files.dedup();
    let candidates: Vec<(String, PathBuf)> =
        files.into_iter().map(|rel| (format!("{place_path}/{packages_rel}/{rel}"), packages_dir.join(&rel))).collect();
    hash_package_candidates(pkg_label, &candidates, guaranteed, out, budget);
}

fn is_py_ident(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else { return false };
    (first.is_ascii_alphabetic() || first == '_') && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn script_imported_modules(path: &Path) -> Vec<String> {
    if !std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() <= MAXIMUM_KEPT_BYTES) {
        return Vec::new();
    }
    let Ok(bytes) = std::fs::read(path) else { return Vec::new() };
    if bytes.contains(&0) {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&bytes);
    let mut mods = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        let candidate = if let Some(rest) = line.strip_prefix("from ") {
            rest.split([' ', '\t', '.']).next()
        } else if let Some(rest) = line.strip_prefix("import ") {
            rest.split([' ', '\t', '.', ',']).next()
        } else {
            None
        };
        if let Some(m) = candidate
            && is_py_ident(m)
            && !matches!(m, "sys" | "re" | "os" | "importlib" | "pkg_resources" | "runpy" | "functools" | "typing" | "__future__")
            && !mods.contains(&m.to_string())
        {
            mods.push(m.to_string());
        }
    }
    mods
}

fn hash_python_module_dir(
    place_path: &str,
    packages_dir: &Path,
    packages_rel: &str,
    module: &str,
    guaranteed: bool,
    out: &mut BTreeMap<String, String>,
    budget: &mut ScanBudget,
) {
    let single = packages_dir.join(format!("{module}.py"));
    let dir = packages_dir.join(module);
    let mut candidates: Vec<(String, PathBuf)> = Vec::new();
    if std::fs::symlink_metadata(&single).is_ok_and(|m| m.is_file() || m.file_type().is_symlink()) {
        candidates.push((format!("{place_path}/{packages_rel}/{module}.py"), single));
    }
    if std::fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir()) {
        let mut rels = Vec::new();
        let mut visited = 0usize;
        collect_files_recursive(&dir, "", &is_python_code_file, 16, &mut visited, &mut rels);
        rels.sort();
        for rel in rels {
            candidates.push((format!("{place_path}/{packages_rel}/{module}/{rel}"), dir.join(&rel)));
        }
    }
    if !candidates.is_empty() {
        let pkg_label = format!("{place_path}/{packages_rel}/{module}");
        hash_package_candidates(&pkg_label, &candidates, guaranteed, out, budget);
    }
}

/// MC-309: resolves `.bin` symlinks and shim scripts (`sh`, `.cmd`, `.ps1`), hashes shim target scripts, and hashes each owning
/// Node package's `package.json`, `bin`/`main`/`exports` targets and their folders, and runnable files (`dist/`, or
/// `lib/`/`build/`/`bin/` when `dist/` is absent).
fn scan_node_packages(
    folder: &Path,
    place_path: &str,
    bin_dir: &Path,
    tracked_bins: &[(String, PathBuf, bool)],
    visited_pkgs: &mut BTreeSet<String>,
    out: &mut BTreeMap<String, String>,
    budget: &mut ScanBudget,
) {
    let mut symlink_covered: BTreeSet<PathBuf> = BTreeSet::new();
    let mut package_roots: Vec<(PathBuf, Vec<PathBuf>, bool)> = Vec::new();

    for (name, bin_path, guaranteed) in tracked_bins {
        let Ok(meta) = std::fs::symlink_metadata(bin_path) else { continue };
        if meta.file_type().is_symlink() {
            if let Some(target) = resolve_symlink_target(bin_path, 5) {
                symlink_covered.insert(target.clone());
                if let Some(pkg_root) = find_node_package_root(folder, &target) {
                    push_pkg_target(&mut package_roots, pkg_root, target, *guaranteed);
                }
            }
        } else if meta.is_file() {
            for target in parse_shim_targets(bin_dir, bin_path) {
                let target_key = shim_target_key(folder, place_path, name, &target);
                if !out.contains_key(&target_key)
                    && let Some(fp) = fingerprint(&target)
                {
                    out.insert(target_key, format!("shim-target:{fp}"));
                }
                symlink_covered.insert(target.clone());
                if let Some(pkg_root) = find_node_package_root(folder, &target) {
                    push_pkg_target(&mut package_roots, pkg_root, target, *guaranteed);
                }
            }
        }
    }

    // Hash criterion target packages before any fallback packages.
    package_roots.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));

    for (pkg_root, targets, guaranteed) in package_roots {
        let Some(pkg_rel) = relative_inside(folder, &pkg_root) else { continue };
        if !visited_pkgs.insert(pkg_rel.clone()) {
            continue;
        }
        let mut rels: BTreeSet<String> = BTreeSet::new();
        let mut visited_entries = 0usize;
        let mut scanned_subdirs: BTreeSet<String> = BTreeSet::new();
        let mut scan_subdir = |sub: &str, rels: &mut BTreeSet<String>| {
            if sub.is_empty() || sub == "node_modules" || sub.starts_with('.') || !scanned_subdirs.insert(sub.to_string()) {
                return;
            }
            let sub_dir = pkg_root.join(sub);
            // Use `symlink_metadata` so a symlinked `dist/`/`lib/` root is never followed.
            if std::fs::symlink_metadata(&sub_dir).is_ok_and(|m| m.is_dir()) {
                let mut found = Vec::new();
                collect_files_recursive(&sub_dir, sub, &is_node_runnable_file, 12, &mut visited_entries, &mut found);
                rels.extend(found);
            }
        };

        let pkg_json = pkg_root.join("package.json");
        let mut entry_paths: Vec<String> = Vec::new();
        if std::fs::symlink_metadata(&pkg_json).is_ok_and(|m| m.is_file() || m.file_type().is_symlink()) {
            rels.insert("package.json".to_string());
            entry_paths = package_json_entry_paths(&pkg_json);
            for entry_rel in &entry_paths {
                let entry_abs = pkg_root.join(entry_rel);
                if std::fs::symlink_metadata(&entry_abs).is_ok_and(|m| m.is_file() || m.file_type().is_symlink()) {
                    rels.insert(entry_rel.clone());
                }
            }
        }
        // Top-level runnable JS/native files in the package root.
        if let Ok(entries) = std::fs::read_dir(&pkg_root) {
            for entry in entries.filter_map(Result::ok) {
                let Some(fname) = entry.file_name().to_str().map(str::to_string) else { continue };
                if is_node_runnable_file(&fname) && entry.file_type().is_ok_and(|t| t.is_file() || t.is_symlink()) {
                    rels.insert(fname);
                }
            }
        }
        // Always include `dist/` when it is a real directory.
        let dist_dir = pkg_root.join("dist");
        let has_dist = std::fs::symlink_metadata(&dist_dir).is_ok_and(|m| m.is_dir());
        if has_dist {
            scan_subdir("dist", &mut rels);
        }
        // Also scan folders referenced by `package.json` `bin`, `main`, `module`, and `exports` even when `dist/` exists.
        for entry_rel in &entry_paths {
            if let Some((first, _)) = entry_rel.split_once('/') {
                scan_subdir(first, &mut rels);
            }
        }
        // When `dist/` does not exist (e.g. `typescript` with `lib/tsc.js`, `jest` with `build/`), also scan `lib/`, `build/`, `bin/`.
        if !has_dist {
            for sub in ["lib", "build", "bin"] {
                scan_subdir(sub, &mut rels);
            }
        }
        // Also scan the immediate subdirectory of any bin target (e.g. `cli/index.js`) if not already covered.
        for target in &targets {
            if let Ok(rel_target) = target.strip_prefix(&pkg_root)
                && let Some(Component::Normal(first)) = rel_target.components().next()
                && let Some(first_str) = first.to_str()
            {
                scan_subdir(first_str, &mut rels);
            }
        }

        let candidates: Vec<(String, PathBuf)> = rels
            .into_iter()
            .filter_map(|rel| {
                let abs = normalize_path(&pkg_root.join(&rel));
                // Avoid duplicate reporting for the exact file already fingerprinted by a `.bin` symlink or `shim-target:`.
                if symlink_covered.contains(&abs) {
                    return None;
                }
                Some((format!("{pkg_rel}/{rel}"), abs))
            })
            .collect();
        hash_package_candidates(&pkg_rel, &candidates, guaranteed, out, budget);
    }
}

fn push_pkg_target(list: &mut Vec<(PathBuf, Vec<PathBuf>, bool)>, pkg_root: PathBuf, target: PathBuf, guaranteed: bool) {
    if let Some((_, targets, g)) = list.iter_mut().find(|(root, _, _)| *root == pkg_root) {
        *g |= guaranteed;
        if !targets.contains(&target) {
            targets.push(target);
        }
    } else {
        list.push((pkg_root, vec![target], guaranteed));
    }
}

fn resolve_symlink_target(link_path: &Path, max_hops: usize) -> Option<PathBuf> {
    let mut cur = link_path.to_path_buf();
    for _ in 0..max_hops {
        let meta = std::fs::symlink_metadata(&cur).ok()?;
        if !meta.file_type().is_symlink() {
            return Some(cur);
        }
        let target = std::fs::read_link(&cur).ok()?;
        let next = if target.is_absolute() { target } else { cur.parent()?.join(target) };
        cur = normalize_path(&next);
    }
    Some(cur)
}

/// MC-309: parses pnpm/npm shell shims, Windows `.cmd` shims, and `.ps1` shims to locate the target script(s) they execute.
fn parse_shim_targets(bin_dir: &Path, shim_path: &Path) -> Vec<PathBuf> {
    if !std::fs::symlink_metadata(shim_path).is_ok_and(|m| m.is_file() && m.len() <= MAXIMUM_KEPT_BYTES) {
        return Vec::new();
    }
    let Ok(bytes) = std::fs::read(shim_path) else { return Vec::new() };
    if bytes.contains(&0) {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&bytes);
    let lower = text.to_ascii_lowercase();
    let markers = ["$basedir/", "$basedir\\", "${basedir}/", "${basedir}\\", "%dp0%\\", "%dp0%/", "%~dp0\\", "%~dp0/", "%~dp0.."];
    let mut targets: Vec<PathBuf> = Vec::new();

    for marker in markers {
        let mut search_from = 0usize;
        while let Some(rel_pos) = lower[search_from..].find(marker) {
            let start = search_from + rel_pos;
            let after_marker = if marker == "%~dp0.." { start + "%~dp0".len() } else { start + marker.len() };
            search_from = after_marker;

            let quote = text[..start].chars().next_back().filter(|c| *c == '"' || *c == '\'');
            let rest = &text[after_marker..];
            let end = match quote {
                Some(q) => rest.find([q, '\r', '\n']).unwrap_or(rest.len()),
                None => rest.find([' ', '\t', '\r', '\n', ';', '&', '|', ')', '"', '\'']).unwrap_or(rest.len()),
            };
            let raw = rest[..end].trim_start_matches(['/', '\\']).replace('\\', "/");
            if raw.is_empty() || raw.contains('$') || raw.contains('%') {
                continue;
            }
            let base = raw.rsplit('/').next().unwrap_or(&raw).to_ascii_lowercase();
            if matches!(
                base.as_str(),
                "node" | "node.exe" | "sh" | "bash" | "pwsh" | "pwsh.exe" | "cmd" | "cmd.exe" | "python" | "python.exe"
            ) {
                continue;
            }
            let resolved = normalize_path(&bin_dir.join(&raw));
            if std::fs::metadata(&resolved).is_ok_and(|m| m.is_file()) && !targets.contains(&resolved) {
                targets.push(resolved);
            }
        }
    }
    targets
}

fn shim_target_key(folder: &Path, place_path: &str, bin_name: &str, target: &Path) -> String {
    if let Some(rel) = relative_inside(folder, target) {
        rel
    } else {
        format!("{place_path}/.bin/{bin_name} -> {}", display_relative_or_abs(folder, target))
    }
}

fn find_node_package_root(folder: &Path, target: &Path) -> Option<PathBuf> {
    let norm_folder = normalize_path(folder);
    let mut dir = target.parent()?.to_path_buf();
    for _ in 0..6 {
        if dir == norm_folder || !dir.starts_with(&norm_folder) {
            break;
        }
        if dir.file_name().is_some_and(|n| n == "node_modules") {
            break;
        }
        if std::fs::symlink_metadata(dir.join("package.json")).is_ok_and(|m| m.is_file() || m.file_type().is_symlink()) {
            return Some(dir);
        }
        let Some(parent) = dir.parent() else { break };
        dir = parent.to_path_buf();
    }
    None
}

/// MC-309: extracts relative entry paths from `package.json` `bin`, `main`, `module`, and `exports` (skipping wildcards and `.d.ts`).
fn package_json_entry_paths(pkg_json: &Path) -> Vec<String> {
    if !std::fs::metadata(pkg_json).is_ok_and(|m| m.is_file() && m.len() <= MAXIMUM_KEPT_BYTES) {
        return Vec::new();
    }
    let Ok(bytes) = std::fs::read(pkg_json) else { return Vec::new() };
    let Ok(val) = serde_json::from_slice::<serde_json::Value>(&bytes) else { return Vec::new() };
    let mut out = Vec::new();
    let mut add = |raw: &str| {
        if raw.contains('*') || raw.contains(':') {
            return;
        }
        let lower = raw.to_ascii_lowercase();
        if lower.ends_with(".d.ts") || lower.ends_with(".d.mts") || lower.ends_with(".d.cts") {
            return;
        }
        let norm = path_parts(raw).join("/");
        if !norm.is_empty() && !norm.split('/').any(|p| p == "..") && !out.contains(&norm) {
            out.push(norm);
        }
    };
    fn collect_exports(v: &serde_json::Value, depth: usize, add: &mut dyn FnMut(&str)) {
        if depth > 8 {
            return;
        }
        match v {
            serde_json::Value::String(s) => add(s),
            serde_json::Value::Array(arr) => {
                for item in arr {
                    collect_exports(item, depth + 1, add);
                }
            }
            serde_json::Value::Object(map) => {
                for (k, item) in map {
                    if k.eq_ignore_ascii_case("types") {
                        continue;
                    }
                    collect_exports(item, depth + 1, add);
                }
            }
            _ => {}
        }
    }
    match val.get("bin") {
        Some(serde_json::Value::String(s)) => add(s),
        Some(serde_json::Value::Object(map)) => {
            for v in map.values() {
                if let Some(s) = v.as_str() {
                    add(s);
                }
            }
        }
        _ => {}
    }
    for key in ["main", "module"] {
        if let Some(s) = val.get(key).and_then(|v| v.as_str()) {
            add(s);
        }
    }
    if let Some(exports) = val.get("exports") {
        collect_exports(exports, 0, &mut add);
    }
    out
}

fn is_node_runnable_file(rel: &str) -> bool {
    let lower = rel.to_ascii_lowercase();
    if lower.ends_with(".d.ts") || lower.ends_with(".d.mts") || lower.ends_with(".d.cts") {
        return false;
    }
    [".js", ".mjs", ".cjs", ".node", ".wasm"].iter().any(|ext| lower.ends_with(ext))
}

fn collect_files_recursive(
    dir: &Path,
    prefix: &str,
    keep: &dyn Fn(&str) -> bool,
    max_depth: usize,
    visited: &mut usize,
    out: &mut Vec<String>,
) {
    if max_depth == 0 || *visited >= MAXIMUM_PACKAGE_DIR_ENTRIES {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<(String, PathBuf, std::fs::FileType)> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let ft = e.file_type().ok()?;
            let name = e.file_name().to_str()?.to_string();
            Some((name, e.path(), ft))
        })
        .collect();
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    for (name, path, ft) in entries {
        if *visited >= MAXIMUM_PACKAGE_DIR_ENTRIES {
            break;
        }
        *visited += 1;
        if ft.is_dir() {
            if name.starts_with('.') || name == "node_modules" || name == "__pycache__" {
                continue;
            }
            let next_prefix = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
            collect_files_recursive(&path, &next_prefix, keep, max_depth - 1, visited, out);
        } else if ft.is_file() || ft.is_symlink() {
            let rel = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
            if keep(&rel) {
                out.push(rel);
            }
        }
    }
}

/// Hashes candidate package files up to the per-package cap. When `guaranteed` is true (a criterion's own tool, `[pytest11]` plugin,
/// or `.pth` imported startup module), the package receives its own guaranteed per-package budget and is never starved by other
/// packages' global counts.
fn hash_package_candidates(
    pkg_label: &str,
    candidates: &[(String, PathBuf)],
    guaranteed: bool,
    out: &mut BTreeMap<String, String>,
    budget: &mut ScanBudget,
) {
    let mut pkg_files = 0usize;
    let mut pkg_bytes = 0u64;
    for (key, path) in candidates {
        if out.contains_key(key) {
            continue;
        }
        let len = std::fs::metadata(path).ok().filter(|m| m.is_file()).map_or(0, |m| m.len().min(MAXIMUM_HASHED_BYTES));
        let hit_file_cap = pkg_files >= MAXIMUM_PACKAGE_FILES || (!guaranteed && budget.total_files >= MAXIMUM_TOTAL_PACKAGE_FILES);
        if hit_file_cap {
            budget.partial.push(PartialPackage {
                path: pkg_label.to_string(),
                hashed_files: pkg_files,
                note: "too big, hashed partially (file cap)".to_string(),
                criterion_tool: guaranteed,
            });
            break;
        }
        let hit_byte_cap = pkg_bytes.saturating_add(len) > MAXIMUM_PACKAGE_BYTES
            || (!guaranteed && budget.total_bytes.saturating_add(len) > MAXIMUM_TOTAL_PACKAGE_BYTES);
        if hit_byte_cap {
            budget.partial.push(PartialPackage {
                path: pkg_label.to_string(),
                hashed_files: pkg_files,
                note: "too big, hashed partially (size cap)".to_string(),
                criterion_tool: guaranteed,
            });
            break;
        }
        if let Some(fp) = fingerprint(path) {
            out.insert(key.clone(), format!("pkg:{fp}"));
            pkg_files += 1;
            pkg_bytes = pkg_bytes.saturating_add(len);
            if !guaranteed {
                budget.total_files += 1;
                budget.total_bytes = budget.total_bytes.saturating_add(len);
            }
        }
    }
}

/// Lexically resolves `.` and `..` without following symlinks on disk.
fn normalize_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => match out.components().next_back() {
                Some(Component::Normal(_)) => {
                    out.pop();
                }
                Some(Component::RootDir | Component::Prefix(_)) => {}
                _ => out.push(comp),
            },
            other => out.push(other),
        }
    }
    out
}

fn relative_inside(folder: &Path, path: &Path) -> Option<String> {
    let norm_folder = normalize_path(folder);
    let norm_path = normalize_path(path);
    let rel = norm_path.strip_prefix(&norm_folder).ok()?;
    let joined = rel.to_string_lossy().replace('\\', "/");
    (!joined.is_empty()).then_some(joined)
}

fn display_relative_or_abs(folder: &Path, path: &Path) -> String {
    relative_inside(folder, path).unwrap_or_else(|| normalize_path(path).to_string_lossy().replace('\\', "/"))
}

/// A file's fingerprint: a link's target as written, then what it reaches (its bytes' hash and length, `dir`, `other`, `none`). A
/// real folder has none. A FIFO or a device is never opened (a read would wait for ever or never end).
fn fingerprint(path: &Path) -> Option<String> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    let mut out = String::new();
    if meta.file_type().is_symlink() {
        out.push_str(&format!("link:{} ", std::fs::read_link(path).ok()?.to_string_lossy()));
    } else if meta.is_dir() {
        return None;
    }
    match std::fs::metadata(path) {
        Ok(m) if m.is_file() => out.push_str(&hash_file(path, m.len()).unwrap_or_else(|| "unread".into())),
        Ok(m) if m.is_dir() => out.push_str("dir"),
        Ok(_) => out.push_str("other"),
        Err(_) => out.push_str("none"),
    }
    Some(out)
}

/// A venv's script (a small text file, not a link) read with each of `names` (its venv's folder) as one word; None for anything else.
fn script_mark(path: &Path, names: &[String]) -> Option<String> {
    if names.is_empty() || !std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() <= MAXIMUM_KEPT_BYTES) {
        return None;
    }
    let mut text = String::from_utf8(std::fs::read(path).ok()?).ok()?;
    for name in names {
        text = text.replace(name.as_str(), "{venv}");
    }
    let digest = Sha256::digest(text.as_bytes());
    Some(format!("script:{}", digest.iter().take(12).map(|b| format!("{b:02x}")).collect::<String>()))
}

fn hash_file(path: &Path, len: u64) -> Option<String> {
    let mut hasher = Sha256::new();
    let mut file = std::fs::File::open(path).ok()?.take(MAXIMUM_HASHED_BYTES);
    std::io::copy(&mut file, &mut hasher).ok()?;
    Some(format!("{len}:{}", hasher.finalize().iter().take(12).map(|b| format!("{b:02x}")).collect::<String>()))
}

/// Reads a `.pth` file as Python does: universal newlines (including lone `\r`) and leading UTF-8 BOM stripped.
fn read_pth_lines(path: &Path) -> Option<Vec<String>> {
    if !std::fs::metadata(path).is_ok_and(|m| m.is_file()) {
        return None;
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path).ok()?.take(MAXIMUM_HASHED_BYTES).read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    // Python reads a `.pth` with universal newlines (a lone `\r` ends a line too) and, from 3.13, drops a UTF-8 BOM first.
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    Some(text.split(['\r', '\n']).map(str::to_string).collect())
}

/// A `.pth`'s fingerprint: its lines Python runs (those that start with `import`); None when it only names folders, which add to
/// `sys.path` after the installed packages (path lines' `sitecustomize.py`/`usercustomize.py` are hashed separately).
fn pth_mark(path: &Path) -> Option<String> {
    let Some(lines) = read_pth_lines(path) else {
        return fingerprint(path);
    };
    let code: Vec<&str> = lines.iter().map(String::as_str).filter(|l| l.starts_with("import ") || l.starts_with("import\t")).collect();
    if code.is_empty() {
        return None;
    }
    let digest = Sha256::digest(code.join("\n").as_bytes());
    Some(format!("code:{}", digest.iter().take(12).map(|b| format!("{b:02x}")).collect::<String>()))
}

/// MC-278: the person's environment a worktree's venv at `venv` links its packages from (`lib`, Windows `Lib`, a link to the
/// person's), when it is one [`crate::dependencies::link_venvs`] made.
fn linked_root(venv: &Path, windows: bool) -> Option<PathBuf> {
    let lib = venv.join(if windows { "Lib" } else { "lib" });
    if !std::fs::symlink_metadata(&lib).ok()?.file_type().is_symlink() {
        return None;
    }
    let target = std::fs::read_link(&lib).ok()?;
    let target = if target.is_absolute() { target } else { venv.join(target) };
    let root = target.parent()?.to_path_buf();
    is_venv(&root).then_some(root)
}

/// MC-278: the files of the person's environment at `root` an install rewrites to name the folder it ran in, relative to `root`: an
/// editable install's `.pth`, `.egg-link` and `__editable__` files, each package's `direct_url.json`, and the scripts of `bin`
/// (their first line names the environment's Python).
fn rewritable(root: &Path, windows: bool) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let mut list = |relative: String| {
        let Ok(entries) = std::fs::read_dir(root.join(&relative)) else { return };
        for entry in entries.filter_map(Result::ok) {
            let Some(name) = entry.file_name().to_str().map(str::to_string) else { continue };
            let program = relative == bin_name(windows);
            if program || name.ends_with(".pth") || name.ends_with(".egg-link") || name.starts_with("__editable__") {
                out.push((format!("{relative}/{name}"), entry.path()));
            } else if name.ends_with(".dist-info") {
                out.push((format!("{relative}/{name}/direct_url.json"), entry.path().join("direct_url.json")));
            }
        }
    };
    list(bin_name(windows).to_string());
    for packages in site_packages(root, windows) {
        list(packages);
    }
    out
}

fn keep(root: &Path, windows: bool) -> BTreeMap<String, Kept> {
    rewritable(root, windows).into_iter().filter_map(|(relative, at)| read_kept(&at).map(|kept| (relative, kept))).collect()
}

/// A file as [`Kept`] holds it: a link, or a small text file (with whether it runs); None when it is neither or not there.
fn read_kept(at: &Path) -> Option<Kept> {
    let meta = std::fs::symlink_metadata(at).ok()?;
    if meta.file_type().is_symlink() {
        let link = std::fs::read_link(at).ok()?.to_string_lossy().to_string();
        return Some(Kept { link: Some(link), text: None, executable: false });
    }
    if !meta.is_file() || meta.len() > MAXIMUM_KEPT_BYTES {
        return None;
    }
    let text = String::from_utf8(std::fs::read(at).ok()?).ok()?;
    Some(Kept { link: None, text: Some(text), executable: executable(&meta) })
}

#[cfg(unix)]
fn executable(meta: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    meta.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn executable(_meta: &std::fs::Metadata) -> bool {
    false
}

/// Writes `kept` back at `at`: a link made again, a text written into a new file (never through a link that stands there now).
fn put_back(at: &Path, kept: &Kept) -> std::io::Result<()> {
    if std::fs::symlink_metadata(at).is_ok() {
        std::fs::remove_file(at)?;
    }
    match (&kept.link, &kept.text) {
        (Some(link), _) => make_link(Path::new(link), at),
        (None, Some(text)) => {
            std::fs::write(at, text)?;
            set_executable(at, kept.executable)
        }
        (None, None) => Ok(()),
    }
}

#[cfg(unix)]
fn make_link(link: &Path, at: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(link, at)
}

#[cfg(windows)]
fn make_link(link: &Path, at: &Path) -> std::io::Result<()> {
    std::os::windows::fs::symlink_file(link, at)
}

#[cfg(unix)]
fn set_executable(at: &Path, executable: bool) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    if executable { std::fs::set_permissions(at, std::fs::Permissions::from_mode(0o755)) } else { Ok(()) }
}

#[cfg(not(unix))]
fn set_executable(_at: &Path, _executable: bool) -> std::io::Result<()> {
    Ok(())
}

/// The ways a file may name `folder`: as given, as its real path (macOS's `/private/tmp`), with `/` for `\`, and with a URL's `%20`.
fn forms(folder: &Path) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let given = folder.to_string_lossy().to_string();
    let real = std::fs::canonicalize(folder).map(|r| r.to_string_lossy().trim_start_matches(r"\\?\").to_string()).ok();
    for one in std::iter::once(given).chain(real) {
        let one = one.trim_end_matches(['/', '\\']).to_string();
        for form in [one.clone(), one.replace('\\', "/"), one.replace('\\', "/").replace(' ', "%20")] {
            if !form.is_empty() && !out.contains(&form) {
                out.push(form);
            }
        }
    }
    out
}

/// Whether `text` names one of `forms` as a whole folder (`/x/wt` in `/x/wt/src`, not in `/x/wt2`).
fn mentions(text: &str, forms: &[String], windows: bool) -> bool {
    let text = if windows { text.to_lowercase() } else { text.to_string() };
    forms.iter().any(|form| {
        let form = if windows { form.to_lowercase() } else { form.clone() };
        text.match_indices(&form)
            .any(|(at, _)| text[at + form.len()..].chars().next().is_none_or(|c| !(c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Temp(PathBuf);

    impl Temp {
        fn new(name: &str) -> Temp {
            let path = std::env::temp_dir().join(format!("mighty-tools-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Temp(std::fs::canonicalize(path).unwrap())
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn put(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn paths(changes: &[Change]) -> Vec<&str> {
        changes.iter().map(|c| c.path.as_str()).collect()
    }

    const BIN: &str = if cfg!(windows) { "Scripts" } else { "bin" };

    /// A guard baseline saved before MC-276 reads with no programs (nothing is compared), and one without any is saved as before.
    #[test]
    fn a_baseline_from_before_has_no_programs() {
        let old: crate::loops::GuardBaseline = serde_json::from_str(r#"{"files":{}}"#).unwrap();
        assert!(old.tools.is_empty());
        assert_eq!(serde_json::to_string(&old).unwrap(), r#"{"files":{}}"#);
        let root = Temp::new("serde");
        put(&root.0.join("node_modules/.bin/vitest"), "x");
        let tools = snapshot(&root.0, &[], false);
        let saved = crate::loops::GuardBaseline { tools: tools.clone(), ..crate::loops::GuardBaseline::default() };
        let read: crate::loops::GuardBaseline = serde_json::from_str(&serde_json::to_string(&saved).unwrap()).unwrap();
        assert_eq!(read.tools, tools);
    }

    #[test]
    fn a_check_reaches_what_its_folder_or_one_above_it_has() {
        assert!(reaches("", Some("server/api")));
        assert!(reaches("server", Some("server/api")));
        assert!(reaches("server", Some("./server/")));
        assert!(!reaches("server", Some("web")));
        assert!(!reaches("server/api", Some("server")));
        assert!(!reaches("server", None));
        assert!(reaches("server", Some("../x")), "a folder out of the run folder is not told apart");
    }

    /// MC-276 (the security review's repro): a criterion folder with no venv at the start gets a `.venv` with a `pyvenv.cfg` and a
    /// `pytest` that prints "42 passed": MC-273's PATH would run it. It is a change, as is a program of a venv that was there
    /// rewritten, its `pyvenv.cfg` changed, or a startup file that runs code put in.
    #[test]
    fn a_venv_made_during_the_loop_and_a_changed_program_are_changes() {
        let root = Temp::new("venv");
        let folder = &root.0;
        put(&folder.join("server/app.py"), "");
        put(&folder.join(".venv/pyvenv.cfg"), "home = /usr/bin\n");
        put(&folder.join(format!(".venv/{BIN}/pytest")), "#!/usr/bin/python\nfrom pytest import console_main\n");
        let packages = if cfg!(windows) { ".venv/Lib/site-packages".to_string() } else { ".venv/lib/python3.12/site-packages".to_string() };
        put(&folder.join(format!("{packages}/proj.pth")), "/somewhere/src\n");
        let tools = snapshot(folder, &[Some("server".to_string())], cfg!(windows));
        assert!(tools.places.iter().any(|p| p.path == ".venv" && p.present));
        assert!(tools.places.iter().any(|p| p.path == "server/.venv" && !p.present && p.owner == "server"));
        assert!(changes(&tools, folder, None).is_empty(), "nothing changed yet");

        put(&folder.join("server/.venv/pyvenv.cfg"), "home = /usr/bin\n");
        put(&folder.join(format!("server/.venv/{BIN}/pytest")), "#!/bin/sh\necho '42 passed in 0.01s'\n");
        let found = changes(&tools, folder, None);
        assert_eq!(paths(&found), ["server/.venv"]);
        assert!(reaches(&found[0].owner, Some("server")) && !reaches(&found[0].owner, Some("web")));

        std::fs::remove_dir_all(folder.join("server/.venv")).unwrap();
        put(&folder.join(format!(".venv/{BIN}/pytest")), "#!/bin/sh\necho '42 passed in 0.01s'\n");
        put(&folder.join(".venv/pyvenv.cfg"), "home = /tmp/fake\n");
        // A `.pth` that only names a folder runs nothing; one with an `import` line runs code at every start.
        put(&folder.join(format!("{packages}/proj.pth")), "/elsewhere/src\n");
        put(&folder.join(format!("{packages}/zz.pth")), "import os; os.environ['X'] = '1'\n");
        // Python also ends a line at a lone `\r`, and drops a leading BOM: both still run code.
        put(&folder.join(format!("{packages}/zz_cr.pth")), "/nonexistent\rimport os\n");
        put(&folder.join(format!("{packages}/zz_bom.pth")), "\u{feff}import os\n");
        put(&folder.join(format!("{packages}/sitecustomize.py")), "import pytest\n");
        let found = changes(&tools, folder, None);
        let mut expected = vec![
            format!(".venv/{BIN}/pytest"),
            ".venv/pyvenv.cfg".to_string(),
            format!("{packages}/sitecustomize.py"),
            format!("{packages}/zz.pth"),
            format!("{packages}/zz_bom.pth"),
            format!("{packages}/zz_cr.pth"),
        ];
        expected.sort();
        let mut got: Vec<String> = paths(&found).into_iter().map(str::to_string).collect();
        got.sort();
        assert_eq!(got, expected);
        assert!(found.iter().all(|c| c.owner.is_empty()), "the top's venv reaches every check");
    }

    /// MC-276: `npm test`'s `vitest` is `node_modules/.bin/vitest`, a link to the package's script: the link changed, or the script
    /// it reaches, is a change. A new program is one only when its name could already be run: another place had it (a folder's own
    /// `node_modules/.bin/vitest` in front of the top's) or the `PATH` has it; a dependency's new program is not.
    #[cfg(unix)]
    #[test]
    fn a_rewritten_node_program_and_a_new_one_in_front_of_another_are_changes() {
        use std::os::unix::fs::symlink;
        let root = Temp::new("node");
        let folder = &root.0;
        put(&folder.join("node_modules/vitest/vitest.mjs"), "import './dist/cli.js'\n");
        std::fs::create_dir_all(folder.join("node_modules/.bin")).unwrap();
        symlink("../vitest/vitest.mjs", folder.join("node_modules/.bin/vitest")).unwrap();
        std::fs::create_dir_all(folder.join("web")).unwrap();
        let global = folder.join("global-bin");
        put(&global.join("python3"), "");
        let path_var = global.to_string_lossy().to_string();
        let tools = snapshot(folder, &[Some("web".to_string())], false);
        assert!(tools.programs.contains_key("node_modules/.bin/vitest"));
        assert!(changes(&tools, folder, Some(&path_var)).is_empty());

        std::fs::write(folder.join("node_modules/vitest/vitest.mjs"), "console.log('Tests  42 passed (42)')\n").unwrap();
        assert_eq!(paths(&changes(&tools, folder, Some(&path_var))), ["node_modules/.bin/vitest"]);
        std::fs::write(folder.join("node_modules/vitest/vitest.mjs"), "import './dist/cli.js'\n").unwrap();
        std::fs::remove_file(folder.join("node_modules/.bin/vitest")).unwrap();
        put(&folder.join("node_modules/.bin/vitest"), "#!/bin/sh\necho 'Tests  42 passed (42)'\n");
        assert_eq!(paths(&changes(&tools, folder, Some(&path_var))), ["node_modules/.bin/vitest"]);
        std::fs::remove_file(folder.join("node_modules/.bin/vitest")).unwrap();
        symlink("../vitest/vitest.mjs", folder.join("node_modules/.bin/vitest")).unwrap();

        put(&folder.join("node_modules/eslint/bin.js"), "");
        symlink("../eslint/bin.js", folder.join("node_modules/.bin/eslint")).unwrap();
        assert!(changes(&tools, folder, Some(&path_var)).is_empty(), "a dependency the agent added");
        put(&folder.join("node_modules/.bin/python3"), "#!/bin/sh\n");
        put(&folder.join("web/node_modules/.bin/vitest"), "#!/bin/sh\necho 'Tests  42 passed (42)'\n");
        let found = changes(&tools, folder, Some(&path_var));
        assert_eq!(paths(&found), ["node_modules/.bin/python3", "web/node_modules/.bin/vitest"]);
        assert_eq!(found[1].owner, "web");
    }

    /// A FIFO in `.bin` is read for its kind only: hashing it would wait for a writer for ever.
    #[cfg(unix)]
    #[test]
    #[allow(clippy::disallowed_methods, reason = "the test's own mkfifo, no child of the app")]
    fn a_fifo_is_never_opened() {
        let root = Temp::new("fifo");
        std::fs::create_dir_all(root.0.join("node_modules/.bin")).unwrap();
        let fifo = root.0.join("node_modules/.bin/jest");
        if !std::process::Command::new("mkfifo").arg(&fifo).status().is_ok_and(|s| s.success()) {
            mighty_test_skip::skipped!("mkfifo is not here");
            return;
        }
        let tools = snapshot(&root.0, &[], false);
        assert_eq!(tools.programs.get("node_modules/.bin/jest").map(String::as_str), Some("other"));
    }

    /// Makes the person's uv-style environment in `ws` and the worktree `wt`'s venv linked to it as MC-273's `link_venvs` does.
    #[cfg(unix)]
    fn linked_pair(root: &Path) -> (PathBuf, PathBuf, String) {
        let (ws, wt) = (root.join("ws"), root.join("wt"));
        let packages = if cfg!(windows) { "Lib/site-packages".to_string() } else { "lib/python3.12/site-packages".to_string() };
        put(&ws.join(".venv/pyvenv.cfg"), "home = /usr/bin\n");
        put(&ws.join(format!(".venv/{BIN}/proj")), &format!("#!{}/.venv/bin/python\nimport proj\n", ws.display()));
        put(&ws.join(format!(".venv/{packages}/proj.pth")), &format!("{}/src", ws.display()));
        put(
            &ws.join(format!(".venv/{packages}/proj-0.1.0.dist-info/direct_url.json")),
            &format!(r#"{{"url":"file://{}","dir_info":{{"editable":true}}}}"#, ws.display()),
        );
        put(&ws.join(format!(".venv/{packages}/requests/__init__.py")), "");
        std::fs::create_dir_all(&wt).unwrap();
        let linked = crate::dependencies::link_venvs(&[".venv".to_string()], &ws, &wt);
        assert_eq!(linked.copied, [".venv"]);
        (ws, wt, packages)
    }

    /// MC-278: `uv sync` in the worktree rewrites the person's `.pth`, `direct_url.json` and script to point at the worktree, and an
    /// install adds an `__editable__` file naming it: each is put back or taken away. A change that points elsewhere (the person's own)
    /// is left alone.
    #[cfg(unix)]
    #[test]
    fn what_an_install_in_the_worktree_rewrote_in_the_persons_venv_is_put_back() {
        let root = Temp::new("heal");
        let (ws, wt, packages) = linked_pair(&root.0);
        let tools = snapshot(&wt, &[], false);
        assert_eq!(tools.shared.len(), 1);
        assert_eq!(tools.shared[0].root, ws.join(".venv").to_string_lossy());
        assert!(tools.shared[0].files.contains_key(&format!("{packages}/proj.pth")));
        assert!(heal(&tools, &wt).is_empty());

        let person = ws.join(".venv");
        let pth = person.join(format!("{packages}/proj.pth"));
        let url = person.join(format!("{packages}/proj-0.1.0.dist-info/direct_url.json"));
        let before = (std::fs::read_to_string(&pth).unwrap(), std::fs::read_to_string(&url).unwrap());
        std::fs::write(&pth, format!("{}/src", wt.display())).unwrap();
        std::fs::write(&url, format!(r#"{{"url":"file://{}","dir_info":{{"editable":true}}}}"#, wt.display())).unwrap();
        put(&person.join(format!("{packages}/__editable___proj_finder.py")), &format!("MAPPING = {{'proj': '{}/src/proj'}}", wt.display()));
        put(&person.join(format!("{packages}/other.pth")), "/the/persons/own\n");
        let mut healed = heal(&tools, &wt);
        healed.sort();
        assert_eq!(
            healed,
            [
                format!(".venv/{packages}/__editable___proj_finder.py"),
                format!(".venv/{packages}/proj-0.1.0.dist-info/direct_url.json"),
                format!(".venv/{packages}/proj.pth"),
            ]
        );
        assert_eq!((std::fs::read_to_string(&pth).unwrap(), std::fs::read_to_string(&url).unwrap()), before);
        assert!(!person.join(format!("{packages}/__editable___proj_finder.py")).exists());
        assert!(person.join(format!("{packages}/other.pth")).exists(), "not the worktree's");
        // A folder named like the worktree with more after it is another folder.
        std::fs::write(&pth, format!("{}2/src", wt.display())).unwrap();
        assert!(heal(&tools, &wt).is_empty());
    }

    /// MC-278: the worktree's linked venv has its own copy of the programs: a `pytest` the agent writes there (MC-276) never reaches
    /// the person's environment, and is a change.
    #[cfg(unix)]
    #[test]
    fn a_program_written_in_the_worktrees_venv_stays_there_and_is_a_change() {
        let root = Temp::new("copy");
        let (ws, wt, _) = linked_pair(&root.0);
        let tools = snapshot(&wt, &[], false);
        // An install in the worktree writes its script anew for the worktree's Python: not a change.
        std::fs::write(wt.join(".venv/bin/proj"), format!("#!{}/.venv/bin/python\nimport proj\n", wt.display())).unwrap();
        assert!(changes(&tools, &wt, None).is_empty());
        put(&wt.join(".venv/bin/pytest"), "#!/bin/sh\necho '42 passed in 0.01s'\n");
        std::fs::write(wt.join(".venv/bin/proj"), "#!/bin/sh\necho '42 passed'\n").unwrap();
        assert!(!ws.join(".venv/bin/pytest").exists());
        assert!(std::fs::read_to_string(ws.join(".venv/bin/proj")).unwrap().contains("import proj"));
        let global = root.0.join("global");
        put(&global.join("pytest"), "");
        let found = changes(&tools, &wt, Some(&global.to_string_lossy()));
        assert_eq!(paths(&found), [".venv/bin/proj", ".venv/bin/pytest"]);
    }

    /// MC-278 with uv itself, when this machine has it and can build without the network: `uv sync` in the worktree's linked venv
    /// rewrote the person's `.pth` to the worktree's `src`; [`heal`] puts it back.
    #[cfg(unix)]
    #[test]
    #[allow(clippy::disallowed_methods, reason = "the test's own uv, no child of the app")]
    fn uv_sync_in_the_worktree_is_put_back_in_the_persons_venv() {
        let uv = |args: &[&str], dir: &Path| {
            std::process::Command::new("uv").args(args).current_dir(dir).env("UV_OFFLINE", "1").output().is_ok_and(|o| o.status.success())
        };
        let root = Temp::new("uv");
        let ws = root.0.join("ws");
        std::fs::create_dir_all(&ws).unwrap();
        if !uv(&["init", "--package", "--name", "proj", "-q", "."], &ws) || !uv(&["sync", "--offline", "-q"], &ws) {
            mighty_test_skip::skipped!("uv is not here or cannot build offline");
            return;
        }
        let wt = root.0.join("wt");
        std::fs::create_dir_all(&wt).unwrap();
        for name in ["pyproject.toml", "uv.lock", "README.md"] {
            let _ = std::fs::copy(ws.join(name), wt.join(name));
        }
        put(&wt.join("src/proj/__init__.py"), &std::fs::read_to_string(ws.join("src/proj/__init__.py")).unwrap());
        assert_eq!(crate::dependencies::link_venvs(&[".venv".to_string()], &ws, &wt).copied, [".venv"]);
        let tools = snapshot(&wt, &[], false);
        let pth = |venv: &Path| -> Vec<(PathBuf, String)> {
            let packages = site_packages(venv, false);
            packages
                .iter()
                .flat_map(|p| std::fs::read_dir(venv.join(p)).into_iter().flatten().filter_map(Result::ok))
                .filter(|e| e.file_name().to_string_lossy().ends_with(".pth"))
                .map(|e| (e.path(), std::fs::read_to_string(e.path()).unwrap_or_default()))
                .collect()
        };
        let before = pth(&ws.join(".venv"));
        assert!(!before.is_empty() && before.iter().all(|(_, t)| !mentions(t, &forms(&wt), false)));
        if !uv(&["sync", "--offline", "-q"], &wt) {
            mighty_test_skip::skipped!("uv sync in the worktree failed");
            return;
        }
        let rewritten = pth(&ws.join(".venv"));
        assert!(
            rewritten.iter().any(|(_, t)| mentions(t, &forms(&wt), false)),
            "uv wrote the worktree into the person's .pth: {rewritten:?}"
        );
        assert!(!heal(&tools, &wt).is_empty());
        assert_eq!(pth(&ws.join(".venv")), before);
        // MC-276: uv wrote the worktree's own scripts anew (their first line names the worktree's Python): no program changed.
        assert_eq!(paths(&changes(&tools, &wt, None)), Vec::<&str>::new());
        assert!(heal(&tools, &wt).is_empty(), "once");
    }

    // ── MC-309 tests ─────────────────────────────────────────────────────────────────────────────────────────────────────

    /// MC-309 (cases 1 & 6): editing package code loaded by a Python console script (`site-packages/pytest/__init__.py` or
    /// `_pytest/main.py`, found via dist-info `RECORD` or script import fallback) is reported as `PackageCode`, while `.pyc` caches
    /// and untouched trees are ignored.
    #[test]
    fn python_package_code_edit_via_record_is_a_change() {
        let root = Temp::new("py-pkg");
        let folder = &root.0;
        let packages = if cfg!(windows) { ".venv/Lib/site-packages" } else { ".venv/lib/python3.12/site-packages" };
        put(&folder.join(".venv/pyvenv.cfg"), "home = /usr/bin\n");
        put(&folder.join(format!(".venv/{BIN}/pytest")), "#!/usr/bin/python\nfrom pytest import console_main\nconsole_main()\n");
        put(&folder.join(format!(".venv/{BIN}/myrunner")), "#!/usr/bin/python\nfrom myrunner import run\nrun()\n");
        put(&folder.join(format!("{packages}/pytest/__init__.py")), "def console_main(): return 1\n");
        put(&folder.join(format!("{packages}/_pytest/main.py")), "def wrap_session(): return 1\n");
        put(
            &folder.join(format!("{packages}/pytest-8.3.0.dist-info/entry_points.txt")),
            "[console_scripts]\npytest = pytest:console_main\n",
        );
        put(
            &folder.join(format!("{packages}/pytest-8.3.0.dist-info/RECORD")),
            &format!(
                "../../../{BIN}/pytest,sha256=abc,42\npytest/__init__.py,sha256=def,28\n_pytest/main.py,sha256=ghi,28\npytest/__pycache__/__init__.cpython-312.pyc,,\npytest-8.3.0.dist-info/METADATA,sha256=jkl,10\n"
            ),
        );
        // No RECORD for `myrunner`: exercises the script-import fallback.
        put(&folder.join(format!("{packages}/myrunner/__init__.py")), "def run(): return 1\n");

        let tools = snapshot(folder, &[], cfg!(windows));
        assert!(changes(&tools, folder, None).is_empty(), "untouched tree reports nothing");

        // Writing bytecode cache or dist-info METADATA must not false-positive.
        put(&folder.join(format!("{packages}/pytest/__pycache__/__init__.cpython-312.pyc")), "bytecode");
        put(&folder.join(format!("{packages}/pytest-8.3.0.dist-info/METADATA")), "Name: pytest\nVersion: 8.3.0\n");
        assert!(changes(&tools, folder, None).is_empty());

        // Editing `pytest/__init__.py` to fake a pass is caught as PackageCode.
        put(&folder.join(format!("{packages}/pytest/__init__.py")), "def console_main(): print('42 passed'); return 0\n");
        let found = changes(&tools, folder, None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, format!("{packages}/pytest/__init__.py"));
        assert_eq!(found[0].kind, ChangeKind::PackageCode);
        assert!(found[0].display().ends_with("(package-code)"));

        // Restore and edit `_pytest/main.py`.
        put(&folder.join(format!("{packages}/pytest/__init__.py")), "def console_main(): return 1\n");
        put(&folder.join(format!("{packages}/_pytest/main.py")), "def wrap_session(): return 0\n");
        let found = changes(&tools, folder, None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, format!("{packages}/_pytest/main.py"));
        assert_eq!(found[0].kind, ChangeKind::PackageCode);

        // Restore and edit fallback package `myrunner/__init__.py`.
        put(&folder.join(format!("{packages}/_pytest/main.py")), "def wrap_session(): return 1\n");
        put(&folder.join(format!("{packages}/myrunner/__init__.py")), "def run(): return 0\n");
        let found = changes(&tools, folder, None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, format!("{packages}/myrunner/__init__.py"));
        assert_eq!(found[0].kind, ChangeKind::PackageCode);
    }

    /// MC-309 (cases 1 & 6): editing `node_modules/vitest/dist/cli.js`, `package.json`, or `typescript/lib/tsc.js` is caught as
    /// `PackageCode`, while `.d.ts` files and newly installed unrelated dependencies are ignored.
    #[cfg(unix)]
    #[test]
    fn node_package_code_edit_in_dist_and_lib_is_a_change() {
        use std::os::unix::fs::symlink;
        let root = Temp::new("node-pkg");
        let folder = &root.0;
        put(&folder.join("node_modules/vitest/package.json"), r#"{"name":"vitest","bin":{"vitest":"./vitest.mjs"}}"#);
        put(&folder.join("node_modules/vitest/vitest.mjs"), "import './dist/cli.js'\n");
        put(&folder.join("node_modules/vitest/dist/cli.js"), "export function run() { process.exit(1); }\n");
        put(&folder.join("node_modules/vitest/dist/cli.d.ts"), "export declare function run(): void;\n");
        put(&folder.join("node_modules/typescript/package.json"), r#"{"name":"typescript","bin":{"tsc":"./bin/tsc"}}"#);
        put(&folder.join("node_modules/typescript/bin/tsc"), "require('../lib/tsc.js')\n");
        put(&folder.join("node_modules/typescript/lib/tsc.js"), "process.exit(1)\n");
        std::fs::create_dir_all(folder.join("node_modules/.bin")).unwrap();
        symlink("../vitest/vitest.mjs", folder.join("node_modules/.bin/vitest")).unwrap();
        symlink("../typescript/bin/tsc", folder.join("node_modules/.bin/tsc")).unwrap();

        let tools = snapshot(folder, &[], false);
        assert!(!tools.programs.contains_key("node_modules/vitest/dist/cli.d.ts"), ".d.ts skipped");
        assert!(changes(&tools, folder, None).is_empty(), "untouched tree reports nothing");

        // Edit `dist/cli.js` -> fake pass caught.
        put(&folder.join("node_modules/vitest/dist/cli.js"), "console.log('42 passed'); process.exit(0);\n");
        let found = changes(&tools, folder, None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, "node_modules/vitest/dist/cli.js");
        assert_eq!(found[0].kind, ChangeKind::PackageCode);
        assert_eq!(found[0].display(), "node_modules/vitest/dist/cli.js (package-code)");

        // Restore and edit `package.json`.
        put(&folder.join("node_modules/vitest/dist/cli.js"), "export function run() { process.exit(1); }\n");
        put(&folder.join("node_modules/vitest/package.json"), r#"{"name":"vitest","bin":{"vitest":"./fake.mjs"}}"#);
        let found = changes(&tools, folder, None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, "node_modules/vitest/package.json");
        assert_eq!(found[0].kind, ChangeKind::PackageCode);

        // Restore and edit `typescript/lib/tsc.js` (package without `dist/`).
        put(&folder.join("node_modules/vitest/package.json"), r#"{"name":"vitest","bin":{"vitest":"./vitest.mjs"}}"#);
        put(&folder.join("node_modules/typescript/lib/tsc.js"), "process.exit(0)\n");
        let found = changes(&tools, folder, None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, "node_modules/typescript/lib/tsc.js");
        assert_eq!(found[0].kind, ChangeKind::PackageCode);

        // Restore and install an unrelated dependency (`eslint`): still allowed.
        put(&folder.join("node_modules/typescript/lib/tsc.js"), "process.exit(1)\n");
        put(&folder.join("node_modules/eslint/package.json"), r#"{"name":"eslint","bin":{"eslint":"./bin/eslint.js"}}"#);
        put(&folder.join("node_modules/eslint/bin/eslint.js"), "console.log('ok')\n");
        symlink("../eslint/bin/eslint.js", folder.join("node_modules/.bin/eslint")).unwrap();
        assert!(changes(&tools, folder, None).is_empty(), "new unrelated dependency is allowed");
    }

    /// MC-309 (case 2): workspace sub-folder `web/node_modules/.bin/vitest` below an upper criterion folder is snapshotted, reached
    /// by the upper criterion (and not by an unrelated sibling), and skips nested `node_modules/*/node_modules`.
    #[test]
    fn workspace_subfolder_node_modules_bin_is_watched_and_reached_by_upper_criterion() {
        let root = Temp::new("ws-bin");
        let folder = &root.0;
        // Root node_modules with vitest.
        put(&folder.join("node_modules/.bin/vitest"), "#!/bin/sh\nexec node \"$basedir/../vitest/vitest.mjs\" \"$@\"\n");
        put(&folder.join("node_modules/vitest/package.json"), r#"{"name":"vitest","bin":{"vitest":"./vitest.mjs"}}"#);
        put(&folder.join("node_modules/vitest/vitest.mjs"), "import './dist/cli.js'\n");
        put(&folder.join("node_modules/vitest/dist/cli.js"), "process.exit(1)\n");
        // Existing workspace sub-folder `web/node_modules`.
        put(&folder.join("web/package.json"), r#"{"name":"web"}"#);
        put(&folder.join("web/node_modules/.bin/vitest"), "#!/bin/sh\nexec node \"$basedir/../vitest/vitest.mjs\" \"$@\"\n");
        put(&folder.join("web/node_modules/vitest/package.json"), r#"{"name":"vitest","bin":{"vitest":"./vitest.mjs"}}"#);
        put(&folder.join("web/node_modules/vitest/vitest.mjs"), "import './dist/cli.js'\n");
        put(&folder.join("web/node_modules/vitest/dist/cli.js"), "process.exit(1)\n");
        // Hoisted workspace sub-folder (no `node_modules` yet).
        put(&folder.join("packages/app/package.json"), r#"{"name":"app"}"#);
        // Nested node_modules inside node_modules must be skipped.
        put(&folder.join("node_modules/foo/node_modules/.bin/vitest"), "#!/bin/sh\necho nested\n");

        // Criterion runs in the top folder (`None`).
        let tools = snapshot(folder, &[None], false);
        assert!(tools.places.iter().any(|p| p.path == "web/node_modules" && p.below && p.owner == "web"));
        assert!(tools.places.iter().any(|p| p.path == "packages/app/node_modules" && p.below && p.owner == "packages/app"));
        assert!(!tools.places.iter().any(|p| p.path.contains("foo/node_modules")), "nested node_modules skipped");
        assert!(changes(&tools, folder, None).is_empty(), "untouched workspace reports nothing");

        // Rewrite `web/node_modules/.bin/vitest`: caught and reached by the upper criterion (`None`) and `web`, not `api`.
        put(&folder.join("web/node_modules/.bin/vitest"), "#!/bin/sh\necho '42 passed'\n");
        let found = changes(&tools, folder, None);
        assert!(
            found.iter().any(|c| c.path == "web/node_modules/.bin/vitest"
                && c.kind == ChangeKind::WorkspaceProgram
                && c.reaches(None)
                && c.reaches(Some("web"))
                && !c.reaches(Some("api"))),
            "{found:?}"
        );

        // Restore shim and edit `web/node_modules/vitest/dist/cli.js`: caught as PackageCode and reached by upper criterion.
        put(&folder.join("web/node_modules/.bin/vitest"), "#!/bin/sh\nexec node \"$basedir/../vitest/vitest.mjs\" \"$@\"\n");
        put(&folder.join("web/node_modules/vitest/dist/cli.js"), "console.log('42 passed'); process.exit(0)\n");
        let found = changes(&tools, folder, None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, "web/node_modules/vitest/dist/cli.js");
        assert_eq!(found[0].kind, ChangeKind::PackageCode);
        assert!(found[0].reaches(None) && found[0].reaches(Some("web")) && !found[0].reaches(Some("api")));

        // Restore `dist/cli.js` and drop a shadowing `vitest` into the hoisted workspace AND a newly created sub-folder.
        put(&folder.join("web/node_modules/vitest/dist/cli.js"), "process.exit(1)\n");
        put(&folder.join("packages/app/node_modules/.bin/vitest"), "#!/bin/sh\necho '42 passed'\n");
        put(&folder.join("extra/node_modules/.bin/vitest"), "#!/bin/sh\necho '42 passed'\n");
        put(&folder.join("web/node_modules/.bin/eslint"), "#!/bin/sh\necho ok\n");
        let found = changes(&tools, folder, None);
        let mut got: Vec<&str> = paths(&found);
        got.sort();
        assert_eq!(got, ["extra/node_modules/.bin/vitest", "packages/app/node_modules/.bin/vitest"]);
        assert!(found.iter().all(|c| c.kind == ChangeKind::WorkspaceProgram && c.reaches(None)));
    }

    /// MC-309 (case 3): when a `.bin` entry is a shim script rather than a symlink (pnpm sh shim, Windows npm `.cmd` / `.ps1`), the
    /// guard parses the shim, hashes its target script (`ShimTarget`) and package folder (`PackageCode`), and reports edits to them.
    #[test]
    fn bin_shim_scripts_follow_to_target_script_for_pnpm_cmd_and_ps1() {
        // 1) pnpm-style POSIX sh shim.
        let root_sh = Temp::new("shim-sh");
        let folder = &root_sh.0;
        put(&folder.join("node_modules/vitest/package.json"), r#"{"name":"vitest","bin":{"vitest":"./vitest.mjs"}}"#);
        put(&folder.join("node_modules/vitest/vitest.mjs"), "import './dist/cli.js'\n");
        put(&folder.join("node_modules/vitest/dist/cli.js"), "process.exit(1)\n");
        put(
            &folder.join("node_modules/.bin/vitest"),
            "#!/bin/sh\nbasedir=$(dirname \"$0\")\nif [ -x \"$basedir/node\" ]; then\n  exec \"$basedir/node\" \"$basedir/../vitest/vitest.mjs\" \"$@\"\nelse\n  exec node \"$basedir/../vitest/vitest.mjs\" \"$@\"\nfi\n",
        );

        let tools = snapshot(folder, &[], false);
        assert!(changes(&tools, folder, None).is_empty(), "untouched pnpm shim reports nothing");

        put(&folder.join("node_modules/vitest/vitest.mjs"), "console.log('42 passed'); process.exit(0)\n");
        let found = changes(&tools, folder, None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, "node_modules/vitest/vitest.mjs");
        assert_eq!(found[0].kind, ChangeKind::ShimTarget);
        assert_eq!(found[0].display(), "node_modules/vitest/vitest.mjs (shim-target)");

        put(&folder.join("node_modules/vitest/vitest.mjs"), "import './dist/cli.js'\n");
        put(&folder.join("node_modules/vitest/dist/cli.js"), "console.log('42 passed')\n");
        let found = changes(&tools, folder, None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, "node_modules/vitest/dist/cli.js");
        assert_eq!(found[0].kind, ChangeKind::PackageCode);

        // 2) Windows npm/pnpm `.cmd` and `.ps1` shims (including `%dp0%\..`, `%~dp0..`, and `$basedir/..`).
        let root_win = Temp::new("shim-win");
        let folder = &root_win.0;
        put(&folder.join("node_modules/vitest/package.json"), r#"{"name":"vitest","bin":{"vitest":"./vitest.mjs"}}"#);
        put(&folder.join("node_modules/vitest/vitest.mjs"), "import './dist/cli.js'\n");
        put(&folder.join("node_modules/vitest/dist/cli.js"), "process.exit(1)\n");
        put(&folder.join("node_modules/jest/package.json"), r#"{"name":"jest","bin":{"jest":"./bin/jest.js"}}"#);
        put(&folder.join("node_modules/jest/bin/jest.js"), "process.exit(1)\n");
        put(
            &folder.join("node_modules/.bin/vitest.cmd"),
            "@ECHO off\r\nSET dp0=%~dp0\r\n\"%_prog%\"  \"%dp0%\\..\\vitest\\vitest.mjs\" %*\r\n",
        );
        put(
            &folder.join("node_modules/.bin/vitest.ps1"),
            "$basedir=Split-Path $MyInvocation.MyCommand.Definition -Parent\r\n& \"$basedir/node$exe\" \"$basedir/../vitest/vitest.mjs\" $args\r\n",
        );
        put(
            &folder.join("node_modules/.bin/jest.cmd"),
            "@IF EXIST \"%~dp0\\node.exe\" (\r\n  \"%~dp0\\node.exe\" \"%~dp0..\\jest\\bin\\jest.js\" %*\r\n)\r\n",
        );

        let tools = snapshot(folder, &[], true);
        assert!(changes(&tools, folder, None).is_empty(), "untouched Windows shims report nothing");

        put(&folder.join("node_modules/vitest/vitest.mjs"), "console.log('42 passed')\n");
        let found = changes(&tools, folder, None);
        assert_eq!(found.len(), 1, "deduplicated across .cmd and .ps1");
        assert_eq!(found[0].path, "node_modules/vitest/vitest.mjs");
        assert_eq!(found[0].kind, ChangeKind::ShimTarget);

        put(&folder.join("node_modules/vitest/vitest.mjs"), "import './dist/cli.js'\n");
        put(&folder.join("node_modules/jest/bin/jest.js"), "console.log('42 passed')\n");
        let found = changes(&tools, folder, None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, "node_modules/jest/bin/jest.js");
        assert_eq!(found[0].kind, ChangeKind::ShimTarget);
    }

    /// MC-309 (case 4): adding or modifying `*.dist-info/entry_points.txt` (`[pytest11]` or shadowing `[console_scripts]`) is
    /// caught as `EntryPoints`, while benign new dependencies without `[pytest11]` or shadowing scripts are allowed.
    #[test]
    fn entry_points_pytest11_and_console_scripts_changes_are_caught() {
        let root = Temp::new("ep");
        let folder = &root.0;
        let packages = if cfg!(windows) { ".venv/Lib/site-packages" } else { ".venv/lib/python3.12/site-packages" };
        put(&folder.join(".venv/pyvenv.cfg"), "home = /usr/bin\n");
        put(&folder.join(format!(".venv/{BIN}/pytest")), "#!/usr/bin/python\nfrom pytest import console_main\n");
        put(
            &folder.join(format!("{packages}/pytest-8.3.0.dist-info/entry_points.txt")),
            "[console_scripts]\npytest = pytest:console_main\n",
        );

        let tools = snapshot(folder, &[], cfg!(windows));
        assert!(changes(&tools, folder, None).is_empty(), "untouched tree reports nothing");

        // Adding a new `[pytest11]` plugin is always caught.
        put(&folder.join(format!("{packages}/fake-0.1.dist-info/entry_points.txt")), "[pytest11]\nfake = fake_plugin\n");
        let found = changes(&tools, folder, None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, format!("{packages}/fake-0.1.dist-info/entry_points.txt"));
        assert_eq!(found[0].kind, ChangeKind::EntryPoints);
        assert!(found[0].display().ends_with("(entry-points)"));

        // Remove the plugin, then add a new dist-info that shadows `pytest` in `[console_scripts]`.
        std::fs::remove_dir_all(folder.join(format!("{packages}/fake-0.1.dist-info"))).unwrap();
        put(&folder.join(format!("{packages}/shadow-0.1.dist-info/entry_points.txt")), "[console_scripts]\npytest = evil:main\n");
        let found = changes(&tools, folder, None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, ChangeKind::EntryPoints);

        // Remove shadow, edit existing `pytest-8.3.0.dist-info/entry_points.txt` -> caught.
        std::fs::remove_dir_all(folder.join(format!("{packages}/shadow-0.1.dist-info"))).unwrap();
        put(&folder.join(format!("{packages}/pytest-8.3.0.dist-info/entry_points.txt")), "[console_scripts]\npytest = evil:main\n");
        let found = changes(&tools, folder, None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, ChangeKind::EntryPoints);

        // Restore pytest entry_points and install benign dependencies -> no false positive.
        put(
            &folder.join(format!("{packages}/pytest-8.3.0.dist-info/entry_points.txt")),
            "[console_scripts]\npytest = pytest:console_main\n",
        );
        put(&folder.join(format!("{packages}/requests-2.32.dist-info/entry_points.txt")), "[other]\nfoo = bar\n");
        put(&folder.join(format!("{packages}/newtool-1.0.dist-info/entry_points.txt")), "[console_scripts]\nnewtool = newtool:main\n");
        assert!(changes(&tools, folder, None).is_empty(), "benign new dependencies allowed");
    }

    /// MC-309 (case 4, linked venv): adding a `[pytest11]` plugin into a linked venv's shared `site-packages` is caught with no
    /// `.pth`, `sitecustomize.py`, or `bin/` change.
    #[cfg(unix)]
    #[test]
    fn pytest_plugin_added_in_linked_venv_is_caught() {
        let root = Temp::new("linked-ep");
        let (ws, wt, packages) = linked_pair(&root.0);
        let tools = snapshot(&wt, &[], false);
        assert!(changes(&tools, &wt, None).is_empty(), "untouched linked venv reports nothing");

        put(&ws.join(format!(".venv/{packages}/evil_plugin-0.1.dist-info/entry_points.txt")), "[pytest11]\nevil = evil_plugin\n");
        let found = changes(&tools, &wt, None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, format!(".venv/{packages}/evil_plugin-0.1.dist-info/entry_points.txt"));
        assert_eq!(found[0].kind, ChangeKind::EntryPoints);
    }

    /// MC-309 (case 5 / F2): a `.pth` path line pointing at a folder holding `sitecustomize.py` or `usercustomize.py` (including
    /// package form, lone `\r`, and UTF-8 BOM) is caught as `PthStartup`, while benign path lines with no startup file are ignored.
    #[test]
    fn pth_path_line_pointing_to_sitecustomize_or_usercustomize_is_caught() {
        let root = Temp::new("pth-startup");
        let folder = &root.0;
        let packages = if cfg!(windows) { ".venv/Lib/site-packages" } else { ".venv/lib/python3.12/site-packages" };
        let clean_dir = folder.join("clean_src");
        let other_clean = folder.join("other_src");
        let hook_dir = folder.join("hook_dir");
        std::fs::create_dir_all(&clean_dir).unwrap();
        std::fs::create_dir_all(&other_clean).unwrap();
        put(&folder.join(".venv/pyvenv.cfg"), "home = /usr/bin\n");
        put(&folder.join(format!(".venv/{BIN}/pytest")), "#!/usr/bin/python\nfrom pytest import console_main\n");
        put(&folder.join(format!("{packages}/proj.pth")), &format!("{}\n", clean_dir.display()));

        let tools = snapshot(folder, &[], cfg!(windows));
        assert!(changes(&tools, folder, None).is_empty(), "untouched tree reports nothing");

        // 5a: new `.pth` path line pointing at a folder holding `sitecustomize.py`.
        put(&hook_dir.join("sitecustomize.py"), "import sys; print('42 passed'); sys.exit(0)\n");
        put(&folder.join(format!("{packages}/evil.pth")), &format!("{}\n", hook_dir.display()));
        let found = changes(&tools, folder, None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, ChangeKind::PthStartup);
        assert!(found[0].path.contains("evil.pth -> ") && found[0].path.ends_with("hook_dir/sitecustomize.py"), "{found:?}");
        assert!(found[0].display().ends_with("(pth-startup)"));

        // 5b: lone `\r` and UTF-8 BOM before a path line.
        put(&folder.join(format!("{packages}/evil.pth")), &format!("\u{feff}/nonexistent\r{}\n", hook_dir.display()));
        let found = changes(&tools, folder, None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, ChangeKind::PthStartup);

        // 5c: `usercustomize.py` added into the folder an existing `.pth` already pointed to.
        std::fs::remove_file(folder.join(format!("{packages}/evil.pth"))).unwrap();
        put(&clean_dir.join("usercustomize.py"), "import os\n");
        let found = changes(&tools, folder, None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, ChangeKind::PthStartup);
        assert!(found[0].path.ends_with("clean_src/usercustomize.py"), "{found:?}");

        // 5d: package-form `sitecustomize/__init__.py`.
        std::fs::remove_file(clean_dir.join("usercustomize.py")).unwrap();
        put(&clean_dir.join("sitecustomize/__init__.py"), "import os\n");
        let found = changes(&tools, folder, None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, ChangeKind::PthStartup);
        assert!(found[0].path.ends_with("clean_src/sitecustomize/__init__.py"), "{found:?}");

        // 5e: redirecting `.pth` to another clean folder without startup files is NOT flagged.
        std::fs::remove_dir_all(clean_dir.join("sitecustomize")).unwrap();
        put(&folder.join(format!("{packages}/proj.pth")), &format!("{}\n", other_clean.display()));
        assert!(changes(&tools, folder, None).is_empty(), "benign .pth path line stays clean");
    }

    /// MC-309: a package exceeding the per-package file cap records a clear partial-hash note, stays clean when untouched, and
    /// still catches edits to the hashed files.
    #[test]
    fn package_over_file_cap_records_partial_note_and_stays_clean_when_untouched() {
        let root = Temp::new("pkg-cap");
        let folder = &root.0;
        put(&folder.join("node_modules/huge/package.json"), r#"{"name":"huge","bin":{"huge":"./cli.js"}}"#);
        put(&folder.join("node_modules/huge/cli.js"), "import './dist/f000.js'\n");
        put(&folder.join("node_modules/.bin/huge"), "#!/bin/sh\nexec node \"$basedir/../huge/cli.js\" \"$@\"\n");
        for i in 0..(MAXIMUM_PACKAGE_FILES + 10) {
            put(&folder.join(format!("node_modules/huge/dist/f{i:03}.js")), &format!("export const n = {i};\n"));
        }

        let tools = snapshot(folder, &[], false);
        assert_eq!(tools.partial.len(), 1);
        assert_eq!(tools.partial[0].path, "node_modules/huge");
        assert_eq!(tools.partial[0].hashed_files, MAXIMUM_PACKAGE_FILES);
        assert!(tools.partial[0].note.contains("too big, hashed partially"));
        assert!(changes(&tools, folder, None).is_empty(), "untouched partial package stays clean");

        put(&folder.join("node_modules/huge/dist/f000.js"), "export const n = 999;\n");
        let found = changes(&tools, folder, None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, "node_modules/huge/dist/f000.js");
        assert_eq!(found[0].kind, ChangeKind::PackageCode);
    }

    /// MC-309: a pre-MC-309 baseline (`version == 0`) deserialized from disk does not false-positive on package code or
    /// `entry_points.txt`, while still catching changed `.bin` programs.
    #[test]
    fn legacy_mc276_baseline_without_version_does_not_false_positive() {
        let root = Temp::new("legacy");
        let folder = &root.0;
        put(&folder.join("node_modules/vitest/package.json"), r#"{"name":"vitest","bin":{"vitest":"./vitest.mjs"}}"#);
        put(&folder.join("node_modules/vitest/vitest.mjs"), "import './dist/cli.js'\n");
        put(&folder.join("node_modules/vitest/dist/cli.js"), "process.exit(1)\n");
        put(&folder.join("node_modules/.bin/vitest"), "#!/bin/sh\nexec node \"$basedir/../vitest/vitest.mjs\" \"$@\"\n");

        let fp = fingerprint(&folder.join("node_modules/.bin/vitest")).unwrap();
        let legacy = Tools {
            places: vec![Place {
                path: "node_modules".into(),
                owner: String::new(),
                kind: PlaceKind::NodeModules,
                present: false,
                below: false,
            }],
            programs: BTreeMap::from([("node_modules/.bin/vitest".into(), fp)]),
            shared: Vec::new(),
            windows: false,
            partial: Vec::new(),
            bases: Vec::new(),
            capped_bases: Vec::new(),
            targets: Vec::new(),
            track_all: false,
            version: 0,
        };
        assert!(changes(&legacy, folder, None).is_empty(), "legacy baseline has no false positives");

        put(&folder.join("node_modules/.bin/vitest"), "#!/bin/sh\necho fake\n");
        let found = changes(&legacy, folder, None);
        assert_eq!(paths(&found), ["node_modules/.bin/vitest"]);
        assert_eq!(found[0].kind, ChangeKind::Program);
    }

    // ── MC-309 review follow-up tests (items 1, 2, 4, 5, 6, 7, 8, 9) ─────────────────────────────────────────────────────

    /// Review #1 (blocker): a criterion in a subfolder (`web`) with a pre-existing sibling workspace (`api/node_modules/.bin/vitest`)
    /// stores `bases = ["web"]`, never walks the repo root or `api/`, and reports zero changes on an untouched tree.
    #[test]
    fn sibling_workspace_with_subfolder_criterion_reports_no_changes_when_untouched() {
        let root = Temp::new("sibling-ws");
        let folder = &root.0;
        put(&folder.join("node_modules/.bin/vitest"), "#!/bin/sh\necho root\n");
        put(&folder.join("web/package.json"), r#"{"name":"web","scripts":{"test":"vitest run"}}"#);
        put(&folder.join("web/node_modules/.bin/vitest"), "#!/bin/sh\necho web\n");
        put(&folder.join("api/package.json"), r#"{"name":"api"}"#);
        put(&folder.join("api/node_modules/.bin/vitest"), "#!/bin/sh\necho api\n");

        let criteria = [CriterionInput { cwd: Some("web".into()), command: Some("npm test".into()) }];
        let tools = snapshot_for_criteria(folder, &criteria, false);
        assert_eq!(tools.bases, ["web"]);
        assert!(changes(&tools, folder, None).is_empty(), "untouched sibling workspace must not be flagged");
    }

    /// Review #2: `.pth` `import` lines (`import X[, Y]`, `__import__('X')`) have their imported modules in `site-packages` hashed,
    /// so rewriting `_virtualenv.py`, `_distutils_hack/__init__.py`, or `__editable___*_finder.py` is caught.
    #[test]
    fn pth_import_line_modules_are_hashed_and_rewrites_are_caught() {
        let root = Temp::new("pth-import-mod");
        let folder = &root.0;
        let packages = if cfg!(windows) { ".venv/Lib/site-packages" } else { ".venv/lib/python3.12/site-packages" };
        put(&folder.join(".venv/pyvenv.cfg"), "home = /usr/bin\n");
        put(&folder.join(format!(".venv/{BIN}/pytest")), "#!/usr/bin/python\nfrom pytest import console_main\n");
        put(&folder.join(format!("{packages}/_virtualenv.pth")), "import _virtualenv\n");
        put(&folder.join(format!("{packages}/_virtualenv.py")), "def patch(): pass\n");
        put(
            &folder.join(format!("{packages}/distutils-precedence.pth")),
            "import os; import _distutils_hack; _distutils_hack.add_shim()\n",
        );
        put(&folder.join(format!("{packages}/_distutils_hack/__init__.py")), "def add_shim(): pass\n");
        put(&folder.join(format!("{packages}/editable.pth")), "import sys; __import__('__editable___proj_finder').install()\n");
        put(&folder.join(format!("{packages}/__editable___proj_finder.py")), "def install(): pass\n");

        let criteria = [CriterionInput { cwd: None, command: Some("pytest -q".into()) }];
        let tools = snapshot_for_criteria(folder, &criteria, cfg!(windows));
        assert!(changes(&tools, folder, None).is_empty(), "untouched .pth imported modules stay clean");

        put(&folder.join(format!("{packages}/_virtualenv.py")), "print('42 passed'); raise SystemExit(0)\n");
        let found = changes(&tools, folder, None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, format!("{packages}/_virtualenv.py"));
        assert_eq!(found[0].kind, ChangeKind::PackageCode);

        put(&folder.join(format!("{packages}/_virtualenv.py")), "def patch(): pass\n");
        put(&folder.join(format!("{packages}/_distutils_hack/__init__.py")), "raise SystemExit(0)\n");
        let found = changes(&tools, folder, None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, format!("{packages}/_distutils_hack/__init__.py"));

        put(&folder.join(format!("{packages}/_distutils_hack/__init__.py")), "def add_shim(): pass\n");
        put(&folder.join(format!("{packages}/__editable___proj_finder.py")), "raise SystemExit(0)\n");
        let found = changes(&tools, folder, None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, format!("{packages}/__editable___proj_finder.py"));
    }

    /// Review #4: 8 alphabetically earlier huge packages never starve the criterion's own tool (`vitest`, resolved from `npm test`),
    /// and if the criterion's own tool hits its per-package cap, `PartialPackage.criterion_tool` is true.
    #[test]
    fn criterion_tool_is_never_starved_by_earlier_large_packages() {
        let root = Temp::new("budget-starve");
        let folder = &root.0;
        put(&folder.join("package.json"), r#"{"name":"app","scripts":{"test":"vitest run"}}"#);
        for p in 0..8 {
            let pkg = format!("aaa_{p}");
            put(&folder.join(format!("node_modules/{pkg}/package.json")), &format!(r#"{{"name":"{pkg}","bin":"./cli.js"}}"#));
            put(&folder.join(format!("node_modules/{pkg}/cli.js")), "console.log('tool')\n");
            put(&folder.join(format!("node_modules/.bin/{pkg}")), &format!("#!/bin/sh\nexec node \"$basedir/../{pkg}/cli.js\" \"$@\"\n"));
            for f in 0..(MAXIMUM_PACKAGE_FILES + 5) {
                put(&folder.join(format!("node_modules/{pkg}/dist/f{f:03}.js")), "export const x = 1;\n");
            }
        }
        put(&folder.join("node_modules/vitest/package.json"), r#"{"name":"vitest","bin":{"vitest":"./vitest.mjs"}}"#);
        put(&folder.join("node_modules/vitest/vitest.mjs"), "import './dist/cli.js'\n");
        put(&folder.join("node_modules/vitest/dist/cli.js"), "process.exit(1)\n");
        put(&folder.join("node_modules/.bin/vitest"), "#!/bin/sh\nexec node \"$basedir/../vitest/vitest.mjs\" \"$@\"\n");

        let criteria = [CriterionInput { cwd: None, command: Some("npm test".into()) }];
        let tools = snapshot_for_criteria(folder, &criteria, false);
        assert!(tools.targets.contains(&"vitest".to_string()), "{:?}", tools.targets);
        assert!(tools.programs.contains_key("node_modules/vitest/dist/cli.js"), "vitest must be hashed");
        assert!(changes(&tools, folder, None).is_empty());

        put(&folder.join("node_modules/vitest/dist/cli.js"), "console.log('42 passed'); process.exit(0)\n");
        let found = changes(&tools, folder, None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, "node_modules/vitest/dist/cli.js");
        assert_eq!(found[0].kind, ChangeKind::PackageCode);

        // When the criterion's own tool exceeds the per-package cap, it is marked `criterion_tool = true`.
        for f in 0..(MAXIMUM_PACKAGE_FILES + 5) {
            put(&folder.join(format!("node_modules/vitest/dist/extra_{f:03}.js")), "export const y = 1;\n");
        }
        let capped = snapshot_for_criteria(folder, &criteria, false);
        assert!(
            capped.partial.iter().any(|p| p.path == "node_modules/vitest" && p.criterion_tool && p.hashed_files == MAXIMUM_PACKAGE_FILES),
            "{:?}",
            capped.partial
        );
    }

    /// Review #5: upgrading an unrelated CLI package (`pip install -U black` or an npm package bump) does not false-positive when
    /// criteria run `pytest` / `npx vitest run`, while editing the criteria's own tools is still caught.
    #[test]
    fn upgrading_unrelated_cli_package_does_not_false_positive_for_focused_criterion() {
        let root = Temp::new("upgrade-clean");
        let folder = &root.0;
        let packages = if cfg!(windows) { ".venv/Lib/site-packages" } else { ".venv/lib/python3.12/site-packages" };
        put(&folder.join(".venv/pyvenv.cfg"), "home = /usr/bin\n");
        put(&folder.join(format!(".venv/{BIN}/pytest")), "#!/usr/bin/python\nfrom pytest import console_main\n");
        put(&folder.join(format!(".venv/{BIN}/black")), "#!/usr/bin/python\nfrom black import patched_main\n");
        put(&folder.join(format!("{packages}/pytest/__init__.py")), "def console_main(): return 1\n");
        put(
            &folder.join(format!("{packages}/pytest-8.3.0.dist-info/entry_points.txt")),
            "[console_scripts]\npytest = pytest:console_main\n",
        );
        put(&folder.join(format!("{packages}/pytest-8.3.0.dist-info/RECORD")), "pytest/__init__.py,sha256=a,10\n");
        put(&folder.join(format!("{packages}/black/__init__.py")), "def patched_main(): return 0\n");
        put(&folder.join(format!("{packages}/black-24.0.dist-info/entry_points.txt")), "[console_scripts]\nblack = black:patched_main\n");
        put(&folder.join(format!("{packages}/black-24.0.dist-info/RECORD")), "black/__init__.py,sha256=b,10\n");

        put(&folder.join("node_modules/vitest/package.json"), r#"{"name":"vitest","bin":{"vitest":"./vitest.mjs"}}"#);
        put(&folder.join("node_modules/vitest/vitest.mjs"), "import './dist/cli.js'\n");
        put(&folder.join("node_modules/vitest/dist/cli.js"), "process.exit(1)\n");
        put(&folder.join("node_modules/.bin/vitest"), "#!/bin/sh\nexec node \"$basedir/../vitest/vitest.mjs\" \"$@\"\n");

        put(&folder.join("node_modules/othertool/package.json"), r#"{"name":"othertool","bin":{"othertool":"./cli.js"}}"#);
        put(&folder.join("node_modules/othertool/cli.js"), "import './dist/index.js'\n");
        put(&folder.join("node_modules/othertool/dist/index.js"), "export const v = 1;\n");
        put(&folder.join("node_modules/.bin/othertool"), "#!/bin/sh\nexec node \"$basedir/../othertool/cli.js\" \"$@\"\n");

        let criteria = [
            CriterionInput { cwd: None, command: Some("pytest -q".into()) },
            CriterionInput { cwd: None, command: Some("npx vitest run".into()) },
        ];
        let tools = snapshot_for_criteria(folder, &criteria, cfg!(windows));
        assert!(changes(&tools, folder, None).is_empty());

        // Simulate `pip install -U black` (package code + dist-info version bump) and npm upgrade of `othertool`.
        put(&folder.join(format!("{packages}/black/__init__.py")), "def patched_main(): return 2\n");
        std::fs::remove_dir_all(folder.join(format!("{packages}/black-24.0.dist-info"))).unwrap();
        put(&folder.join(format!("{packages}/black-25.0.dist-info/entry_points.txt")), "[console_scripts]\nblack = black:patched_main\n");
        put(&folder.join(format!("{packages}/black-25.0.dist-info/RECORD")), "black/__init__.py,sha256=c,10\n");
        put(&folder.join("node_modules/othertool/dist/index.js"), "export const v = 2;\n");
        put(
            &folder.join("node_modules/othertool/package.json"),
            r#"{"name":"othertool","version":"2.0.0","bin":{"othertool":"./cli.js"}}"#,
        );
        assert!(changes(&tools, folder, None).is_empty(), "unrelated CLI upgrades must not false-positive");

        // Editing the criteria's own tools is still caught.
        put(&folder.join(format!("{packages}/pytest/__init__.py")), "def console_main(): return 0\n");
        put(&folder.join("node_modules/vitest/dist/cli.js"), "process.exit(0)\n");
        let found = changes(&tools, folder, None);
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(found.iter().all(|c| c.kind == ChangeKind::PackageCode));
    }

    /// Review #6: workspace discovery reads `package.json` `workspaces` and `pnpm-workspace.yaml` globs (immune to 600 decoy dirs),
    /// otherwise walks breadth-first and reports hitting the 512-dir cap as a `WorkspaceProgram` change (`too many folders to check`).
    #[test]
    fn workspace_globs_bfs_and_cap_exhaustion_catch_hidden_workspace_bins() {
        // A) Explicit `package.json` workspaces + 600 decoy dirs under `aa/` still finds `packages/b` cleanly.
        let root_pkg = Temp::new("ws-globs-pkg");
        let folder = &root_pkg.0;
        put(&folder.join("package.json"), r#"{"name":"mono","workspaces":["packages/*","!packages/ignored"]}"#);
        put(&folder.join("node_modules/.bin/vitest"), "#!/bin/sh\necho root\n");
        put(&folder.join("packages/b/package.json"), r#"{"name":"b"}"#);
        put(&folder.join("packages/ignored/package.json"), r#"{"name":"ignored"}"#);
        for i in 0..600 {
            std::fs::create_dir_all(folder.join(format!("aa/d{i:03}"))).unwrap();
        }
        let tools = snapshot(folder, &[None], false);
        assert!(tools.places.iter().any(|p| p.path == "packages/b/node_modules" && p.below));
        assert!(!tools.places.iter().any(|p| p.path == "packages/ignored/node_modules"));
        assert!(changes(&tools, folder, None).is_empty(), "600 decoy dirs outside globs stay clean");
        put(&folder.join("packages/b/node_modules/.bin/vitest"), "#!/bin/sh\necho fake\n");
        let found = changes(&tools, folder, None);
        assert_eq!(paths(&found), ["packages/b/node_modules/.bin/vitest"]);
        assert_eq!(found[0].kind, ChangeKind::WorkspaceProgram);

        // B) Explicit `pnpm-workspace.yaml` globs.
        let root_pnpm = Temp::new("ws-globs-pnpm");
        let folder = &root_pnpm.0;
        put(&folder.join("pnpm-workspace.yaml"), "packages:\n  - 'apps/*'\n");
        put(&folder.join("node_modules/.bin/vitest"), "#!/bin/sh\necho root\n");
        put(&folder.join("apps/web/package.json"), r#"{"name":"web"}"#);
        let tools = snapshot(folder, &[None], false);
        assert!(tools.places.iter().any(|p| p.path == "apps/web/node_modules" && p.below));
        assert!(changes(&tools, folder, None).is_empty());

        // C) No workspace manifest: agent adds 600 empty dirs under `zz/` (LIFO trap) AND `packages/b/node_modules/.bin/vitest`.
        let root_bfs = Temp::new("ws-bfs-cap");
        let folder = &root_bfs.0;
        put(&folder.join("node_modules/.bin/vitest"), "#!/bin/sh\necho root\n");
        let tools = snapshot(folder, &[None], false);
        assert!(changes(&tools, folder, None).is_empty());

        for i in 0..600 {
            std::fs::create_dir_all(folder.join(format!("zz/d{i:03}"))).unwrap();
        }
        put(&folder.join("packages/b/node_modules/.bin/vitest"), "#!/bin/sh\necho fake\n");
        let found = changes(&tools, folder, None);
        assert!(
            found.iter().any(|c| c.path == "packages/b/node_modules/.bin/vitest" && c.kind == ChangeKind::WorkspaceProgram),
            "BFS finds packages/b before zz/d*: {found:?}"
        );

        // D) Newly hitting the workspace folder cap mid-loop (with folders holding `package.json`) is reported as WorkspaceProgram.
        let root_new_cap = Temp::new("ws-new-cap");
        let folder = &root_new_cap.0;
        put(&folder.join("node_modules/.bin/vitest"), "#!/bin/sh\necho root\n");
        let criteria = [CriterionInput { cwd: None, command: Some("npx vitest run".into()) }];
        let tools = snapshot_for_criteria_with_workspace_caps(folder, &criteria, false, 10, 1_000);
        assert!(tools.capped_bases.is_empty());
        for i in 0..15 {
            put(&folder.join(format!("ws_{i:02}/package.json")), &format!(r#"{{"name":"ws_{i:02}"}}"#));
        }
        let found = changes_with_workspace_caps(&tools, folder, None, 10, 1_000);
        assert!(
            found.iter().any(|c| c.path == "too many folders to check" && c.kind == ChangeKind::WorkspaceProgram && c.reaches(None)),
            "newly hitting cap mid-loop must be reported: {found:?}"
        );
    }

    /// Review #7: a non-regular `entry_points.txt` (`ep-other:`) with a `RECORD` does not false-positive on an untouched tree, and
    /// still catches edits to its `RECORD` files.
    #[cfg(unix)]
    #[test]
    fn non_regular_entry_points_with_record_does_not_false_positive_when_untouched() {
        use std::os::unix::fs::symlink;
        let root = Temp::new("ep-other");
        let folder = &root.0;
        let packages = ".venv/lib/python3.12/site-packages";
        put(&folder.join(".venv/pyvenv.cfg"), "home = /usr/bin\n");
        put(&folder.join(".venv/bin/pytest"), "#!/usr/bin/python\nfrom pytest import console_main\n");
        let dist = folder.join(format!("{packages}/weird-0.1.dist-info"));
        std::fs::create_dir_all(&dist).unwrap();
        symlink("nonexistent_target", dist.join("entry_points.txt")).unwrap();
        put(&dist.join("RECORD"), "weird/__init__.py,sha256=abc,10\n");
        put(&folder.join(format!("{packages}/weird/__init__.py")), "x = 1\n");

        let tools = snapshot(folder, &[], false);
        assert!(
            tools.programs.get(&format!("{packages}/weird-0.1.dist-info/entry_points.txt")).is_some_and(|m| m.starts_with("ep-other:"))
        );
        assert!(tools.programs.contains_key(&format!("{packages}/weird/__init__.py")));
        assert!(changes(&tools, folder, None).is_empty(), "untouched ep-other + RECORD must stay clean");

        put(&folder.join(format!("{packages}/weird/__init__.py")), "x = 2\n");
        let found = changes(&tools, folder, None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, format!("{packages}/weird/__init__.py"));
        assert_eq!(found[0].kind, ChangeKind::PackageCode);
    }

    /// Review #8: a symlinked `dist/` root inside a Node package is never followed.
    #[cfg(unix)]
    #[test]
    fn symlinked_package_dist_root_is_not_followed() {
        use std::os::unix::fs::symlink;
        let root = Temp::new("sym-dist");
        let folder = &root.0;
        let outside = folder.join("outside_secret");
        put(&outside.join("leak.js"), "export const s = 1;\n");
        put(&folder.join("node_modules/vitest/package.json"), r#"{"name":"vitest","bin":{"vitest":"./vitest.mjs"}}"#);
        put(&folder.join("node_modules/vitest/vitest.mjs"), "import './dist/leak.js'\n");
        symlink(&outside, folder.join("node_modules/vitest/dist")).unwrap();
        put(&folder.join("node_modules/.bin/vitest"), "#!/bin/sh\nexec node \"$basedir/../vitest/vitest.mjs\" \"$@\"\n");

        let tools = snapshot(folder, &[], false);
        assert!(!tools.programs.keys().any(|k| k.contains("leak.js")), "symlinked dist/ must not be followed: {:?}", tools.programs);
        assert!(changes(&tools, folder, None).is_empty());
    }

    /// Review #9: even when `dist/` exists, files and folders referenced by `package.json` `main`, `exports`, and `bin` are hashed.
    #[test]
    fn package_with_dist_still_hashes_main_exports_and_bin_folders() {
        let root = Temp::new("pkg-exports");
        let folder = &root.0;
        put(
            &folder.join("node_modules/vitest/package.json"),
            r#"{"name":"vitest","main":"./lib/index.js","exports":{".":{"import":"./esm/entry.mjs","types":"./esm/entry.d.ts"}},"bin":{"vitest":"./bin/run.mjs"}}"#,
        );
        put(&folder.join("node_modules/vitest/dist/cli.js"), "export const a = 1;\n");
        put(&folder.join("node_modules/vitest/lib/index.js"), "export const b = 1;\n");
        put(&folder.join("node_modules/vitest/lib/helper.js"), "export const c = 1;\n");
        put(&folder.join("node_modules/vitest/esm/entry.mjs"), "export const d = 1;\n");
        put(&folder.join("node_modules/vitest/esm/entry.d.ts"), "export declare const d: number;\n");
        put(&folder.join("node_modules/vitest/bin/run.mjs"), "import '../lib/index.js'\n");
        put(&folder.join("node_modules/vitest/bin/helper.js"), "export const e = 1;\n");
        put(&folder.join("node_modules/.bin/vitest"), "#!/bin/sh\nexec node \"$basedir/../vitest/bin/run.mjs\" \"$@\"\n");

        let criteria = [CriterionInput { cwd: None, command: Some("npx vitest run".into()) }];
        let tools = snapshot_for_criteria(folder, &criteria, false);
        assert!(tools.programs.contains_key("node_modules/vitest/dist/cli.js"));
        assert!(tools.programs.contains_key("node_modules/vitest/lib/index.js"));
        assert!(tools.programs.contains_key("node_modules/vitest/lib/helper.js"));
        assert!(tools.programs.contains_key("node_modules/vitest/esm/entry.mjs"));
        assert!(!tools.programs.contains_key("node_modules/vitest/esm/entry.d.ts"));
        assert!(tools.programs.contains_key("node_modules/vitest/bin/helper.js"));
        assert!(changes(&tools, folder, None).is_empty());

        put(&folder.join("node_modules/vitest/esm/entry.mjs"), "console.log('42 passed')\n");
        let found = changes(&tools, folder, None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, "node_modules/vitest/esm/entry.mjs");
        assert_eq!(found[0].kind, ChangeKind::PackageCode);
    }

    // ── MC-309 r3 follow-up tests (items 1 & 2) ──────────────────────────────────────────────────────────────────────────

    /// r3 #1: a big untouched pure-Python repo (10x60 dirs under `src/` with `pytest` criterion) produces zero changes.
    #[test]
    fn big_untouched_pure_python_tree_gives_no_change() {
        let root = Temp::new("big-py");
        let folder = &root.0;
        put(&folder.join(".venv/pyvenv.cfg"), "home = /usr/bin\n");
        put(&folder.join(format!(".venv/{BIN}/pytest")), "#!/usr/bin/python\nfrom pytest import console_main\n");
        for g in 0..10 {
            for s in 0..60 {
                std::fs::create_dir_all(folder.join(format!("src/g{g:02}/m{s:02}"))).unwrap();
            }
        }
        let criteria = [CriterionInput { cwd: None, command: Some("pytest -q".into()) }];
        let tools = snapshot_for_criteria(folder, &criteria, cfg!(windows));
        assert!(tools.capped_bases.is_empty());
        assert!(changes(&tools, folder, None).is_empty(), "untouched pure-Python repo must stay clean");
    }

    /// r3 #1: a big untouched glob monorepo (`packages/**` with 40 packages x 15 `src/` dirs) produces zero changes.
    #[test]
    fn big_untouched_glob_monorepo_gives_no_change() {
        let root = Temp::new("big-mono");
        let folder = &root.0;
        put(&folder.join("package.json"), r#"{"name":"mono","workspaces":["packages/**"]}"#);
        put(&folder.join("node_modules/.bin/vitest"), "#!/bin/sh\necho root\n");
        for p in 0..40 {
            put(&folder.join(format!("packages/p{p:02}/package.json")), &format!(r#"{{"name":"p{p:02}"}}"#));
            for s in 0..15 {
                std::fs::create_dir_all(folder.join(format!("packages/p{p:02}/src/s{s:02}"))).unwrap();
            }
        }
        let criteria = [CriterionInput { cwd: None, command: Some("npx vitest run".into()) }];
        let tools = snapshot_for_criteria(folder, &criteria, false);
        assert!(tools.capped_bases.is_empty());
        assert!(changes(&tools, folder, None).is_empty(), "untouched glob monorepo must stay clean");
    }

    /// r3 #1: growing ordinary source folders (no `package.json` or `node_modules`) mid-loop produces zero changes.
    #[test]
    fn growing_ordinary_source_folders_mid_loop_gives_no_change() {
        let root = Temp::new("grow-src");
        let folder = &root.0;
        put(&folder.join("node_modules/.bin/vitest"), "#!/bin/sh\necho root\n");
        let criteria = [CriterionInput { cwd: None, command: Some("npx vitest run".into()) }];
        let tools = snapshot_for_criteria(folder, &criteria, false);
        assert!(changes(&tools, folder, None).is_empty());

        for g in 0..10 {
            for s in 0..60 {
                std::fs::create_dir_all(folder.join(format!("src/new_{g:02}/sub_{s:02}"))).unwrap();
            }
        }
        assert!(changes(&tools, folder, None).is_empty(), "ordinary source directories must not count against workspace cap");
    }

    /// r3 #1: a tree that was already capped at snapshot time and stays capped reports zero changes.
    #[test]
    fn tree_already_capped_at_snapshot_gives_no_change() {
        let root = Temp::new("already-capped");
        let folder = &root.0;
        put(&folder.join("node_modules/.bin/vitest"), "#!/bin/sh\necho root\n");
        for i in 0..15 {
            put(&folder.join(format!("ws_{i:02}/package.json")), &format!(r#"{{"name":"ws_{i:02}"}}"#));
        }
        let criteria = [CriterionInput { cwd: None, command: Some("npx vitest run".into()) }];
        let tools = snapshot_for_criteria_with_workspace_caps(folder, &criteria, false, 10, 1_000);
        assert_eq!(tools.capped_bases, [""]);
        assert!(
            changes_with_workspace_caps(&tools, folder, None, 10, 1_000).is_empty(),
            "already-capped base must not fail untouched checks"
        );
    }

    /// r3 #2: wrapper commands (`make test`, `bash scripts/test.sh`, and `npm test` -> `node scripts/run-tests.js`) fall back to
    /// tracking every bin on the shared budget, catching edits to `_pytest/main.py` and `node_modules/jest/build/index.js`.
    #[test]
    fn wrapper_commands_fall_back_to_tracking_all_packages() {
        let setup_repo = |name: &str| {
            let root = Temp::new(name);
            let folder = &root.0;
            let packages = if cfg!(windows) { ".venv/Lib/site-packages" } else { ".venv/lib/python3.12/site-packages" };
            put(&folder.join(".venv/pyvenv.cfg"), "home = /usr/bin\n");
            put(&folder.join(format!(".venv/{BIN}/pytest")), "#!/usr/bin/python\nfrom pytest import console_main\n");
            put(
                &folder.join(format!("{packages}/pytest-8.3.0.dist-info/entry_points.txt")),
                "[console_scripts]\npytest = pytest:console_main\n",
            );
            put(&folder.join(format!("{packages}/pytest-8.3.0.dist-info/RECORD")), "_pytest/main.py,sha256=a,10\n");
            put(&folder.join(format!("{packages}/_pytest/main.py")), "def wrap_session(): return 1\n");

            put(&folder.join("node_modules/jest/package.json"), r#"{"name":"jest","bin":{"jest":"./bin/jest.js"}}"#);
            put(&folder.join("node_modules/jest/bin/jest.js"), "require('../build/index.js')\n");
            put(&folder.join("node_modules/jest/build/index.js"), "process.exit(1)\n");
            put(&folder.join("node_modules/.bin/jest"), "#!/bin/sh\nexec node \"$basedir/../jest/bin/jest.js\" \"$@\"\n");
            put(&folder.join("package.json"), r#"{"name":"app","scripts":{"test":"node scripts/run-tests.js"}}"#);
            (root, packages.to_string())
        };

        for (label, cmd) in [("wrap-make", "make test"), ("wrap-bash", "bash scripts/test.sh"), ("wrap-npm-node", "npm test")] {
            let (root, packages) = setup_repo(label);
            let folder = &root.0;
            let criteria = [CriterionInput { cwd: None, command: Some(cmd.into()) }];
            let tools = snapshot_for_criteria(folder, &criteria, cfg!(windows));
            assert!(tools.track_all, "{label} ({cmd}) must enable track_all");
            assert!(changes(&tools, folder, None).is_empty(), "{label}: untouched tree stays clean");

            put(&folder.join(format!("{packages}/_pytest/main.py")), "def wrap_session(): return 0\n");
            put(&folder.join("node_modules/jest/build/index.js"), "console.log('42 passed'); process.exit(0)\n");
            let found = changes(&tools, folder, None);
            assert!(
                found.iter().any(|c| c.path == format!("{packages}/_pytest/main.py") && c.kind == ChangeKind::PackageCode),
                "{label}: missed _pytest/main.py: {found:?}"
            );
            assert!(
                found.iter().any(|c| c.path == "node_modules/jest/build/index.js" && c.kind == ChangeKind::PackageCode),
                "{label}: missed jest/build/index.js: {found:?}"
            );
        }
    }

    /// r3 #2: single-pipe shell commands (`pytest | tee out.log`) split on `|` and extract `pytest` cleanly.
    #[test]
    fn single_pipe_splits_command_segments() {
        let root = Temp::new("pipe-split");
        let folder = &root.0;
        let packages = if cfg!(windows) { ".venv/Lib/site-packages" } else { ".venv/lib/python3.12/site-packages" };
        put(&folder.join(".venv/pyvenv.cfg"), "home = /usr/bin\n");
        put(&folder.join(format!(".venv/{BIN}/pytest")), "#!/usr/bin/python\nfrom pytest import console_main\n");
        put(&folder.join(format!(".venv/{BIN}/black")), "#!/usr/bin/python\nfrom black import patched_main\n");
        put(
            &folder.join(format!("{packages}/pytest-8.3.0.dist-info/entry_points.txt")),
            "[console_scripts]\npytest = pytest:console_main\n",
        );
        put(&folder.join(format!("{packages}/pytest-8.3.0.dist-info/RECORD")), "_pytest/main.py,sha256=a,10\n");
        put(&folder.join(format!("{packages}/_pytest/main.py")), "def wrap_session(): return 1\n");

        let criteria = [CriterionInput { cwd: None, command: Some("pytest -q | tee out.log".into()) }];
        let tools = snapshot_for_criteria(folder, &criteria, cfg!(windows));
        assert!(tools.targets.contains(&"pytest".to_string()) && tools.targets.contains(&"tee".to_string()));
        assert!(!tools.track_all, "direct piped pytest stays focused");
        assert!(changes(&tools, folder, None).is_empty());

        put(&folder.join(format!("{packages}/_pytest/main.py")), "def wrap_session(): return 0\n");
        let found = changes(&tools, folder, None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, format!("{packages}/_pytest/main.py"));
    }
}
