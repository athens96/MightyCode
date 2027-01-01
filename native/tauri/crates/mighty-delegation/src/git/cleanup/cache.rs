//! Exceptions for generated content inside a Git-ignored directory. Unknown siblings still go on the list.
use std::collections::HashSet;
use std::fs;
use std::io::Read as _;
use std::path::Path;

use base64::Engine as _;
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::reparse_point;

fn plain(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && !reparse_point(&m))
}

fn json(path: &Path) -> Option<Value> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || reparse_point(&meta) || meta.len() > 8 << 20 {
        return None;
    }
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

fn hex(value: &str, size: usize) -> bool {
    value.len() == size && value.bytes().all(|c| c.is_ascii_hexdigit())
}

// Accept the short module version used by local caches and canonical numeric releases.
// A suffix such as "-notes" is ambiguous even on a read-only directory.
fn release(version: &str, short: bool) -> bool {
    let Some(numbers) = version.strip_prefix('v') else { return false };
    let mut parts = numbers.split('.');
    let count = parts.clone().count();
    (count == 3 || short && count == 1)
        && parts.all(|n| !n.is_empty() && (n == "0" || !n.starts_with('0')) && n.bytes().all(|b| b.is_ascii_digit()))
}

#[derive(PartialEq)]
pub(super) enum Go {
    Local,
    Verified,
}

pub(super) fn go_module(root: &Path, name: &str, path: &Path) -> Option<Go> {
    let unit = name.strip_prefix(".go/pkg/mod/")?;
    let (module, version) = unit.split_once('@')?;
    if module.is_empty() || module.ends_with('/') || module.starts_with("cache/") || !release(version, true) {
        return None;
    }
    if !version.contains('.') {
        return Some(Go::Local);
    }
    let stamp = super::checked_path(root, &format!(".go/pkg/mod/cache/download/{module}/@v/{version}.ziphash"))?;
    let expected = small_text(&stamp)?;
    let hash = expected.strip_prefix("h1:")?;
    if hash.len() != 44 || unit.contains(char::is_control) {
        return None;
    }
    (go_hash(path, unit, module)? == hash).then_some(Go::Verified)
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

pub(super) fn local_go_entry(path: &Path, kind: fs::FileType) -> bool {
    if kind.is_symlink() {
        return fs::symlink_metadata(path).is_ok_and(|m| super::is_directory_link(path, &m));
    }
    if !kind.is_file() || !plain(path) || !path.extension().is_some_and(|ext| ext == "go") {
        return false;
    }
    let mut prefix = Vec::new();
    if fs::File::open(path).and_then(|f| f.take(8192).read_to_end(&mut prefix)).is_err() {
        return false;
    }
    let Ok(text) = std::str::from_utf8(&prefix) else { return false };
    let mut lines = text.lines().map(str::trim).filter(|s| !s.is_empty() && !s.starts_with("//"));
    let Some(line) = lines.next() else { return false };
    let mut words = line.split_whitespace();
    words.next() == Some("package")
        && words.next().is_some_and(|id| {
            id.starts_with(|c: char| c.is_ascii_alphabetic()) && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
        })
        && words.next().is_none()
        && !text.contains('\0')
        && lines.next().is_none_or(|s| matches!(s.split_whitespace().next(), Some("import" | "const" | "type" | "var" | "func")))
}

pub(super) fn go_download(name: &str) -> bool {
    let Some((module, file)) = name.strip_prefix(".go/pkg/mod/cache/download/").and_then(|p| p.split_once("/@v/")) else { return false };
    !module.is_empty()
        && !module.contains('@')
        && file
            .rsplit_once('.')
            .is_some_and(|(version, ext)| matches!(ext, "zip" | "ziphash" | "info" | "mod" | "lock") && release(version, false))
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
            if json(&manifest)?["name"] != lock["name"] {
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

pub(super) enum Cache<'a> {
    Cargo(&'a Path, Option<String>),
    Npm { lock: Value, vite: HashSet<String> },
    Tauri,
    Unknown,
}

impl<'a> Cache<'a> {
    pub(super) fn at(root: &'a Path, dir: &Path) -> Self {
        let Some(project) = dir.parent() else { return Self::Unknown };
        if dir.ends_with("target") && plain(&project.join("Cargo.toml")) {
            let tag = dir.join("CACHEDIR.TAG");
            if plain(&tag)
                && fs::metadata(&tag).is_ok_and(|m| m.len() < 1024)
                && fs::read_to_string(tag).is_ok_and(|s| {
                    s.starts_with("Signature: 8a477f597d28d172789f06886806bc55\n# This file is a cache directory tag created by cargo.\n")
                })
            {
                let package = small_text(&project.join("Cargo.toml"))
                    .and_then(|text| text.parse::<toml::Table>().ok())
                    .and_then(|manifest| Some(manifest.get("package")?.get("name")?.as_str()?.to_owned()));
                return Self::Cargo(root, package);
            }
        } else if dir.ends_with("node_modules")
            && let Some(lock) = npm_lock(project, dir)
        {
            return Self::Npm { lock, vite: vite_files(dir).unwrap_or_default() };
        } else if dir.ends_with("src-tauri/gen") && plain(&project.join("tauri.conf.json")) {
            return Self::Tauri;
        }
        Self::Unknown
    }

    pub(super) fn generated(&self, relative: &str, path: &Path, kind: fs::FileType) -> bool {
        match self {
            Self::Cargo(root, package) => cargo(root, relative, path, kind, package.as_deref()),
            Self::Npm { lock, vite } => {
                kind.is_file() && relative.strip_prefix(".vite/deps/").is_some_and(|file| vite.contains(file))
                    || npm(lock, relative, path, kind)
            }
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
        }
    }
}

fn small_text(path: &Path) -> Option<String> {
    let meta = fs::symlink_metadata(path).ok()?;
    (meta.is_file() && !reparse_point(&meta) && meta.len() <= 65536).then(|| fs::read_to_string(path).ok())?
}

fn header(path: &Path, magic: &[u8]) -> bool {
    let mut bytes = [0; 16];
    plain(path) && fs::File::open(path).and_then(|mut f| f.read_exact(&mut bytes)).is_ok() && bytes.starts_with(magic)
}

fn base36(value: &str, width: usize) -> bool {
    value.len() == width && value.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

// rustc names completed sessions after their lock and a content hash. Inspect each leaf independently.
fn incremental(relative: &str, path: &Path, crate_name: &str) -> bool {
    let Some((unit, rest)) = relative.split_once('/') else { return false };
    if !unit.rsplit_once('-').is_some_and(|(name, hash)| name == crate_name && base36(hash, 13)) {
        return false;
    }
    let session =
        |name: &str| name.strip_prefix("s-").and_then(|s| s.split_once('-')).is_some_and(|(time, id)| base36(time, 10) && base36(id, 7));
    let lock = |p: &Path| fs::symlink_metadata(p).is_ok_and(|m| m.is_file() && !reparse_point(&m) && m.len() == 0);
    if let Some(stem) = rest.strip_suffix(".lock") {
        return session(stem) && lock(path);
    }
    let Some((dir, file)) = rest.split_once('/') else { return false };
    let Some((stem, hash)) = dir.rsplit_once('-') else { return false };
    if !session(stem) || !base36(hash, 25) || file.contains('/') {
        return false;
    }
    let Some(parent) = path.parent() else { return false };
    if !lock(&parent.with_file_name(format!("{stem}.lock"))) || !header(&parent.join("dep-graph.bin"), b"RSIC\0\0") {
        return false;
    }
    match file {
        "dep-graph.bin" | "query-cache.bin" | "work-products.bin" => header(path, b"RSIC\0\0"),
        "metadata.rmeta" => header(path, b"rust\0\0\0"),
        _ => {
            file.strip_suffix(".o").is_some_and(|id| base36(id, 25))
                && (header(path, b"\x7fELF") || header(path, &[0xcf, 0xfa, 0xed, 0xfe]))
        }
    }
}

// Accept one Cargo rule. Protect escaped spaces while splitting the prerequisite list.
fn library_sources(output: &Path, deps: &str) -> bool {
    let Some(project) = output.ancestors().nth(3) else { return false };
    let Some(rule) = deps.strip_suffix('\n').filter(|s| !s.contains(char::is_control)) else { return false };
    let Some(output) = output.to_str() else { return false };
    let Some(sources) = rule.strip_prefix(&format!("{}: ", output.replace(' ', "\\ "))) else { return false };
    let mut has_lib = false;
    for entry in sources.replace("\\ ", "\t").split(' ') {
        let source = entry.replace('\t', " ");
        let Ok(relative) = Path::new(&source).strip_prefix(project) else { return false };
        if !relative.starts_with("src")
            || !source.ends_with(".rs")
            || !relative.to_str().and_then(|s| super::checked_path(project, s)).is_some_and(|p| plain(&p))
        {
            return false;
        }
        has_lib |= relative == Path::new("src/lib.rs");
    }
    has_lib
}

fn cargo_library(path: &Path) -> bool {
    let lib = path.with_extension("rlib");
    let Some(deps) = small_text(&path.with_extension("d")) else { return false };
    if !plain(&lib) {
        return false;
    }
    let Some(output) = fs::canonicalize(&lib).ok() else { return false };
    let mut archive = Vec::new();
    library_sources(&output, &deps)
        && fs::File::open(lib).and_then(|f| f.take(65536).read_to_end(&mut archive)).is_ok()
        && archive.starts_with(b"!<arch>\n")
        && archive.windows(9).any(|w| w == b"lib.rmeta")
}

fn cargo(root: &Path, relative: &str, path: &Path, kind: fs::FileType, package: Option<&str>) -> bool {
    if matches!(relative, "CACHEDIR.TAG" | ".rustc_info.json" | "nextest/default/junit.xml") {
        return kind.is_file();
    }
    let Some((profile, artifact)) = relative.split_once('/') else { return false };
    if !matches!(profile, "debug" | "release") {
        return false;
    }
    // Cargo's per-crate build units have a hash, a fingerprint and a private output tree.
    if kind.is_dir() {
        return artifact.strip_prefix("build/").and_then(|s| s.split_once('/')).is_some_and(|(_, hash)| {
            hex(hash, 16) && fs::symlink_metadata(path.join("fingerprint")).is_ok_and(|m| m.is_dir() && !reparse_point(&m))
        });
    }
    if !kind.is_file() {
        return false;
    }
    if let Some(package) = package.filter(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))) {
        if let Some(unit) = artifact.strip_prefix(".fingerprint/").and_then(|s| s.strip_suffix("/invoked.timestamp")) {
            return unit.rsplit_once('-').is_some_and(|(name, hash)| name == package && hex(hash, 16))
                && small_text(path)
                    .is_some_and(|s| s.strip_suffix('\n').unwrap_or(&s) == "This file has an mtime of when this was started.");
        }
        let crate_name = package.replace('-', "_");
        if let Some(rest) = artifact.strip_prefix("incremental/") {
            return incremental(rest, path, &crate_name);
        }
        if artifact == format!("lib{crate_name}.rlib") || artifact == format!("lib{crate_name}.d") {
            return cargo_library(path);
        }
    }
    if let Some(dep) = artifact.strip_prefix("deps/") {
        return !dep.contains('/')
            && dep.rsplit_once('-').is_some_and(|(_, suffix)| {
                let (hash, ext) = suffix.split_once('.').unwrap_or((suffix, ""));
                (hex(hash, 8) || hex(hash, 16)) && matches!(ext, "" | "rlib" | "rmeta" | "d" | "so" | "dylib" | "dll" | "exe")
            });
    }
    if matches!(artifact, ".cargo-artifact-lock" | ".cargo-build-lock" | ".cargo-lock") {
        return true;
    }
    // Tauri copies bundled resources into the profile. Only identical copies are expendable.
    if artifact.starts_with("pets/") {
        let Some(source) = super::checked_path(root, &format!("assets/{artifact}")) else { return false };
        return plain(&source)
            && fs::metadata(&source).is_ok_and(|m| m.len() <= 8 << 20 && fs::metadata(path).is_ok_and(|p| p.len() == m.len()))
            && fs::read(source).is_ok_and(|bytes| fs::read(path).is_ok_and(|copy| copy == bytes));
    }
    let binary = artifact.strip_prefix("examples/").unwrap_or(artifact);
    if binary.ends_with(".d") && !binary.contains('/') {
        return plain(&path.with_extension(""));
    }
    // Only native executables in Cargo's output slots, never arbitrary files in the profile.
    let mut magic = [0; 4];
    !binary.contains('/')
        && !binary.trim_end_matches(".exe").contains('.')
        && fs::File::open(path).and_then(|mut f| f.read_exact(&mut magic)).is_ok()
        && (magic == *b"\x7fELF" || magic == [0xcf, 0xfa, 0xed, 0xfe] || magic.starts_with(b"MZ"))
}

fn npm(lock: &Value, relative: &str, path: &Path, kind: fs::FileType) -> bool {
    if kind.is_dir() {
        let packages = &lock["packages"];
        let Some(version) = packages.get(format!("node_modules/{relative}")).and_then(|p| p["version"].as_str()) else { return false };
        return !version.is_empty()
            && json(&path.join("package.json")).is_some_and(|pkg| pkg["name"] == relative && pkg["version"] == version);
    }
    if kind.is_symlink()
        && let Some(command) = relative.strip_prefix(".bin/")
    {
        return fs::read_link(path).is_ok_and(|link| {
            let Some(target) = link.to_str().and_then(|s| s.strip_prefix("../")) else { return false };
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
            let Some(modules) = path.parent().and_then(Path::parent) else { return false };
            lock["packages"][format!("node_modules/{package}")]["bin"][command] == file
                && super::checked_path(modules, target).is_some_and(|p| plain(&p))
        });
    }
    kind.is_file()
        && (matches!(
            relative,
            ".package-lock.json" | ".vite/vitest/CACHEDIR.TAG" | ".vitest-cache/CACHEDIR.TAG" | ".vitest-cache/_metadata.json"
        ) || relative.strip_prefix(".vitest-cache/").is_some_and(|s| hex(s, 40))
            || relative.strip_prefix(".vitest-cache/_manifest-web-").and_then(|s| s.strip_suffix(".json")).is_some_and(|s| hex(s, 8))
            || relative.strip_prefix(".vite/vitest/").and_then(|s| s.strip_suffix("/results.json")).is_some_and(|s| hex(s, 40)))
}

#[test]
fn cargo_library_dependencies_stay_in_the_project() {
    let tmp = tempfile::tempdir().unwrap();
    let project = tmp.path().join("book example");
    fs::create_dir_all(project.join("src")).unwrap();
    for file in ["src/lib.rs", "src/prices.rs", "src/notes.txt", "other.rs"] {
        fs::write(project.join(file), "").unwrap();
    }
    let output = project.join("target/debug/libbook_example.rlib");
    let root = project.to_str().unwrap().replace(' ', "\\ ");
    let rule = format!("{}: {root}/src/lib.rs", output.to_str().unwrap().replace(' ', "\\ "));
    assert!(!library_sources(&output.with_file_name("libother.rlib"), &format!("{rule}\n")));
    assert!(library_sources(&output, &format!("{rule} {root}/src/prices.rs\n")));
    for bad in ["src/../other.rs", "src/notes.txt", "src/missing.rs", "other.rs"] {
        assert!(!library_sources(&output, &format!("{rule} {root}/{bad}\n")));
    }
    assert!(!library_sources(&output, &format!("{rule} /other/src/lib.rs\n")));
    assert!(!library_sources(&output, &format!("{rule} savings notes\n")));
}
