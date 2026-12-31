//! MC-587: an app update leaves `~/.local/bin/mighty` as the version that installed it wrote it, and an old one takes the subcommands it
//! does not know (`event`, `bot`, `loop`) for a request to put in a composer. So the installed app looks at it once as it starts and
//! writes the current one over it.
//!
//! Only over a script of its own: a plain file whose every byte is a script an app wrote ([`WRITTEN`]), for this app or for one that is no
//! longer there. Another program's `mighty`, a link, a script with any edit, a newer app's script, and one that runs another app still on
//! this Mac stay as they are, and nothing is installed where nothing was.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::written::WRITTEN;
use super::{APP, NAME, app_path, folder, put, script};
use crate::host::Host;

/// No script an app wrote is near this long: a longer file is not read.
const LONGEST: u64 = 64 * 1024;

/// What [`refresh`] found or did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refreshed {
    /// No `mighty` there: the person never asked for it.
    NotInstalled,
    /// The current script for this app already.
    Current,
    /// An old script of the app's, now the current one.
    Replaced,
    /// Something else, left as it is: why, for the log.
    LeftAlone(&'static str),
}

/// Looks at the installed command off the start's way. Only the installed release on the default profile does: a development build must
/// not take the command over.
pub fn start(host: &Arc<Host>) {
    if host.smoke.is_some() || !host.may_change_machine() || !crate::startup::owns_registrations() {
        return;
    }
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from).filter(|home| home.is_absolute()) else { return };
    let host = host.clone();
    tauri::async_runtime::spawn_blocking(move || match refresh(&home, &app_path()) {
        Ok(Refreshed::NotInstalled | Refreshed::Current) => {}
        Ok(Refreshed::Replaced) => host.log.line("shell command: an older version's 'mighty' replaced with the current one"),
        Ok(Refreshed::LeftAlone(why)) => host.log.line(&format!("shell command: 'mighty' left as it is: {why}")),
        Err(error) => host.log.line(&format!("shell command: 'mighty' not refreshed: {error}")),
    });
}

/// The command under `home` made the current one for `app` when it is an old script of the app's own; its mode kept.
pub fn refresh(home: &Path, app: &Path) -> std::io::Result<Refreshed> {
    let folder = folder(home);
    let path = folder.join(NAME);
    let found = match std::fs::symlink_metadata(&path) {
        Ok(found) => found,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Refreshed::NotInstalled),
        Err(error) => return Err(error),
    };
    if !found.file_type().is_file() {
        return Ok(Refreshed::LeftAlone("a link or a folder, not a file"));
    }
    if found.len() > LONGEST {
        return Ok(Refreshed::LeftAlone("not a script Mighty Code wrote"));
    }
    let before = std::fs::read(&path)?;
    let Some(runs) = std::str::from_utf8(&before).ok().and_then(written_for) else {
        return Ok(Refreshed::LeftAlone("not a script Mighty Code wrote, or changed since"));
    };
    let current = format!("{}\n", script(app));
    if before == current.as_bytes() {
        return Ok(Refreshed::Current);
    }
    if runs.is_some_and(|other| another_app(&other, app)) {
        return Ok(Refreshed::LeftAlone("it runs another copy of the app"));
    }
    // The last look before the move: what changed meanwhile is someone else's.
    let unchanged = || {
        std::fs::symlink_metadata(&path).is_ok_and(|now| now.file_type().is_file()) && std::fs::read(&path).is_ok_and(|now| now == before)
    };
    Ok(if put(&folder, &current, Some(found.permissions()), unchanged)? {
        Refreshed::Replaced
    } else {
        Refreshed::LeftAlone("it changed meanwhile")
    })
}

/// Whether `text` is, to the last byte, a script an app wrote: None when it is not, else the app it runs (None for the ones from before
/// the control commands, which only open links).
fn written_for(text: &str) -> Option<Option<PathBuf>> {
    let text = text.strip_suffix('\n')?;
    WRITTEN.iter().find_map(|written| match written.split_once(APP) {
        None => (text == *written).then_some(None),
        Some((head, tail)) => unquoted(text.strip_prefix(head)?.strip_suffix(tail)?).map(Some),
    })
}

/// The path [`script`] quoted as `text`; None for anything it does not write.
fn unquoted(text: &str) -> Option<PathBuf> {
    let mut path = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => path.push(chars.next().filter(|c| "\"$`\\".contains(*c))?),
            '"' | '$' | '`' => return None,
            c if c.is_control() => return None,
            c => path.push(c),
        }
    }
    path.starts_with('/').then(|| PathBuf::from(path))
}

/// Whether `other` is an app still on this Mac that is not `app` (one that cannot be looked at counts as there).
fn another_app(other: &Path, app: &Path) -> bool {
    if other == app || !other.try_exists().unwrap_or(true) {
        return false;
    }
    !matches!((std::fs::canonicalize(other), std::fs::canonicalize(app)), (Ok(other), Ok(app)) if other == app)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};

    use super::super::{Installed, SCRIPT, install};
    use super::*;

    /// A home and an app of the test's own.
    struct Place {
        root: PathBuf,
        home: PathBuf,
        mighty: PathBuf,
        app: PathBuf,
    }

    impl Place {
        fn new() -> Place {
            let root = std::env::temp_dir().join(format!("mighty-refresh-{}-{}", std::process::id(), mighty_core::wire::new_id()));
            let (home, app) = (root.join("home"), root.join("My \"odd\" $APP").join("MightyCode"));
            std::fs::create_dir_all(folder(&home)).unwrap();
            std::fs::create_dir_all(app.parent().unwrap()).unwrap();
            std::fs::write(&app, "").unwrap();
            Place { mighty: folder(&home).join(NAME), root, home, app }
        }

        fn refresh(&self) -> Refreshed {
            refresh(&self.home, &self.app).unwrap()
        }

        /// `text` as the installed command stays byte for byte.
        fn stays(&self, text: &str, what: &str) {
            std::fs::write(&self.mighty, text).unwrap();
            assert!(matches!(self.refresh(), Refreshed::LeftAlone(_)), "{what}");
            assert_eq!(std::fs::read_to_string(&self.mighty).unwrap(), text, "{what}");
            assert_eq!(std::fs::read_dir(folder(&self.home)).unwrap().count(), 1, "{what}: nothing beside it");
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    /// `written` as an app at `app` installed it.
    fn installed(written: &str, app: &Path) -> String {
        format!("{}\n", script(app)).replace(&script(app), &written.replace(APP, &quoted(app)))
    }

    fn quoted(app: &Path) -> String {
        let (head, tail) = SCRIPT.split_once(APP).unwrap();
        script(app).strip_prefix(head).unwrap().strip_suffix(tail).unwrap().to_string()
    }

    #[test]
    fn the_current_script_is_the_last_one_written() {
        assert_eq!(
            *WRITTEN.last().unwrap(),
            SCRIPT,
            "SCRIPT changed: add it at the end of written.rs and leave the ones there as they are"
        );
    }

    #[test]
    fn every_script_an_earlier_version_wrote_becomes_the_current_one() {
        let place = Place::new();
        let current = format!("{}\n", script(&place.app));
        for (n, written) in WRITTEN[..WRITTEN.len() - 1].iter().enumerate() {
            for app in [&place.app, &place.root.join("gone.app/MightyCode")] {
                std::fs::write(&place.mighty, installed(written, app)).unwrap();
                std::fs::set_permissions(&place.mighty, std::fs::Permissions::from_mode(0o700)).unwrap();
                assert_eq!(place.refresh(), Refreshed::Replaced, "script {n}");
                assert_eq!(std::fs::read_to_string(&place.mighty).unwrap(), current, "script {n}");
                assert_eq!(std::fs::metadata(&place.mighty).unwrap().mode() & 0o7777, 0o700, "its mode is kept");
                assert_eq!(std::fs::read_dir(folder(&place.home)).unwrap().count(), 1, "no staged file left");
            }
        }
        // The current one is not written again.
        let inode = std::fs::metadata(&place.mighty).unwrap().ino();
        assert_eq!(place.refresh(), Refreshed::Current);
        assert_eq!(std::fs::metadata(&place.mighty).unwrap().ino(), inode);
        // The app moved: the current script for the old place runs nothing, so it is written for the new one.
        std::fs::write(&place.mighty, installed(SCRIPT, &place.root.join("gone.app/MightyCode"))).unwrap();
        assert_eq!(place.refresh(), Refreshed::Replaced);
        assert_eq!(std::fs::read_to_string(&place.mighty).unwrap(), current);
    }

    #[test]
    fn what_is_not_the_apps_own_script_is_left_alone() {
        let place = Place::new();
        place.stays("#!/bin/sh\necho another tool\n", "another program's");
        place.stays("", "an empty file");
        for written in WRITTEN {
            let ours = installed(written, &place.app);
            place.stays(&format!("{ours}# mine\n"), "a line added");
            place.stays(&ours.replace("exec open", "exec /usr/bin/open"), "a line edited");
            place.stays(ours.trim_end(), "the last newline gone");
            place.stays(&ours.replace("#!/bin/sh", "#!/bin/zsh"), "another shell");
        }
        let old = WRITTEN[WRITTEN.len() - 2];
        for path in ["/x\"; echo mine; echo \"", "$HOME/MightyCode", "relative/MightyCode", "/x\nmine"] {
            place.stays(&format!("{}\n", old.replace(APP, path)), path);
        }
        let other = place.root.join("other.app");
        std::fs::write(&other, "").unwrap();
        place.stays(&installed(old, &other), "a script for another app still there");
        place.stays(&installed(&SCRIPT.replace("|loop|", "|loop|later|"), &place.app), "a newer app's");
    }

    #[test]
    fn a_link_is_left_alone_even_to_the_apps_own_script() {
        let place = Place::new();
        let target = place.root.join("dotfiles-mighty");
        let ours = installed(WRITTEN[4], &place.app);
        std::fs::write(&target, &ours).unwrap();
        std::os::unix::fs::symlink(&target, &place.mighty).unwrap();
        assert!(matches!(place.refresh(), Refreshed::LeftAlone(_)));
        assert!(std::fs::symlink_metadata(&place.mighty).unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read_to_string(&target).unwrap(), ours);
    }

    #[test]
    fn a_command_never_asked_for_is_not_installed() {
        let place = Place::new();
        assert_eq!(place.refresh(), Refreshed::NotInstalled);
        assert!(!place.mighty.exists());
        std::fs::remove_dir_all(&place.home).unwrap();
        assert_eq!(place.refresh(), Refreshed::NotInstalled);
        assert!(!place.home.exists(), "no folder made either");
    }

    #[test]
    fn what_the_menu_installs_is_current() {
        let place = Place::new();
        assert!(matches!(install(&place.home, false).unwrap(), Installed::Written(_)));
        assert_eq!(refresh(&place.home, &app_path()).unwrap(), Refreshed::Current);
    }

    #[test]
    fn a_folder_that_cannot_be_written_is_an_error_and_changes_nothing() {
        let place = Place::new();
        let ours = installed(WRITTEN[5], &place.app);
        std::fs::write(&place.mighty, &ours).unwrap();
        std::fs::set_permissions(folder(&place.home), std::fs::Permissions::from_mode(0o500)).unwrap();
        let outcome = refresh(&place.home, &place.app);
        std::fs::set_permissions(folder(&place.home), std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(outcome.is_err());
        assert_eq!(std::fs::read_to_string(&place.mighty).unwrap(), ours);
    }
}
