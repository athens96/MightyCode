//! What Cargo and rustc wrote in a `target` folder, told by what they leave with it rather than by a list of the workspace's members
//! (MC-629). Cargo 1.100 keeps a unit in `build/<package>/<hash>/`; before it, in `.fingerprint/`, `deps/` and `build/<package>-<hash>/`.
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{ErrorKind, Read as _, Seek as _, SeekFrom};
use std::path::{Component, Path, PathBuf};

use serde_json::Value;

use super::cache::{Entry, hex, json, plain, small_text, text};
use super::reparse_point;

pub(super) struct Target<'a> {
    root: &'a Path,
    /// The crates an incremental folder may be of: the package's own and every one Cargo has a fingerprint of here (libraries, binaries,
    /// integration tests, examples, build scripts).
    crates: HashSet<String>,
    seen: RefCell<Seen>,
}

/// MC-635: what many files of one walk ask for, each looked up the first time only, so that the walk's work grows with the files and
/// not with their square.
#[derive(Default)]
struct Seen {
    /// The programs and libraries in the folder last asked for, by their name with every `-` as `_`.
    programs: Option<(PathBuf, HashMap<String, Vec<PathBuf>>)>,
    dep_infos: HashMap<PathBuf, Option<DepInfo>>,
    /// Whether the worktree has a place, and no link there.
    places: HashMap<PathBuf, bool>,
}

/// Cargo's dep-info for an output beside it.
#[derive(Clone)]
struct DepInfo {
    output: PathBuf,
    /// The output is a program, and no library.
    program: bool,
    /// A library that can be built again: every source is still in the worktree, one of them in Rust.
    own: bool,
}

impl<'a> Target<'a> {
    /// The `target` folder `dir` in the worktree `root`, when Cargo's own tag is in it. Cargo tags only a folder it makes itself: one
    /// with no tag, which another program made first (nextest, for its report: MC-635), is Cargo's when its notes on rustc are in it
    /// and a profile with its lock file and a unit's fingerprint.
    pub(super) fn at(root: &'a Path, dir: &Path) -> Option<Self> {
        let manifest = dir.parent()?.join("Cargo.toml");
        if !dir.ends_with("target") || !plain(&manifest) {
            return None;
        }
        let tag = "Signature: 8a477f597d28d172789f06886806bc55\n# This file is a cache directory tag created by cargo.\n";
        let place = dir.join("CACHEDIR.TAG");
        let mut made = match fs::symlink_metadata(&place) {
            Err(error) if error.kind() == ErrorKind::NotFound && rustc_info(&dir.join(".rustc_info.json")) => false,
            _ if text(&place, 1023)?.starts_with(tag) => true,
            _ => return None,
        };
        let mut crates = HashSet::new();
        let package = small_text(&manifest).and_then(|text| text.parse::<toml::Table>().ok());
        if let Some(name) = package.as_ref().and_then(|manifest| manifest.get("package")?.get("name")?.as_str()) {
            crates.insert(name.replace('-', "_"));
        }
        for profile in ["debug", "release"].map(|name| dir.join(name)).iter().filter(|profile| folder(profile)) {
            let units = folders(&profile.join("build")).flat_map(|package| folders(&package)).map(|unit| unit.join("fingerprint"));
            let locked = empty(&profile.join(".cargo-lock"));
            for unit in units.chain(folders(&profile.join(".fingerprint"))) {
                let stems = fingerprints(&unit);
                made |= locked && !stems.is_empty();
                crates.extend(stems.iter().filter_map(|stem| unit_target(stem)).map(|name| name.replace('-', "_")));
            }
        }
        made.then(|| Self { root, crates, seen: RefCell::default() })
    }

    /// `known`: the folder it is in was an [`Entry::Folder`].
    pub(super) fn entry(&self, relative: &str, path: &Path, kind: fs::FileType, known: bool) -> Entry {
        let is = |generated: bool| if generated { Entry::Generated } else { Entry::Unknown };
        if matches!(relative, "CACHEDIR.TAG" | ".rustc_info.json" | "nextest/default/junit.xml") {
            return is(kind.is_file());
        }
        let Some((profile, artifact)) = relative.split_once('/') else { return Entry::Unknown };
        if !matches!(profile, "debug" | "release") || !kind.is_dir() && !kind.is_file() {
            return Entry::Unknown;
        }
        let parts: Vec<&str> = artifact.split('/').collect();
        if kind.is_dir() {
            return match parts[..] {
                // Cargo's per-crate build units have a hash, a fingerprint and private output trees. Only those trees go unseen.
                ["build", _, hash] if hex(hash, 16) && folder(&path.join("fingerprint")) => Entry::Folder,
                ["build", _, _, "fingerprint" | "out" | "run"] if known => Entry::Generated,
                ["build", name] if script_unit(path, name) => Entry::Folder,
                ["build", unit, "out"] if known && hashed(unit) => Entry::Generated,
                ["build", _] if folders(path).any(|unit| folder(&unit.join("fingerprint"))) => Entry::Folder,
                [".fingerprint", name] if hashed(name) && (started(path) || !fingerprints(path).is_empty()) => Entry::Folder,
                ["incremental", name] if self.incremental(name) => Entry::Folder,
                ["incremental", _, name] if known && session_folder(path, name) => Entry::Folder,
                _ => Entry::Unknown,
            };
        }
        is(match parts[..] {
            ["build", unit, name] => known && hashed(unit) && script_file(path, name),
            [".fingerprint", _, name] => known && fingerprint_file(path, name),
            ["incremental", _, name] => known && name.strip_suffix(".lock").is_some_and(session) && empty(path),
            ["incremental", _, _, name] => known && session_file(path, name),
            ["deps", name] => dependency(path, name),
            [".cargo-artifact-lock" | ".cargo-build-lock" | ".cargo-lock"] => true,
            // Tauri copies bundled resources into the profile. Only identical copies are expendable.
            ["pets", ..] => {
                let Some(source) = super::checked_path(self.root, &format!("assets/{artifact}")) else { return Entry::Unknown };
                plain(&source)
                    && fs::metadata(&source).is_ok_and(|m| m.len() <= 8 << 20 && fs::metadata(path).is_ok_and(|p| p.len() == m.len()))
                    && fs::read(source).is_ok_and(|bytes| fs::read(path).is_ok_and(|copy| copy == bytes))
            }
            ["examples", name] => dependency(path, name) || self.output(path, name),
            [name] => self.output(path, name),
            _ => false,
        })
    }

    fn incremental(&self, unit: &str) -> bool {
        unit.rsplit_once('-').is_some_and(|(name, hash)| self.crates.contains(name) && base36(hash, 13))
    }

    /// An artifact Cargo put out of its build units for the person: an executable by its header, a library also by the dep-info beside
    /// it, and that dep-info.
    fn output(&self, path: &Path, name: &str) -> bool {
        if let Some(stem) = name.strip_suffix(".d") {
            return self.dep_info(path, stem).is_some_and(|info| if info.program { executable(&info.output) } else { info.own });
        }
        let Some((stem, end)) = artifact(name) else { return false };
        let made = match end {
            "" | ".exe" => return executable(path),
            ".pdb" => return self.debug_info(path, stem),
            ".rlib" => rust_library(path),
            ".a" | ".lib" | ".dll.a" | ".dll.lib" => header(path, b"!<arch>\n"),
            ".dll.exp" => object(path),
            _ => executable(path),
        };
        made && self.dep_info(&path.with_file_name(format!("{stem}.d")), stem).is_some_and(|info| info.own)
    }

    /// A `.pdb` beside what it is of, whose name it has with every `-` as `_`.
    fn debug_info(&self, path: &Path, stem: &str) -> bool {
        let Some(dir) = path.parent().filter(|_| header(path, b"Microsoft C/C++ ")) else { return false };
        let mut seen = self.seen.borrow_mut();
        if seen.programs.as_ref().is_none_or(|(listed, _)| listed != dir) {
            let mut programs: HashMap<String, Vec<PathBuf>> = HashMap::new();
            for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
                if let Some((name, ".exe" | ".dll")) = entry.file_name().to_str().and_then(artifact) {
                    programs.entry(name.replace('-', "_")).or_default().push(entry.path());
                }
            }
            seen.programs = Some((dir.to_owned(), programs));
        }
        let programs = seen.programs.as_ref().and_then(|(_, programs)| programs.get(stem));
        programs.is_some_and(|programs| programs.iter().any(|program| executable(program)))
    }

    fn dep_info(&self, path: &Path, stem: &str) -> Option<DepInfo> {
        if let Some(info) = self.seen.borrow().dep_infos.get(path) {
            return info.clone();
        }
        let info = self.read_dep_info(path, stem);
        self.seen.borrow_mut().dep_infos.insert(path.to_owned(), info.clone());
        info
    }

    /// Cargo's dep-info for an output of that stem beside it, `<output>: <source> ...` on one line with the spaces in a path escaped.
    fn read_dep_info(&self, path: &Path, stem: &str) -> Option<DepInfo> {
        let text = text(path, 4 << 20)?;
        let rule = text.strip_suffix('\n').filter(|rule| !rule.contains(char::is_control))?.replace("\\ ", "\t");
        let (output, sources) = rule.split_once(": ")?;
        let output = PathBuf::from(output.replace('\t', " "));
        let (name, end) = artifact(output.file_name()?.to_str()?)?;
        let beside = path.with_file_name(output.file_name()?);
        // Cargo writes the worktree as it was given to it, which may not be how Git names it.
        let dir = path.parent()?.strip_prefix(self.root).ok()?;
        let root = output.parent()?.ancestors().nth(dir.components().count())?;
        if name != stem
            || !plain(&beside)
            || root.join(dir) != output.parent()?
            || fs::canonicalize(root).ok()? != fs::canonicalize(self.root).ok()?
        {
            return None;
        }
        let program = matches!(end, "" | ".exe");
        // A source named again and again is one source.
        let sources: HashSet<&str> = if program { HashSet::new() } else { sources.split(' ').collect() };
        let own = sources.iter().any(|source| Path::new(source).extension().is_some_and(|end| end == "rs"))
            && sources
                .iter()
                .all(|source| Path::new(&source.replace('\t', " ")).strip_prefix(root).is_ok_and(|relative| self.holds(relative)));
        Some(DepInfo { output: beside, program, own })
    }

    /// Whether the worktree has the file or folder `relative` with no link on the way. `include_str!` leaves `..` in the middle of it.
    fn holds(&self, relative: &Path) -> bool {
        let mut place = self.root.to_owned();
        let mut depth = 0;
        for part in relative.components() {
            match part {
                Component::Normal(name) => {
                    place.push(name);
                    depth += 1;
                    let known = self.seen.borrow().places.get(&place).copied();
                    let there = known.unwrap_or_else(|| {
                        let there = fs::symlink_metadata(&place).is_ok_and(|m| !reparse_point(&m));
                        self.seen.borrow_mut().places.insert(place.clone(), there);
                        there
                    });
                    if !there {
                        return false;
                    }
                }
                Component::ParentDir if depth > 0 => {
                    place.pop();
                    depth -= 1;
                }
                _ => return false,
            }
        }
        depth > 0
    }
}

fn folder(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && !reparse_point(&m))
}

fn folders(dir: &Path) -> impl Iterator<Item = PathBuf> + use<> {
    let entries = folder(dir).then(|| fs::read_dir(dir).ok()).flatten();
    entries.into_iter().flatten().flatten().filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir())).map(|entry| entry.path())
}

/// `<name>-<hash>`, as Cargo names a unit.
fn hashed(name: &str) -> bool {
    name.rsplit_once('-').is_some_and(|(name, hash)| !name.is_empty() && hex(hash, 16))
}

/// The target a fingerprint is of: its name is `[test-|doc-|run-]<kind>-<target>`.
fn unit_target(stem: &str) -> Option<&str> {
    let unit = ["test-", "doc-", "run-"].iter().find_map(|mode| stem.strip_prefix(mode)).unwrap_or(stem);
    let kinds = ["lib-", "bin-", "example-", "integration-test-", "bench-", "build-script-"];
    kinds.iter().find_map(|kind| unit.strip_prefix(kind)).filter(|name| !name.is_empty())
}

/// The names of the fingerprints in `dir`.
fn fingerprints(dir: &Path) -> Vec<String> {
    let entries = folder(dir).then(|| fs::read_dir(dir).ok()).flatten();
    let names = entries.into_iter().flatten().flatten().filter_map(|entry| entry.file_name().into_string().ok());
    names.filter_map(|name| Some(name.strip_suffix(".json")?.to_owned())).filter(|stem| fingerprinted(dir, stem)).collect()
}

/// Cargo writes a unit's hash in `<stem>`, emptied while it builds the unit again, and what the hash is of in `<stem>.json`.
fn fingerprinted(dir: &Path, stem: &str) -> bool {
    unit_target(stem).is_some()
        && text(&dir.join(stem), 16).is_some_and(|hash| hash.is_empty() || hex(&hash, 16))
        && plain(&dir.join(format!("{stem}.json")))
}

/// `.rustc_info.json`, where Cargo keeps what rustc answered to its questions: each answer as it came, its version among them.
fn rustc_info(path: &Path) -> bool {
    let answer = |(question, said): (&String, &Value)| {
        question.parse::<u64>().is_ok()
            && said["success"].is_boolean()
            && ["status", "stdout", "stderr"].iter().all(|name| said[name].is_string())
    };
    let version =
        |said: &Value| said["stdout"].as_str().is_some_and(|text| text.starts_with("rustc ") && text.contains("\nbinary: rustc\n"));
    json(path).is_some_and(|info| {
        info["rustc_fingerprint"].is_u64()
            && info["successes"].is_object()
            && info["outputs"].as_object().is_some_and(|said| said.iter().all(answer) && said.values().any(version))
    })
}

fn started(dir: &Path) -> bool {
    small_text(&dir.join("invoked.timestamp"))
        .is_some_and(|text| text.strip_suffix('\n').unwrap_or(&text) == "This file has an mtime of when this was started.")
}

/// A file of `.fingerprint/<unit>/`.
fn fingerprint_file(path: &Path, name: &str) -> bool {
    let Some(dir) = path.parent() else { return false };
    if name == "invoked.timestamp" {
        return started(dir);
    }
    // The compiler's messages are there without a fingerprint when the unit never compiled.
    if let Some(stem) = name.strip_prefix("output-")
        && unit_target(stem).is_some()
        && header(path, b"{\"$message_type\"")
    {
        return true;
    }
    let of = name.strip_prefix("dep-").or_else(|| name.strip_prefix("output-")).or_else(|| name.strip_suffix(".json"));
    let stem = of.unwrap_or(name);
    fingerprinted(dir, stem) && json(&dir.join(format!("{stem}.json"))).is_some_and(|unit| unit["rustc"].is_u64())
}

/// `build/<package>-<hash>/`, a build script or its run: Cargo has the fingerprint under the same name.
fn script_unit(path: &Path, name: &str) -> bool {
    hashed(name)
        && path
            .ancestors()
            .nth(2)
            .is_some_and(|profile| fingerprints(&profile.join(".fingerprint").join(name)).iter().any(|stem| stem.contains("build-script-")))
}

/// A file of such a unit: the script, under its two names, or what its run said.
fn script_file(path: &Path, name: &str) -> bool {
    matches!(name, "invoked.timestamp" | "output" | "root-output" | "stderr")
        || name.starts_with("build-script-") && executable(path)
        || name.starts_with("build_script_") && dependency(path, name)
}

/// A file in `deps/`, `<crate>-<hash of the unit>.<ending>`. A name without an ending is one a person may give a file too, so that one
/// must be the program it stands for (MC-635).
fn dependency(path: &Path, name: &str) -> bool {
    let (unit, end) = name.split_once('.').unwrap_or((name, ""));
    hashed(unit)
        && match end {
            "" => executable(path),
            "rlib" | "rmeta" | "d" | "so" | "dylib" | "dll" | "exe" | "pdb" | "a" | "lib" | "dll.a" | "dll.lib" | "dll.exp" => true,
            _ => end.strip_suffix(".rcgu.o").is_some_and(|part| codegen_unit(part, unit)),
        }
}

/// rustc's name for a part of the code of `unit`: its hash, which an id of the run may follow, or without incremental builds
/// `<crate>.<hash of the crate>-cgu.<number>`, that hash with no leading zeros (Cargo before 1.100 has them in `deps/`).
fn codegen_unit(part: &str, unit: &str) -> bool {
    match part.split('.').collect::<Vec<_>>()[..] {
        [name, hash, number] if hash.ends_with("-cgu") => {
            let hash = &hash[..hash.len() - 4];
            unit.rsplit_once('-').is_some_and(|(of, _)| of == name)
                && hex(hash, hash.len().clamp(1, 16))
                && !number.is_empty()
                && number.bytes().all(|b| b.is_ascii_digit())
        }
        [id, ..] => base36(id, 25),
        [] => false,
    }
}

fn base36(value: &str, width: usize) -> bool {
    value.len() == width && value.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

fn session(name: &str) -> bool {
    name.strip_prefix("s-").and_then(|s| s.split_once('-')).is_some_and(|(time, id)| base36(time, 10) && base36(id, 7))
}

fn empty(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && !reparse_point(&m) && m.len() == 0)
}

const RUSTC: &[u8] = b"RSIC\0\0";

/// rustc names a finished session after its lock and a content hash, and leaves `-working` on one that was stopped.
fn session_folder(path: &Path, name: &str) -> bool {
    name.rsplit_once('-').is_some_and(|(stem, end)| {
        session(stem)
            && empty(&path.with_file_name(format!("{stem}.lock")))
            && (end == "working" || base36(end, 25) && header(&path.join("dep-graph.bin"), RUSTC))
    })
}

/// Each file of a session is inspected on its own.
fn session_file(path: &Path, name: &str) -> bool {
    match name {
        "dep-graph.bin" | "dep-graph.part.bin" | "query-cache.bin" | "work-products.bin" => header(path, RUSTC),
        "metadata.rmeta" => header(path, b"rust\0\0\0"),
        _ => name.strip_suffix(".o").is_some_and(|id| base36(id, 25)) && object(path),
    }
}

/// An artifact's name without its ending, and the ending.
fn artifact(name: &str) -> Option<(&str, &'static str)> {
    let ends = [".dll.lib", ".dll.exp", ".dll.a", ".rlib", ".dylib", ".so", ".dll", ".exe", ".pdb", ".a", ".lib"];
    let found =
        ends.iter().find_map(|end| Some((name.strip_suffix(end)?, *end))).or_else(|| (!name.contains('.')).then_some((name, "")))?;
    (!found.0.is_empty()).then_some(found)
}

fn start(path: &Path) -> Vec<u8> {
    let mut bytes = Vec::new();
    if plain(path) && fs::File::open(path).and_then(|f| f.take(20).read_to_end(&mut bytes)).is_err() {
        bytes.clear();
    }
    bytes
}

fn header(path: &Path, magic: &[u8]) -> bool {
    start(path).starts_with(magic)
}

const ELF: &[u8] = b"\x7fELF";
const MACH_O: &[u8] = &[0xcf, 0xfa, 0xed, 0xfe];

/// ELF, Mach-O, or COFF, which starts with the machine and has no optional header in an object.
fn object(path: &Path) -> bool {
    let b = start(path);
    let machine = matches!(b[..], [0x64, 0x86 | 0xaa, ..] | [0x4c, 0x01, ..]) && b.get(16..18) == Some(&[0, 0]);
    b.starts_with(ELF) || b.starts_with(MACH_O) || machine || b.starts_with(&[0, 0, 0xff, 0xff])
}

fn executable(path: &Path) -> bool {
    let b = start(path);
    b.starts_with(ELF) || b.starts_with(MACH_O) || b.starts_with(b"MZ")
}

/// An archive with rustc's `lib.rmeta`, which comes after an index of any size.
fn rust_library(path: &Path) -> bool {
    let find = || -> Option<bool> {
        let mut file = fs::File::open(path).ok()?;
        let mut at = 8;
        for _ in 0..8 {
            let mut member = [0; 72];
            file.seek(SeekFrom::Start(at)).ok()?;
            file.read_exact(&mut member).ok()?;
            // A BSD archive has the name after the member's header.
            if member.starts_with(b"lib.rmeta/") || member.starts_with(b"#1/") && member[60..].starts_with(b"lib.rmeta\0") {
                return Some(true);
            }
            let size: u64 = std::str::from_utf8(&member[48..58]).ok()?.trim().parse().ok()?;
            at += 60 + size.next_multiple_of(2);
        }
        None
    };
    header(path, b"!<arch>\n") && find().is_some()
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;
    use crate::git::cleanup::{Limit, ignored_paths, inspect, look_into};

    const TAG: &str = "Signature: 8a477f597d28d172789f06886806bc55\n# This file is a cache directory tag created by cargo.\n";
    const HASH: &str = "0123456789abcdef";
    const SESSION: &str = "s-hpm5fa9uvz-197jrml";
    const DONE: &str = "s-hpm5fa9uvz-197jrml-5efwlyr3v4eccjp57tdhylrfs";
    const OBJECT: &str = "629iqj3aujek2smau4qt32hna.o";
    const INFO: &str = r#"{"rustc_fingerprint":2395103636456030336,"outputs":{"4932843678350050392":{"success":true,"status":"","code":0,"stdout":"rustc 1.100.0 (0ef1bc386 2026-11-09)\nbinary: rustc\nhost: aarch64-apple-darwin\n","stderr":""}},"successes":{}}"#;

    fn put(root: &Path, name: &str, bytes: impl AsRef<[u8]>) {
        let path = root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn left(root: &Path) -> Vec<String> {
        let mut files = Vec::new();
        ignored_paths(root, "target", false, &mut files).unwrap();
        files.sort();
        files
    }

    /// A unit's folder in `incremental/` with one finished session.
    fn compiled(root: &Path, unit: &str) {
        let unit = format!("target/debug/incremental/{unit}");
        put(root, &format!("{unit}/{SESSION}.lock"), "");
        for name in ["dep-graph.bin", "query-cache.bin", "work-products.bin"] {
            put(root, &format!("{unit}/{DONE}/{name}"), b"RSIC\0\0\x1e1.100.0");
        }
        put(root, &format!("{unit}/{DONE}/metadata.rmeta"), b"rust\0\0\0\x0b");
        put(root, &format!("{unit}/{DONE}/{OBJECT}"), [MACH_O, &[0; 28]].concat());
    }

    fn fingerprint(root: &Path, dir: &str, stem: &str) {
        put(root, &format!("{dir}/{stem}"), HASH);
        put(root, &format!("{dir}/{stem}.json"), r#"{"rustc":4106920547260086991,"features":"[]"}"#);
        put(root, &format!("{dir}/dep-{stem}"), b"\x01\0\0\0");
        put(root, &format!("{dir}/output-{stem}"), r#"{"$message_type":"unused_extern"}"#);
        put(root, &format!("{dir}/invoked.timestamp"), "This file has an mtime of when this was started.");
    }

    /// A workspace with no package of its own, whose member `alpha-lib` has the library `renamed`.
    fn workspace() -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        put(root, "Cargo.toml", "[workspace]\nmembers = ['crates/*']\n");
        put(root, "crates/alpha-lib/Cargo.toml", "[package]\nname = 'alpha-lib'\n");
        put(root, "target/CACHEDIR.TAG", TAG);
        tmp
    }

    #[test]
    fn members_are_known_by_the_fingerprints_cargo_left() {
        let tmp = workspace();
        let root = tmp.path();
        for (at, (stem, unit)) in [
            ("lib-renamed", "renamed"),
            ("test-integration-test-it-one", "it_one"),
            ("test-bin-MightyCode", "MightyCode"),
            ("example-show", "show"),
            ("build-script-build-script-build", "build_script_build"),
        ]
        .into_iter()
        .enumerate()
        {
            compiled(root, &format!("{unit}-1gyr4fcx5u1ew"));
            assert!(!left(root).is_empty(), "{unit}: no fingerprint names it yet");
            fingerprint(root, &format!("target/debug/build/alpha-lib/{at}123456789abcdef/fingerprint"), stem);
            assert_eq!(left(root), [""; 0], "{unit}");
        }
        // Cargo empties the hash while it builds the unit again; a build stopped there leaves it so, and the session unfinished.
        put(root, "target/debug/build/alpha-lib/0123456789abcdef/fingerprint/lib-renamed", "");
        let stopped = "target/debug/incremental/renamed-1gyr4fcx5u1ew/s-hpm5fa9uvz-0000000";
        put(root, &format!("{stopped}.lock"), "");
        put(root, &format!("{stopped}-working/dep-graph.part.bin"), b"RSIC\0\0\x1e1.100.0");
        assert_eq!(left(root), [""; 0]);
    }

    #[test]
    fn files_of_a_person_among_the_build_are_kept() {
        let tmp = workspace();
        let root = tmp.path();
        compiled(root, "renamed-1gyr4fcx5u1ew");
        fingerprint(root, "target/debug/build/alpha-lib/0123456789abcdef/fingerprint", "lib-renamed");
        fingerprint(root, "target/debug/.fingerprint/alpha-lib-0123456789abcdef", "lib-renamed");
        assert_eq!(left(root), [""; 0]);
        let unit = "target/debug/incremental/renamed-1gyr4fcx5u1ew";
        let mut kept = [
            "target/debug/.fingerprint/alpha-lib-0123456789abcdef/lib-budget",
            "target/debug/.fingerprint/alpha-lib-0123456789abcdef/output-lib-budget",
            "target/debug/.fingerprint/budget.csv",
            "target/debug/build/alpha-lib/0123456789abcdef/budget.csv",
            "target/debug/build/alpha-lib/budget.csv",
            "target/debug/build/budget.csv",
            "target/debug/examples/notes",
            "target/debug/incremental/budget.csv",
            // Shaped as a unit, but no crate here has the name.
            "target/debug/incremental/budget-1gyr4fcx5u1ew/s-hpm5fa9uvz-197jrml.lock",
            "target/debug/libnotes.a",
            "target/debug/libnotes.rlib",
            "target/debug/notes",
            "target/debug/notes.d",
            "target/debug/notes.dll",
            "target/debug/notes.pdb",
            "target/debug/notes.txt",
            "target/nextest/budget.csv",
            "target/tmp/budget.csv",
        ]
        .map(str::to_owned)
        .to_vec();
        kept.extend(
            // Shaped as rustc's files, with another header.
            [format!("{DONE}/budget.csv"), format!("{DONE}/00000000000000000000000000.o"), format!("{DONE}/02pruq71ogknolqyyhopn2lqr.o")]
                .map(|name| format!("{unit}/{name}")),
        );
        kept.push(format!("{unit}/budget.csv"));
        kept.push(format!("{unit}/s-hpm5fa9uvz-0000001-5efwlyr3v4eccjp57tdhylrfs/query-cache.bin"));
        for name in &kept {
            put(root, name, "month,total\n2027-01,120000\n");
        }
        kept.sort();
        assert_eq!(left(root), kept);
    }

    #[test]
    fn a_folder_called_target_is_not_a_build_without_cargos_tag() {
        let tmp = workspace();
        let root = tmp.path();
        compiled(root, "renamed-1gyr4fcx5u1ew");
        fingerprint(root, "target/debug/build/alpha-lib/0123456789abcdef/fingerprint", "lib-renamed");
        assert_eq!(left(root), [""; 0]);
        for tag in [Some("Signature: 8a477f597d28d172789f06886806bc55\n"), None] {
            match tag {
                Some(tag) => put(root, "target/CACHEDIR.TAG", tag),
                None => fs::remove_file(root.join("target/CACHEDIR.TAG")).unwrap(),
            }
            assert_eq!(left(root).len(), 11 + usize::from(tag.is_some()), "{tag:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_link_in_the_build_is_kept_and_not_followed() {
        use std::os::unix::fs::symlink;
        let unit = "target/debug/incremental/renamed-1gyr4fcx5u1ew";
        let session = format!("{unit}/{DONE}");
        let print = "target/debug/build/alpha-lib/0123456789abcdef/fingerprint";
        for name in ["target/debug", "target/debug/incremental", unit, &session, "target/debug/build/alpha-lib/0123456789abcdef", print] {
            let tmp = workspace();
            let outside = tempfile::tempdir().unwrap();
            let root = tmp.path();
            compiled(root, "renamed-1gyr4fcx5u1ew");
            fingerprint(root, print, "lib-renamed");
            fs::rename(root.join(name), outside.path().join("moved")).unwrap();
            symlink(outside.path().join("moved"), root.join(name)).unwrap();
            assert!(left(root).contains(&name.to_owned()), "{name}: {:?}", left(root));
        }
    }

    /// The names the OSes give to the same outputs (`.exe`, `.dll`, `.pdb`, `.lib`; `.so`; `.dylib`), each by its header.
    #[test]
    fn outputs_are_known_on_every_os() {
        let tmp = workspace();
        let root = tmp.path();
        put(root, "crates/alpha-lib/src/lib.rs", "");
        put(root, "crates/alpha-lib/src/main.rs", "");
        let spelled = fs::canonicalize(root).unwrap();
        let (at, src) = (spelled.join("target").join("debug"), spelled.join("crates").join("alpha-lib").join("src"));
        let rule = |output: &str, source: &str| {
            let escape = |path: PathBuf| path.to_str().unwrap().replace(' ', "\\ ");
            format!("{}: {}\n", escape(at.join(output)), escape(src.join(source)))
        };
        let program = |magic: &[u8]| [magic, &[0; 28]].concat();
        let coff = program(&[0x64, 0x86, 0x02, 0x00]);
        let archive = program(b"!<arch>\n");
        for (folder, magic) in [("debug", &b"MZ\x90\0"[..]), ("debug/examples", b"MZ\x90\0")] {
            put(root, &format!("target/{folder}/beta-tool.exe"), program(magic));
            put(root, &format!("target/{folder}/beta_tool.pdb"), b"Microsoft C/C++ MSF 7.00\r\n");
        }
        put(root, "target/debug/beta-tool.d", rule("beta-tool.exe", "main.rs"));
        put(root, "target/debug/renamed.dll", program(b"MZ\x90\0"));
        put(root, "target/debug/renamed.pdb", b"Microsoft C/C++ MSF 7.00\r\n");
        put(root, "target/debug/renamed.dll.lib", &archive);
        put(root, "target/debug/renamed.dll.exp", &coff);
        put(root, "target/debug/renamed.lib", &archive);
        put(root, "target/debug/renamed.d", rule("renamed.dll", "lib.rs"));
        put(root, "target/debug/librenamed.so", program(ELF));
        put(root, "target/debug/librenamed.dylib", program(MACH_O));
        put(root, "target/debug/librenamed.a", &archive);
        put(root, "target/debug/librenamed.d", rule("librenamed.so", "lib.rs"));
        for end in ["exe", "pdb", "dll.lib", "dll.exp", "so", "02pruq71ogknolqyyhopn2lqr.1r2wvuw.rcgu.o"] {
            put(root, &format!("target/debug/deps/beta_tool-{HASH}.{end}"), "compiled");
        }
        compiled(root, "renamed-1gyr4fcx5u1ew");
        fingerprint(root, "target/debug/build/alpha-lib/0123456789abcdef/fingerprint", "lib-renamed");
        for object in [coff, program(&[0x64, 0xaa, 0x02, 0x00]), program(&[0, 0, 0xff, 0xff]), program(ELF)] {
            put(root, &format!("target/debug/incremental/renamed-1gyr4fcx5u1ew/{DONE}/{OBJECT}"), object);
            assert_eq!(left(root), [""; 0]);
        }
        // With no dep-info of Cargo's, a library beside the programs may be one the person put there.
        fs::remove_file(root.join("target/debug/renamed.d")).unwrap();
        let alone = ["renamed.dll", "renamed.dll.exp", "renamed.dll.lib", "renamed.lib"].map(|name| format!("target/debug/{name}"));
        assert_eq!(left(root), alone);
    }

    #[test]
    fn a_library_goes_only_when_its_sources_are_in_the_worktree() {
        let tmp = workspace();
        // Reached by another spelling than Cargo's, as /var and /private/var on the Mac.
        let root = tmp.path().join("book example");
        fs::create_dir_all(root.join("target/debug")).unwrap();
        for name in ["Cargo.toml", "target/CACHEDIR.TAG"] {
            fs::copy(tmp.path().join(name), root.join(name)).unwrap();
        }
        for name in ["crates/alpha-lib/src/lib.rs", "crates/alpha-lib/build.rs", "crates/beta/src/lib.rs", "data dir/prices.txt"] {
            put(&root, name, "");
        }
        put(tmp.path(), "outside.rs", "");
        // A big crate's index comes before `lib.rmeta`, past any fixed prefix.
        let member = |name: &str, size: usize| format!("{name:<16}{:<32}{size:<10}`\n{}", "0", "x".repeat(size)).into_bytes();
        put(&root, "target/debug/librenamed.rlib", [&b"!<arch>\n"[..], &member("/", 100_001), b"\n", &member("lib.rmeta/", 40)].concat());
        let spelled = fs::canonicalize(&root).unwrap();
        let escape = |path: PathBuf| path.to_str().unwrap().replace(' ', "\\ ");
        let check = |output: &str, sources: &[&str]| {
            let sources: Vec<String> = sources.iter().map(|name| escape(spelled.join(name))).collect();
            let output = escape(spelled.join("target").join("debug").join(output));
            put(&root, "target/debug/librenamed.d", format!("{output}: {}\n", sources.join(" ")));
            left(&root)
        };
        let lib = "crates/alpha-lib/src/lib.rs";
        let good =
            [lib, "crates/alpha-lib/build.rs", "crates/beta/src/lib.rs", "crates/alpha-lib/src/../../../data dir/prices.txt", "data dir"];
        assert_eq!(check("librenamed.rlib", &good), [""; 0]);
        let both = ["target/debug/librenamed.d", "target/debug/librenamed.rlib"];
        for bad in ["../outside.rs", "crates/../../outside.rs", "crates/missing.rs"] {
            assert_eq!(check("librenamed.rlib", &[lib, bad]), both, "{bad}");
        }
        assert_eq!(check("librenamed.rlib", &["data dir/prices.txt"]), both, "no Rust");
        assert_eq!(check("libother.rlib", &[lib]), both, "another output");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(tmp.path(), root.join("linked")).unwrap();
            assert_eq!(check("librenamed.rlib", &[lib, "linked/outside.rs"]), both, "through a link");
        }
        assert_eq!(check("librenamed.rlib", &[lib]), [""; 0]);
        put(&root, "target/debug/librenamed.rlib", "!<arch>\nan archive of something else");
        assert_eq!(check("librenamed.rlib", &[lib]), ["target/debug/librenamed.rlib"]);
    }

    /// Cargo before 1.100: a unit's fingerprint, its products and a build script's results are in three folders.
    #[test]
    fn the_older_layout_is_known_too() {
        let tmp = workspace();
        let root = tmp.path();
        let profile = "target/release";
        fingerprint(root, &format!("{profile}/.fingerprint/alpha-lib-{HASH}"), "lib-renamed");
        fingerprint(root, &format!("{profile}/.fingerprint/alpha-lib-1{}", &HASH[1..]), "run-build-script-build-script-build");
        // This one never compiled: when it started, and the compiler's messages.
        let never = format!("{profile}/.fingerprint/alpha-lib-2{}", &HASH[1..]);
        put(root, &format!("{never}/invoked.timestamp"), "This file has an mtime of when this was started.");
        put(root, &format!("{never}/output-lib-renamed"), r#"{"$message_type":"diagnostic"}"#);
        put(root, &format!("{profile}/build/alpha-lib-1{}/out/generated.rs", &HASH[1..]), "pub const G: u8 = 1;");
        put(root, &format!("{profile}/deps/renamed-{HASH}.d"), "");
        put(root, &format!("{profile}/examples/show-{HASH}.d"), "");
        assert_eq!(left(root), [""; 0]);
        // No build script's fingerprint has the first's name.
        let kept =
            [format!("alpha-lib-{HASH}/out"), format!("alpha-lib-1{}", &HASH[1..])].map(|at| format!("{profile}/build/{at}/budget.csv"));
        for name in &kept {
            put(root, name, "total");
        }
        assert_eq!(left(root), kept);
    }

    /// MC-635: Cargo puts no tag in a `target` folder that was there before it, as it is when nextest made it for its report.
    #[test]
    fn a_folder_made_before_cargo_is_a_build_by_what_only_cargo_writes() {
        let tmp = workspace();
        let root = tmp.path();
        let print = "target/debug/build/alpha-lib/0123456789abcdef/fingerprint";
        fs::remove_file(root.join("target/CACHEDIR.TAG")).unwrap();
        put(root, "target/nextest/default/junit.xml", "<testsuites/>");
        put(root, "target/.rustc_info.json", INFO);
        put(root, "target/debug/.cargo-lock", "");
        compiled(root, "renamed-1gyr4fcx5u1ew");
        fingerprint(root, print, "lib-renamed");
        assert_eq!(left(root), [""; 0]);
        let kept = ["target/budget.csv", "target/debug/notes.txt", "target/nextest/default/notes.txt"];
        for name in kept {
            put(root, name, "total");
        }
        assert_eq!(left(root), kept);
        for name in kept {
            fs::remove_file(root.join(name)).unwrap();
        }
        // Without one of them it is a folder that is called so.
        let hash = format!("{print}/lib-renamed");
        for (name, text) in [
            ("target/.rustc_info.json", None),
            ("target/.rustc_info.json", Some("{}")),
            ("target/.rustc_info.json", Some(r#"{"rustc_fingerprint":1,"outputs":{},"successes":{}}"#)),
            ("target/.rustc_info.json", Some(r#"{"rustc_fingerprint":1,"outputs":{"1":{"stdout":"rustc"}},"successes":{}}"#)),
            ("target/debug/.cargo-lock", None),
            ("target/debug/.cargo-lock", Some("mine")),
            (&hash, None),
            (&hash, Some("mine")),
            ("target/CACHEDIR.TAG", Some("Signature: 8a477f597d28d172789f06886806bc55\n")),
        ] {
            let was = fs::read(root.join(name)).ok();
            match text {
                Some(text) => put(root, name, text),
                None => fs::remove_file(root.join(name)).unwrap(),
            }
            let files = left(root);
            assert!(files.contains(&format!("{print}/invoked.timestamp")), "{name} {text:?}: {files:?}");
            match was {
                Some(was) => put(root, name, was),
                None => fs::remove_file(root.join(name)).unwrap(),
            }
        }
        assert_eq!(left(root), [""; 0]);
    }

    /// MC-635: a unit's hash is 16 digits, and a date at the end of a name is none.
    #[test]
    fn a_file_in_deps_is_known_by_more_than_digits_at_its_end() {
        let tmp = workspace();
        let root = tmp.path();
        let deps = "target/debug/deps";
        for end in [
            "02pruq71ogknolqyyhopn2lqr.1r2wvuw.rcgu.o",
            "02pruq71ogknolqyyhopn2lqr.rcgu.o",
            // Cargo before 1.100 without incremental builds; the crate's hash has no leading zeros.
            "renamed.2d7f9430a5be78c2-cgu.0.rcgu.o",
            "renamed.a8cd34165fc5d47-cgu.12.rcgu.o",
            "d",
            "rmeta",
        ] {
            put(root, &format!("{deps}/renamed-{HASH}.{end}"), "compiled");
        }
        for name in ["deps/renamed", "examples/show"] {
            put(root, &format!("target/debug/{name}-{HASH}"), [MACH_O, &[0; 28]].concat());
        }
        assert_eq!(left(root), [""; 0]);
        let mut kept = [
            "examples/notes-0123456789abcdef",
            "deps/notes-0123456789abcdef",
            "deps/notes-20270102",
            "deps/notes-20270102.a",
            "deps/notes-20270102.d",
            "deps/notes-20270102.rlib",
            "deps/renamed-0123456789abcdef.notes.2d7f9430a5be78c2-cgu.0.rcgu.o",
            "deps/renamed-0123456789abcdef.renamed.2d7f9430a5be78c2-cgu.x.rcgu.o",
            "deps/renamed-0123456789abcdef.renamed.notes-cgu.0.rcgu.o",
            "deps/renamed-0123456789abcdef.renamed.rcgu.o",
        ]
        .map(|name| format!("target/debug/{name}"))
        .to_vec();
        for name in &kept {
            put(root, name, "month,total\n2027-01,120000\n");
        }
        // Also one that is a program: no unit has a hash so short.
        kept.push(format!("{deps}/tool-20270102"));
        put(root, kept.last().unwrap(), [MACH_O, &[0; 28]].concat());
        kept.sort();
        assert_eq!(left(root), kept);
    }

    /// MC-635: a folder is listed, a dep-info read and a source looked up once for a walk, however many outputs ask for it. What is
    /// there only since the first look shows it, and no clock is needed.
    #[test]
    fn a_walk_looks_up_once_what_many_outputs_ask_for() {
        let tmp = workspace();
        let root = tmp.path();
        put(root, "crates/alpha-lib/src/lib.rs", "");
        let spelled = fs::canonicalize(root).unwrap();
        let at = |parts: &[&str]| parts.iter().fold(spelled.clone(), |at, part| at.join(part)).to_str().unwrap().replace(' ', "\\ ");
        let source = at(&["crates", "alpha-lib", "src", "lib.rs"]);
        let library = |name: &str| {
            put(root, &format!("target/debug/{name}.so"), [ELF, &[0; 28]].concat());
            put(root, &format!("target/debug/{name}.a"), b"!<arch>\n");
            put(root, &format!("target/debug/{name}.d"), format!("{}: {source}\n", at(&["target", "debug", &format!("{name}.so")])));
        };
        let program = |name: &str| {
            put(root, &format!("target/debug/{name}.exe"), b"MZ\x90\0");
            put(root, &format!("target/debug/{name}.pdb"), b"Microsoft C/C++ MSF 7.00\r\n");
        };
        let walk = || {
            let target = Target::at(root, &root.join("target")).unwrap();
            move |name: &str| {
                let path = root.join("target/debug").join(name);
                let kind = fs::symlink_metadata(&path).unwrap().file_type();
                target.entry(&format!("debug/{name}"), &path, kind, false)
            }
        };
        program("one");
        library("libone");
        library("libtwo");
        let entry = walk();
        assert_eq!([entry("one.pdb"), entry("libone.so")], [Entry::Generated, Entry::Generated]);
        program("two");
        fs::remove_file(root.join("target/debug/libone.d")).unwrap();
        fs::remove_file(root.join("crates/alpha-lib/src/lib.rs")).unwrap();
        assert_eq!(entry("two.pdb"), Entry::Unknown, "the folder is listed once");
        assert_eq!(entry("libone.a"), Entry::Generated, "the dep-info is read once");
        assert_eq!(entry("libtwo.so"), Entry::Generated, "the source is looked up once");
        let entry = walk();
        assert_eq!([entry("two.pdb"), entry("libone.a"), entry("libtwo.so")], [Entry::Generated, Entry::Unknown, Entry::Unknown]);
    }

    /// MC-635: a look has an end, and what is known counts, also what is passed over with everything in it.
    #[test]
    fn a_look_ends_at_a_count_of_all_entries_and_at_a_time() {
        let tmp = workspace();
        let root = tmp.path();
        fingerprint(root, "target/debug/build/alpha-lib/0123456789abcdef/fingerprint", "lib-renamed");
        for at in 0..50 {
            put(root, &format!("target/debug/build/alpha-lib/0123456789abcdef/out/{at}.o"), "");
        }
        put(root, "other/notes.txt", "");
        let look = |names: &[&str], entries, within| {
            let limit = Limit { entries, until: Instant::now() + Duration::from_secs(within) };
            look_into(root, &names.iter().map(|name| name.to_string()).collect::<Vec<_>>(), false, limit).unwrap()
        };
        let (stamp, files) = look(&["target/"], 1000, 3600);
        assert!(files.is_empty() && stamp.entries == 63, "{stamp:?} {files:?}");
        assert_eq!(look(&["target/"], 63, 3600), (stamp, vec![]));
        assert_eq!(look(&["target/"], 62, 3600).1, ["target/"]);
        assert_eq!(look(&["target/", "other/"], 63, 3600).1, ["other/"], "the count is for all folders together");
        assert_eq!(look(&["target/debug/build/alpha-lib/0123456789abcdef/out/", "other/"], 40, 3600).1.last().unwrap(), "other/");
        assert_eq!(look(&["target/", "other/"], 1000, 3600).1, ["other/notes.txt"]);
        assert_eq!(look(&["target/"], 1000, 0).1, ["target/"]);
        let mut files = vec![];
        inspect(root, "target/", false, Instant::now(), &mut files).unwrap();
        assert_eq!(files, ["target/"], "nor does the reading go on");
    }

    /// The walk's limit is for what it does not know.
    #[test]
    fn a_big_build_is_inspected_whole_and_a_big_unknown_folder_is_not() {
        let tmp = workspace();
        let root = tmp.path();
        compiled(root, "renamed-1gyr4fcx5u1ew");
        fingerprint(root, "target/debug/build/alpha-lib/0123456789abcdef/fingerprint", "lib-renamed");
        let unit = root.join("target/debug/incremental/renamed-1gyr4fcx5u1ew");
        for at in 0..4200 {
            fs::create_dir(unit.join(format!("s-hpm5fa9uvz-{at:07}-working"))).unwrap();
            fs::write(unit.join(format!("s-hpm5fa9uvz-{at:07}.lock")), "").unwrap();
        }
        put(root, "target/budget.csv", "total");
        assert_eq!(left(root), ["target/budget.csv"]);
        for at in 0..4200 {
            fs::write(unit.join(format!("{at}.csv")), "").unwrap();
        }
        assert!(left(root).contains(&"target/".to_owned()));
    }
}
