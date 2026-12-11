//! MC-325: the Codex chat each shell pane reopens when it is restored (mighty-terminal's `resume`), kept by the host in
//! `<data dir>/terminal-resume.json` (0600): `{"version":1,"panes":{"<pane id>":{program, threadId, noDaemon?, cwd?, sha256, savedAt}}}`.
//!
//! It is the host's own file, not the pane's saved state: the state's panes are written whole to the page, the phone and a remote
//! mirror, and none of them needs a program path or a thread id. No pane's token is ever in it (tokens live only in memory and in
//! each shell's environment). A pane's entry goes when the pane leaves the state; at most [`LIMIT`] are kept, the oldest going first.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard};

use mighty_terminal::resume::Registration;
use serde::{Deserialize, Serialize};

const FILE: &str = "terminal-resume.json";
/// The most panes kept.
const LIMIT: usize = 64;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    #[serde(flatten)]
    registration: Registration,
    #[serde(default)]
    saved_at: i64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
struct Store {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    panes: BTreeMap<String, Entry>,
}

/// The store as last read or written, with the file it is.
static STORE: LazyLock<Mutex<Option<(PathBuf, Store)>>> = LazyLock::new(Default::default);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn read(path: &Path) -> Store {
    std::fs::read(path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

fn write(path: &Path, store: &Store) {
    let Ok(bytes) = serde_json::to_vec_pretty(store) else { return };
    if mighty_core::automation::write_atomic(path, &bytes).is_ok() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
        }
    }
}

/// Runs `edit` over the store of `data_dir` (read the first time) and writes it when `edit` says it changed.
fn with_store<T>(data_dir: &Path, edit: impl FnOnce(&mut Store) -> (T, bool)) -> T {
    let path = data_dir.join(FILE);
    let mut slot = lock(&STORE);
    if slot.as_ref().is_none_or(|(held, _)| *held != path) {
        *slot = Some((path.clone(), read(&path)));
    }
    let (_, store) = slot.as_mut().expect("just set");
    let (out, changed) = edit(store);
    if changed {
        store.version = 1;
        write(&path, store);
    }
    out
}

/// The registration kept for `pane`.
pub fn get(data_dir: &Path, pane: &str) -> Option<Registration> {
    with_store(data_dir, |store| (store.panes.get(pane).map(|entry| entry.registration.clone()), false))
}

/// `pane`'s registration from now on (None: the pane has none).
pub fn set(data_dir: &Path, pane: &str, registration: Option<Registration>) {
    with_store(data_dir, |store| {
        let changed = match registration {
            Some(registration) => {
                let same = store.panes.get(pane).is_some_and(|entry| entry.registration == registration);
                if !same {
                    let saved_at =
                        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or_default();
                    store.panes.insert(pane.to_string(), Entry { registration, saved_at });
                    while store.panes.len() > LIMIT {
                        let oldest = store
                            .panes
                            .iter()
                            .filter(|(id, _)| id.as_str() != pane)
                            .min_by_key(|(_, entry)| entry.saved_at)
                            .map(|(id, _)| id.clone());
                        let Some(oldest) = oldest else { break };
                        store.panes.remove(&oldest);
                    }
                }
                !same
            }
            None => store.panes.remove(pane).is_some(),
        };
        ((), changed)
    });
}

/// The panes that left the state lose their entries.
pub fn forget<'a>(data_dir: &Path, panes: impl IntoIterator<Item = &'a str>) {
    with_store(data_dir, |store| {
        let before = store.panes.len();
        for pane in panes {
            store.panes.remove(pane);
        }
        ((), store.panes.len() != before)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use mighty_terminal::resume::ResumeCommand;

    /// One test for the whole store: it is one process-wide cache, so the steps run in order.
    #[test]
    fn registrations_round_trip_through_the_file_without_any_token_and_go_with_their_panes() {
        let dir = std::env::temp_dir().join(format!("mighty-terminal-resume-store-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let registration = Registration {
            command: ResumeCommand {
                program: "/opt/homebrew/Caskroom/codex/0.176.0/codex-aarch64-apple-darwin".into(),
                thread_id: "0199a213-81c0-7800-8aa1-bbab2a035a53".into(),
                no_daemon: false,
                cwd: Some("/Users/me/app".into()),
            },
            sha256: "ab".repeat(32),
        };
        assert_eq!(get(&dir, "p1"), None);
        set(&dir, "p1", Some(registration.clone()));
        set(&dir, "p2", Some(registration.clone()));
        assert_eq!(get(&dir, "p1"), Some(registration.clone()));

        let text = std::fs::read_to_string(dir.join(FILE)).unwrap();
        assert!(text.contains("\"threadId\"") && text.contains("\"sha256\"") && !text.contains("TOKEN") && !text.contains("mac"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(dir.join(FILE)).unwrap().permissions().mode() & 0o777, 0o600);
        }
        // Read back from the file, as the next app does.
        *lock(&STORE) = None;
        assert_eq!(get(&dir, "p1"), Some(registration.clone()));

        set(&dir, "p1", None);
        assert_eq!(get(&dir, "p1"), None);
        forget(&dir, ["p2"]);
        *lock(&STORE) = None;
        assert_eq!(get(&dir, "p2"), None);

        for n in 0..LIMIT + 5 {
            set(&dir, &format!("many-{n}"), Some(registration.clone()));
        }
        let kept = read(&dir.join(FILE)).panes;
        assert_eq!(kept.len(), LIMIT, "at most {LIMIT} panes kept");
        assert!(kept.contains_key(&format!("many-{}", LIMIT + 4)), "never the one just set");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
