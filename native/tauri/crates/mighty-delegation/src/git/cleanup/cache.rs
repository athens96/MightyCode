//! Exceptions for generated content inside a Git-ignored directory. Unknown siblings still go on the list.
use std::fs;
use std::path::Path;

use serde_json::Value;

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

pub(super) fn go_module(name: &str) -> bool {
    let Some((module, version)) = name.strip_prefix(".go/pkg/mod/").and_then(|p| p.split_once('@')) else { return false };
    !module.is_empty() && !module.ends_with('/') && !module.starts_with("cache/") && release(version, true)
}

pub(super) fn go_download(name: &str) -> bool {
    let Some((module, file)) = name.strip_prefix(".go/pkg/mod/cache/download/").and_then(|p| p.split_once("/@v/")) else { return false };
    !module.is_empty()
        && !module.contains('@')
        && file
            .rsplit_once('.')
            .is_some_and(|(version, ext)| matches!(ext, "zip" | "ziphash" | "info" | "mod" | "lock") && release(version, false))
}

pub(super) enum Cache<'a> {
    Cargo(&'a Path),
    Npm(Value),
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
                return Self::Cargo(root);
            }
        } else if dir.ends_with("node_modules")
            && let Some(manifest) = json(&project.join("package.json")).or_else(|| json(&project.join("package-lock.json")))
            && let Some(lock) = json(&dir.join(".package-lock.json"))
            && manifest["name"].is_string()
            && manifest["name"] == lock["name"]
            && lock["lockfileVersion"] == 3
            && lock["packages"].is_object()
        {
            return Self::Npm(lock);
        } else if dir.ends_with("src-tauri/gen") && plain(&project.join("tauri.conf.json")) {
            return Self::Tauri;
        }
        Self::Unknown
    }

    pub(super) fn generated(&self, relative: &str, path: &Path, kind: fs::FileType) -> bool {
        match self {
            Self::Cargo(root) => cargo(root, relative, path, kind),
            Self::Npm(lock) => npm(lock, relative, path, kind),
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

fn cargo(root: &Path, relative: &str, path: &Path, kind: fs::FileType) -> bool {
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
    use std::io::Read as _;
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
            let Ok(target) = link.strip_prefix("..") else { return false };
            let Some(target) = target.to_str() else { return false };
            // Scoped packages have two path components, e.g. @expo/cli.
            let Some(end) = target.match_indices('/').nth(usize::from(target.starts_with('@'))) else { return false };
            let package = &target[..end.0];
            let file = &target[end.0 + 1..];
            !target.split('/').any(|part| part == "..") && lock["packages"][format!("node_modules/{package}")]["bin"][command] == file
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
