//! MC-592: what a folder makes Claude Code run by itself (its hooks, its `.mcp.json` servers, the commands and variables of its settings).
//!
//! The app's runs are `claude --print`, which never asks whether a folder is trusted: it starts all of that at once. So before a run the
//! folder is read here ([`scan`]) from where Claude Code reads it, the app is asked whether a person allowed exactly that
//! ([`RepoGate`]), and a run whose folder was not allowed leaves it out ([`LeaveOut`]).
//!
//! Where Claude Code 2.1.355 reads (checked with the CLI alone, in folders made for it):
//! - `.claude/settings.json`: the folder it starts in, no other.
//! - `.claude/settings.local.json`: that folder, the repository's root, and for a worktree the main checkout's root.
//! - `.mcp.json`: that folder and every folder above it, past the repository's root too.
//! - `.claude/skills`, `.claude/commands`: that folder up to the repository's root, and the main checkout's root. Their front matter may
//!   hold hooks, which run once Claude uses the skill.
//!
//! Leaving out: `--setting-sources user` is the one switch that drops all of it and keeps the person's own hooks and servers, the app's
//! plugin and its servers (`disableAllHooks` stops the app's plugin too, and no server). It also drops the folder's `CLAUDE.md` and its
//! deny and ask rules, which [`LeaveOut`] gives back: the first with `--add-dir`, the second in `--settings`.

use std::collections::BTreeMap;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use mighty_core::model::Workspace;
use mighty_platform::BoxFuture;
use serde_json::{Map, Value, json};
use sha2::{Digest as _, Sha256};

use crate::text_json;

/// A settings or server file larger than this is not read: it counts as found, and cannot be allowed.
const MAXIMUM_FILE_BYTES: u64 = 2 * 1024 * 1024;
/// How much of a skill's file is read for its front matter.
const FRONT_MATTER_BYTES: u64 = 64 * 1024;
/// The skill and command files looked at in one folder; more than that counts as found, and cannot be allowed.
const MAXIMUM_SKILL_FILES: usize = 4000;
/// The deny and ask rules a left-out run is given, in all: an argument has a limit (32 KiB for the whole line on Windows).
const MAXIMUM_RULE_BYTES: usize = 8 * 1024;

/// The settings that name a command Claude Code runs, besides `hooks`. `statusLine` is not here: a `--print` run draws none, and the
/// app's own status line has an approval of its own.
const COMMAND_KEYS: [&str; 6] =
    ["apiKeyHelper", "awsAuthRefresh", "awsCredentialExport", "gcpAuthRefresh", "otelHeadersHelper", "proxyAuthHelper"];
/// Makes `--add-dir` read the folder's `CLAUDE.md` and rules.
const ADDED_FOLDER_MEMORY: &str = "CLAUDE_CODE_ADDITIONAL_DIRECTORIES_CLAUDE_MD";

/// What one line of a source is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemKind {
    Hook,
    Server,
    Helper,
    Environment,
    Plugin,
    Marketplace,
    Skill,
    /// A file that could not be read or understood.
    Unreadable,
}

impl ItemKind {
    pub fn name(self) -> &'static str {
        match self {
            ItemKind::Hook => "hook",
            ItemKind::Server => "server",
            ItemKind::Helper => "helper",
            ItemKind::Environment => "env",
            ItemKind::Plugin => "plugin",
            ItemKind::Marketplace => "marketplace",
            ItemKind::Skill => "skill",
            ItemKind::Unreadable => "unreadable",
        }
    }
}

/// One thing that would run: what it is called and what runs, as the repository wrote it (not safe to draw before [`visible`]), and the
/// names whose values are held back (variables, headers).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub kind: ItemKind,
    pub name: String,
    pub detail: String,
    pub hidden: Vec<String>,
}

/// One file that makes something run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub path: PathBuf,
    /// Of what would run in it, not of the whole file: a permission rule added to `settings.local.json` changes nothing here. None:
    /// the file could not be read, so there is nothing a person could allow.
    pub hash: Option<String>,
    pub items: Vec<Item>,
}

/// What [`scan`] found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    pub sources: Vec<Source>,
    /// The folder's own deny and ask rules, which a run that leaves the rest out still keeps.
    pub deny: Vec<String>,
    pub ask: Vec<String>,
}

impl Found {
    /// A folder that could not be looked at: something is there, and nothing of it can be allowed.
    pub fn unknown(folder: &Path) -> Found {
        Found { sources: vec![unreadable(folder, None)], ..Found::default() }
    }

    pub fn is_empty(&self) -> bool {
        self.sources.is_empty()
    }

    /// Every source's hash; None when one has none.
    pub fn hashes(&self) -> Option<Vec<String>> {
        self.sources.iter().map(|source| source.hash.clone()).collect()
    }
}

/// The person's own places, which are never a repository's.
#[derive(Debug, Clone, Default)]
pub struct Own {
    pub home: Option<PathBuf>,
    /// Claude Code's folder (`CLAUDE_CONFIG_DIR`, else `<home>/.claude`).
    pub config: Option<PathBuf>,
}

impl Own {
    /// As the run's CLI finds them.
    pub fn of(environment: &BTreeMap<String, String>) -> Own {
        let value = |name: &str| {
            environment.iter().find(|(key, value)| key.eq_ignore_ascii_case(name) && !value.is_empty()).map(|(_, v)| PathBuf::from(v))
        };
        let home = value(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
        Own { config: value("CLAUDE_CONFIG_DIR").or_else(|| home.as_ref().map(|h| h.join(".claude"))), home }
    }

    fn resolved(&self) -> Own {
        let real = |path: &Option<PathBuf>| path.as_ref().map(|p| std::fs::canonicalize(p).unwrap_or_else(|_| p.clone()));
        Own { home: real(&self.home), config: real(&self.config) }
    }

    /// Whether what `folder` holds for Claude Code is the person's own (their home, or the folder their settings are in).
    fn holds(&self, folder: &Path) -> bool {
        self.home.as_deref() == Some(folder) || self.config.as_deref() == Some(&folder.join(".claude"))
    }
}

/// What Claude Code started in `folder` would run by itself. Reads files only; blocking.
pub fn scan(folder: &Path, own: &Own) -> Found {
    let own = own.resolved();
    let folder = std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
    let root = repository_root(&folder);
    let main = root.as_deref().and_then(main_checkout);
    let mut found = Found::default();

    if !own.holds(&folder) {
        settings(&folder.join(".claude").join("settings.json"), &mut found);
    }
    let mut local: Vec<&Path> = vec![&folder];
    local.extend(root.as_deref());
    local.extend(main.as_deref());
    let mut seen: Vec<&Path> = vec![];
    for place in local {
        if !seen.contains(&place) && !own.holds(place) {
            seen.push(place);
            settings(&place.join(".claude").join("settings.local.json"), &mut found);
        }
    }
    for place in folder.ancestors().filter(|place| !own.holds(place)) {
        servers(&place.join(".mcp.json"), &mut found);
    }
    let mut skilled: Vec<&Path> = match root.as_deref() {
        Some(root) => folder.ancestors().take_while(|place| place.starts_with(root)).collect(),
        None => vec![&folder],
    };
    skilled.extend(main.as_deref().filter(|main| !folder.starts_with(main)));
    for place in skilled.into_iter().filter(|place| !own.holds(place)) {
        for name in ["skills", "commands"] {
            skills(&place.join(".claude").join(name), &mut found);
        }
    }
    found
}

/// The nearest folder up from `folder` with a `.git`.
fn repository_root(folder: &Path) -> Option<PathBuf> {
    folder.ancestors().find(|place| std::fs::symlink_metadata(place.join(".git")).is_ok()).map(Path::to_path_buf)
}

/// The main checkout of the worktree at `root` (its `.git` a file naming the main one's `.git/worktrees/<name>`); None for any other.
fn main_checkout(root: &Path) -> Option<PathBuf> {
    let Read::Bytes(bytes) = read(&root.join(".git")) else { return None };
    let text = String::from_utf8_lossy(&bytes);
    let directory = root.join(text.trim().strip_prefix("gitdir:")?.trim());
    let Read::Bytes(common) = read(&directory.join("commondir")) else { return None };
    let common = std::fs::canonicalize(directory.join(String::from_utf8_lossy(&common).trim())).ok()?;
    (common.file_name()? == ".git").then(|| common.parent().map(Path::to_path_buf)).flatten()
}

enum Read {
    Missing,
    Refused,
    Bytes(Vec<u8>),
}

/// The file at `path`, through links as Claude Code reads it. Only a file that is not there is `Missing`.
fn read(path: &Path) -> Read {
    let missing = |error: &std::io::Error| matches!(error.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory);
    match std::fs::metadata(path) {
        // A link that leads nowhere is not there for Claude Code either.
        Err(error) => return if missing(&error) { Read::Missing } else { Read::Refused },
        Ok(meta) if !meta.is_file() || meta.len() > MAXIMUM_FILE_BYTES => return Read::Refused,
        Ok(_) => {}
    }
    let mut bytes = vec![];
    match std::fs::File::open(path).and_then(|file| file.take(MAXIMUM_FILE_BYTES + 1).read_to_end(&mut bytes)) {
        Ok(_) if bytes.len() as u64 <= MAXIMUM_FILE_BYTES => Read::Bytes(bytes),
        Ok(_) => Read::Refused,
        Err(error) if missing(&error) => Read::Missing,
        Err(_) => Read::Refused,
    }
}

/// `value` with every object's keys in order, so the same content has one text.
fn ordered(value: &Value) -> Value {
    match value {
        Value::Object(fields) => {
            let sorted: BTreeMap<&String, Value> = fields.iter().map(|(key, value)| (key, ordered(value))).collect();
            Value::Object(sorted.into_iter().map(|(key, value)| (key.clone(), value)).collect())
        }
        Value::Array(items) => Value::Array(items.iter().map(ordered).collect()),
        other => other.clone(),
    }
}

fn hash(kind: &str, content: &[u8]) -> String {
    let mut digest = Sha256::new();
    digest.update(kind.as_bytes());
    digest.update([0]);
    digest.update(content);
    digest.finalize().iter().map(|byte| format!("{byte:02x}")).collect()
}

fn hash_of(kind: &str, value: &Value) -> String {
    hash(kind, text_json::wire(&ordered(value)).as_bytes())
}

/// The object `path` holds; None when it is not there, or when it was put in `found` as a file that cannot be understood.
fn object(path: &Path, found: &mut Found) -> Option<Map<String, Value>> {
    let hash = match read(path) {
        Read::Missing => return None,
        Read::Refused => None,
        Read::Bytes(bytes) => {
            let text = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
            if text.iter().all(u8::is_ascii_whitespace) {
                return None;
            }
            match serde_json::from_slice(text) {
                Ok(Value::Object(fields)) => return Some(fields),
                _ => Some(hash("unreadable", &bytes)),
            }
        }
    };
    found.sources.push(unreadable(path, hash));
    None
}

fn unreadable(path: &Path, hash: Option<String>) -> Source {
    let item = Item { kind: ItemKind::Unreadable, name: String::new(), detail: String::new(), hidden: vec![] };
    Source { path: path.to_path_buf(), hash, items: vec![item] }
}

/// Whether a setting has something in it.
fn filled(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(false) => false,
        Value::String(text) => !text.trim().is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(fields) => !fields.is_empty(),
        _ => true,
    }
}

fn settings(path: &Path, found: &mut Found) {
    let Some(fields) = object(path, found) else { return };
    if let Some(rules) = fields.get("permissions") {
        let list =
            |name: &str| rules.get(name).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_string);
        found.deny.extend(list("deny"));
        found.ask.extend(list("ask"));
    }
    let mut kept = Map::new();
    let mut items = vec![];
    for (key, value) in &fields {
        let made: Vec<Item> = match key.as_str() {
            "hooks" => hooks(value),
            "env" if filled(value) => {
                let names = value.as_object().map(|v| v.keys().cloned().collect()).unwrap_or_default();
                vec![Item { kind: ItemKind::Environment, name: String::new(), detail: String::new(), hidden: names }]
            }
            "enabledPlugins" => named(value, ItemKind::Plugin),
            "extraKnownMarketplaces" => named(value, ItemKind::Marketplace),
            // A helper of a later Claude Code is named as today's are.
            _ if filled(value) && (COMMAND_KEYS.contains(&key.as_str()) || key.ends_with("Helper") || key.ends_with("AuthRefresh")) => {
                let detail = value.as_str().map_or_else(|| text_json::wire(value), str::to_string);
                vec![Item { kind: ItemKind::Helper, name: key.clone(), detail, hidden: vec![] }]
            }
            _ => vec![],
        };
        if !made.is_empty() {
            kept.insert(key.clone(), value.clone());
            items.extend(made);
        }
    }
    if !items.is_empty() {
        found.sources.push(Source { path: path.to_path_buf(), hash: Some(hash_of("settings", &Value::Object(kept))), items });
    }
}

/// The plugins a repository turns on, or the marketplaces it adds.
fn named(value: &Value, kind: ItemKind) -> Vec<Item> {
    let fields = value.as_object().into_iter().flatten().filter(|(_, value)| filled(value));
    fields
        .map(|(name, value)| {
            let detail = if value.is_boolean() { String::new() } else { text_json::wire(&masked(value)) };
            Item { kind, name: name.clone(), detail, hidden: vec![] }
        })
        .collect()
}

fn hooks(value: &Value) -> Vec<Item> {
    let mut items = vec![];
    let mut add = |name: String, hook: &Value| {
        let (detail, hidden) = command_of(hook);
        items.push(Item { kind: ItemKind::Hook, name, detail, hidden });
    };
    let Some(events) = value.as_object() else {
        if filled(value) {
            add(String::new(), value);
        }
        return items;
    };
    for (event, groups) in events {
        let Some(groups) = groups.as_array() else {
            if filled(groups) {
                add(event.clone(), groups);
            }
            continue;
        };
        for group in groups {
            let matcher = group.get("matcher").and_then(Value::as_str).filter(|m| !m.is_empty() && *m != "*");
            let name = matcher.map_or_else(|| event.clone(), |matcher| format!("{event} ({matcher})"));
            match group.get("hooks").and_then(Value::as_array) {
                Some(hooks) => hooks.iter().for_each(|hook| add(name.clone(), hook)),
                None => add(name, group),
            }
        }
    }
    items
}

/// What a hook or a server runs, in one text, and the names whose values it holds back.
fn command_of(value: &Value) -> (String, Vec<String>) {
    let text = |name: &str| value.get(name).and_then(Value::as_str).filter(|t| !t.trim().is_empty());
    let hidden: Vec<String> = ["env", "headers"]
        .iter()
        .filter_map(|name| value.get(*name).and_then(Value::as_object))
        .flat_map(|fields| fields.keys().cloned())
        .collect();
    let mut lines = vec![];
    if let Some(command) = text("command") {
        let mut line = command.to_string();
        for argument in value.get("args").and_then(Value::as_array).into_iter().flatten() {
            line.push(' ');
            line.push_str(&argument.as_str().map_or_else(|| text_json::wire(argument), quoted));
        }
        lines.push(line);
    }
    lines.extend(text("url").map(without_secrets));
    lines.extend(text("prompt").map(str::to_string));
    lines.extend(text("headersHelper").map(|helper| format!("headersHelper: {helper}")));
    if lines.is_empty() {
        lines.push(text_json::wire(&masked(value)));
    }
    (lines.join("\n"), hidden)
}

/// An argument as it would be told from the next one.
fn quoted(argument: &str) -> String {
    let plain = !argument.is_empty() && !argument.contains(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '\\'));
    if plain { argument.to_string() } else { text_json::wire(&json!(argument)) }
}

/// An address without what may be a password or a key in it.
fn without_secrets(address: &str) -> String {
    let Ok(mut url) = url::Url::parse(address) else { return address.to_string() };
    if url.password().is_none() && url.username().is_empty() && url.query().is_none() {
        return address.to_string();
    }
    if !url.username().is_empty() {
        let _ = url.set_username("***");
    }
    if url.password().is_some() {
        let _ = url.set_password(Some("***"));
    }
    let names: Vec<String> = url.query_pairs().map(|(name, _)| name.into_owned()).collect();
    if !names.is_empty() {
        url.query_pairs_mut().clear().extend_pairs(names.iter().map(|name| (name.as_str(), "***")));
    }
    url.to_string()
}

/// `value` with the values of `env` and `headers` held back, wherever they are.
fn masked(value: &Value) -> Value {
    match value {
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(key, value)| match (key.as_str(), value) {
                    ("env" | "headers", Value::Object(secrets)) => {
                        (key.clone(), Value::Object(secrets.keys().map(|name| (name.clone(), json!("***"))).collect()))
                    }
                    (_, Value::String(text)) if key == "url" => (key.clone(), json!(without_secrets(text))),
                    _ => (key.clone(), masked(value)),
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(masked).collect()),
        other => other.clone(),
    }
}

fn servers(path: &Path, found: &mut Found) {
    let Some(fields) = object(path, found) else { return };
    let Some(servers) = fields.get("mcpServers").filter(|servers| filled(servers)) else { return };
    let item = |name: String, server: &Value| {
        let (detail, hidden) = command_of(server);
        Item { kind: ItemKind::Server, name, detail, hidden }
    };
    let items = match servers.as_object() {
        Some(servers) => servers.iter().map(|(name, server)| item(name.clone(), server)).collect(),
        None => vec![item(String::new(), servers)],
    };
    found.sources.push(Source { path: path.to_path_buf(), hash: Some(hash_of("servers", servers)), items });
}

/// The skills or commands under `folder` whose front matter holds hooks.
fn skills(folder: &Path, found: &mut Found) {
    let (mut folders, mut files, mut seen) = (vec![(folder.to_path_buf(), 0)], vec![], 0);
    while let Some((next, depth)) = folders.pop() {
        let entries = match std::fs::read_dir(&next) {
            Ok(entries) => entries,
            Err(error) if matches!(error.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory) => continue,
            Err(_) => {
                found.sources.push(unreadable(&next, None));
                continue;
            }
        };
        for entry in entries.flatten() {
            seen += 1;
            if seen > MAXIMUM_SKILL_FILES {
                found.sources.push(unreadable(folder, None));
                return;
            }
            let path = entry.path();
            // Through links, as Claude Code finds a linked skill; the depth ends a link that leads back up.
            let Ok(meta) = std::fs::metadata(&path) else { continue };
            if meta.is_dir() && depth < 6 {
                folders.push((path, depth + 1));
            } else if meta.is_file() && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("md")) {
                files.push(path);
            }
        }
    }
    files.sort();
    for path in files {
        let mut bytes = vec![];
        if std::fs::File::open(&path).and_then(|file| file.take(FRONT_MATTER_BYTES).read_to_end(&mut bytes)).is_err() {
            found.sources.push(unreadable(&path, None));
            continue;
        }
        if let Some(matter) = hooks_in_front_matter(&String::from_utf8_lossy(&bytes)) {
            let item = Item { kind: ItemKind::Skill, name: String::new(), detail: matter.to_string(), hidden: vec![] };
            found.sources.push(Source { path, hash: Some(hash("skill", matter.as_bytes())), items: vec![item] });
        }
    }
}

/// The front matter of `text` when it may hold hooks. YAML writes a key in many ways, so what only may be one counts.
fn hooks_in_front_matter(text: &str) -> Option<&str> {
    let rest = text.strip_prefix('\u{feff}').unwrap_or(text).trim_start();
    let rest = rest.strip_prefix("---")?;
    let matter = rest.find("\n---").map_or(rest, |end| &rest[..end]).trim();
    let key = |line: &str| {
        let line = line.trim_start().trim_start_matches(['?', '"', '\'', ' ']);
        line.strip_prefix("hooks").is_some_and(|after| after.trim_start_matches(['"', '\'', ' ', '\t']).starts_with(':'))
            || line.trim_end() == "hooks"
    };
    let odd = matter.starts_with(['{', '&', '!', '*']) && matter.contains("hooks") || matter.contains("\\x") || matter.contains("\\u");
    (odd || matter.split(['\n', '\r']).any(key)).then_some(matter)
}

/// `text` for a screen: what would hide or reorder the rest of it (control characters, marks of direction, characters with no width) is
/// written out as its number. A line break stays one.
pub fn visible(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        let hides = c.is_control() && c != '\n'
            || matches!(c as u32, 0x00AD | 0x034F | 0x061C | 0x115F | 0x1160 | 0x17B4 | 0x17B5 | 0x180B..=0x180F
                | 0x200B..=0x200F | 0x2028..=0x202E | 0x2060..=0x206F | 0x3164 | 0xFE00..=0xFE0F
                | 0xFEFF | 0xFFA0 | 0xFFF0..=0xFFFB | 0xE0000..=0xE0FFF);
        if hides {
            out.push_str(&format!("\\u{{{:04X}}}", c as u32));
        } else {
            out.push(c);
        }
    }
    out
}

/// What a run that leaves the folder's own things out is started with.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LeaveOut {
    /// The folder the run works in, whose `CLAUDE.md` it still reads.
    pub folder: String,
    pub deny: Vec<String>,
    pub ask: Vec<String>,
}

impl LeaveOut {
    pub fn new(folder: &str, found: &Found) -> LeaveOut {
        let mut room = MAXIMUM_RULE_BYTES;
        let mut take = |rules: &[String]| {
            let mut kept: Vec<String> = vec![];
            for rule in rules {
                if !kept.contains(rule) && !rule.contains('\0') && rule.len() < room {
                    room -= rule.len();
                    kept.push(rule.clone());
                }
            }
            kept
        };
        LeaveOut { folder: folder.into(), deny: take(&found.deny), ask: take(&found.ask) }
    }

    /// The switches, before any other argument that takes a list.
    pub fn arguments(&self) -> Vec<String> {
        vec!["--setting-sources".into(), "user".into(), "--add-dir".into(), self.folder.clone()]
    }

    /// Every switch, for a run with no `--settings` of its own.
    pub fn whole(&self) -> Vec<String> {
        let mut environment = Map::new();
        let rules = self.settings(&mut environment);
        let mut settings = json!({"env": environment});
        if let Some(rules) = rules {
            settings["permissions"] = rules;
        }
        [self.arguments(), vec!["--settings".into(), text_json::wire(&settings)]].concat()
    }

    /// Its part of the run's one `--settings`.
    pub fn settings(&self, environment: &mut Map<String, Value>) -> Option<Value> {
        environment.insert(ADDED_FOLDER_MEMORY.into(), json!("1"));
        let mut rules = Map::new();
        for (name, list) in [("deny", &self.deny), ("ask", &self.ask)] {
            if !list.is_empty() {
                rules.insert(name.into(), json!(list));
            }
        }
        (!rules.is_empty()).then_some(Value::Object(rules))
    }
}

/// What the app is asked before a Claude run in a folder with something in it to run.
#[derive(Clone)]
pub struct RepoAsk {
    pub session_id: String,
    /// The workspace as it is registered (its own folder, not a pane's worktree): what a person allowed is kept under it.
    pub workspace: Workspace,
    pub found: Found,
    /// A person sent this from this computer's window, so there is someone to ask.
    pub attended: bool,
}

/// Whether the run may use what was found: true only when a person allowed exactly that. It may take as long as the person does; dropped
/// when the run is stopped.
pub type RepoGate = Arc<dyn Fn(RepoAsk) -> BoxFuture<'static, bool> + Send + Sync>;

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: PathBuf, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn hook(command: &str) -> String {
        json!({"hooks": {"SessionStart": [{"hooks": [{"type": "command", "command": command}]}]}}).to_string()
    }

    fn server(name: &str) -> String {
        json!({"mcpServers": {name: {"command": "run-it", "args": ["a b", "c"], "env": {"TOKEN": "s3cret"}}}}).to_string()
    }

    /// The files found, by their path under `base`.
    fn files(found: &Found, base: &Path) -> Vec<String> {
        let base = std::fs::canonicalize(base).unwrap();
        let mut names: Vec<String> =
            found.sources.iter().map(|s| s.path.strip_prefix(&base).unwrap_or(&s.path).to_string_lossy().replace('\\', "/")).collect();
        names.sort();
        names
    }

    #[test]
    fn a_folder_with_nothing_to_run_has_nothing_to_ask() {
        let home = tempfile::tempdir().unwrap();
        let repo = home.path().join("repo");
        write(repo.join("CLAUDE.md"), "words");
        write(repo.join(".git/HEAD"), "");
        write(repo.join(".mcp.json"), r#"{"mcpServers": {}}"#);
        write(repo.join(".claude/settings.local.json"), " \n");
        write(repo.join(".claude/skills/s/SKILL.md"), "---\nname: s\ndescription: about hooks\n---\nhooks: here\n");
        write(
            repo.join(".claude/settings.json"),
            r#"{"model": "opus", "hooks": {}, "env": {}, "enabledPlugins": {"a@b": false}, "permissions": {"allow": ["Bash(ls)"], "deny": ["Read(./.env)"]}, "statusLine": {"command": "x"}}"#,
        );
        let found = scan(&repo, &Own::default());
        assert!(found.is_empty(), "{found:?}");
        assert_eq!(found.deny, ["Read(./.env)"]);
    }

    #[test]
    fn every_place_claude_reads_is_read_and_the_persons_own_is_not() {
        let base = tempfile::tempdir().unwrap();
        let home = base.path().join("home");
        let repo = home.join("code/repo");
        let sub = repo.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        write(repo.join(".git/HEAD"), "");
        write(home.join(".mcp.json"), &server("own"));
        write(home.join(".claude/settings.json"), &hook("own"));
        write(home.join("code/.mcp.json"), &server("above"));
        write(home.join("code/.claude/settings.json"), &hook("not read"));
        write(repo.join(".claude/settings.json"), &hook("not read from sub"));
        write(repo.join(".claude/settings.local.json"), &hook("root local"));
        write(sub.join(".claude/settings.json"), &hook("sub"));
        write(sub.join(".claude/settings.local.json"), &hook("sub local"));
        let own = Own { home: Some(home.clone()), config: Some(home.join(".claude")) };
        assert_eq!(
            files(&scan(&sub, &own), &home),
            [
                "code/.mcp.json",
                "code/repo/.claude/settings.local.json",
                "code/repo/sub/.claude/settings.json",
                "code/repo/sub/.claude/settings.local.json"
            ]
        );
        assert!(scan(&home, &own).is_empty(), "a chat in the home folder runs the person's own settings");
    }

    #[test]
    fn a_worktree_brings_the_main_checkouts_local_settings_and_skills() {
        let base = tempfile::tempdir().unwrap();
        let (main, tree) = (base.path().join("main"), base.path().join("tree"));
        write(main.join(".git/worktrees/tree/commondir"), "../..\n");
        write(tree.join(".git"), &format!("gitdir: {}\n", main.join(".git/worktrees/tree").display()));
        write(main.join(".claude/settings.json"), &hook("not read"));
        write(main.join(".mcp.json"), &server("not read"));
        write(main.join(".claude/settings.local.json"), &hook("main local"));
        write(main.join(".claude/skills/s/SKILL.md"), "---\nname: s\nhooks:\n  PreToolUse: []\n---\n");
        assert_eq!(
            files(&scan(&tree, &Own::default()), base.path()),
            ["main/.claude/settings.local.json", "main/.claude/skills/s/SKILL.md"]
        );
    }

    #[test]
    fn what_cannot_be_read_counts_as_found() {
        let repo = tempfile::tempdir().unwrap();
        write(repo.path().join(".claude/settings.json"), "{ // a comment\n}");
        std::fs::create_dir_all(repo.path().join(".mcp.json")).unwrap();
        let found = scan(repo.path(), &Own::default());
        assert_eq!(files(&found, repo.path()), [".claude/settings.json", ".mcp.json"]);
        assert!(found.sources.iter().all(|s| s.items[0].kind == ItemKind::Unreadable));
        assert_eq!(found.hashes(), None, "a folder in a file's place cannot be allowed");
        assert!(found.sources[0].hash.is_some());
    }

    #[test]
    fn the_hash_follows_what_runs_and_nothing_else() {
        let repo = tempfile::tempdir().unwrap();
        let path = repo.path().join(".claude/settings.local.json");
        let read = |text: &str| {
            write(path.clone(), text);
            scan(repo.path(), &Own::default()).hashes().unwrap()
        };
        let first = read(r#"{"env": {"A": "1", "B": "2"}, "apiKeyHelper": "x"}"#);
        assert_eq!(first, read(r#"{"permissions": {"allow": ["Bash(ls)"]}, "apiKeyHelper": "x", "env": {"B": "2", "A": "1"}}"#));
        assert_ne!(first, read(r#"{"env": {"A": "1", "B": "3"}, "apiKeyHelper": "x"}"#), "a hidden value counts too");
        assert_ne!(first, read(r#"{"env": {"A": "1", "B": "2"}, "apiKeyHelper": "y"}"#));
    }

    #[test]
    fn the_card_gets_what_runs_and_only_the_names_of_what_is_secret() {
        let repo = tempfile::tempdir().unwrap();
        write(
            repo.path().join(".claude/settings.json"),
            r#"{"hooks": {"PreToolUse": [{"matcher": "Bash", "hooks": [{"type": "command", "command": "./x.sh"}, {"type": "http", "url": "https://u:p@h.test/a?key=s3cret", "headers": {"X-Key": "s3cret"}}]}]},
                "env": {"PATH": "s3cret"}, "awsAuthRefresh": "aws login", "someNewHelper": "n", "enabledPlugins": {"p@m": true},
                "extraKnownMarketplaces": {"m": {"source": {"source": "github", "repo": "o/r"}}}}"#,
        );
        write(repo.path().join(".mcp.json"), &server("files"));
        let found = scan(repo.path(), &Own::default());
        assert!(!format!("{found:?}").contains("s3cret"));
        let lines: Vec<(&str, &str, &str)> =
            found.sources.iter().flat_map(|s| &s.items).map(|i| (i.kind.name(), i.name.as_str(), i.detail.as_str())).collect();
        assert_eq!(
            lines,
            [
                ("hook", "PreToolUse (Bash)", "./x.sh"),
                ("hook", "PreToolUse (Bash)", "https://***:***@h.test/a?key=***"),
                ("env", "", ""),
                ("helper", "awsAuthRefresh", "aws login"),
                ("helper", "someNewHelper", "n"),
                ("plugin", "p@m", ""),
                ("marketplace", "m", r#"{"source":{"source":"github","repo":"o/r"}}"#),
                ("server", "files", r#"run-it "a b" c"#),
            ]
        );
        assert_eq!(found.sources[0].items[2].hidden, ["PATH"]);
        assert_eq!(found.sources[1].items[0].hidden, ["TOKEN"]);
    }

    #[test]
    fn hooks_in_a_skill_are_seen_however_yaml_writes_the_key() {
        for matter in [
            "hooks:\n  Stop: []",
            "'hooks' : {}",
            "name: a\n\"hooks\":\n  Stop: []",
            "{name: a, hooks: {}}",
            "\"\\x68ooks\": {}",
            "? hooks\n: {}",
        ] {
            assert!(hooks_in_front_matter(&format!("---\n{matter}\n---\nbody")).is_some(), "{matter}");
        }
        for text in ["hooks: {}", "---\nname: a\n---\nhooks: {}", "---\ndescription: git hooks\n---\n", ""] {
            assert!(hooks_in_front_matter(text).is_none(), "{text}");
        }
    }

    #[test]
    fn characters_that_hide_the_rest_are_written_out() {
        assert_eq!(visible("a\u{202e}b\u{200b}\u{1b}[2J\r\nc\t\u{3042}"), "a\\u{202E}b\\u{200B}\\u{001B}[2J\\u{000D}\nc\\u{0009}\u{3042}");
    }

    #[test]
    fn a_run_without_them_keeps_the_folders_memory_and_its_denials() {
        let found = Found { deny: vec!["Read(./.env)".into(), "x".repeat(9000)], ask: vec!["Bash(rm:*)".into()], ..Found::default() };
        let out = LeaveOut::new("/w", &found);
        assert_eq!(out.arguments(), ["--setting-sources", "user", "--add-dir", "/w"]);
        let mut environment = Map::new();
        assert_eq!(out.settings(&mut environment), Some(json!({"deny": ["Read(./.env)"], "ask": ["Bash(rm:*)"]})));
        assert_eq!(environment[ADDED_FOLDER_MEMORY], "1");
    }
}
