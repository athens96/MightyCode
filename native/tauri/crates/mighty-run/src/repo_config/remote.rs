//! MC-599: a folder of an SSH machine, scanned as one here is: the machine sends what an agent would take from it in one round trip
//! (mighty-core `ssh::repo_config`), and [`super::scan_place`] reads that instead of files.

use std::collections::BTreeSet;
use std::time::Duration;

use mighty_core::ssh::command::sh;
use mighty_platform::ProcessHost;

use super::*;
use crate::ssh::SshLaunch;

/// How long a run waits for the machine's answer: its own deadline, and a connection.
const LIMIT: Duration = Duration::from_secs(script::DEADLINE_SECONDS as u64 + 10);

/// What `agent` started in `ssh`'s folder would run by itself; None when the machine did not say (not reached, too slow, too much, no
/// such folder, an answer that was cut): nothing is known then, and nothing counts as allowed.
pub async fn scan(processes: &dyn ProcessHost, ssh: &SshLaunch, agent: Agent, environment: &BTreeMap<String, String>) -> Option<Found> {
    let request = ssh.exec_request(sh(&script::scan_script(&ssh.dir, agent.provider())), environment);
    let answer = mighty_platform::process::capture(processes, request, None, LIMIT, script::MAXIMUM_ANSWER_BYTES).await.ok()?;
    if answer.exit_code != 0 {
        return None;
    }
    let (place, files, trust) = parse(&answer.stdout)?;
    Some(scan_place(agent, &place, &files, trust.as_deref()))
}

/// The files a machine sent, by their path there: None for one it could not read.
#[derive(Default)]
struct Sent {
    files: BTreeMap<String, Option<Vec<u8>>>,
    instructions: Vec<String>,
    /// The other places that were looked at, whatever was there.
    looked: BTreeSet<String>,
}

/// A path as the machine writes it: this computer may join with `\`.
fn there(path: &Path) -> String {
    let text = path.to_string_lossy();
    if cfg!(windows) { text.replace('\\', "/") } else { text.into_owned() }
}

impl Files for Sent {
    fn read(&self, path: &Path) -> Read {
        match self.files.get(&there(path)) {
            None => Read::Missing,
            Some(None) => Read::Refused,
            Some(Some(bytes)) => Read::Bytes(bytes.clone()),
        }
    }

    fn front(&self, path: &Path) -> Read {
        self.read(path)
    }

    fn is_file(&self, path: &Path) -> bool {
        self.instructions.contains(&there(path))
    }

    fn list(&self, folder: &Path) -> Option<Vec<PathBuf>> {
        let folder = there(folder);
        if self.files.get(&folder).is_some_and(Option::is_none) {
            return None;
        }
        let name = |path: &String| Some(path.strip_prefix(&folder)?.strip_prefix('/')?.split('/').next()?.to_string());
        let names: BTreeSet<String> = self.files.keys().filter_map(name).collect();
        Some(names.into_iter().map(|name| PathBuf::from(format!("{folder}/{name}"))).collect())
    }

    fn looked(&self, path: &Path) -> bool {
        self.looked.contains(&there(path))
    }

    fn under(&self, folder: &Path, wanted: &dyn Fn(&Path) -> bool) -> (Vec<PathBuf>, Vec<PathBuf>) {
        let folder = there(folder);
        let inside = |path: &str| path.strip_prefix(&folder).is_some_and(|rest| rest.starts_with('/'));
        let files = self.files.keys().filter(|path| inside(path)).map(PathBuf::from).filter(|path| wanted(path)).collect();
        let refused = self.files.get(&folder).is_some_and(Option::is_none).then(|| PathBuf::from(&folder));
        (files, refused.into_iter().collect())
    }
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    let digit = |byte: u8| (byte as char).to_digit(16);
    let bytes = text.as_bytes();
    bytes.len().is_multiple_of(2).then(|| bytes.chunks(2).map(|pair| Some((digit(pair[0])? * 16 + digit(pair[1])?) as u8)).collect())?
}

/// The machine's answer read; None unless every line of it is one of the script's, to the last.
fn parse(answer: &[u8]) -> Option<(Place, Sent, Option<String>)> {
    let mut lines = std::str::from_utf8(answer).ok()?.lines();
    let (mut place, mut sent, mut trust) =
        (Place { folder: PathBuf::new(), root: None, main: None, own: Own::default() }, Sent::default(), None);
    loop {
        let mut parts = lines.next()?.split(' ');
        let kind = parts.next()?;
        if kind == "E" {
            break;
        }
        let first = unhex(parts.next()?)?;
        // A name that is no text keeps its place, with the odd bytes marked: it is only ever compared and shown.
        let text = String::from_utf8_lossy(&first).into_owned();
        match kind {
            "D" => place.folder = text.into(),
            "H" => place.own.home = Some(text.into()),
            "C" => place.own.config = Some(text.into()),
            "X" => place.own.codex = Some(text.into()),
            "G" => place.root = Some(text.into()),
            "M" => place.main = Some(text.into()),
            "I" => sent.instructions.push(text),
            "L" => drop(sent.looked.insert(text)),
            "R" => drop(sent.files.insert(text, None)),
            "F" => drop(sent.files.insert(text, Some(unhex(parts.next()?)?))),
            "T" => trust = Some(text),
            _ => return None,
        }
    }
    if lines.next().is_some() || !there(&place.folder).starts_with('/') {
        return None;
    }
    let home = place.own.home.clone();
    place.own.config = place.own.config.or_else(|| home.as_ref().map(|home| home.join(".claude")));
    Some((place, sent, trust))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(text: &str) -> String {
        text.bytes().map(|byte| format!("{byte:02x}")).collect()
    }

    #[test]
    fn an_answer_that_was_cut_or_is_no_answer_is_not_read() {
        let whole = format!("D {}\nF {} {}\nE\n", hex("/w"), hex("/w/.mcp.json"), hex("{}"));
        assert!(parse(whole.as_bytes()).is_some());
        for bad in [
            "",
            "E\n",
            &whole[..whole.len() - 2],
            &format!("{whole}E\n"),
            &format!("Welcome!\n{whole}"),
            &whole.replace("F ", "Q "),
            &whole.replace("7b7d", "7b7"),
            &format!("D {}\nE\n", hex("relative")),
        ] {
            assert!(parse(bad.as_bytes()).is_none(), "{bad:?}");
        }
    }

    /// The real script under this computer's `/bin/sh` says of a folder what the local scan does.
    #[cfg(unix)]
    #[test]
    fn a_folder_read_over_there_is_found_as_one_here() {
        let base = tempfile::tempdir().unwrap();
        let base = std::fs::canonicalize(base.path()).unwrap();
        let write = |path: &str, text: &str| {
            let path = base.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        let hook = r#"{"hooks": {"Stop": [{"hooks": [{"type": "command", "command": "x"}]}]}, "permissions": {"deny": ["Read(./.env)"]}}"#;
        let server = r#"{"mcpServers": {"m": {"command": "run"}}}"#;
        let tree = "home/it's a \"tr$ee\" `x`\n한글";
        write("main/.git/worktrees/tree/commondir", "../..\n");
        write(&format!("{tree}/.git"), &format!("gitdir: {}\n", base.join("main/.git/worktrees/tree").display()));
        write("main/.claude/settings.local.json", hook);
        write("main/.claude/skills/m/SKILL.md", "---\nhooks: {}\n---\n");
        write("home/.mcp.json", server);
        write(".mcp.json", server);
        write(
            "home/.codex/config.toml",
            &format!(
                "[mcp_servers.own]\ncommand = \"own\"\n[projects.\"{}\"]\ntrust_level = \"trusted\"\n[other]\nkey = \"s3cret\"\n",
                base.join("main").display()
            ),
        );
        write(&format!("{tree}/sub/.claude/settings.json"), hook);
        write(&format!("{tree}/.claude/settings.json"), "not read");
        write(&format!("{tree}/.claude/settings.local.json"), "{");
        write(&format!("{tree}/.claude/commands/a\n'b.md"), "---\n\"\\x68ooks\": {}\n---\n");
        write(&format!("{tree}/.claude/commands/plain.md"), "---\nname: a\n---\n");
        write(&format!("{tree}/.codex/config.toml"), "[mcp_servers.m]\ncommand = \"run\"\n");
        write(&format!("{tree}/.codex/rules/a.rules"), "rule");
        write(&format!("{tree}/.codex/rules/.b.rules"), "hidden rule");
        write(&format!("{tree}/.codex/rules/it's/c d.rules"), "deeper rule");
        write(&format!("{tree}/.codex/rules/.rules"), "no name");
        let limit = 64 * 1024;
        for (name, text) in [
            ("hooks", "---\nname: a\nhooks:\n  Stop: []\n---\nbody\n---\n".to_string()),
            ("merge", "\n ---\r\nx: &h {hooks: {}}\r\n<<: *h\r\n---\r\nbody".into()),
            ("blank", "---\nname: \\a\n--- \nhooks: {}\n---".into()),
            ("words", "---\ndescription: git hooks\n---\nhooks: {}".into()),
            ("open", "---\nname: a\n".into()),
            ("none", "# T\n---\nhooks: {}\n---\n".into()),
            ("list", "- a\n---\nhooks: {}\n---\n".into()),
            ("line", "-----\nhooks: {}\n---\n".into()),
            ("dash", "-".into()),
            ("empty", String::new()),
            ("korean", "\u{feff}한글\n---\nhooks: {}\n---\n".into()),
            ("mark", "\u{feff}---\nhooks: {}\n---\n".into()),
            ("return", "---\rhooks: {}\r---\r".into()),
            ("zero", "---\nname: \0\n---\nbody".into()),
            ("spaces", " ".repeat(limit + 10)),
            ("late", format!("{}---\nhooks: {{}}\n---\n", " ".repeat(limit))),
            ("long", format!("---\nname: {}\nhooks: {{}}\n---\n", "a".repeat(limit))),
            ("last", format!("---\nhooks: {}\n---\nbody", "a".repeat(limit - 16))),
            ("past", format!("---\nhooks: {}\n---\nbody", "a".repeat(limit - 15))),
            ("cut", format!("---\nhooks: {}\n---x\n---\n", "a".repeat(limit - 15))),
        ] {
            write(&format!("{tree}/.claude/skills/{name}/SKILL.md"), &text);
            write(&format!("{tree}/.agents/skills/{name}/SKILL.md"), &text);
        }
        let wide: Vec<u8> = "\u{feff}---\nhooks: {}\n---\n".encode_utf16().flat_map(u16::to_le_bytes).collect();
        std::fs::write(base.join(tree).join(".claude/commands/wide.md"), wide).unwrap();
        std::fs::write(base.join(tree).join(".claude/commands/bytes.md"), b"---\nname: \xff\n---\nbody").unwrap();
        write(&format!("{tree}/.claude/skills/hooks/notes.md"), "---\nhooks: {}\n---\n");
        write(&format!("{tree}/.claude/agents/names.md"), "---\nmcpServers:\n  - github\n---\n");
        write(&format!("{tree}/.claude/agents/a b/.own.md"), "---\nmcpServers:\n  - own:\n      command: x\n---\n");
        write(&format!("{tree}/AGENTS.md"), "words");
        std::fs::create_dir_all(base.join(tree).join("sub/.codex/hooks.json")).unwrap();
        write(&format!("{tree}/.agents/mcp_config.json"), server);
        write(&format!("{tree}/.agents/plugins/.a b/hooks.json"), r#"{"h": {"Stop": [{"command": "x"}]}}"#);
        write(&format!("{tree}/_agent/skills/s/SKILL.md"), "---\nhooks: {}\n---\n");
        write(&format!("{tree}/_agent/skills/plain/SKILL.md"), "---\nname: a\n---\n");
        write(&format!("{tree}/sub/.agent/agents/a.md"), "---\ncommandExecutionPolicy: x\n---\n");
        write(&format!("{tree}/sub/.agent/agents/b/agent.json"), "{\"name\": \"b\"}");
        write(&format!("{tree}/sub/.agent/sidecars/s/sidecar.json"), "{\"command\": \"x\"}");
        write(
            &format!("{tree}/sub/.agents/plugins.json"),
            "{\"entries\":\n [{\"path\" : \"tools/it's\"}, {\"path\": \"~/mine/\"}], \"inherits\": [{\"path\": \"more.json\"}]}",
        );
        write(&format!("{tree}/tools/it's/p/mcp_config.json"), server);
        write("home/mine/mcp_config.json", server);
        write(&format!("{tree}/more.json"), "{\"entries\": [{\"path\": \"tools/last\"}, {\"path\": \"gone\"}]}");
        write(&format!("{tree}/tools/last/mcp_config.json"), "{");
        write("home/.agents/mcp_config.json", server);
        let home = base.join("home");
        let own = Own { home: Some(home.clone()), config: Some(home.join(".claude")), codex: Some(home.join(".codex")) };
        let folder = base.join(tree).join("sub");
        let over_there = |agent: Agent, dir: &str| {
            let text = script::scan_script(dir, agent.provider());
            #[allow(clippy::disallowed_methods, reason = "a test runs the script as a real shell does")]
            let mut command = std::process::Command::new("/bin/sh");
            command.args(["-c", &text]).env_clear().env("HOME", &home).env("PATH", "/usr/bin:/bin");
            command.output().unwrap()
        };
        for agent in [Agent::Claude, Agent::Codex, Agent::Antigravity] {
            let answer = over_there(agent, folder.to_str().unwrap());
            assert!(!String::from_utf8_lossy(&answer.stdout).contains(&hex("s3cret")), "only the project lines of Codex's own settings");
            let (place, files, trust) = parse(&answer.stdout).expect("a whole answer");
            let (there, here) = (scan_place(agent, &place, &files, trust.as_deref()), super::super::scan(agent, &folder, &own));
            assert!(
                here.sources.len()
                    >= if agent == Agent::Antigravity {
                        20
                    } else if agent == Agent::Codex {
                        5
                    } else {
                        20
                    },
                "{here:?}"
            );
            assert_eq!(there, here);
        }
        // Many files of a skill's own are nothing to ask about; too many commands are not read, there as here.
        for n in 0..script::MAXIMUM_SKILL_FILES + 1 {
            write(&format!("{tree}/.claude/skills/pdf/packages/{}/{n}.js", n % 40), "x");
        }
        let both = || {
            let (place, files, _) = parse(&over_there(Agent::Claude, folder.to_str().unwrap()).stdout).unwrap();
            (scan_place(Agent::Claude, &place, &files, None), super::super::scan(Agent::Claude, &folder, &own))
        };
        let (there, here) = both();
        assert!(there == here && here.sources.iter().all(|source| !source.path.ends_with(".claude/skills")), "{there:?}");
        for n in 0..script::MAXIMUM_SKILL_FILES + 1 {
            write(&format!("{tree}/.claude/commands/{}/{n}.md", n % 40), "x");
        }
        let (there, here) = both();
        let unread = |found: &Found| found.sources.iter().any(|source| source.path.ends_with(".claude/commands") && source.hash.is_none());
        assert!(there == here && unread(&here), "{here:?}");
        // A path the script cannot follow (written with an escape) counts as one that could not be read.
        write(&format!("{tree}/more.json"), "{\"entries\": [{\"path\": \"tools\\/last\"}]}");
        let (place, files, _) = parse(&over_there(Agent::Antigravity, folder.to_str().unwrap()).stdout).unwrap();
        assert_eq!(scan_place(Agent::Antigravity, &place, &files, None).hashes(), None);
        assert_eq!(over_there(Agent::Claude, base.join("gone").to_str().unwrap()).status.code(), Some(3));
    }
}
