//! Exceptions for generated content inside a Git-ignored directory. Unknown siblings still go on the list.
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read as _;
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

use base64::Engine as _;
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::cargo::Target;
use super::reparse_point;

pub(super) fn plain(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && !reparse_point(&m))
}

pub(super) fn json(path: &Path) -> Option<Value> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || reparse_point(&meta) || meta.len() > 8 << 20 {
        return None;
    }
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

pub(super) fn hex(value: &str, size: usize) -> bool {
    value.len() == size && value.bytes().all(|c| c.is_ascii_hexdigit())
}

// Canonical numeric releases only: a suffix such as "-notes" is ambiguous even on a read-only directory, and a short version such as
// "v1" has no recorded hash to be held to (MC-634).
fn release(version: &str) -> bool {
    let Some(numbers) = version.strip_prefix('v') else { return false };
    numbers.split('.').count() == 3
        && numbers.split('.').all(|n| !n.is_empty() && (n == "0" || !n.starts_with('0')) && n.bytes().all(|b| b.is_ascii_digit()))
}

/// The read-only folder at `path`, when every file in it is as in the hash Go keeps of the module it unpacked there.
pub(super) fn go_module(root: &Path, name: &str, path: &Path) -> Option<()> {
    let unit = name.strip_prefix(".go/pkg/mod/")?;
    let (module, version) = unit.split_once('@')?;
    if module.is_empty() || module.ends_with('/') || module.starts_with("cache/") || !release(version) {
        return None;
    }
    let stamp = super::checked_path(root, &format!(".go/pkg/mod/cache/download/{module}/@v/{version}.ziphash"))?;
    let expected = small_text(&stamp)?;
    let hash = expected.strip_prefix("h1:")?;
    if hash.len() != 44 || unit.contains(char::is_control) {
        return None;
    }
    (go_hash(path, unit, module)? == hash).then_some(())
}

// Go dirhash.Hash1 sorts slash-separated names, then hashes one checksum line per file.
// On any uncertainty the ordinary ignored-file walk lists the module's contents instead.
fn go_hash(path: &Path, unit: &str, module: &str) -> Option<String> {
    let mut remaining = 4096usize;
    let mut bytes = 32u64 << 20;
    let mut pending = vec![(path.to_owned(), unit.to_owned())];
    let mut files = Vec::new();
    let mut manifest = false;
    while let Some((dir, prefix)) = pending.pop() {
        for entry in fs::read_dir(&dir).ok()? {
            remaining = remaining.checked_sub(1)?;
            let entry = entry.ok()?;
            let path = entry.path();
            let meta = fs::symlink_metadata(&path).ok()?;
            let name = entry.file_name().into_string().ok()?;
            if reparse_point(&meta) || !meta.permissions().readonly() || name.contains(char::is_control) {
                return None;
            }
            let full = format!("{prefix}/{name}");
            if meta.is_dir() {
                pending.push((path, full));
                continue;
            }
            let is_manifest = prefix == unit && name == "go.mod";
            if !meta.is_file() || !(is_manifest || name.ends_with(".go")) {
                return None;
            }
            bytes = bytes.checked_sub(meta.len())?;
            let mut content = Vec::new();
            fs::File::open(path).ok()?.take(meta.len() + 1).read_to_end(&mut content).ok()?;
            if content.len() as u64 != meta.len() {
                return None;
            }
            if is_manifest {
                let line = std::str::from_utf8(&content).ok()?.lines().find(|s| !s.trim().is_empty())?;
                manifest = line.split_whitespace().eq(["module", module]);
            }
            files.push((full, Sha256::digest(content)));
        }
    }
    if !manifest {
        return None;
    }
    files.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    let mut hash = Sha256::new();
    for (name, digest) in files {
        hash.update(format!("{digest:x}  {name}\n"));
    }
    Some(base64::engine::general_purpose::STANDARD.encode(hash.finalize()))
}

pub(super) fn go_download(name: &str) -> bool {
    let Some((module, file)) = name.strip_prefix(".go/pkg/mod/cache/download/").and_then(|p| p.split_once("/@v/")) else { return false };
    !module.is_empty()
        && !module.contains('@')
        && file
            .rsplit_once('.')
            .is_some_and(|(version, ext)| matches!(ext, "zip" | "ziphash" | "info" | "mod" | "lock") && release(version))
}

// scripts/install-web.mjs creates the manifest only in a temporary directory. In that case
// require the installed lock to agree with the project lock's root and every installed version.
fn npm_lock(project: &Path, dir: &Path) -> Option<Value> {
    let lock = json(&dir.join(".package-lock.json"))?;
    let packages = lock["packages"].as_object()?;
    if lock["lockfileVersion"] != 3 || lock["name"].as_str()?.is_empty() {
        return None;
    }
    let manifest = project.join("package.json");
    match fs::symlink_metadata(&manifest) {
        Ok(_) => {
            // npm takes the name of one without from the project's lock or folder, either made elsewhere.
            let name = &json(&manifest)?["name"];
            if !name.is_null() && name != &lock["name"] {
                return None;
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let source = json(&project.join("package-lock.json"))?;
            let root = &source["packages"][""];
            if source["lockfileVersion"] != 3
                || root["name"] != lock["name"]
                || lock["version"].as_str()?.is_empty()
                || root["version"] != lock["version"]
                || !packages.iter().all(|(name, pkg)| pkg["version"].is_string() && source["packages"][name]["version"] == pkg["version"])
            {
                return None;
            }
        }
        Err(_) => return None,
    }
    Some(lock)
}

// Vite lists optimized dependency filenames and shared chunks. Keep files absent from that manifest.
fn vite_files(dir: &Path) -> Option<HashSet<String>> {
    let meta = json(&super::checked_path(dir, ".vite/deps/_metadata.json")?)?;
    let mut files = HashSet::new();
    for group in ["optimized", "chunks"] {
        for entry in meta[group].as_object()?.values() {
            let file = entry["file"].as_str()?;
            if !file.ends_with(".js") || file.contains(['/', '\\']) {
                return None;
            }
            files.insert(file.to_owned());
            files.insert(format!("{file}.map"));
        }
    }
    if files.is_empty() {
        return None;
    }
    files.insert("_metadata.json".into());
    if json(&dir.join(".vite/deps/package.json")) == Some(serde_json::json!({"type":"module"})) {
        files.insert("package.json".into());
    }
    Some(files)
}

/// What the walk does with an entry of an ignored folder. Only an unknown one counts against its limit.
#[derive(Debug, PartialEq)]
pub(super) enum Entry {
    /// Passed over, with everything in it.
    Generated,
    /// A folder a tool made, whose entries are inspected one by one.
    Folder,
    Unknown,
}

pub(super) enum Cache<'a> {
    Cargo(Target<'a>),
    Npm(Npm<'a>),
    Tauri,
    Unknown,
}

impl<'a> Cache<'a> {
    pub(super) fn at(root: &'a Path, dir: &Path) -> Self {
        let Some(project) = dir.parent() else { return Self::Unknown };
        if let Some(target) = Target::at(root, dir) {
            return Self::Cargo(target);
        } else if let Some(npm) = Npm::at(root, dir) {
            return Self::Npm(npm);
        } else if dir.ends_with("src-tauri/gen") && plain(&project.join("tauri.conf.json")) {
            return Self::Tauri;
        }
        Self::Unknown
    }

    /// `known`: the folder it is in was an [`Entry::Folder`].
    pub(super) fn entry(&self, relative: &str, path: &Path, kind: fs::FileType, known: bool) -> Entry {
        let generated = match self {
            Self::Cargo(target) => return target.entry(relative, path, kind, known),
            Self::Npm(npm) => return npm.entry(relative, path, kind, known),
            Self::Tauri => {
                kind.is_file()
                    && matches!(
                        relative,
                        "schemas/acl-manifests.json"
                            | "schemas/capabilities.json"
                            | "schemas/desktop-schema.json"
                            | "schemas/macOS-schema.json"
                            | "schemas/windows-schema.json"
                            | "schemas/linux-schema.json"
                    )
                    && json(path).is_some_and(|v| v.is_object())
            }
            Self::Unknown => false,
        };
        if generated { Entry::Generated } else { Entry::Unknown }
    }
}

pub(super) fn text(path: &Path, limit: u64) -> Option<String> {
    let meta = fs::symlink_metadata(path).ok()?;
    (meta.is_file() && !reparse_point(&meta) && meta.len() <= limit).then(|| fs::read_to_string(path).ok())?
}

pub(super) fn small_text(path: &Path) -> Option<String> {
    text(path, 65536)
}

/// A `node_modules` npm filled. npm keeps no list of a package's files, but writes its lock last, after it unpacked the packages and ran
/// their scripts (npm itself trusts the lock only while no package folder is newer). So what changed in a package since is not npm's
/// (MC-634); an edit in the same instant as the install may pass.
pub(super) struct Npm<'a> {
    root: &'a Path,
    /// The project folder whose lock it is, and where in the lock this folder's packages are: `node_modules/`, or for what npm put in a
    /// workspace member's own folder `packages/one/node_modules/`.
    project: PathBuf,
    base: String,
    lock: Value,
    written: SystemTime,
    /// The packages that are the ones the lock names, by their place in this folder, each with the time npm last wrote in it.
    packages: HashMap<String, SystemTime>,
    vite: HashSet<String>,
}

impl<'a> Npm<'a> {
    fn at(root: &'a Path, dir: &Path) -> Option<Self> {
        let home = dir.parent().filter(|_| dir.ends_with("node_modules"))?;
        let project =
            home.ancestors().take_while(|at| at.starts_with(root)).find(|at| plain(&at.join("node_modules/.package-lock.json")))?;
        let modules = project.join("node_modules");
        let lock = npm_lock(project, &modules)?;
        let member = slashed(home.strip_prefix(project).ok()?)?;
        if !member.is_empty() && (!lock["packages"][&member].is_object() || reparse_point(&fs::symlink_metadata(&modules).ok()?)) {
            return None;
        }
        let base = if member.is_empty() { "node_modules/".to_owned() } else { format!("{member}/node_modules/") };
        let stamp = fs::symlink_metadata(modules.join(".package-lock.json")).ok()?;
        let written = stamp.modified().ok()?;
        // A later install writes over the same file, and would make an edit from before it look like npm's. The file's birth still tells the
        // first install, and no later one writes in a package from then: another version is unpacked into a new folder.
        let first = stamp.created().ok().filter(|first| *first < written);
        let mut npm = Self { root, project: project.to_owned(), base, lock, written, packages: HashMap::new(), vite: HashSet::new() };
        npm.vite = vite_files(dir).unwrap_or_default();
        for (key, package) in npm.lock["packages"].as_object()? {
            let Some(place) = key.strip_prefix(&npm.base) else { continue };
            let path = dir.join(place);
            let Some(meta) = npm.package(place, package, &path) else { continue };
            let since = first.filter(|first| meta.created().is_ok_and(|made| made <= *first)).unwrap_or(written);
            npm.packages.insert(place.to_owned(), since);
        }
        Some(npm)
    }

    /// The folder at `path`, when it holds the package and version the lock has there. An alias's folder has another name than its package,
    /// which the lock then gives.
    fn package(&self, place: &str, package: &Value, path: &Path) -> Option<fs::Metadata> {
        let folder = place.rsplit_once("node_modules/").map_or(place, |(_, name)| name);
        let (name, version) = (package["name"].as_str().unwrap_or(folder), package["version"].as_str().filter(|v| !v.is_empty())?);
        let meta = fs::symlink_metadata(path).ok().filter(|meta| meta.is_dir() && !reparse_point(meta))?;
        let manifest = json(&path.join("package.json"))?;
        let scope = path.parent().filter(|_| folder.starts_with('@'));
        (manifest["name"] == name && manifest["version"] == version && !brought(path, self.written))
            .then_some(meta)
            .filter(|_| scope.is_none_or(|scope| !brought(scope, self.written)))
    }

    fn entry(&self, relative: &str, path: &Path, kind: fs::FileType, known: bool) -> Entry {
        let listed = &self.lock["packages"][format!("{}{relative}", self.base)];
        if kind.is_dir() && listed.is_object() {
            return if self.packages.contains_key(relative) { Entry::Folder } else { Entry::Unknown };
        }
        if kind.is_symlink() && self.member(listed, path)
            || kind.is_file() && self.tool_file(relative)
            || self.command(relative, path, kind)
        {
            return Entry::Generated;
        }
        // The package it is in. Packages a bundle brought along without the lock naming them count as part of the one they came with.
        let package = relative.rmatch_indices('/').find_map(|(end, _)| self.packages.get(&relative[..end]));
        let Some(since) = package.filter(|_| known) else { return Entry::Unknown };
        if !kind.is_dir() {
            let same = fs::symlink_metadata(path).ok().and_then(|meta| changed(&meta)).is_some_and(|at| at <= *since);
            return if same { Entry::Generated } else { Entry::Unknown };
        }
        // A later install does change the folders that hold packages.
        let mut above = relative.rsplit('/');
        let holds = above.next() == Some("node_modules") || above.next() == Some("node_modules");
        if brought(path, if holds { self.written } else { *since }) { Entry::Unknown } else { Entry::Folder }
    }

    /// npm links a workspace member, or a folder the project depends on, and has nothing of its own there. The link goes when it leads to
    /// the folder the lock names, in this worktree.
    fn member(&self, listed: &Value, path: &Path) -> bool {
        let same = |place: PathBuf| Some(fs::canonicalize(path).ok()? == fs::canonicalize(place).ok()?);
        self.linked(listed).filter(|place| place.is_dir()).and_then(same).unwrap_or(false)
    }

    /// The place in this worktree a link of the lock names, reached through real folders only and no link itself.
    fn linked(&self, listed: &Value) -> Option<PathBuf> {
        let resolved = listed["resolved"].as_str().filter(|_| listed["link"] == true)?;
        let mut place = PathBuf::new();
        for part in self.project.strip_prefix(self.root).ok()?.join(resolved).components() {
            match part {
                Component::Normal(part) => place.push(part),
                Component::ParentDir if place.pop() => {}
                Component::CurDir => {}
                _ => return None,
            }
        }
        let place = super::checked_path(self.root, &slashed(&place)?)?;
        fs::symlink_metadata(&place).is_ok_and(|meta| !reparse_point(&meta)).then_some(place)
    }

    /// A command's link, in this folder's `.bin` or that of a package's own `node_modules`, goes when it leads to the file the lock has for
    /// the command. So do the files npm writes instead on Windows (`x`, `x.cmd` and `x.ps1`), as long as npm was the last to write them.
    fn command(&self, relative: &str, path: &Path, kind: fs::FileType) -> bool {
        let Some((modules, command)) = relative.rsplit_once(".bin/") else { return false };
        if !modules.is_empty() && !modules.ends_with("/node_modules/") {
            return false;
        }
        let (command, started) = if kind.is_symlink() {
            (command, fs::read_link(path).ok().and_then(|link| Some(link.to_str()?.strip_prefix("../")?.to_owned())))
        } else if kind.is_file() && !changed_since(path, self.written) {
            let text = small_text(path).unwrap_or_default().replace('\\', "/");
            let started = text.split_once("/../").and_then(|(_, rest)| rest.split_once('"'));
            (command.trim_end_matches(".cmd").trim_end_matches(".ps1"), started.map(|(target, _)| target.to_owned()))
        } else {
            return false;
        };
        started.is_some_and(|target| {
            if command.is_empty() || command.contains('/') || target.split('/').any(|p| matches!(p, "" | "." | "..")) {
                return false;
            }
            // Scoped commands point into @scope/package, not just @scope.
            let Some((first, rest)) = target.split_once('/') else { return false };
            let (package, file) = if first.starts_with('@') {
                let Some((name, file)) = rest.split_once('/') else { return false };
                (format!("{first}/{name}"), file)
            } else {
                (first.to_owned(), rest)
            };
            let Some(folder) = path.parent().and_then(Path::parent) else { return false };
            let packages = &self.lock["packages"];
            let listed = &packages[format!("{}{modules}{package}", self.base)];
            // A member's commands are with the folder its link leads to.
            let (listed, place) = match self.linked(listed) {
                Some(member) => (&packages[listed["resolved"].as_str().unwrap_or_default()], super::checked_path(&member, file)),
                None => (listed, super::checked_path(folder, &target)),
            };
            listed["bin"][command] == file && place.is_some_and(|p| plain(&p))
        })
    }

    fn tool_file(&self, relative: &str) -> bool {
        matches!(
            relative,
            ".package-lock.json" | ".vite/vitest/CACHEDIR.TAG" | ".vitest-cache/CACHEDIR.TAG" | ".vitest-cache/_metadata.json"
        ) || relative.strip_prefix(".vite/deps/").is_some_and(|file| self.vite.contains(file))
            || relative.strip_prefix(".vitest-cache/").is_some_and(|s| hex(s, 40))
            || relative.strip_prefix(".vitest-cache/_manifest-web-").and_then(|s| s.strip_suffix(".json")).is_some_and(|s| hex(s, 8))
            || relative.strip_prefix(".vite/vitest/").and_then(|s| s.strip_suffix("/results.json")).is_some_and(|s| hex(s, 40))
    }
}

/// `path` with `/` between its parts, as in a lock.
fn slashed(path: &Path) -> Option<String> {
    Some(path.components().map(|part| part.as_os_str().to_str()).collect::<Option<Vec<_>>>()?.join("/"))
}

/// When what is at a path last changed. On Unix that is also the ctime, which a move, a `cp -p` or a time set back does not hide;
/// elsewhere a copy keeps its original's mtime, but not its birth.
fn changed(meta: &fs::Metadata) -> Option<SystemTime> {
    #[cfg(unix)]
    let other = {
        use std::os::unix::fs::MetadataExt as _;
        SystemTime::UNIX_EPOCH + std::time::Duration::new(meta.ctime().try_into().ok()?, meta.ctime_nsec().try_into().ok()?)
    };
    #[cfg(not(unix))]
    let other = meta.created().ok()?;
    Some(meta.modified().ok()?.max(other))
}

fn changed_since(path: &Path, since: SystemTime) -> bool {
    fs::symlink_metadata(path).ok().and_then(|meta| changed(&meta)).is_none_or(|at| at > since)
}

/// Whether the folder at `path` was put there after `since`, or something was put in it that does not say so: what is moved keeps the
/// times of all that is in it.
fn brought(path: &Path, since: SystemTime) -> bool {
    let entries_changed = |path: &Path| fs::symlink_metadata(path).and_then(|meta| meta.modified()).is_ok_and(|at| at > since);
    if !changed_since(path, since) {
        return false;
    }
    if cfg!(unix) {
        // What is moved has a new ctime itself. With no change to its entries the folder was; with one it may have been too, unless the
        // folder above had none: then it only lost something, and what came to it is listed by its own name.
        if !entries_changed(path) {
            return true;
        }
        if !path.parent().is_some_and(entries_changed) {
            return false;
        }
    }
    !has_changed_file(path, since)
}

/// Whether a file that says itself that it is newer than `since` explains why the folder at `path` changed.
fn has_changed_file(path: &Path, since: SystemTime) -> bool {
    fs::read_dir(path).is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            let path = entry.path();
            changed_since(&path, since) && (!entry.file_type().is_ok_and(|kind| kind.is_dir()) || has_changed_file(&path, since))
        })
    })
}
