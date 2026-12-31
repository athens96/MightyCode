//! MC-599: what a folder makes Codex and opencode run by themselves, and each one's own switch to leave it out.
//!
//! Codex CLI 0.177.1 (tried alone, in an empty home, with a server and a hook that only write a file):
//! - It reads `.codex/config.toml`, `.codex/hooks.json` and `.codex/rules/*.rules` of every folder from the repository's root to the one it
//!   starts in, each only where that folder, the root or the main checkout is a trusted project of its own settings.
//! - `codex exec` leaves an unknown folder's out. `codex app-server` (the app's runs that ask for approval) does not: a thread started
//!   with `workspace-write` writes the folder down as trusted, unasked, and starts its servers at once.
//! - A hook runs only once the person reviewed it in Codex (`/hooks`), whatever this app allowed.
//! - The switch: `-c projects={"<folder>"={trust_level="untrusted"}}`. It counts for the named folder alone, so every folder up to the root
//!   is named. It also keeps the trust from being written, and drops `AGENTS.md`, which the run is told to read ([`read_instructions`]).
//!
//! opencode 2.7.0 (the same): it reads `opencode.json(c)`, `.opencode/opencode.json(c)` and `.opencode/plugin(s)` of the folder and of
//! every folder above it, past the repository's root, and never asks. A model provider those files define may name a package or a file
//! (`npm`, `package`), whose code runs as the model is chosen. The switch: `OPENCODE_DISABLE_PROJECT_CONFIG=1`. It drops the
//! repository's `AGENTS.md` too, which goes back in as `instructions` of the run's own configuration. `.opencode/tool` and
//! `.opencode/tools` are not read: a file there did not run in a session in which one in `plugin(s)` did, nor was its tool offered.

use super::*;

/// opencode's switch.
pub const OPENCODE_WITHOUT_FOLDER: &str = "OPENCODE_DISABLE_PROJECT_CONFIG";
/// The files opencode loads as plugins.
const OPENCODE_PLUGINS: [&str; 6] = ["js", "ts", "mjs", "mts", "cjs", "cts"];

/// What Codex is told of the folders whose `.codex` it may read, for one run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodexTrust {
    pub trusted: bool,
    pub projects: Vec<String>,
}

impl CodexTrust {
    /// The value of the run's `-c`: one table, so a path with a dot or a quote in it stays one key.
    pub fn setting(&self) -> String {
        let level = if self.trusted { "trusted" } else { "untrusted" };
        // JSON's escapes are a TOML basic string's; a delete character is the one JSON leaves as it is and TOML refuses.
        let key = |path: &String| text_json::wire(&json!(path)).replace('\u{7f}', "\\u007F");
        let entries: Vec<String> = self.projects.iter().map(|path| format!("{}={{trust_level=\"{level}\"}}", key(path))).collect();
        format!("projects={{{}}}", entries.join(","))
    }
}

/// The words that give a left-out Codex run its folder's instructions back: read with its own tools, as any file of the folder, and
/// never put above the person's request.
pub fn read_instructions(files: &[PathBuf]) -> Option<String> {
    let names: Vec<String> = files.iter().map(|path| visible(&path.to_string_lossy()).replace('\n', "\\n")).collect();
    (!names.is_empty())
        .then(|| format!("(This folder's instructions were not loaded by themselves. Read them before you start: {})", names.join(", ")))
}

fn toml_value(text: &[u8]) -> Option<Value> {
    toml::from_str(std::str::from_utf8(text).ok()?).ok()
}

/// Whether Codex's own settings (`text`, or only the project lines of them) trust one of `projects`.
fn trusts(text: &str, projects: &[String]) -> bool {
    let Some(settings) = toml_value(text.as_bytes()) else { return false };
    let Some(known) = settings.get("projects").and_then(Value::as_object) else { return false };
    known.iter().any(|(path, project)| {
        project.get("trust_level").and_then(Value::as_str) == Some("trusted")
            && projects.iter().any(|p| if cfg!(windows) { p.eq_ignore_ascii_case(path) } else { p == path })
    })
}

/// `path` as Codex names a project: on Windows without the `\\?\` the real path has.
fn project(path: &Path) -> String {
    let text = path.to_string_lossy().into_owned();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC\\") => rest.to_string(),
        _ => text,
    }
}

pub(super) fn codex(place: &Place, files: &dyn Files, trust: Option<&str>, found: &mut Found) {
    let within = place.within();
    found.projects = within.iter().copied().chain(place.main.as_deref()).map(project).collect();
    found.trusted = trust.is_some_and(|text| trusts(text, &found.projects));
    for folder in within {
        let instructions = folder.join("AGENTS.md");
        if files.is_file(&instructions) {
            found.instructions.push(instructions);
        }
        if place.own.holds(folder) {
            continue;
        }
        let layer = folder.join(".codex");
        codex_settings(files, &layer.join("config.toml"), found);
        let path = layer.join("hooks.json");
        if let Some(fields) = object(files, &path, found) {
            let items = fields.get("hooks").map(hooks).unwrap_or_default();
            if !items.is_empty() {
                found.sources.push(Source { path, hash: Some(hash_of("codex-hooks", &Value::Object(fields))), items });
            }
        }
        let (rules, refused) = files.under(&layer.join("rules"), &|path| path.extension().is_some_and(|e| e == "rules"));
        found.sources.extend(refused.iter().map(|path| unreadable(path, None)));
        for path in rules {
            let source = match files.read(&path) {
                Read::Missing => continue,
                Read::Refused => unreadable(&path, None),
                Read::Bytes(bytes) if bytes.iter().all(u8::is_ascii_whitespace) => continue,
                Read::Bytes(bytes) => {
                    let detail = String::from_utf8_lossy(&bytes).trim().to_string();
                    let item = Item { kind: ItemKind::Rules, name: String::new(), detail, hidden: vec![] };
                    Source { path, hash: Some(hash("codex-rules", &bytes)), items: vec![item] }
                }
            };
            found.sources.push(source);
        }
    }
}

/// A `.codex/config.toml`: with something in it to run, all of it is shown and hashed, as a yes puts all of it into effect.
fn codex_settings(files: &dyn Files, path: &Path, found: &mut Found) {
    let Some(fields) = parsed(files, path, found, toml_value) else { return };
    let (mut items, mut rest) = (vec![], vec![]);
    for (key, value) in fields.iter().filter(|(_, value)| filled(value)) {
        match key.as_str() {
            "mcp_servers" => items.extend(started(value)),
            "hooks" => items.extend(hooks(value)),
            "plugins" => items.extend(named(value, ItemKind::Plugin)),
            "marketplaces" => items.extend(named(value, ItemKind::Marketplace)),
            "shell_environment_policy" => {
                let hidden = value.get("set").and_then(Value::as_object).map(|set| set.keys().cloned().collect()).unwrap_or_default();
                items.push(Item { kind: ItemKind::Environment, name: String::new(), detail: String::new(), hidden });
            }
            _ => rest.push(Item {
                kind: ItemKind::Setting,
                name: key.clone(),
                detail: value.as_str().map_or_else(|| text_json::wire(&masked(value)), str::to_string),
                hidden: vec![],
            }),
        }
    }
    if !items.is_empty() {
        items.extend(rest);
        found.sources.push(Source { path: path.to_path_buf(), hash: Some(hash_of("codex", &Value::Object(fields))), items });
    }
}

/// The servers of `value` that are not turned off.
fn started(value: &Value) -> Vec<Item> {
    let on = value.as_object().into_iter().flatten().filter(|(_, server)| server.get("enabled") != Some(&Value::Bool(false)));
    on.map(|(name, server)| {
        let (detail, hidden) = command_of(server);
        Item { kind: ItemKind::Server, name: name.clone(), detail, hidden }
    })
    .collect()
}

pub(super) fn opencode(place: &Place, files: &dyn Files, found: &mut Found) {
    for folder in place.within() {
        let instructions = folder.join("AGENTS.md");
        if files.is_file(&instructions) {
            found.instructions.push(instructions);
        }
    }
    for folder in place.folder.ancestors().filter(|folder| !place.own.holds(folder)) {
        for layer in [folder.to_path_buf(), folder.join(".opencode")] {
            for name in ["opencode.json", "opencode.jsonc"] {
                opencode_settings(files, &layer.join(name), found);
            }
        }
        for name in ["plugin", "plugins"] {
            let code = |path: &Path| path.extension().and_then(|e| e.to_str()).is_some_and(|e| OPENCODE_PLUGINS.contains(&e));
            let (paths, refused) = files.under(&folder.join(".opencode").join(name), &code);
            found.sources.extend(refused.iter().map(|path| unreadable(path, None)));
            for path in paths {
                let source = match files.read(&path) {
                    Read::Missing => continue,
                    Read::Refused => unreadable(&path, None),
                    Read::Bytes(bytes) => {
                        let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                        let item = Item { kind: ItemKind::Plugin, name, detail: String::new(), hidden: vec![] };
                        Source { path, hash: Some(hash("opencode-plugin", &bytes)), items: vec![item] }
                    }
                };
                found.sources.push(source);
            }
        }
    }
}

fn opencode_settings(files: &dyn Files, path: &Path, found: &mut Found) {
    let Some(fields) = parsed(files, path, found, |text| serde_json::from_slice(&plain_json(text)).ok()) else { return };
    let (mut kept, mut items) = (Map::new(), vec![]);
    for (key, value) in fields.iter().filter(|(_, value)| filled(value)) {
        let setting = |kind: ItemKind| {
            let detail = value.as_str().map_or_else(|| text_json::wire(&masked(value)), str::to_string);
            vec![Item { kind, name: key.clone(), detail, hidden: vec![] }]
        };
        let made = match key.as_str() {
            "mcp" => started(value),
            "plugin" | "plugins" => setting(ItemKind::Plugin),
            "formatter" | "lsp" | "shell" => setting(ItemKind::Helper),
            // A model provider may name a package or a file of the folder, which is loaded as code, and where requests are sent.
            "provider" | "providers" => setting(ItemKind::Helper),
            _ => vec![],
        };
        if !made.is_empty() {
            kept.insert(key.clone(), value.clone());
            items.extend(made);
        }
    }
    if !items.is_empty() {
        found.sources.push(Source { path: path.to_path_buf(), hash: Some(hash_of("opencode", &Value::Object(kept))), items });
    }
}

/// JSON with comments and trailing commas, as opencode takes it, as plain JSON.
pub(super) fn plain_json(text: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(text.len());
    let (mut at, mut quoted) = (0, false);
    while at < text.len() {
        let byte = text[at];
        if quoted {
            out.push(byte);
            if byte == b'\\' && at + 1 < text.len() {
                at += 1;
                out.push(text[at]);
            }
            quoted = byte != b'"';
        } else if text[at..].starts_with(b"//") {
            while at < text.len() && text[at] != b'\n' {
                at += 1;
            }
            continue;
        } else if text[at..].starts_with(b"/*") {
            at += 2;
            while at < text.len() && !text[at..].starts_with(b"*/") {
                at += 1;
            }
            at += 2;
            out.push(b' ');
            continue;
        } else {
            if matches!(byte, b'}' | b']') {
                let end = out.iter().rposition(|b| !b.is_ascii_whitespace());
                if let Some(end) = end.filter(|end| out[*end] == b',') {
                    out[end] = b' ';
                }
            }
            quoted = byte == b'"';
            out.push(byte);
        }
        at += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: PathBuf, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn lines(found: &Found) -> Vec<(&str, &str, &str)> {
        found.sources.iter().flat_map(|s| &s.items).map(|i| (i.kind.name(), i.name.as_str(), i.detail.as_str())).collect()
    }

    #[test]
    fn every_codex_layer_up_to_the_root_is_read_and_named() {
        let base = tempfile::tempdir().unwrap();
        let base = std::fs::canonicalize(base.path()).unwrap();
        let (home, repo) = (base.join("home"), base.join("home/re.po"));
        let sub = repo.join("sub");
        write(repo.join(".git/HEAD"), "");
        write(repo.join("AGENTS.md"), "words");
        write(home.join(".codex/config.toml"), "[mcp_servers.own]\ncommand = \"own\"\n");
        write(base.join(".codex/config.toml"), "[mcp_servers.above]\ncommand = \"not read\"\n");
        let server = "model = \"m\"\n[mcp_servers.a]\ncommand = \"run-it\"\nargs = [\"x y\"]\nenv = { TOKEN = \"s3cret\" }\n\
                      [mcp_servers.off]\ncommand = \"no\"\nenabled = false\n";
        write(repo.join(".codex/config.toml"), server);
        write(repo.join(".codex/rules/a.rules"), "prefix_rule(pattern = [\"x\"], decision = \"allow\")\n");
        write(sub.join(".codex/hooks.json"), r#"{"hooks": {"Stop": [{"hooks": [{"type": "command", "command": "./h.sh"}]}]}}"#);
        write(sub.join(".codex/config.toml"), "model = \"only a model\"\n");
        let own = Own { home: Some(home.clone()), config: None, codex: Some(home.join(".codex")) };
        let found = scan(Agent::Codex, &sub, &own);
        assert_eq!(
            lines(&found),
            [
                ("hook", "Stop", "./h.sh"),
                ("server", "a", "run-it \"x y\""),
                ("setting", "model", "m"),
                ("rules", "", "prefix_rule(pattern = [\"x\"], decision = \"allow\")"),
            ]
        );
        assert!(!format!("{found:?}").contains("s3cret"));
        assert_eq!(found.instructions, [repo.join("AGENTS.md")]);
        assert_eq!(found.projects, [project(&sub), project(&repo)]);
        assert!(!found.trusted);
        let trust = CodexTrust { trusted: false, projects: found.projects.clone() };
        let read = toml_value(trust.setting().as_bytes()).unwrap();
        assert_eq!(read["projects"][project(&repo)]["trust_level"], "untrusted");
        // Codex's own list, as it writes it.
        write(home.join(".codex/config.toml"), &format!("[projects.{}]\ntrust_level = \"trusted\"\n", json!(project(&repo))));
        assert!(scan(Agent::Codex, &sub, &own).trusted);
        assert!(scan(Agent::Codex, &home, &own).is_empty(), "the person's own");
    }

    #[test]
    fn a_project_name_stays_one_key() {
        let odd = "/a/it's \"b\".c\\d\u{7f}".to_string();
        let read = toml_value(CodexTrust { trusted: true, projects: vec![odd.clone()] }.setting().as_bytes()).unwrap();
        assert_eq!(read["projects"], json!({odd: {"trust_level": "trusted"}}));
    }

    #[test]
    fn an_opencode_provider_is_told_of_as_it_may_load_code() {
        let base = tempfile::tempdir().unwrap();
        let repo = std::fs::canonicalize(base.path()).unwrap();
        for key in ["provider", "providers"] {
            let text = json!({"model": "x/y", key: {"x": {"npm": "file:///p.js", "options": {"apiKey": "s3cret"}}}}).to_string();
            write(repo.join("opencode.json"), &text);
            let found = scan(Agent::Opencode, &repo, &Own::default());
            let shown = lines(&found);
            assert!(shown.len() == 1 && shown[0].1 == key && shown[0].2.contains("file:///p.js"), "{shown:?}");
            assert!(!format!("{found:?}").contains("s3cret"));
        }
    }

    #[test]
    fn opencode_reads_above_the_root_and_its_plugins_are_told_by_content() {
        let base = tempfile::tempdir().unwrap();
        let base = std::fs::canonicalize(base.path()).unwrap();
        let repo = base.join("above/repo");
        write(repo.join(".git/HEAD"), "");
        write(repo.join("AGENTS.md"), "words");
        write(
            base.join("above/opencode.jsonc"),
            "{ // \"a\" comment\n \"mcp\": {\"up\": {\"type\": \"local\", \"command\": [\"run\", \"a b\"], \"environment\": {\"K\": \"s3cret\"}},}, /* x */ \"model\": \"h//m\",}",
        );
        write(repo.join(".opencode/plugins/p/index.ts"), "one");
        write(
            repo.join("opencode.json"),
            r#"{"$schema": "https://opencode.ai/config.json", "model": "x", "mcp": {"off": {"command": ["n"], "enabled": false}}}"#,
        );
        let found = scan(Agent::Opencode, &repo, &Own::default());
        assert_eq!(lines(&found), [("plugin", "index.ts", ""), ("server", "up", "run \"a b\"")]);
        assert_eq!(found.sources[1].items[0].hidden, ["K"]);
        assert!(!format!("{found:?}").contains("s3cret"));
        assert_eq!(found.instructions, [repo.join("AGENTS.md")]);
        write(repo.join(".opencode/plugins/p/index.ts"), "two");
        assert_ne!(found.hashes(), scan(Agent::Opencode, &repo, &Own::default()).hashes());
    }
}
