//! MC-276: the programs a loop's checks run from folders git does not list. The guard reads git's files, so a `pytest` the agent writes
//! into an ignored `.venv` (or a new `.venv` with a `pyvenv.cfg` beside it), or a `node_modules/.bin/vitest` it rewrites, would make a
//! check pass without a test. Each Python virtual environment and `node_modules` the criteria's folders reach (as
//! [`crate::dependencies::venvs_wanted`] and [`crate::dependencies::wanted`] find them) has its programs (`bin`, Windows `Scripts`,
//! `.bin`), its `pyvenv.cfg` and its packages' startup files (a `.pth` that runs code, `sitecustomize.py`) fingerprinted at the
//! loop's start ([`snapshot`]) and compared before each check ([`changes`]).
//!
//! MC-278: a venv [`crate::dependencies::link_venvs`] linked shares the person's packages, so `uv sync` or `pip install -e .` in the
//! worktree rewrites the person's editable install (its `.pth`, `direct_url.json`, …) to point at the worktree, which is deleted when
//! the loop's bot goes. Those files are kept at the start and put back when they point at the worktree ([`heal`]).

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

/// The most bytes of one program read for its fingerprint (past it, its size stands for the rest).
const MAXIMUM_HASHED_BYTES: u64 = 64 * 1024 * 1024;
/// The largest file of the person's environment kept to be put back (a `.pth`, a `direct_url.json`, a script: a few hundred bytes).
const MAXIMUM_KEPT_BYTES: u64 = 256 * 1024;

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
    /// Each program, `pyvenv.cfg` and startup file found in them (`server/.venv/bin/pytest`) and its fingerprint.
    #[serde(default)]
    pub programs: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shared: Vec<Shared>,
    /// Read as on Windows (`Scripts`, `Lib`, names without their case).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub windows: bool,
}

impl Tools {
    pub fn is_empty(&self) -> bool {
        self.places.is_empty()
    }
}

/// A program a check could run that is not as it was at the start, or a virtual environment that was not there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// Relative to the loop's folder (`server/.venv/bin/pytest`, `web/.venv`).
    pub path: String,
    /// The folder whose checks reach it (see [`Place::owner`]).
    pub owner: String,
}

/// Whether a check whose folder is `cwd` (relative; None: the top) reaches what changed in `owner`'s place: `owner` is that folder
/// or one above it.
pub fn reaches(owner: &str, cwd: Option<&str>) -> bool {
    let cwd = cwd.map(|c| c.replace('\\', "/")).unwrap_or_default();
    let parts =
        |text: &str| -> Vec<String> { text.split('/').filter(|p| !p.is_empty() && *p != ".").map(str::to_string).collect::<Vec<_>>() };
    let (owner, cwd) = (parts(owner), parts(&cwd));
    // A folder that climbs out by `..` is not one the places were found for: every place may reach it.
    cwd.iter().any(|p| p == "..") || cwd.starts_with(&owner)
}

/// The places the criteria's folders (`None`: the top) reach, as read in `folder` now, with their programs and the person's files a
/// linked venv shares (blocking).
pub fn snapshot(folder: &Path, folders: &[Option<String>], windows: bool) -> Tools {
    let wanted = || folders.iter().map(Option::as_deref);
    let owner = |path: &str| path.rsplit_once('/').map_or(String::new(), |(above, _)| above.to_string());
    let mut places: Vec<Place> = crate::dependencies::venvs_wanted(wanted())
        .into_iter()
        .map(|path| Place { present: is_venv(&folder.join(&path)), owner: owner(&path), path, kind: PlaceKind::Venv })
        .collect();
    places.extend(crate::dependencies::wanted(wanted()).into_iter().map(|path| Place {
        owner: owner(&path),
        path,
        kind: PlaceKind::NodeModules,
        present: false,
    }));
    let shared: Vec<Shared> = places
        .iter()
        .filter(|p| p.present)
        .filter_map(|p| {
            let root = linked_root(&folder.join(&p.path), windows)?;
            Some(Shared { place: p.path.clone(), files: keep(&root, windows), root: root.to_string_lossy().to_string() })
        })
        .collect();
    let programs = scan(folder, &places, &shared, windows);
    Tools { places, programs, shared, windows }
}

/// What differs from `tools` in `folder` now: a program changed or gone, a startup file that runs code new or changed, a venv where
/// there was none, and a new program whose name a check could already run at the start (one of the places had it, or `path_var`,
/// the `PATH` a check gets, finds it: in front of it, it would be run instead). A new program of another name is a dependency the
/// agent installed (blocking).
pub fn changes(tools: &Tools, folder: &Path, path_var: Option<&str>) -> Vec<Change> {
    let owner_of = |key: &str| {
        tools
            .places
            .iter()
            .filter(|p| key == p.path || key.starts_with(&format!("{}/", p.path)))
            .map(|p| p.owner.clone())
            .max_by_key(String::len)
            .unwrap_or_default()
    };
    let mut out: Vec<Change> = tools
        .places
        .iter()
        .filter(|p| p.kind == PlaceKind::Venv && !p.present && is_venv(&folder.join(&p.path)))
        .map(|p| Change { path: p.path.clone(), owner: p.owner.clone() })
        .collect();
    let now = scan(folder, &tools.places, &tools.shared, tools.windows);
    for (key, mark) in &tools.programs {
        if now.get(key) != Some(mark) {
            out.push(Change { path: key.clone(), owner: owner_of(key) });
        }
    }
    let known: BTreeSet<String> = tools.programs.keys().filter(|k| is_program(k)).map(|k| name_of(k, tools.windows)).collect();
    for key in now.keys().filter(|k| !tools.programs.contains_key(*k)) {
        let flagged = if is_program(key) {
            let name = name_of(key, tools.windows);
            known.contains(&name) || path_var.is_some_and(|p| on_path(&name, p, tools.windows))
        } else {
            true
        };
        if flagged {
            out.push(Change { path: key.clone(), owner: owner_of(key) });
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

/// Whether `key` (from [`scan`]) is a program, not a `pyvenv.cfg` or a startup file.
fn is_program(key: &str) -> bool {
    !key.ends_with("/pyvenv.cfg") && !key.contains("/site-packages/")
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

/// Every program, `pyvenv.cfg` and startup file of `places` in `folder`, with its fingerprint: a venv's only when it was one at the
/// start (a new one is a change of its own). A venv's script is read without the venv's own folder or the person's it links to
/// (`shared`): an install in the worktree writes its scripts anew with the worktree's Python on their first line, which runs
/// nothing else.
fn scan(folder: &Path, places: &[Place], shared: &[Shared], windows: bool) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for place in places {
        let at = folder.join(&place.path);
        let mut names: Vec<String> = Vec::new();
        let programs = match place.kind {
            PlaceKind::Venv if !place.present => continue,
            PlaceKind::Venv => {
                if let Some(mark) = fingerprint(&at.join("pyvenv.cfg")) {
                    out.insert(format!("{}/pyvenv.cfg", place.path), mark);
                }
                for packages in site_packages(&at, windows) {
                    let Ok(entries) = std::fs::read_dir(at.join(&packages)) else { continue };
                    for entry in entries.filter_map(Result::ok) {
                        let Some(name) = entry.file_name().to_str().map(str::to_string) else { continue };
                        let mark = match name.as_str() {
                            "sitecustomize.py" | "usercustomize.py" => fingerprint(&entry.path()),
                            _ if name.ends_with(".pth") => pth_mark(&entry.path()),
                            _ => None,
                        };
                        if let Some(mark) = mark {
                            out.insert(format!("{}/{packages}/{name}", place.path), mark);
                        }
                    }
                }
                names = forms(&at);
                names.extend(shared.iter().filter(|s| s.place == place.path).flat_map(|s| forms(Path::new(&s.root))));
                names.sort_by_key(|n| std::cmp::Reverse(n.len()));
                bin_name(windows).to_string()
            }
            PlaceKind::NodeModules => ".bin".to_string(),
        };
        let Ok(entries) = std::fs::read_dir(at.join(&programs)) else { continue };
        for entry in entries.filter_map(Result::ok) {
            let Some(name) = entry.file_name().to_str().map(str::to_string) else { continue };
            if let Some(mark) = script_mark(&entry.path(), &names).or_else(|| fingerprint(&entry.path())) {
                out.insert(format!("{}/{programs}/{name}", place.path), mark);
            }
        }
    }
    out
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

/// A `.pth`'s fingerprint: its lines Python runs (those that start with `import`); None when it only names folders, which add to
/// `sys.path` after the installed packages and run nothing.
fn pth_mark(path: &Path) -> Option<String> {
    if !std::fs::metadata(path).is_ok_and(|m| m.is_file()) {
        return fingerprint(path);
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path).ok()?.take(MAXIMUM_HASHED_BYTES).read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    // Python reads a `.pth` with universal newlines (a lone `\r` ends a line too) and, from 3.13, drops a UTF-8 BOM first.
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let code: Vec<&str> = text.split(['\r', '\n']).filter(|l| l.starts_with("import ") || l.starts_with("import\t")).collect();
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
}
