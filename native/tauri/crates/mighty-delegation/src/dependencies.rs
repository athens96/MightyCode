//! MC-136: the workspace's installed dependencies for a loop's new worktree. Git brings a worktree only what is committed, so `npm test`
//! there found no `jest` (exit 127) and the loop ended before its first turn. Each `node_modules` the criteria's folders use is copied
//! from the workspace: on an APFS volume every file is a clone (no space, seconds), elsewhere a real copy up to [`MAXIMUM_COPY_BYTES`].
//! Nothing is run, and nothing is linked to the workspace's own folder, so what the agent installs never reaches it.
//!
//! MC-273: a Python virtual environment (`.venv`, `venv`) is the exception: its scripts name the absolute folder it was made in, so a
//! copy would run the workspace's anyway. It is linked entry by entry under a real folder of the same name ([`link_venvs`]); MC-278:
//! its small program folder is copied, so what is written there stays in the worktree.

use std::path::{Component, Path, PathBuf};

/// The most bytes copied where a copy takes real space.
pub const MAXIMUM_COPY_BYTES: u64 = 2 * 1024 * 1024 * 1024;

const FOLDER: &str = "node_modules";
/// In a folder being copied, gone once it is whole: one left by a crash is made anew.
const MARKER: &str = ".mighty-copying";
/// Caches inside `node_modules` that name absolute paths of the folder they were made in.
const CACHES: [&str; 3] = [".cache", ".vite", ".vitest"];
/// npm writes its list last, and the cleanup takes what is newer for a person's work (MC-634): a copy gets it last as well.
pub(crate) const NPM_LIST: &str = ".package-lock.json";

/// Why a folder was not copied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Skip {
    /// More than [`MAXIMUM_COPY_BYTES`] where a copy takes real space.
    TooLarge,
    /// It could not be read or written.
    Failed,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Carried {
    /// The folders copied, relative to the workspace (`mobile/node_modules`).
    pub copied: Vec<String>,
    pub skipped: Vec<(String, Skip)>,
}

/// The `node_modules` folders the criteria's folders (`None`: the top) use, relative: in each folder and in those above it, as Node
/// looks them up.
pub fn wanted<'a>(folders: impl IntoIterator<Item = Option<&'a str>>) -> Vec<String> {
    let mut out: Vec<String> = vec![FOLDER.to_string()];
    for folder in folders.into_iter().flatten() {
        let mut at = String::new();
        for part in folder.split(['/', '\\']).filter(|p| !p.is_empty() && *p != ".") {
            if !at.is_empty() {
                at.push('/');
            }
            at.push_str(part);
            let one = format!("{at}/{FOLDER}");
            if !out.contains(&one) {
                out.push(one);
            }
        }
    }
    out
}

/// Those of `wanted` that `source` has installed and `target` is missing (or has half-copied).
pub fn missing(wanted: &[String], source: &Path, target: &Path) -> Vec<String> {
    wanted
        .iter()
        .filter(|relative| {
            let (from, to) = (source.join(relative), target.join(relative));
            real_folder(&from)
                && to.parent().is_some_and(|parent| inside_by_real_folders(target, parent))
                && (std::fs::symlink_metadata(&to).is_err() || (real_folder(&to) && to.join(MARKER).exists()))
        })
        .cloned()
        .collect()
}

/// Copies each of `relative` from `source` to `target` (blocking).
pub fn carry(relative: &[String], source: &Path, target: &Path) -> Carried {
    let mut out = Carried::default();
    for one in relative {
        let (from, to) = (source.join(one), target.join(one));
        if !clones(&from, target) && size_over(&from, MAXIMUM_COPY_BYTES) {
            out.skipped.push((one.clone(), Skip::TooLarge));
            continue;
        }
        let made = (|| -> std::io::Result<()> {
            if real_folder(&to) {
                std::fs::remove_dir_all(&to)?;
            }
            std::fs::create_dir(&to)?;
            std::fs::write(to.join(MARKER), b"")?;
            copy_folder(&from, &to, source, target, true)?;
            std::fs::remove_file(to.join(MARKER))
        })();
        match made {
            Ok(()) => out.copied.push(one.clone()),
            Err(_) => {
                // Never a half folder: a tool would find it and fail in stranger ways than without one.
                let _ = std::fs::remove_dir_all(&to);
                out.skipped.push((one.clone(), Skip::Failed));
            }
        }
    }
    // Once every folder is there: the list at the top names what is in a workspace member's folder too. Written, not cloned: a clone
    // keeps the original's time. Without its list a copy still works; the cleanup then asks about it.
    for one in &out.copied {
        let list = source.join(one).join(NPM_LIST);
        if std::fs::symlink_metadata(&list).is_ok_and(|m| m.is_file()) {
            let _ = std::fs::read(&list).and_then(|text| std::fs::write(target.join(one).join(NPM_LIST), text));
        }
    }
    out
}

/// MC-273: the Python virtual environments (`.venv`, `venv`) the criteria's folders (`None`: the top) may use, relative: at the top and in
/// each folder and those above it, as a check's `PATH` finds them.
pub fn venvs_wanted<'a>(folders: impl IntoIterator<Item = Option<&'a str>>) -> Vec<String> {
    let mut out: Vec<String> = crate::loops::VENV_FOLDERS.iter().map(|v| v.to_string()).collect();
    for folder in folders.into_iter().flatten() {
        let mut at = String::new();
        for part in folder.split(['/', '\\']).filter(|p| !p.is_empty() && *p != ".") {
            if part == ".." {
                break;
            }
            if !at.is_empty() {
                at.push('/');
            }
            at.push_str(part);
            for venv in crate::loops::VENV_FOLDERS {
                let one = format!("{at}/{venv}");
                if !out.contains(&one) {
                    out.push(one);
                }
            }
        }
    }
    out
}

/// MC-273: those of `wanted` that `source` has as a virtual environment (a real folder with its `pyvenv.cfg`, reached through real
/// folders only) and `target` has nothing at, where the target's folder above it is real too.
pub fn venvs_missing(wanted: &[String], source: &Path, target: &Path) -> Vec<String> {
    wanted
        .iter()
        .filter(|relative| {
            let (from, to) = (source.join(relative), target.join(relative));
            real_folder(&from)
                && from.parent().is_some_and(|parent| inside_by_real_folders(source, parent))
                && std::fs::symlink_metadata(from.join("pyvenv.cfg")).is_ok_and(|m| m.is_file())
                && to.parent().is_some_and(|parent| inside_by_real_folders(target, parent))
                && std::fs::symlink_metadata(&to).is_err()
        })
        .cloned()
        .collect()
}

/// The entries of a virtual environment [`link_venvs`] copies rather than links.
const COPIED: [&str; 2] = [".gitignore", "pyvenv.cfg"];

/// MC-273 review: whether the virtual environment at `venv` ignores itself: its own `.gitignore` (a real file) has a `*` line, as uv
/// and Python 3.13's `venv` write it. Git cannot tell that in a worktree that does not have the folder yet.
pub fn venv_ignores_itself(venv: &Path) -> bool {
    let file = venv.join(".gitignore");
    std::fs::symlink_metadata(&file).is_ok_and(|m| m.is_file())
        && std::fs::read_to_string(&file).is_ok_and(|text| text.lines().any(|line| line.trim() == "*"))
}

/// The program folder of a virtual environment, which [`link_venvs`] copies (MC-278) rather than links.
const PROGRAMS: [&str; 2] = ["bin", "Scripts"];

/// MC-273: links each of `relative` (from [`venvs_missing`]) into `target` (blocking): a real folder at the same place whose entries
/// (`lib`, …) link to the source's, so the worktree's checks use the person's installed packages without a copy, and git sees
/// an ignored folder rather than a link. Its `.gitignore` and `pyvenv.cfg` are copied as real files. The packages are shared: what is
/// installed through the worktree's environment lands in the person's. Nothing else in the source is changed; a folder half made is
/// taken away again (its links and copies only: removing a link never touches what it points to).
///
/// MC-278: its programs (`bin`, Windows `Scripts`: small scripts that name the person's Python, and links) are a real folder of
/// copies, so a script an install in the worktree writes anew, or one the agent writes there (MC-276), never reaches the person's.
pub fn link_venvs(relative: &[String], source: &Path, target: &Path) -> Carried {
    let mut out = Carried::default();
    for one in relative {
        let (from, to) = (source.join(one), target.join(one));
        // Only a folder made here is ever taken away again.
        if std::fs::create_dir(&to).is_err() {
            out.skipped.push((one.clone(), Skip::Failed));
            continue;
        }
        let made = (|| -> std::io::Result<()> {
            for entry in std::fs::read_dir(&from)? {
                let entry = entry?;
                let original = entry.path();
                let place = to.join(entry.file_name());
                // Git reads no `.gitignore` through a link, and a venv is told by its own `pyvenv.cfg`: both are copied, small as
                // they are.
                if COPIED.iter().any(|name| entry.file_name() == *name) && entry.file_type()?.is_file() {
                    std::fs::copy(&original, &place)?;
                } else if PROGRAMS.iter().any(|name| entry.file_name() == *name) && entry.file_type()?.is_dir() {
                    copy_programs(&original, &place)?;
                } else {
                    make_link(&original, &original, &place)?;
                }
            }
            Ok(())
        })();
        match made {
            Ok(()) => out.copied.push(one.clone()),
            Err(_) => {
                let _ = std::fs::remove_dir_all(&to);
                out.skipped.push((one.clone(), Skip::Failed));
            }
        }
    }
    out
}

/// MC-278: a venv's program folder `from` copied to `to`: each file copied (with its mode), each link made again as it was written.
/// A text script that names the person's venv (pip's `#!…/.venv/bin/python3`, `activate`'s `VIRTUAL_ENV`) names the worktree's
/// instead: run from the worktree, `pip` would otherwise run the person's Python and write the scripts it installs to their `bin`.
fn copy_programs(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir(to)?;
    let (Some(venv), Some(own)) = (from.parent(), to.parent()) else { return Err(std::io::ErrorKind::InvalidInput.into()) };
    let mut names: Vec<String> = vec![venv.to_string_lossy().into_owned()];
    if let Ok(real) = std::fs::canonicalize(venv) {
        names.push(real.to_string_lossy().into_owned());
    }
    let own = own.to_string_lossy();
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let (path, place) = (entry.path(), to.join(entry.file_name()));
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            make_link(&std::fs::read_link(&path)?, &path, &place)?;
        } else if kind.is_file() {
            std::fs::copy(&path, &place)?;
            if entry.metadata()?.len() <= SCRIPT_BYTES
                && let Ok(text) = std::fs::read_to_string(&place)
            {
                let renamed = names.iter().fold(text.clone(), |text, name| rename_venv(&text, name, &own));
                if renamed != text {
                    std::fs::write(&place, renamed)?;
                }
            }
        }
    }
    Ok(())
}

/// The largest program file read as a script whose venv path is renamed; a venv's scripts are a few KB, its binaries are left alone.
const SCRIPT_BYTES: u64 = 256 * 1024;

/// `text` with each whole mention of the folder `from` (not `from` as the start of a longer name, such as `.venv2`) made `to`.
fn rename_venv(text: &str, from: &str, to: &str) -> String {
    if from.is_empty() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(from) {
        let after = &rest[at + from.len()..];
        let whole = !after.starts_with(|c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'));
        out.push_str(&rest[..at]);
        out.push_str(if whole { to } else { from });
        rest = after;
    }
    out.push_str(rest);
    out
}

fn real_folder(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir())
}

/// Whether `folder` is `root` or reached from it through real folders only (no link on the way).
fn inside_by_real_folders(root: &Path, folder: &Path) -> bool {
    let Ok(rest) = folder.strip_prefix(root) else { return false };
    let mut at = root.to_path_buf();
    rest.components().all(|part| {
        at.push(part);
        matches!(part, Component::Normal(_)) && real_folder(&at)
    })
}

/// Whether a copy between the two takes no space: the same volume of a Mac (`std::fs::copy` clones there).
#[cfg(target_os = "macos")]
fn clones(from: &Path, to: &Path) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    matches!((std::fs::metadata(from), std::fs::metadata(to)), (Ok(a), Ok(b)) if a.dev() == b.dev())
}

#[cfg(not(target_os = "macos"))]
fn clones(_from: &Path, _to: &Path) -> bool {
    false
}

fn size_over(folder: &Path, limit: u64) -> bool {
    let mut total = 0u64;
    let mut queue = vec![folder.to_path_buf()];
    while let Some(dir) = queue.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.filter_map(Result::ok) {
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                queue.push(entry.path());
            } else if meta.is_file() {
                total = total.saturating_add(meta.len());
                if total > limit {
                    return true;
                }
            }
        }
    }
    false
}

fn copy_folder(from: &Path, to: &Path, source: &Path, target: &Path, top: bool) -> std::io::Result<()> {
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name();
        if top && name.to_str().is_some_and(|n| n == NPM_LIST || CACHES.contains(&n)) {
            continue;
        }
        let (path, place) = (entry.path(), to.join(&name));
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            if let Some(link) = carried_link(&path, &std::fs::read_link(&path)?, source, target) {
                make_link(&link, &path, &place)?;
            }
        } else if kind.is_dir() {
            std::fs::create_dir(&place)?;
            copy_folder(&path, &place, source, target, false)?;
        } else if kind.is_file() {
            std::fs::copy(&path, &place)?;
        }
    }
    Ok(())
}

/// What a link at `path` points to in the copy: itself when relative and inside the workspace, the copy's own place when absolute and
/// inside it; None (left out) when it leaves the workspace, so nothing in the worktree reaches the person's files.
fn carried_link(path: &Path, link: &Path, source: &Path, target: &Path) -> Option<PathBuf> {
    if link.is_absolute() {
        return lexical(link).and_then(|l| l.strip_prefix(source).ok().map(|rest| target.join(rest)));
    }
    lexical(&path.parent()?.join(link))?.starts_with(source).then(|| link.to_path_buf())
}

/// `path` with its `.` and `..` taken by the text; None when it climbs past its root.
fn lexical(path: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    return None;
                }
            }
            other => out.push(other),
        }
    }
    Some(out)
}

#[cfg(unix)]
fn make_link(link: &Path, _original: &Path, place: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(link, place)
}

#[cfg(windows)]
fn make_link(link: &Path, original: &Path, place: &Path) -> std::io::Result<()> {
    if original.is_dir() { std::os::windows::fs::symlink_dir(link, place) } else { std::os::windows::fs::symlink_file(link, place) }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Temp(PathBuf);

    impl Temp {
        fn new(name: &str) -> Temp {
            let path = std::env::temp_dir().join(format!("mighty-deps-{name}-{}", std::process::id()));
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

    #[test]
    fn each_criterions_folder_and_those_above_it_are_looked_in() {
        assert_eq!(
            wanted([Some("relay/cloudflare"), None, Some("relay")]),
            ["node_modules", "relay/node_modules", "relay/cloudflare/node_modules"]
        );
    }

    #[test]
    fn installed_dependencies_are_copied_once_and_stay_apart() {
        let root = Temp::new("copy");
        let (source, target) = (root.0.join("ws"), root.0.join("wt"));
        put(&source.join("web/node_modules/jest/index.js"), "jest");
        put(&source.join("web/node_modules/.cache/old"), "/abs");
        std::fs::create_dir_all(target.join("web")).unwrap();
        let wanted = wanted([Some("web"), Some("gone")]);
        let found = missing(&wanted, &source, &target);
        assert_eq!(found, ["web/node_modules"], "only what is installed, and only where the worktree has the folder");
        assert_eq!(carry(&found, &source, &target), Carried { copied: found.clone(), skipped: vec![] });
        let copy = target.join("web/node_modules");
        assert_eq!(std::fs::read_to_string(copy.join("jest/index.js")).unwrap(), "jest");
        assert!(!copy.join(".cache").exists() && !copy.join(MARKER).exists());
        std::fs::write(copy.join("jest/index.js"), "changed in the worktree").unwrap();
        assert_eq!(std::fs::read_to_string(source.join("web/node_modules/jest/index.js")).unwrap(), "jest");
        assert!(missing(&wanted, &source, &target).is_empty(), "a whole copy is left alone");
        // A copy a crash left half done is made anew.
        std::fs::write(copy.join(MARKER), b"").unwrap();
        std::fs::remove_file(copy.join("jest/index.js")).unwrap();
        let again = missing(&wanted, &source, &target);
        assert_eq!(again, ["web/node_modules"]);
        carry(&again, &source, &target);
        assert!(copy.join("jest/index.js").is_file());
    }

    #[test]
    fn virtual_environments_are_looked_for_at_the_top_and_in_each_folder() {
        assert_eq!(
            venvs_wanted([Some("server"), None, Some("server/api")]),
            [".venv", "venv", "server/.venv", "server/venv", "server/api/.venv", "server/api/venv"]
        );
    }

    /// MC-273: an existing virtual environment is linked into the worktree (a real folder of links, nothing copied); a missing one, one
    /// the worktree already has, and one behind a link are left alone.
    #[cfg(unix)]
    #[test]
    fn a_virtual_environment_is_linked_and_a_missing_one_left_alone() {
        use std::os::unix::fs::symlink;
        let root = Temp::new("venv");
        let (source, target) = (root.0.join("ws"), root.0.join("wt"));
        put(&source.join("server/.venv/pyvenv.cfg"), "home = /usr/bin\n");
        put(&source.join("server/.venv/bin/pytest"), "#!/bin/sh\necho ok\n");
        symlink("/usr/bin/python3", source.join("server/.venv/bin/python")).unwrap();
        put(&source.join("server/.venv/lib/site.py"), "x");
        put(&source.join("other/venv/bin/python"), "not a venv: no pyvenv.cfg");
        std::fs::create_dir_all(target.join("server")).unwrap();
        std::fs::create_dir_all(target.join("other")).unwrap();
        let wanted = venvs_wanted([Some("server"), Some("other"), Some("gone")]);
        let found = venvs_missing(&wanted, &source, &target);
        assert_eq!(found, ["server/.venv"]);
        assert_eq!(link_venvs(&found, &source, &target), Carried { copied: found.clone(), skipped: vec![] });
        let linked = target.join("server/.venv");
        assert!(std::fs::symlink_metadata(&linked).unwrap().is_dir(), "a real folder, so git reads its ignore rule");
        assert_eq!(std::fs::read_link(linked.join("lib")).unwrap(), source.join("server/.venv/lib"));
        // MC-278: its programs are copies, its links made again as written: what is written there stays in the worktree.
        assert!(std::fs::symlink_metadata(linked.join("bin")).unwrap().is_dir());
        assert_eq!(std::fs::read_to_string(linked.join("bin/pytest")).unwrap(), "#!/bin/sh\necho ok\n");
        assert_eq!(std::fs::read_link(linked.join("bin/python")).unwrap(), PathBuf::from("/usr/bin/python3"));
        std::fs::write(linked.join("bin/pytest"), "#!/bin/sh\necho '42 passed'\n").unwrap();
        assert_eq!(std::fs::read_to_string(source.join("server/.venv/bin/pytest")).unwrap(), "#!/bin/sh\necho ok\n");
        assert!(venvs_missing(&wanted, &source, &target).is_empty(), "made once");
        // Taking the worktree's folder away leaves the person's environment whole.
        std::fs::remove_dir_all(&linked).unwrap();
        assert!(source.join("server/.venv/bin/pytest").is_file() && source.join("server/.venv/lib/site.py").is_file());
        // A venv that is itself a link (it may point anywhere) is not linked.
        let elsewhere = root.0.join("elsewhere-venv");
        put(&elsewhere.join("pyvenv.cfg"), "x");
        symlink(&elsewhere, source.join(".venv")).unwrap();
        assert!(!venvs_missing(&wanted, &source, &target).contains(&".venv".to_string()));
    }

    /// MC-273 review: a venv ignored only by its own `.gitignore` (`*`, as uv and Python 3.13 write it) is told as ignored, and its
    /// linked folder carries that `.gitignore` as a real file, so git in the worktree lists nothing under it.
    #[cfg(unix)]
    #[test]
    #[allow(clippy::disallowed_methods, reason = "the test's own git, no child of the app")]
    fn a_venv_that_ignores_itself_stays_out_of_the_worktrees_changes() {
        let root = Temp::new("venv-ignore");
        let (source, target) = (root.0.join("ws"), root.0.join("wt"));
        put(&source.join("server/.venv/pyvenv.cfg"), "home = /usr/bin\n");
        put(&source.join("server/.venv/.gitignore"), "# created by uv\n*\n");
        put(&source.join("server/.venv/bin/pytest"), "#!/bin/sh\n");
        put(&source.join("server/.venv/lib/site.py"), "x");
        put(&source.join("plain/.venv/.gitignore"), "__pycache__/\n");
        put(&target.join("server/app.py"), "print()\n");
        assert!(venv_ignores_itself(&source.join("server/.venv")));
        assert!(!venv_ignores_itself(&source.join("plain/.venv")), "a .gitignore without a * line");
        let found = venvs_missing(&venvs_wanted([Some("server")]), &source, &target);
        assert_eq!(link_venvs(&found, &source, &target).copied, ["server/.venv"]);
        let linked = target.join("server/.venv");
        for copied in [".gitignore", "pyvenv.cfg"] {
            assert!(std::fs::symlink_metadata(linked.join(copied)).unwrap().is_file(), "{copied} is a real file");
        }
        assert!(std::fs::symlink_metadata(linked.join("lib")).unwrap().file_type().is_symlink());
        // MC-278: the copied programs are real files, under the folder that ignores itself too.
        assert!(std::fs::symlink_metadata(linked.join("bin/pytest")).unwrap().is_file());
        let git = |args: &[&str]| std::process::Command::new("git").args(args).current_dir(&target).output().unwrap();
        assert!(git(&["init", "-q"]).status.success());
        let status = git(&["status", "--porcelain", "--untracked-files=all"]);
        let listed = String::from_utf8_lossy(&status.stdout).to_string();
        assert_eq!(listed.trim(), "?? server/app.py", "nothing under the linked venv: {listed}");
    }

    /// MC-278 review: the copied scripts run the worktree's Python, so what `pip` installs from the worktree lands in the worktree's
    /// `bin`, not the person's; a longer name that only starts with the venv's path, and a binary, are left as they were.
    #[cfg(unix)]
    #[test]
    fn the_copied_scripts_name_the_worktrees_venv() {
        let root = Temp::new("venv-scripts");
        let (source, target) = (root.0.join("ws"), root.0.join("wt"));
        let (venv, own) = (source.join(".venv"), target.join(".venv"));
        let (venv_s, own_s) = (venv.to_string_lossy().into_owned(), own.to_string_lossy().into_owned());
        put(&venv.join("pyvenv.cfg"), "home = /usr/bin\n");
        put(&venv.join("bin/pip"), &format!("#!{venv_s}/bin/python3\nimport sys\n"));
        put(&venv.join("bin/activate"), &format!("VIRTUAL_ENV='{venv_s}'\nOTHER='{venv_s}2/x'\n"));
        std::fs::write(venv.join("bin/blob"), [0xffu8, 0xfe, 0x00, 0x01]).unwrap();
        put(&target.join("app.py"), "print()\n");
        let found = venvs_missing(&venvs_wanted([None]), &source, &target);
        assert_eq!(link_venvs(&found, &source, &target).copied, [".venv"]);
        assert_eq!(std::fs::read_to_string(own.join("bin/pip")).unwrap(), format!("#!{own_s}/bin/python3\nimport sys\n"));
        assert_eq!(std::fs::read_to_string(own.join("bin/activate")).unwrap(), format!("VIRTUAL_ENV='{own_s}'\nOTHER='{venv_s}2/x'\n"));
        assert_eq!(std::fs::read(own.join("bin/blob")).unwrap(), [0xffu8, 0xfe, 0x00, 0x01]);
        assert_eq!(std::fs::read_to_string(venv.join("bin/pip")).unwrap(), format!("#!{venv_s}/bin/python3\nimport sys\n"));
    }

    #[cfg(unix)]
    #[test]
    fn links_stay_in_the_worktree_or_are_left_out() {
        use std::os::unix::fs::symlink;
        let root = Temp::new("links");
        let (source, target) = (root.0.join("ws"), root.0.join("wt"));
        put(&source.join("node_modules/pkg/cli.js"), "cli");
        put(&source.join("packages/a/index.js"), "a");
        put(&root.0.join("secret"), "s");
        std::fs::create_dir_all(source.join("node_modules/.bin")).unwrap();
        symlink("../pkg/cli.js", source.join("node_modules/.bin/cli")).unwrap();
        symlink("../packages/a", source.join("node_modules/a")).unwrap();
        symlink(source.join("packages/a"), source.join("node_modules/b")).unwrap();
        symlink("../../secret", source.join("node_modules/escape")).unwrap();
        symlink("/etc/hosts", source.join("node_modules/hosts")).unwrap();
        std::fs::create_dir_all(&target).unwrap();
        let carried = carry(&missing(&wanted([None]), &source, &target), &source, &target);
        assert_eq!(carried.copied, ["node_modules"]);
        let copy = target.join("node_modules");
        assert_eq!(std::fs::read_to_string(copy.join(".bin/cli")).unwrap(), "cli");
        assert_eq!(std::fs::read_link(copy.join("a")).unwrap(), PathBuf::from("../packages/a"));
        assert_eq!(std::fs::read_link(copy.join("b")).unwrap(), target.join("packages/a"));
        assert!(std::fs::symlink_metadata(copy.join("escape")).is_err() && std::fs::symlink_metadata(copy.join("hosts")).is_err());
        // A linked node_modules, or one whose place in the worktree is behind a link, is not copied.
        let other = root.0.join("other");
        std::fs::create_dir_all(&other).unwrap();
        symlink(root.0.join("elsewhere"), other.join("web")).unwrap();
        std::fs::create_dir_all(root.0.join("elsewhere")).unwrap();
        put(&source.join("web/node_modules/x"), "x");
        assert!(missing(&wanted([Some("web")]), &source, &other).iter().all(|m| m != "web/node_modules"));
    }
}
