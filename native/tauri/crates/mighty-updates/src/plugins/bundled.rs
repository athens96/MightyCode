//! MC-258: the Claude Code plugins the app ships, installed into the user's own Claude Code.
//!
//! The repository is a plugin marketplace (`.claude-plugin/marketplace.json`, plugins under `claude-plugins/`), and the builds put
//! those two folders into the app as `claude-marketplace`. When the app starts and a shipped plugin's version differs from the one it
//! last installed, the app copies the marketplace into its own data folder (a path that does not move when the app is updated or
//! moved) and runs, through the reader's CLI ([`super::ClaudePluginReader::install_bundled`]):
//!
//! ```text
//! claude plugin marketplace add <copy> --scope user      (or `plugin marketplace update <name>` when it is registered)
//! claude plugin install <plugin>@<name> --scope user --json   (or `plugin update … --scope user --json` when it is installed)
//! ```
//!
//! A version it already installed is never installed again, so a plugin the user removed stays removed until a new version ships.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::Value;

/// The two folders of the marketplace, as the repository and the app's `claude-marketplace` both hold them.
pub const MANIFEST_FOLDER: &str = ".claude-plugin";
pub const PLUGINS_FOLDER: &str = "claude-plugins";
/// The largest manifest read (marketplace or plugin).
const MANIFEST_CAP: u64 = 256 * 1024;

/// One plugin the shipped marketplace lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BundledPlugin {
    pub name: String,
    pub version: String,
}

/// The shipped marketplace: its name and its plugins, each with the version its own `plugin.json` gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BundledMarketplace {
    pub name: String,
    pub plugins: Vec<BundledPlugin>,
}

impl BundledMarketplace {
    /// `name@marketplace`.
    pub fn plugin_id(&self, plugin: &str) -> String {
        format!("{plugin}@{}", self.name)
    }

    /// The plugins whose shipped version is not the one `installed` records.
    pub fn pending<'a>(&'a self, installed: &BTreeMap<String, String>) -> Vec<&'a BundledPlugin> {
        self.plugins.iter().filter(|p| installed.get(&p.name) != Some(&p.version)).collect()
    }
}

/// What the install did: the plugins installed or updated, those that failed, and why it stopped early when it did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BundledInstallResult {
    /// "succeeded", "failed", "skipped" (no usable Claude CLI: try again on the next start), "busy" or "cancelled".
    pub status: String,
    pub detail: String,
    pub installed: Vec<String>,
    pub failed: Vec<String>,
}

impl BundledInstallResult {
    pub fn new(status: &str, detail: impl Into<String>) -> BundledInstallResult {
        BundledInstallResult { status: status.into(), detail: detail.into(), ..BundledInstallResult::default() }
    }
}

/// A plugin or marketplace name the CLI arguments may carry: 1–64 of `a-z 0-9 - _ .`, not starting with `-` or `.`.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && !name.starts_with(['-', '.'])
        && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_' | b'.'))
}

fn manifest(path: &Path) -> Result<Value, String> {
    let size = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?.len();
    if size > MANIFEST_CAP {
        return Err(format!("{}: larger than {MANIFEST_CAP} bytes", path.display()));
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Reads the marketplace in `root` (a folder holding `.claude-plugin/marketplace.json`). Only plugins whose `source` is a relative
/// folder under `claude-plugins/` are taken; a plugin without a `version` in its `plugin.json` is "0".
pub fn read(root: &Path) -> Result<BundledMarketplace, String> {
    let market = manifest(&root.join(MANIFEST_FOLDER).join("marketplace.json"))?;
    let name = market.get("name").and_then(Value::as_str).unwrap_or_default().to_string();
    if !valid_name(&name) {
        return Err(format!("marketplace name {name:?} is not allowed"));
    }
    let mut plugins = Vec::new();
    for entry in market.get("plugins").and_then(Value::as_array).into_iter().flatten() {
        let plugin = entry.get("name").and_then(Value::as_str).unwrap_or_default();
        let source = entry.get("source").and_then(Value::as_str).unwrap_or_default();
        let Some(folder) = source.strip_prefix("./") else { continue };
        let parts: Vec<&str> = folder.split('/').filter(|p| !p.is_empty()).collect();
        if !valid_name(plugin) || parts.first() != Some(&PLUGINS_FOLDER) || parts.iter().any(|p| matches!(*p, "." | "..")) {
            continue;
        }
        let dir = parts.iter().fold(root.to_path_buf(), |dir, part| dir.join(part));
        let Ok(manifest) = manifest(&dir.join(MANIFEST_FOLDER).join("plugin.json")) else { continue };
        let version = manifest.get("version").and_then(Value::as_str).unwrap_or("0").to_string();
        plugins.push(BundledPlugin { name: plugin.to_string(), version });
    }
    Ok(BundledMarketplace { name, plugins })
}

/// Puts a fresh copy of the marketplace's two folders from `from` into `to` (whatever `to` held is replaced). Links are not followed
/// or copied.
pub fn copy(from: &Path, to: &Path) -> io::Result<()> {
    if to.exists() {
        std::fs::remove_dir_all(to)?;
    }
    std::fs::create_dir_all(to)?;
    for folder in [MANIFEST_FOLDER, PLUGINS_FOLDER] {
        let source = from.join(folder);
        if source.is_dir() {
            copy_tree(&source, &to.join(folder))?;
        }
    }
    Ok(())
}

fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let target = to.join(entry.file_name());
        if kind.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else if kind.is_file() {
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

/// The record of what the app installed: `{"installed": {"<plugin>": "<version>"}}` in `path`; empty when missing or unreadable.
pub fn load_record(path: &Path) -> BTreeMap<String, String> {
    let Ok(value) = manifest(path) else { return BTreeMap::new() };
    value
        .get("installed")
        .and_then(Value::as_object)
        .map(|o| o.iter().filter_map(|(k, v)| v.as_str().map(|v| (k.clone(), v.to_string()))).collect())
        .unwrap_or_default()
}

/// Writes the record (through a temporary file beside it, then a rename).
pub fn save_record(path: &Path, installed: &BTreeMap<String, String>) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(&serde_json::json!({ "installed": installed }))?;
    let temporary: PathBuf = path.with_extension("json.tmp");
    std::fs::write(&temporary, text)?;
    std::fs::rename(&temporary, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mighty-bundled-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn marketplace(root: &Path) {
        write(
            &root.join(".claude-plugin/marketplace.json"),
            r#"{"name":"mightycode","plugins":[
                {"name":"mighty-workflow","source":"./claude-plugins/mighty-workflow"},
                {"name":"outside","source":"./elsewhere/outside"},
                {"name":"escape","source":"./claude-plugins/../x"},
                {"name":"remote","source":{"source":"github","repo":"a/b"}},
                {"name":"Bad Name","source":"./claude-plugins/bad"}]}"#,
        );
        write(&root.join("claude-plugins/mighty-workflow/.claude-plugin/plugin.json"), r#"{"name":"mighty-workflow","version":"0.1.0"}"#);
        write(&root.join("claude-plugins/mighty-workflow/skills/a/SKILL.md"), "# a");
        write(&root.join("elsewhere/outside/.claude-plugin/plugin.json"), r#"{"version":"1"}"#);
    }

    #[test]
    fn reads_only_local_plugins_under_the_plugins_folder() {
        let root = temp("read");
        marketplace(&root);
        let market = read(&root).unwrap();
        assert_eq!(market.name, "mightycode");
        assert_eq!(market.plugins, vec![BundledPlugin { name: "mighty-workflow".into(), version: "0.1.0".into() }]);
        assert_eq!(market.plugin_id("mighty-workflow"), "mighty-workflow@mightycode");
    }

    #[test]
    fn pending_skips_the_version_already_installed() {
        let market = BundledMarketplace {
            name: "m".into(),
            plugins: vec![BundledPlugin { name: "a".into(), version: "1".into() }, BundledPlugin { name: "b".into(), version: "2".into() }],
        };
        let installed = BTreeMap::from([("a".to_string(), "1".to_string()), ("b".to_string(), "1".to_string())]);
        let names: Vec<&str> = market.pending(&installed).iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["b"]);
        assert_eq!(market.pending(&BTreeMap::new()).len(), 2);
    }

    #[test]
    fn copy_takes_the_two_folders_only_and_replaces_the_old_copy() {
        let root = temp("copy-from");
        marketplace(&root);
        write(&root.join("README.md"), "not copied");
        let to = temp("copy-to");
        write(&to.join("stale.txt"), "old");
        copy(&root, &to).unwrap();
        assert!(to.join(".claude-plugin/marketplace.json").is_file());
        assert!(to.join("claude-plugins/mighty-workflow/skills/a/SKILL.md").is_file());
        assert!(!to.join("README.md").exists() && !to.join("stale.txt").exists() && !to.join("elsewhere").exists());
        assert_eq!(read(&to).unwrap().plugins.len(), 1);
    }

    #[test]
    fn record_round_trips_and_a_missing_one_is_empty() {
        let dir = temp("record");
        let path = dir.join("claude-skills.json");
        assert!(load_record(&path).is_empty());
        let installed = BTreeMap::from([("mighty-workflow".to_string(), "0.1.0".to_string())]);
        save_record(&path, &installed).unwrap();
        assert_eq!(load_record(&path), installed);
    }

    #[test]
    fn names_are_checked() {
        assert!(valid_name("mighty-workflow") && valid_name("a.b_c"));
        assert!(!valid_name("") && !valid_name("-x") && !valid_name(".x") && !valid_name("A") && !valid_name("a b") && !valid_name("a/b"));
    }
}
