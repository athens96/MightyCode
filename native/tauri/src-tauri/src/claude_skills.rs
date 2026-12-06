//! MC-258: the Claude Code skills the Mighty Code team makes, installed into the user's own Claude Code when the app starts.
//!
//! The builds put the repository's marketplace (`.claude-plugin/` and `claude-plugins/`) into the app as `claude-marketplace`: beside
//! the exe on Windows, in `Contents/Resources` on the Mac. A while after the app starts, and only where the app may change the
//! machine, each shipped plugin whose version is not the one recorded in `<data>/claude-skills.json` is installed or updated at user
//! scope (mighty-updates `plugins::bundled`). The marketplace is registered from a copy in `<data>/claude-marketplace`, a path that
//! stays put when the app is updated or moved. No Claude CLI yet: nothing is recorded, so the next start tries again.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use mighty_updates::plugins::bundled;

use crate::host::Host;

/// The folder the builds put the marketplace in.
const BUNDLE_FOLDER: &str = "claude-marketplace";
/// How long after the start the install waits, so it does not compete with the app's own start.
const START_DELAY: Duration = Duration::from_secs(20);
/// How long it waits before trying again while another plugin operation runs, and how many times.
const BUSY_RETRY: Duration = Duration::from_secs(60);
const BUSY_TRIES: usize = 10;

/// The shipped marketplace: beside the exe, in the Mac bundle's resources, else (a development build only) the repository itself.
fn bundled_marketplace() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok();
    let beside = exe.as_ref().and_then(|exe| exe.parent().map(|dir| dir.join(BUNDLE_FOLDER)));
    let in_bundle = exe
        .as_deref()
        .and_then(mighty_updates::app_update::stage_mac::bundle_of)
        .map(|bundle| bundle.join("Contents").join("Resources").join(BUNDLE_FOLDER));
    #[cfg(debug_assertions)]
    let repository = Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..").join(".."));
    #[cfg(not(debug_assertions))]
    let repository: Option<PathBuf> = None;
    first_marketplace([beside, in_bundle, repository])
}

fn first_marketplace(candidates: [Option<PathBuf>; 3]) -> Option<PathBuf> {
    candidates.into_iter().flatten().find(|dir| dir.join(bundled::MANIFEST_FOLDER).join("marketplace.json").is_file())
}

/// Starts the install a while after the app starts (never in a smoke or where the app may not change the machine).
pub fn start(host: &Arc<Host>, data_dir: &Path) {
    if host.smoke.is_some() || !host.may_change_machine() {
        return;
    }
    let (host, data_dir) = (host.clone(), data_dir.to_path_buf());
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(START_DELAY).await;
        if host.closing() {
            return;
        }
        if let Err(error) = install(&host, &data_dir).await {
            host.log.line(&format!("claude-skills: {error}"));
        }
    });
}

async fn install(host: &Host, data_dir: &Path) -> Result<(), String> {
    let Some(source) = bundled_marketplace() else { return Ok(()) };
    let market = bundled::read(&source)?;
    let record_path = data_dir.join("claude-skills.json");
    let mut record = bundled::load_record(&record_path);
    let pending: Vec<String> = market.pending(&record).iter().map(|p| p.name.clone()).collect();
    if pending.is_empty() {
        return Ok(());
    }
    let copy = data_dir.join(BUNDLE_FOLDER);
    let (from, to) = (source.clone(), copy.clone());
    tauri::async_runtime::spawn_blocking(move || bundled::copy(&from, &to))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("copy to {}: {e}", copy.display()))?;
    let dir = copy.to_string_lossy().into_owned();
    for _ in 0..BUSY_TRIES {
        if host.closing() {
            return Ok(());
        }
        let Some(result) = crate::updates::install_bundled_plugins(host, &dir, &market, &pending).await else {
            return Ok(());
        };
        match result.status.as_str() {
            "busy" => tokio::time::sleep(BUSY_RETRY).await,
            "skipped" | "cancelled" => return Ok(()),
            _ => {
                for name in &result.installed {
                    if let Some(plugin) = market.plugins.iter().find(|p| &p.name == name) {
                        record.insert(plugin.name.clone(), plugin.version.clone());
                    }
                }
                if !result.installed.is_empty() {
                    bundled::save_record(&record_path, &record).map_err(|e| format!("record: {e}"))?;
                }
                host.log.line(&format!(
                    "claude-skills: {} (installed: {}; failed: {}) {}",
                    result.status,
                    result.installed.join(", "),
                    result.failed.join(", "),
                    result.detail
                ));
                return Ok(());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_folder_with_a_marketplace_wins() {
        let base = std::env::temp_dir().join(format!("mighty-claude-skills-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (empty, market, other) = (base.join("empty"), base.join("market"), base.join("other"));
        for dir in [&empty, &market, &other] {
            std::fs::create_dir_all(dir).unwrap();
        }
        for dir in [&market, &other] {
            std::fs::create_dir_all(dir.join(".claude-plugin")).unwrap();
            std::fs::write(dir.join(".claude-plugin/marketplace.json"), "{}").unwrap();
        }
        assert_eq!(first_marketplace([Some(empty.clone()), Some(market.clone()), Some(other)]), Some(market));
        assert_eq!(first_marketplace([None, Some(empty), None]), None);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[cfg(debug_assertions)]
    #[test]
    fn a_development_build_finds_the_repository_marketplace() {
        let found = bundled_marketplace().expect("the repository is a marketplace");
        let market = bundled::read(&found).unwrap();
        assert_eq!(market.name, "mightycode");
        assert!(market.plugins.iter().any(|p| p.name == "mighty-workflow"));
    }
}
