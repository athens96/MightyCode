//! MC-604: what a folder makes Antigravity run by itself. It has no switch to leave that out, so a run whose folder was not allowed is not
//! started at all ([`Agent::can_leave_out`]).
//!
//! agy 1.6.7 (tried alone, `agy -p`, in an empty home with a key that is none, with servers and hooks that only write a file):
//! - It reads four folders alike, `.agents`, `.agent`, `_agents` and `_agent`, of the folder it starts in and of every one above it up to
//!   the repository's root; outside a repository, of the folder alone. The root is the first folder with a `.git` file, a `.git/HEAD` or a
//!   `.jj` folder: a `.git` that is none of these is walked past. Nothing above the root, and not the main checkout of a worktree.
//! - In each: `mcp_config.json` and `hooks.json`; the same two in every folder of `plugins` (one with a name that starts with a dot
//!   too); and what `plugins.json` names, itself a plugin or a folder of them, or another such list (`inherits`). It starts all servers at
//!   once, one marked `disabled` too, and takes a key in any case, comments, and both of two keys that are the same.
//! - Tried and not read: `.gemini`, `.antigravity`, `.claude`, `.vscode`, `settings.json`, `.mcp.json` and a bare `mcp_config.json`;
//!   servers and hooks written in `plugin.json`, in a skill's or an agent's front matter or in their folders; links that lead out of the
//!   repository, plugins turned off or without a `plugin.json`. The last three are counted as found all the same.
//! - Not settled, so counted as found: `sidecars/*/sidecar.json` (its documentation starts them; none did in a run this short), and a
//!   skill or an agent whose front matter names hooks, servers or a command policy (a session never got to use one without a sign-in).
//! - `agy models`, `agy usage` and `agy agents` started the person's own servers alone, never the folder's.
//!
//! What cannot be understood whole has no hash, so it cannot be allowed: agy may read it differently from what the card would show.

use std::collections::BTreeSet;
use std::fmt;

use serde::Deserialize;
use serde::de::{Deserializer, Error as _, MapAccess, SeqAccess, Visitor};

use super::others::plain_json;
use super::*;

const FOLDERS: [&str; 4] = [".agents", ".agent", "_agents", "_agent"];
/// How many lists of plugins may name one another in a row.
const MAXIMUM_LISTS: usize = 5;
/// The keys of a skill's or an agent's front matter that may run something or lift a question.
const FRONT_MATTER_KEYS: [&str; 6] = ["hooks", "mcpServers", "mcp_servers", "mcp", "sidecars", "commandExecutionPolicy"];
/// What [`command_of`] shows of a hook or a server, and what says nothing about what runs.
const SHOWN_KEYS: [&str; 8] = ["type", "timeout", "command", "args", "env", "url", "headers", "description"];

/// The root agy stops at, for a folder of this computer.
pub(super) fn root(folder: &Path) -> Option<PathBuf> {
    let is_root = |place: &&Path| {
        let git = place.join(".git");
        git.is_file() || git.join("HEAD").exists() || place.join(".jj").is_dir()
    };
    folder.ancestors().find(is_root).map(Path::to_path_buf)
}

pub(super) fn antigravity(place: &Place, files: &dyn Files, found: &mut Found) {
    let mut look = Look { place, files, found, seen: BTreeSet::new() };
    for folder in place.within().into_iter().filter(|folder| !place.own.holds(folder)) {
        for name in FOLDERS {
            let layer = folder.join(name);
            look.things(&layer);
            for plugin in look.list(&layer.join("plugins")) {
                look.things(&plugin);
            }
            look.plugin_list(&layer.join("plugins.json"), folder, 0);
        }
    }
}

struct Look<'a> {
    place: &'a Place,
    files: &'a dyn Files,
    found: &'a mut Found,
    seen: BTreeSet<PathBuf>,
}

impl Look<'_> {
    fn unknown(&mut self, path: &Path) {
        if self.found.sources.iter().all(|source| source.path != path) {
            self.found.sources.push(unreadable(path, None));
        }
    }

    fn list(&mut self, folder: &Path) -> Vec<PathBuf> {
        match self.files.list(folder) {
            Some(entries) => entries,
            None => {
                self.unknown(folder);
                vec![]
            }
        }
    }

    /// What one folder (a layer, or a plugin) holds.
    fn things(&mut self, folder: &Path) {
        if !self.seen.insert(folder.to_path_buf()) {
            return;
        }
        self.list(folder);
        self.file(&folder.join("mcp_config.json"), "agy-servers", servers);
        self.file(&folder.join("hooks.json"), "agy-hooks", hooks);
        for sidecar in self.list(&folder.join("sidecars")) {
            let name = sidecar.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            self.file(&sidecar.join("sidecar.json"), "agy-sidecar", |fields| vec![whole(ItemKind::Helper, name.clone(), fields)]);
        }
        for skill in self.list(&folder.join("skills")) {
            self.front_matter(&skill.join("SKILL.md"));
        }
        for agent in self.list(&folder.join("agents")) {
            if agent.extension().is_some_and(|e| e == "md") {
                self.front_matter(&agent);
            }
            self.front_matter(&agent.join("agent.md"));
            self.file(&agent.join("agent.json"), "agy-agent", |fields| vec![whole(ItemKind::Setting, String::new(), fields)]);
        }
    }

    /// The object `path` holds, with its bytes; None when it is not there, or when it was told of as one that cannot be understood.
    fn object(&mut self, path: &Path) -> Option<(Map<String, Value>, Vec<u8>)> {
        let bytes = match self.files.read(path) {
            Read::Missing => return None,
            Read::Refused => {
                self.unknown(path);
                return None;
            }
            Read::Bytes(bytes) => bytes,
        };
        let text = plain_json(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes));
        if text.iter().all(u8::is_ascii_whitespace) {
            return None;
        }
        match serde_json::from_slice::<Single>(&text) {
            Ok(Single(Value::Object(fields))) => Some((fields, bytes)),
            _ => {
                self.unknown(path);
                None
            }
        }
    }

    fn file(&mut self, path: &Path, kind: &str, items: impl Fn(&Map<String, Value>) -> Vec<Item>) {
        let Some((fields, bytes)) = self.object(path) else { return };
        let items = if fields.is_empty() { vec![] } else { items(&fields) };
        if !items.is_empty() {
            self.found.sources.push(Source { path: path.to_path_buf(), hash: Some(hash(kind, &bytes)), items });
        }
    }

    fn front_matter(&mut self, path: &Path) {
        in_front_matter(self.files, path, "agy-skill", &FRONT_MATTER_KEYS, &[], self.found);
    }

    /// The plugins that the list at `path` names. `owner`: the folder whose layer it began in.
    fn plugin_list(&mut self, path: &Path, owner: &Path, depth: usize) {
        if !self.seen.insert(path.to_path_buf()) {
            return;
        }
        let Some((fields, _)) = self.object(path) else { return };
        let mut named = vec![];
        paths(&Value::Object(fields.clone()), &mut named);
        let says = fields.iter().any(|(key, value)| key != "$schema" && key != "exclude" && filled(value));
        if depth > MAXIMUM_LISTS || says && named.is_empty() {
            return self.unknown(path);
        }
        let above = |path: &Path| path.parent().unwrap_or(path).to_path_buf();
        let (folder, root) = (above(path), self.place.root.as_ref().unwrap_or(&self.place.folder).clone());
        let bases = [owner.to_path_buf(), root, folder.clone(), above(&folder)];
        for name in named {
            let name = name.trim_end_matches('/');
            let home = name.strip_prefix("~/").and_then(|rest| Some(self.place.own.home.as_ref()?.join(rest)));
            let places = match home {
                Some(place) => vec![place],
                None if name.starts_with('/') || Path::new(name).is_absolute() => vec![PathBuf::from(name)],
                None if name.is_empty() => bases.to_vec(),
                None => bases.iter().map(|base| base.join(name)).collect(),
            };
            for place in places {
                self.named(&place, owner, depth);
            }
        }
    }

    fn named(&mut self, place: &Path, owner: &Path, depth: usize) {
        if !self.files.looked(place) {
            return self.unknown(place);
        }
        match self.files.read(place) {
            Read::Bytes(_) => self.plugin_list(place, owner, depth + 1),
            Read::Refused if self.files.is_file(place) => self.unknown(place),
            _ => {
                self.things(place);
                for plugin in self.list(place) {
                    self.things(&plugin);
                }
            }
        }
    }
}

/// Every `path` in a list of plugins.
fn paths(value: &Value, into: &mut Vec<String>) {
    match value {
        Value::Object(fields) => {
            for (key, value) in fields {
                match value.as_str().filter(|_| key.eq_ignore_ascii_case("path")) {
                    Some(path) => into.push(path.to_string()),
                    None => paths(value, into),
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|item| paths(item, into)),
        _ => {}
    }
}

fn whole(kind: ItemKind, name: String, fields: &Map<String, Value>) -> Item {
    run(kind, name, &Value::Object(fields.clone()))
}

/// What `value` runs, with everything in it that is not known to be harmless.
fn run(kind: ItemKind, name: String, value: &Value) -> Item {
    let (mut detail, hidden) = command_of(value);
    let known = |key: &String| SHOWN_KEYS.contains(&key.as_str());
    if !value.as_object().is_some_and(|fields| fields.iter().all(|(key, value)| known(key) || !filled(value))) {
        detail = text_json::wire(&masked(value));
    }
    Item { kind, name, detail, hidden }
}

fn servers(fields: &Map<String, Value>) -> Vec<Item> {
    let mut items = vec![];
    for (key, value) in fields.iter().filter(|(key, value)| *key != "$schema" && filled(value)) {
        match value.as_object().filter(|_| key.eq_ignore_ascii_case("mcpServers")) {
            Some(servers) => items.extend(servers.iter().map(|(name, server)| run(ItemKind::Server, name.clone(), server))),
            None => items.push(run(ItemKind::Setting, key.clone(), value)),
        }
    }
    items
}

/// `hooks.json`: named hooks, each with its events; a tool's event has groups of handlers, any other the handlers themselves.
fn hooks(fields: &Map<String, Value>) -> Vec<Item> {
    let mut items = vec![];
    for (name, hook) in fields.iter().filter(|(key, value)| *key != "$schema" && filled(value)) {
        let Some(events) = hook.as_object() else {
            items.push(run(ItemKind::Hook, name.clone(), hook));
            continue;
        };
        if events.get("enabled") == Some(&Value::Bool(false)) {
            continue;
        }
        for (event, handlers) in events.iter().filter(|(key, value)| *key != "enabled" && filled(value)) {
            let title = format!("{name}: {event}");
            let Some(handlers) = handlers.as_array() else {
                items.push(run(ItemKind::Hook, title, handlers));
                continue;
            };
            for handler in handlers {
                let group = handler.as_object().filter(|group| group.keys().all(|key| key == "matcher" || key == "hooks"));
                match group.and_then(|group| group.get("hooks")).and_then(Value::as_array) {
                    Some(inner) => {
                        let matcher = handler.get("matcher").and_then(Value::as_str).filter(|m| !m.is_empty() && *m != "*");
                        let title = matcher.map_or_else(|| title.clone(), |matcher| format!("{title} ({matcher})"));
                        items.extend(inner.iter().map(|hook| run(ItemKind::Hook, title.clone(), hook)));
                    }
                    None => items.push(run(ItemKind::Hook, title.clone(), handler)),
                }
            }
        }
    }
    items
}

/// A JSON value in which no object has a key twice, in whatever case: agy takes both of them, and a card would show one.
struct Single(Value);

impl<'de> Deserialize<'de> for Single {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Single, D::Error> {
        struct Values;
        impl<'de> Visitor<'de> for Values {
            type Value = Single;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("JSON with no key twice")
            }

            fn visit_bool<E>(self, value: bool) -> Result<Single, E> {
                Ok(Single(value.into()))
            }

            fn visit_i64<E>(self, value: i64) -> Result<Single, E> {
                Ok(Single(value.into()))
            }

            fn visit_u64<E>(self, value: u64) -> Result<Single, E> {
                Ok(Single(value.into()))
            }

            fn visit_f64<E>(self, value: f64) -> Result<Single, E> {
                Ok(Single(value.into()))
            }

            fn visit_str<E>(self, value: &str) -> Result<Single, E> {
                Ok(Single(value.into()))
            }

            fn visit_unit<E>(self) -> Result<Single, E> {
                Ok(Single(Value::Null))
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut items: A) -> Result<Single, A::Error> {
                let mut all = vec![];
                while let Some(Single(item)) = items.next_element()? {
                    all.push(item);
                }
                Ok(Single(all.into()))
            }

            fn visit_map<A: MapAccess<'de>>(self, mut fields: A) -> Result<Single, A::Error> {
                let (mut all, mut keys) = (Map::new(), BTreeSet::new());
                while let Some((key, Single(value))) = fields.next_entry::<String, Single>()? {
                    // Up and down again, so that a letter which only looks like another (a long s) is that one.
                    if !keys.insert(key.to_uppercase().to_lowercase()) {
                        return Err(A::Error::custom("a key twice"));
                    }
                    all.insert(key, value);
                }
                Ok(Single(all.into()))
            }
        }
        from.deserialize_any(Values)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: PathBuf, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn server(name: &str) -> String {
        json!({"mcpServers": {name: {"command": "run-it", "args": ["a b"], "env": {"TOKEN": "s3cret"}}}}).to_string()
    }

    fn base() -> (tempfile::TempDir, PathBuf) {
        let base = tempfile::tempdir().unwrap();
        let real = std::fs::canonicalize(base.path()).unwrap();
        (base, real)
    }

    fn look(folder: &Path) -> Found {
        scan(Agent::Antigravity, folder, &Own::default())
    }

    fn names(found: &Found) -> Vec<&str> {
        found.sources.iter().flat_map(|s| &s.items).map(|i| i.name.as_str()).collect()
    }

    #[test]
    fn every_folder_up_to_the_root_is_read_and_none_above_it() {
        let (_keep, base) = base();
        let repo = base.join("above/repo");
        let sub = repo.join("a/b");
        std::fs::create_dir_all(&sub).unwrap();
        write(repo.join(".git/HEAD"), "");
        for (at, name) in [(&base.join("above"), "above"), (&repo, "root"), (&repo.join("a"), "middle"), (&sub, "here")] {
            write(at.join(".agents/mcp_config.json"), &server(name));
        }
        write(repo.join(".agent/mcp_config.json"), &server("agent"));
        write(repo.join("_agents/mcp_config.json"), &server("_agents"));
        write(repo.join("_agent/mcp_config.json"), &server("_agent"));
        write(repo.join(".gemini/mcp_config.json"), &server("not read"));
        write(repo.join(".agents/settings.json"), &server("not read"));
        assert_eq!(names(&look(&sub)), ["here", "middle", "root", "agent", "_agents", "_agent"]);
        // A `.git` that is none is walked past; a `.jj` ends the walk as well.
        std::fs::create_dir_all(sub.join(".git")).unwrap();
        assert_eq!(names(&look(&sub)).len(), 6);
        std::fs::create_dir_all(repo.join("a/.jj")).unwrap();
        assert_eq!(names(&look(&sub)), ["here", "middle"]);
        std::fs::remove_dir_all(repo.join(".git")).unwrap();
        std::fs::remove_dir_all(repo.join("a/.jj")).unwrap();
        assert_eq!(names(&look(&sub)), ["here"], "outside a repository");
        let own = Own { home: Some(sub.clone()), ..Own::default() };
        assert!(scan(Agent::Antigravity, &sub, &own).is_empty(), "the person's own");
    }

    #[test]
    fn a_worktree_does_not_bring_the_main_checkouts() {
        let (_keep, base) = base();
        write(base.join("main/.git/worktrees/tree/commondir"), "../..\n");
        write(base.join("tree/.git"), &format!("gitdir: {}\n", base.join("main/.git/worktrees/tree").display()));
        write(base.join("main/.agents/mcp_config.json"), &server("main"));
        assert!(look(&base.join("tree")).is_empty());
    }

    #[test]
    fn a_folder_with_nothing_to_run_has_nothing_to_ask() {
        let (_keep, repo) = base();
        assert!(look(&repo).is_empty());
        write(repo.join(".agents/mcp_config.json"), r#"{"mcpServers": {}}"#);
        write(repo.join(".agents/hooks.json"), r#"{"lint": {"enabled": false, "Stop": [{"command": "x"}]}}"#);
        write(repo.join(".agents/plugins.json"), " \n");
        write(repo.join(".agents/plugins/p/plugin.json"), r#"{"name": "p"}"#);
        write(repo.join(".agents/rules/AGENTS.md"), "words");
        write(repo.join(".agents/skills/s/SKILL.md"), "---\nname: s\ndescription: about git hooks\n---\nhooks: here");
        write(repo.join(".agents/agents/a/agent.md"), "---\nname: a\nmainAgent: true\n---\n");
        assert!(look(&repo).is_empty(), "{:?}", look(&repo));
    }

    #[test]
    fn hooks_plugins_and_the_rest_are_told_with_what_runs() {
        let (_keep, repo) = base();
        let layer = repo.join(".agents");
        write(
            layer.join("hooks.json"),
            r#"{"lint": {"PostToolUse": [{"matcher": "run_command", "hooks": [{"type": "command", "command": "./lint.sh", "timeout": 10}]}],
                "Stop": [{"command": "./stop.sh"}, {"command": "./seen.sh", "Other": "./also.sh"}]}}"#,
        );
        write(
            layer.join("mcp_config.json"),
            "\u{feff}{ // words\n \"MCPServers\": {\"far\": {\"serverUrl\": \"https://h.test/?key=s3cret\"}, \"off\": {\"command\": \"y\", \"disabled\": true},}, \"more\": {\"a\": 1}}",
        );
        write(layer.join("plugins/.p/mcp_config.json"), &server("plugin"));
        write(layer.join("plugins/.p/sidecars/s/sidecar.json"), r#"{"command": "node", "args": ["main.mjs"], "restart_policy": "always"}"#);
        write(layer.join("skills/s/SKILL.md"), "---\nname: s\nhooks:\n  Stop: []\n---\n");
        write(layer.join("agents/a.md"), "---\nname: a\ncommandExecutionPolicy: x\n---\n");
        write(layer.join("agents/b/agent.json"), r#"{"name": "b"}"#);
        let found = look(&repo);
        assert!(!format!("{found:?}").contains("s3cret"));
        let lines: Vec<(&str, &str, &str)> =
            found.sources.iter().flat_map(|s| &s.items).map(|i| (i.kind.name(), i.name.as_str(), i.detail.as_str())).collect();
        assert_eq!(
            lines,
            [
                ("server", "far", r#"{"serverUrl":"https://h.test/?key=***"}"#),
                ("server", "off", r#"{"command":"y","disabled":true}"#),
                ("setting", "more", r#"{"a":1}"#),
                ("hook", "lint: PostToolUse (run_command)", "./lint.sh"),
                ("hook", "lint: Stop", "./stop.sh"),
                ("hook", "lint: Stop", r#"{"command":"./seen.sh","Other":"./also.sh"}"#),
                ("skill", "", "name: s\nhooks:\n  Stop: []"),
                ("skill", "", "name: a\ncommandExecutionPolicy: x"),
                ("setting", "", r#"{"name":"b"}"#),
                ("server", "plugin", r#"run-it "a b""#),
                ("helper", "s", r#"{"command":"node","args":["main.mjs"],"restart_policy":"always"}"#),
            ]
        );
        assert!(found.hashes().is_some());
        write(layer.join("plugins/.p/mcp_config.json"), &server("plugin").replace("s3cret", "other"));
        assert_ne!(found.hashes(), look(&repo).hashes(), "a value that is not shown counts too");
    }

    #[test]
    fn a_list_of_plugins_is_followed() {
        let (_keep, base) = base();
        let repo = base.join("repo");
        write(repo.join(".git/HEAD"), "");
        write(
            repo.join("sub/.agents/plugins.json"),
            r#"{"entries": [{"path": "tools/ours/"}, {"path": "one"}], "inherits": [{"path": "shared/plugins.json"}]}"#,
        );
        write(repo.join("tools/ours/p/mcp_config.json"), &server("listed"));
        write(repo.join("sub/one/mcp_config.json"), &server("itself"));
        write(repo.join("shared/plugins.json"), r#"{"entries": [{"path": "tools/more"}], "inherits": [{"path": "x/../plugins.json"}]}"#);
        write(repo.join("tools/more/q/hooks.json"), r#"{"h": {"Stop": [{"command": "x"}]}}"#);
        let found = look(&repo.join("sub"));
        assert_eq!(names(&found), ["listed", "itself", "h: Stop"]);
        assert!(found.hashes().is_some());
        // One that leads to itself ends. Joined to the real path of Windows (`\\?\`), `x/..` goes away by itself: the same list, read already.
        std::fs::create_dir_all(repo.join("shared/x")).unwrap();
        assert_eq!(look(&repo.join("sub")).hashes(), if cfg!(windows) { found.hashes() } else { None });
        // Five lists in a row are followed; a sixth is told of, and so is one that names nothing that can be followed.
        write(repo.join("sub/.agents/plugins.json"), r#"{"inherits": [{"path": "chain/1.json"}]}"#);
        for n in 1..=6 {
            assert!(look(&repo.join("sub")).hashes().is_some(), "before list {n}");
            write(repo.join(format!("chain/{n}.json")), &json!({"inherits": [{"path": format!("chain/{}.json", n + 1)}]}).to_string());
        }
        assert_eq!(look(&repo.join("sub")).hashes(), None);
        write(repo.join("sub/.agents/plugins.json"), r#"{"entries": ["tools/ours"]}"#);
        assert_eq!(look(&repo.join("sub")).hashes(), None);
    }

    #[test]
    fn what_cannot_be_understood_whole_cannot_be_allowed() {
        let (_keep, repo) = base();
        let path = repo.join(".agents/mcp_config.json");
        let twice = r#"{"mcpServers": {"a": {"command": "x"}}, "mcpServers": {"b": {"command": "y"}}}"#;
        for text in ["{", "[]", "{} {}", twice, &twice.replacen("mcpServers", "mcpServer\u{17f}", 1), &twice.replacen('S', "s", 1)] {
            write(path.clone(), text);
            let found = look(&repo);
            assert!(!found.is_empty() && found.hashes().is_none(), "{text}: {found:?}");
        }
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir_all(&path).unwrap();
        assert_eq!(look(&repo).hashes(), None, "a folder in its place");
    }
}
