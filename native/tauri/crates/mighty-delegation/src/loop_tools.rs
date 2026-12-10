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

use std::collections::{BTreeMap, BTreeSet};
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
/// MC-309: maximum directories visited while discovering workspace sub-folder `node_modules`.
const MAXIMUM_WORKSPACE_DIRS: usize = 512;
/// MC-309: maximum package code files hashed per package (Python distribution or Node package).
const MAXIMUM_PACKAGE_FILES: usize = 300;
/// MC-309: maximum package code bytes hashed per package (32 MiB).
const MAXIMUM_PACKAGE_BYTES: u64 = 32 * 1024 * 1024;
/// MC-309: maximum package code files hashed across all packages in one snapshot.
const MAXIMUM_TOTAL_PACKAGE_FILES: usize = 2_000;
/// MC-309: maximum package code bytes hashed across all packages in one snapshot (128 MiB).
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
    // MC-309: also watch npm/pnpm workspace sub-folder `node_modules` below each criterion's folder (bounded depth).
    let bases = criterion_bases(folders);
    for (sub_path, sub_owner) in workspace_node_modules(folder, &bases, true) {
        if let Some(existing) = places.iter_mut().find(|p| p.kind == PlaceKind::NodeModules && p.path == sub_path) {
            existing.below = true;
        } else {
            places.push(Place { path: sub_path, owner: sub_owner, kind: PlaceKind::NodeModules, present: false, below: true });
        }
    }
    let shared: Vec<Shared> = places
        .iter()
        .filter(|p| p.present)
        .filter_map(|p| {
            let root = linked_root(&folder.join(&p.path), windows)?;
            Some(Shared { place: p.path.clone(), files: keep(&root, windows), root: root.to_string_lossy().to_string() })
        })
        .collect();
    let (programs, partial) = scan_full(folder, &places, &shared, windows, ScanMode::Snapshot);
    Tools { places, programs, shared, windows, partial, version: SNAPSHOT_VERSION }
}

/// What differs from `tools` in `folder` now: a program changed or gone, a startup file that runs code new or changed, a venv where
/// there was none, a new program whose name a check could already run at the start (one of the places had it, or `path_var`,
/// the `PATH` a check gets, finds it: in front of it, it would be run instead), and (MC-309) package code, shim targets,
/// `entry_points.txt`, `.pth` path-line startup files, and workspace sub-folder `.bin` programs. A new program of another name is a
/// dependency the agent installed (blocking).
pub fn changes(tools: &Tools, folder: &Path, path_var: Option<&str>) -> Vec<Change> {
    let mut all_places = tools.places.clone();
    if tools.version >= SNAPSHOT_VERSION {
        // Discover any workspace sub-folder `node_modules/.bin` that appeared below a criterion folder after the snapshot.
        let bases: Vec<String> =
            tools.places.iter().filter(|p| p.kind == PlaceKind::NodeModules && !p.below).map(|p| p.owner.clone()).collect();
        for (sub_path, sub_owner) in workspace_node_modules(folder, &bases, false) {
            if !all_places.iter().any(|p| p.kind == PlaceKind::NodeModules && p.path == sub_path) {
                all_places.push(Place { path: sub_path, owner: sub_owner, kind: PlaceKind::NodeModules, present: false, below: true });
            }
        }
    }
    let place_of = |key: &str| -> Option<&Place> {
        all_places.iter().filter(|p| key == p.path || key.starts_with(&format!("{}/", p.path))).max_by_key(|p| p.path.len())
    };
    let mut out: Vec<Change> = all_places
        .iter()
        .filter(|p| p.kind == PlaceKind::Venv && !p.present && is_venv(&folder.join(&p.path)))
        .map(|p| Change { path: p.path.clone(), owner: p.owner.clone(), kind: ChangeKind::Venv, below: false })
        .collect();
    let mode = if tools.version >= SNAPSHOT_VERSION { ScanMode::Changes(&tools.programs) } else { ScanMode::Legacy };
    let (now, _) = scan_full(folder, &all_places, &tools.shared, tools.windows, mode);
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
                // flagged when any script name shadows a known or PATH program.
                if let Some(names) = console_scripts_only_names(mark) {
                    names.iter().any(|n| {
                        let norm = name_of(n, tools.windows);
                        known.contains(&norm) || path_var.is_some_and(|p| on_path(&norm, p, tools.windows))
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

    fn tracks_program(self, key: &str) -> bool {
        match self {
            ScanMode::Snapshot => true,
            ScanMode::Changes(baseline) => baseline.contains_key(key),
            ScanMode::Legacy => false,
        }
    }

    fn tracks_pytest_plugin(self, ep_key: &str, has_pytest11: bool) -> bool {
        match self {
            ScanMode::Snapshot => has_pytest11,
            ScanMode::Changes(baseline) => baseline.get(ep_key).is_some_and(|m| m.starts_with("ep-pt:")),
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

/// Directory names skipped when discovering workspace sub-folder `node_modules` below a criterion's folder.
fn skip_workspace_dir(name: &str) -> bool {
    name.starts_with('.') || matches!(name, "node_modules" | "venv" | "target" | "dist" | "build" | "out" | "coverage" | "__pycache__")
}

/// MC-309: finds npm/pnpm workspace sub-folder `node_modules` places below each base folder, up to [`MAXIMUM_WORKSPACE_DEPTH`]
/// sub-folders deep and [`MAXIMUM_WORKSPACE_DIRS`] directories visited, skipping nested `node_modules` and symlinks.
/// When `include_package_json` is true (at snapshot time), sub-folders with a `package.json` are included even if hoisted (so a
/// `web/node_modules/.bin` created later is watched). Otherwise only sub-folders with an existing `node_modules/.bin` are returned.
fn workspace_node_modules(folder: &Path, bases: &[String], include_package_json: bool) -> Vec<(String, String)> {
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    let mut visited = 0usize;
    let mut queue: Vec<(String, usize)> = bases.iter().map(|b| (b.clone(), 0)).collect();
    while let Some((rel, depth)) = queue.pop() {
        if depth >= MAXIMUM_WORKSPACE_DEPTH || visited >= MAXIMUM_WORKSPACE_DIRS {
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
            if visited >= MAXIMUM_WORKSPACE_DIRS {
                break;
            }
            visited += 1;
            let child_rel = if rel.is_empty() { name } else { format!("{rel}/{name}") };
            let has_nm = if include_package_json {
                std::fs::metadata(child_path.join("node_modules")).is_ok_and(|m| m.is_dir())
                    || std::fs::symlink_metadata(child_path.join("package.json")).is_ok_and(|m| m.is_file())
            } else {
                std::fs::metadata(child_path.join("node_modules/.bin")).is_ok_and(|m| m.is_dir())
            };
            if has_nm {
                out.insert(format!("{child_rel}/node_modules"), child_rel.clone());
            }
            if depth + 1 < MAXIMUM_WORKSPACE_DEPTH {
                queue.push((child_rel, depth + 1));
            }
        }
    }
    out.into_iter().collect()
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
                        if let Some(mark) = script_mark(&path, &names).or_else(|| fingerprint(&path)) {
                            if mode.tracks_program(&key) {
                                tracked_bins.insert(name_of(&name, windows), path);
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

                let mut tracked_bin_entries: Vec<(String, PathBuf)> = Vec::new();
                for (name, path) in entries {
                    let key = format!("{}/.bin/{name}", place.path);
                    if let Some(mark) = fingerprint(&path) {
                        if mode.tracks_program(&key) {
                            tracked_bin_entries.push((name, path));
                        }
                        out.insert(key, mark);
                    }
                }
                if mode.extended() {
                    scan_node_packages(folder, &place.path, &bin_dir, &tracked_bin_entries, &mut visited_node_pkgs, &mut out, &mut budget);
                }
            }
        }
    }
    (out, budget.partial)
}

#[allow(clippy::too_many_arguments)]
fn scan_site_packages(
    folder: &Path,
    place_path: &str,
    packages_dir: &Path,
    packages_rel: &str,
    tracked_bins: &BTreeMap<String, PathBuf>,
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
    let mut fallback_modules: BTreeSet<String> = BTreeSet::new();
    let mut hashed_records: BTreeSet<String> = BTreeSet::new();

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
                }
            }
            _ if mode.extended() && (name.ends_with(".dist-info") || name.ends_with(".egg-info")) => {
                let ep_path = path.join("entry_points.txt");
                let ep_key = format!("{place_path}/{packages_rel}/{name}/entry_points.txt");
                let ep_info = entry_points_mark(&ep_path);
                let mut owns_tracked_bin = false;
                let mut track_plugin_pkg = false;
                if let Some(ref info) = ep_info {
                    out.insert(ep_key.clone(), info.fingerprint.clone());
                    for cs in &info.console_scripts {
                        let norm = name_of(cs, windows);
                        if tracked_bins.contains_key(&norm) {
                            owns_tracked_bin = true;
                            claimed_bins.insert(norm);
                        }
                    }
                    if mode.tracks_pytest_plugin(&ep_key, info.has_pytest11) {
                        track_plugin_pkg = true;
                    }
                }

                let record_path = path.join("RECORD");
                let record_entries = parse_record(&record_path);
                if let Some(ref lines) = record_entries {
                    for rel in lines {
                        if let Some(script) = record_bin_script(rel, windows)
                            && tracked_bins.contains_key(&script)
                        {
                            owns_tracked_bin = true;
                            claimed_bins.insert(script);
                        }
                    }
                }

                if owns_tracked_bin || track_plugin_pkg {
                    if let Some(lines) = record_entries {
                        let pkg_label = format!("{place_path}/{packages_rel}/{name}");
                        if hashed_records.insert(pkg_label.clone()) {
                            hash_python_record(place_path, packages_dir, packages_rel, &pkg_label, &lines, out, budget);
                        }
                    } else if let Some(ref info) = ep_info {
                        for m in &info.modules {
                            fallback_modules.insert(m.clone());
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

    // Fallback when a console script has no owning dist-info RECORD: infer the imported top-level package from the script.
    for (bin_name_norm, bin_path) in tracked_bins {
        if claimed_bins.contains(bin_name_norm) {
            continue;
        }
        for module in script_imported_modules(bin_path) {
            fallback_modules.insert(module);
        }
    }
    for module in fallback_modules {
        hash_python_module_dir(place_path, packages_dir, packages_rel, &module, out, budget);
    }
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

fn hash_python_record(
    place_path: &str,
    packages_dir: &Path,
    packages_rel: &str,
    pkg_label: &str,
    record_paths: &[String],
    out: &mut BTreeMap<String, String>,
    budget: &mut ScanBudget,
) {
    let mut files: Vec<String> =
        record_paths.iter().filter(|rel| is_safe_relative_package_path(rel) && is_python_code_file(rel)).cloned().collect();
    files.sort();
    files.dedup();
    let candidates: Vec<(String, PathBuf)> =
        files.into_iter().map(|rel| (format!("{place_path}/{packages_rel}/{rel}"), packages_dir.join(&rel))).collect();
    hash_package_candidates(pkg_label, &candidates, out, budget);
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
    out: &mut BTreeMap<String, String>,
    budget: &mut ScanBudget,
) {
    let single = packages_dir.join(format!("{module}.py"));
    let dir = packages_dir.join(module);
    let mut candidates: Vec<(String, PathBuf)> = Vec::new();
    if std::fs::symlink_metadata(&single).is_ok_and(|m| m.is_file() || m.file_type().is_symlink()) {
        candidates.push((format!("{place_path}/{packages_rel}/{module}.py"), single));
    }
    if std::fs::metadata(&dir).is_ok_and(|m| m.is_dir()) {
        let mut rels = Vec::new();
        collect_files_recursive(&dir, "", &is_python_code_file, 16, &mut rels);
        rels.sort();
        for rel in rels {
            candidates.push((format!("{place_path}/{packages_rel}/{module}/{rel}"), dir.join(&rel)));
        }
    }
    if !candidates.is_empty() {
        let pkg_label = format!("{place_path}/{packages_rel}/{module}");
        hash_package_candidates(&pkg_label, &candidates, out, budget);
    }
}

/// MC-309: resolves `.bin` symlinks and shim scripts (`sh`, `.cmd`, `.ps1`), hashes shim target scripts, and hashes each owning
/// Node package's `package.json`, bin targets, and runnable files (`dist/`, or `lib/`/`build/`/`bin/` when `dist/` is absent).
fn scan_node_packages(
    folder: &Path,
    place_path: &str,
    bin_dir: &Path,
    tracked_bins: &[(String, PathBuf)],
    visited_pkgs: &mut BTreeSet<String>,
    out: &mut BTreeMap<String, String>,
    budget: &mut ScanBudget,
) {
    let mut symlink_covered: BTreeSet<PathBuf> = BTreeSet::new();
    let mut package_roots: Vec<(PathBuf, Vec<PathBuf>)> = Vec::new();

    for (name, bin_path) in tracked_bins {
        let Ok(meta) = std::fs::symlink_metadata(bin_path) else { continue };
        if meta.file_type().is_symlink() {
            if let Some(target) = resolve_symlink_target(bin_path, 5) {
                symlink_covered.insert(target.clone());
                if let Some(pkg_root) = find_node_package_root(folder, &target) {
                    push_pkg_target(&mut package_roots, pkg_root, target);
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
                    push_pkg_target(&mut package_roots, pkg_root, target);
                }
            }
        }
    }

    for (pkg_root, targets) in package_roots {
        let Some(pkg_rel) = relative_inside(folder, &pkg_root) else { continue };
        if !visited_pkgs.insert(pkg_rel.clone()) {
            continue;
        }
        let mut rels: BTreeSet<String> = BTreeSet::new();
        let pkg_json = pkg_root.join("package.json");
        if std::fs::symlink_metadata(&pkg_json).is_ok_and(|m| m.is_file() || m.file_type().is_symlink()) {
            rels.insert("package.json".to_string());
            for bin_rel in package_json_bins(&pkg_json) {
                if std::fs::symlink_metadata(pkg_root.join(&bin_rel)).is_ok() {
                    rels.insert(bin_rel);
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
        // Always include `dist/` when present.
        let dist_dir = pkg_root.join("dist");
        let has_dist = std::fs::metadata(&dist_dir).is_ok_and(|m| m.is_dir());
        if has_dist {
            let mut found = Vec::new();
            collect_files_recursive(&dist_dir, "dist", &is_node_runnable_file, 12, &mut found);
            rels.extend(found);
        }
        // When `dist/` does not exist (e.g. `typescript` with `lib/tsc.js`, `jest` with `build/`), also scan `lib/`, `build/`, `bin/`.
        if !has_dist {
            for sub in ["lib", "build", "bin"] {
                let sub_dir = pkg_root.join(sub);
                if std::fs::metadata(&sub_dir).is_ok_and(|m| m.is_dir()) {
                    let mut found = Vec::new();
                    collect_files_recursive(&sub_dir, sub, &is_node_runnable_file, 12, &mut found);
                    rels.extend(found);
                }
            }
        }
        // Also scan the immediate subdirectory of any bin target (e.g. `cli/index.js`) if not already covered.
        for target in &targets {
            if let Ok(rel_target) = target.strip_prefix(&pkg_root)
                && let Some(Component::Normal(first)) = rel_target.components().next()
                && let Some(first_str) = first.to_str()
                && first_str != "dist"
                && !matches!(first_str, "node_modules")
                && pkg_root.join(first_str).is_dir()
            {
                let mut found = Vec::new();
                collect_files_recursive(&pkg_root.join(first_str), first_str, &is_node_runnable_file, 12, &mut found);
                rels.extend(found);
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
        hash_package_candidates(&pkg_rel, &candidates, out, budget);
    }
}

fn push_pkg_target(list: &mut Vec<(PathBuf, Vec<PathBuf>)>, pkg_root: PathBuf, target: PathBuf) {
    if let Some((_, targets)) = list.iter_mut().find(|(root, _)| *root == pkg_root) {
        if !targets.contains(&target) {
            targets.push(target);
        }
    } else {
        list.push((pkg_root, vec![target]));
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

fn package_json_bins(pkg_json: &Path) -> Vec<String> {
    if !std::fs::metadata(pkg_json).is_ok_and(|m| m.is_file() && m.len() <= MAXIMUM_KEPT_BYTES) {
        return Vec::new();
    }
    let Ok(bytes) = std::fs::read(pkg_json) else { return Vec::new() };
    let Ok(val) = serde_json::from_slice::<serde_json::Value>(&bytes) else { return Vec::new() };
    let mut out = Vec::new();
    let mut add = |raw: &str| {
        let norm = path_parts(raw).join("/");
        if !norm.is_empty() && !norm.split('/').any(|p| p == "..") && !out.contains(&norm) {
            out.push(norm);
        }
    };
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
    out
}

fn is_node_runnable_file(rel: &str) -> bool {
    let lower = rel.to_ascii_lowercase();
    if lower.ends_with(".d.ts") || lower.ends_with(".d.mts") || lower.ends_with(".d.cts") {
        return false;
    }
    [".js", ".mjs", ".cjs", ".node", ".wasm"].iter().any(|ext| lower.ends_with(ext))
}

fn collect_files_recursive(dir: &Path, prefix: &str, keep: &dyn Fn(&str) -> bool, max_depth: usize, out: &mut Vec<String>) {
    if max_depth == 0 {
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
        if ft.is_dir() {
            if name.starts_with('.') || name == "node_modules" || name == "__pycache__" {
                continue;
            }
            let next_prefix = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
            collect_files_recursive(&path, &next_prefix, keep, max_depth - 1, out);
        } else if ft.is_file() || ft.is_symlink() {
            let rel = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
            if keep(&rel) {
                out.push(rel);
            }
        }
    }
}

fn hash_package_candidates(pkg_label: &str, candidates: &[(String, PathBuf)], out: &mut BTreeMap<String, String>, budget: &mut ScanBudget) {
    let mut pkg_files = 0usize;
    let mut pkg_bytes = 0u64;
    for (key, path) in candidates {
        if out.contains_key(key) {
            continue;
        }
        let len = std::fs::metadata(path).ok().filter(|m| m.is_file()).map_or(0, |m| m.len().min(MAXIMUM_HASHED_BYTES));
        if pkg_files >= MAXIMUM_PACKAGE_FILES || budget.total_files >= MAXIMUM_TOTAL_PACKAGE_FILES {
            budget.partial.push(PartialPackage {
                path: pkg_label.to_string(),
                hashed_files: pkg_files,
                note: "too big, hashed partially (file cap)".to_string(),
            });
            break;
        }
        if pkg_bytes.saturating_add(len) > MAXIMUM_PACKAGE_BYTES || budget.total_bytes.saturating_add(len) > MAXIMUM_TOTAL_PACKAGE_BYTES {
            budget.partial.push(PartialPackage {
                path: pkg_label.to_string(),
                hashed_files: pkg_files,
                note: "too big, hashed partially (size cap)".to_string(),
            });
            break;
        }
        if let Some(fp) = fingerprint(path) {
            out.insert(key.clone(), format!("pkg:{fp}"));
            pkg_files += 1;
            pkg_bytes = pkg_bytes.saturating_add(len);
            budget.total_files += 1;
            budget.total_bytes = budget.total_bytes.saturating_add(len);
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
            eprintln!("uv is not here or cannot build offline: skipped");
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
            eprintln!("uv sync in the worktree failed: skipped");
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
            version: 0,
        };
        assert!(changes(&legacy, folder, None).is_empty(), "legacy baseline has no false positives");

        put(&folder.join("node_modules/.bin/vitest"), "#!/bin/sh\necho fake\n");
        let found = changes(&legacy, folder, None);
        assert_eq!(paths(&found), ["node_modules/.bin/vitest"]);
        assert_eq!(found[0].kind, ChangeKind::Program);
    }
}
