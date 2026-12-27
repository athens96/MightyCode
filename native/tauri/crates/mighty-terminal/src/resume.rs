//! MC-325: Codex's terminal resume reports (OSC 7577), so a restored shell pane reopens the Codex conversation it last showed.
//!
//! A local shell pane's shell starts with a fresh random [`ResumeToken`] in `OSC7577_TOKEN` (Unix only). Codex's TUI (rust-v0.176.0,
//! `codex-rs/tui/src/app/terminal_resume.rs`, `codex-rs/arg0/src/lib.rs`) takes the token out of its own environment at startup and,
//! once its chat is saved, writes to the terminal:
//!
//! ```text
//! ESC ] 7577 ; pid=<pid>:time=<unix seconds>:argv=<b64 exe>,<b64 "resume">,<b64 thread id>[,<b64 "--no-daemon">][:cwd=<b64 dir>]:mac=<hex> ESC \
//! ESC ] 7577 ; pid=<pid>:time=<unix seconds>:clear=1:mac=<hex> ESC \
//! ```
//!
//! base64 is the standard alphabet with padding; `<hex>` is the lowercase SHA-256 of `<body>:<token>`, `<body>` being everything
//! between `7577;` and `:mac=`. The whole sequence is at most 2048 bytes. `clear=1` (sent on `/quit`, or when the chat stops being
//! eligible) drops the registration. The exe is the absolute path of Codex's native executable.
//!
//! The pane keeps a report only when its MAC matches its own token (compared in constant time) and its time is not older than the
//! last one taken. A registration is kept only for a program named `codex` (or `codex-<target>`), canonical, an executable regular
//! file owned by root or this user, outside the pane's project and outside any world-writable folder; its SHA-256 is recorded. At
//! restore the program must still pass those checks and hash the same, or nothing runs.

use std::fmt;
use std::io::Read;
use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The environment variable Codex reads the pane's token from.
pub const TOKEN_ENV: &str = "OSC7577_TOKEN";
/// The name older drafts used: never given, always taken out of a shell's environment.
pub const LEGACY_TOKEN_ENV: &str = "PROGRAM_RESUME_TOKEN";
/// The longest whole report Codex sends, `ESC ] … ESC \` included.
pub const REPORT_LIMIT: usize = 2048;
/// The longest payload between `ESC ]` and `ESC \` that fits in [`REPORT_LIMIT`].
pub const PAYLOAD_LIMIT: usize = REPORT_LIMIT - 4;
/// The longest thread id taken (Codex's are UUIDs).
const THREAD_ID_LIMIT: usize = 128;

/// A pane's secret for its shell: 32 bytes from the OS random source as 43 URL-safe characters. Kept in memory only (and in the
/// shell's environment); its `Debug` never shows it.
#[derive(Clone, PartialEq, Eq)]
pub struct ResumeToken(String);

impl ResumeToken {
    /// A new token, None when the OS gave no randomness.
    pub fn generate() -> Option<ResumeToken> {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).ok()?;
        Some(ResumeToken(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Codex's own rule for a token it reports with: 22 to 64 of `A-Z a-z 0-9 _ -`.
    pub fn valid(text: &str) -> bool {
        (22..=64).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    }

    /// A token given as text (one read back from a shell's environment), when Codex would accept it.
    pub fn parse(text: &str) -> Option<ResumeToken> {
        ResumeToken::valid(text).then(|| ResumeToken(text.to_string()))
    }
}

impl fmt::Debug for ResumeToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ResumeToken([redacted])")
    }
}

/// `env` without any resume token (one the app itself inherited, say): only a local shell pane's own shell gets one, its own.
pub fn without_tokens(mut env: std::collections::BTreeMap<String, String>) -> std::collections::BTreeMap<String, String> {
    env.remove(TOKEN_ENV);
    env.remove(LEGACY_TOKEN_ENV);
    env
}

/// What Codex asks a restored pane to run: `<program> resume <thread_id> [--no-daemon]`, in `cwd` when it gave one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResumeCommand {
    pub program: PathBuf,
    pub thread_id: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_daemon: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<PathBuf>,
}

/// One authenticated report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Report {
    Register(ResumeCommand),
    Clear,
}

/// A report whose MAC matched, with the time it says it was sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verified {
    pub pid: u32,
    pub time: i64,
    pub report: Report,
}

/// A registration kept for a pane: the command and its program's SHA-256 (lowercase hex) when it was taken.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Registration {
    #[serde(flatten)]
    pub command: ResumeCommand,
    pub sha256: String,
}

/// Why a program or a registration was refused (for the host's log line; never shown with the token).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    NotUnix,
    NotAbsolute,
    Name,
    Text,
    NotCanonical,
    Missing,
    NotExecutable,
    Owner,
    InProject,
    WritableFolder,
    Changed,
    Shell,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Refusal::NotUnix => "not a Unix terminal",
            Refusal::NotAbsolute => "the program path is not absolute",
            Refusal::Name => "the program is not codex",
            Refusal::Text => "the path holds a character that cannot be typed safely",
            Refusal::NotCanonical => "the program path is not canonical",
            Refusal::Missing => "the program is missing",
            Refusal::NotExecutable => "the program is not an executable file",
            Refusal::Owner => "the program belongs to another user",
            Refusal::InProject => "the program is inside the project",
            Refusal::WritableFolder => "the program is in a world-writable folder",
            Refusal::Changed => "the program changed since it was registered",
            Refusal::Shell => "the shell is not one the command is written for",
        })
    }
}

/// The MAC of `body` under `token`: lowercase hex SHA-256 of `<body>:<token>`.
pub fn mac(body: &str, token: &ResumeToken) -> String {
    hex(&Sha256::new_with_prefix(body.as_bytes()).chain_update(b":").chain_update(token.0.as_bytes()).finalize())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Equal without returning early on the first difference.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn digits<T: std::str::FromStr>(text: &str) -> Option<T> {
    (!text.is_empty() && text.len() <= 19 && text.bytes().all(|b| b.is_ascii_digit())).then(|| text.parse().ok()).flatten()
}

fn decoded(field: &str) -> Option<String> {
    String::from_utf8(STANDARD.decode(field).ok()?).ok()
}

/// A thread id safe to put on a command line: 1 to 128 of `A-Z a-z 0-9 _ -`, not starting with `-`.
pub fn valid_thread_id(id: &str) -> bool {
    (1..=THREAD_ID_LIMIT).contains(&id.len())
        && !id.starts_with('-')
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

/// A path that can be typed in single quotes for every shell [`restore_line`] writes for: no control character, no backslash.
fn typable(text: &str) -> bool {
    !text.chars().any(|c| c.is_control() || c == '\\' || matches!(c, '\u{2028}' | '\u{2029}'))
}

/// One OSC 7577 payload (`7577;…`, as [`crate::signals::OscScanner::take_resume_reports`] gives it) checked against `token` and
/// read; None for anything else (another pane's token, a forged or damaged MAC, a field Codex never writes, an oversize report).
pub fn verify_report(payload: &str, token: &ResumeToken) -> Option<Verified> {
    if payload.len() > PAYLOAD_LIMIT {
        return None;
    }
    let rest = payload.strip_prefix("7577;")?;
    let (body, given) = rest.rsplit_once(":mac=")?;
    if given.len() != 64 || !given.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    if !same(mac(body, token).as_bytes(), given.as_bytes()) {
        return None;
    }
    let mut fields = body.split(':');
    let pid = digits::<u32>(fields.next()?.strip_prefix("pid=")?)?;
    let time = digits::<i64>(fields.next()?.strip_prefix("time=")?).filter(|t| *t > 0)?;
    let what = fields.next()?;
    let report = if what == "clear=1" {
        Report::Clear
    } else {
        let argv: Vec<String> = what.strip_prefix("argv=")?.split(',').map(decoded).collect::<Option<_>>()?;
        let no_daemon = match argv.as_slice() {
            [_, resume, _] if resume == "resume" => false,
            [_, resume, _, flag] if resume == "resume" && flag == "--no-daemon" => true,
            _ => return None,
        };
        let program = PathBuf::from(&argv[0]);
        let thread_id = argv[2].clone();
        if !program.is_absolute() || !valid_thread_id(&thread_id) {
            return None;
        }
        let cwd = match fields.next() {
            Some(field) => Some(PathBuf::from(decoded(field.strip_prefix("cwd=")?)?)).filter(|p| p.is_absolute()),
            None => None,
        };
        Report::Register(ResumeCommand { program, thread_id, no_daemon, cwd })
    };
    fields.next().is_none().then_some(Verified { pid, time, report })
}

/// A report's body and MAC as Codex writes them (tests, and the smoke's fake Codex).
pub fn encode_report(pid: u32, time: i64, report: &Report, token: &ResumeToken) -> String {
    let mut body = format!("pid={pid}:time={time}:");
    match report {
        Report::Clear => body.push_str("clear=1"),
        Report::Register(command) => {
            body.push_str("argv=");
            body.push_str(&STANDARD.encode(command.program.to_string_lossy().as_bytes()));
            let flag = command.no_daemon.then_some("--no-daemon");
            for arg in ["resume", command.thread_id.as_str()].into_iter().chain(flag) {
                body.push(',');
                body.push_str(&STANDARD.encode(arg));
            }
            if let Some(cwd) = &command.cwd {
                body.push_str(":cwd=");
                body.push_str(&STANDARD.encode(cwd.to_string_lossy().as_bytes()));
            }
        }
    }
    let mac = mac(&body, token);
    format!("\x1b]7577;{body}:mac={mac}\x1b\\")
}

/// Codex's executable names: `codex`, or `codex-<target>` (a release archive's binary, e.g. `codex-aarch64-apple-darwin`).
fn codex_name(name: &str) -> bool {
    name == "codex"
        || name
            .strip_prefix("codex-")
            .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')))
}

/// The folder and the git work tree above it (the nearest one holding `.git`), canonical.
fn project_roots(folder: &Path) -> Vec<PathBuf> {
    let Ok(folder) = std::fs::canonicalize(folder) else { return Vec::new() };
    let mut roots = vec![folder.clone()];
    if let Some(top) = folder.ancestors().find(|dir| dir.join(".git").exists()) {
        roots.push(top.to_path_buf());
    }
    roots
}

/// Whether `program` may be registered or run for a pane whose projects are `projects` (its folder, the report's working folder):
/// Codex's own refusal (a program inside the project) and the file's identity on this computer.
pub fn check_program(program: &Path, projects: &[PathBuf]) -> Result<(), Refusal> {
    if !cfg!(unix) {
        return Err(Refusal::NotUnix);
    }
    if !program.is_absolute() {
        return Err(Refusal::NotAbsolute);
    }
    let text = program.to_str().ok_or(Refusal::Text)?;
    if !typable(text) {
        return Err(Refusal::Text);
    }
    if !program.file_name().and_then(|n| n.to_str()).is_some_and(codex_name) {
        return Err(Refusal::Name);
    }
    let canonical = std::fs::canonicalize(program).map_err(|_| Refusal::Missing)?;
    if canonical != program {
        return Err(Refusal::NotCanonical);
    }
    for project in projects {
        if project_roots(project).iter().any(|root| program.starts_with(root)) {
            return Err(Refusal::InProject);
        }
    }
    unix_identity(program)
}

#[cfg(unix)]
fn unix_identity(program: &Path) -> Result<(), Refusal> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let metadata = std::fs::symlink_metadata(program).map_err(|_| Refusal::Missing)?;
    if !metadata.is_file() || metadata.permissions().mode() & 0o111 == 0 || metadata.len() == 0 {
        return Err(Refusal::NotExecutable);
    }
    // SAFETY: getuid has no preconditions.
    let me = unsafe { libc_getuid() };
    if metadata.uid() != 0 && metadata.uid() != me {
        return Err(Refusal::Owner);
    }
    if metadata.permissions().mode() & 0o002 != 0 {
        return Err(Refusal::WritableFolder);
    }
    for dir in program.ancestors().skip(1) {
        let Ok(meta) = std::fs::metadata(dir) else { return Err(Refusal::Missing) };
        if meta.permissions().mode() & 0o002 != 0 {
            return Err(Refusal::WritableFolder);
        }
    }
    Ok(())
}

#[cfg(unix)]
unsafe extern "C" {
    #[link_name = "getuid"]
    fn libc_getuid() -> u32;
}

#[cfg(not(unix))]
fn unix_identity(_program: &Path) -> Result<(), Refusal> {
    Err(Refusal::NotUnix)
}

/// The file's SHA-256, lowercase hex (it reads the whole file: run it off the async threads).
pub fn file_sha256(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1 << 16];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex(&hasher.finalize()))
}

/// A report's command made a registration: its program checked and hashed. Blocking (it reads the program).
pub fn register(command: ResumeCommand, folder: Option<&Path>) -> Result<Registration, Refusal> {
    check_program(&command.program, &projects(&command, folder))?;
    let sha256 = file_sha256(&command.program).map_err(|_| Refusal::Missing)?;
    Ok(Registration { command, sha256 })
}

fn projects(command: &ResumeCommand, folder: Option<&Path>) -> Vec<PathBuf> {
    folder.map(Path::to_path_buf).into_iter().chain(command.cwd.clone()).collect()
}

/// `text` in single quotes for a POSIX shell (and fish): each `'` becomes `'\''`.
pub fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// The shells [`restore_line`] writes for (`cd '…' && '…' resume '…'` reads the same in each).
fn known_shell(shell: &Path) -> bool {
    shell.file_name().and_then(|n| n.to_str()).is_some_and(|name| matches!(name, "sh" | "bash" | "zsh" | "fish" | "dash" | "ksh"))
}

/// The line a restored pane's new `shell` runs for `registration`, its program checked again and hashed the same as when it was
/// registered; the refusal otherwise. Blocking (it reads the program).
pub fn restore_line(registration: &Registration, folder: Option<&Path>, shell: &Path) -> Result<String, Refusal> {
    let command = &registration.command;
    if !known_shell(shell) {
        return Err(Refusal::Shell);
    }
    if !valid_thread_id(&command.thread_id) {
        return Err(Refusal::Text);
    }
    check_program(&command.program, &projects(command, folder))?;
    let sha256 = file_sha256(&command.program).map_err(|_| Refusal::Missing)?;
    if !same(sha256.as_bytes(), registration.sha256.as_bytes()) {
        return Err(Refusal::Changed);
    }
    let program = command.program.to_str().filter(|t| typable(t)).ok_or(Refusal::Text)?;
    let mut line = format!("{} resume {}", shell_quote(program), shell_quote(&command.thread_id));
    if command.no_daemon {
        line.push_str(" --no-daemon");
    }
    if let Some(cwd) = command.cwd.as_deref().filter(|dir| dir.is_absolute() && dir.is_dir()).and_then(Path::to_str).filter(|t| typable(t))
    {
        line = format!("cd {} && {line}", shell_quote(cwd));
    }
    Ok(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "test-pane-token-0123456789";

    fn token() -> ResumeToken {
        ResumeToken::parse(TOKEN).unwrap()
    }

    fn payload(sequence: &str) -> &str {
        sequence.strip_prefix("\x1b]").unwrap().strip_suffix("\x1b\\").unwrap()
    }

    /// An absolute path on this system: `C:` in front on Windows, where `/opt/…` has no drive and is not absolute.
    fn abs(path: &str) -> String {
        if cfg!(windows) { format!("C:{path}") } else { path.to_string() }
    }

    fn command(program: &str) -> ResumeCommand {
        ResumeCommand {
            program: abs(program).into(),
            thread_id: "0199a213-81c0-7800-8aa1-bbab2a035a53".into(),
            no_daemon: false,
            cwd: Some(abs("/work/app").into()),
        }
    }

    #[test]
    fn a_token_is_43_url_safe_characters_codex_accepts_and_never_shown() {
        let first = ResumeToken::generate().unwrap();
        let second = ResumeToken::generate().unwrap();
        assert_eq!(first.as_str().len(), 43);
        assert!(ResumeToken::valid(first.as_str()), "{}", first.as_str().len());
        assert_ne!(first, second, "each pane's shell has its own");
        assert!(!format!("{first:?}").contains(first.as_str()));
        assert!(!ResumeToken::valid("short") && !ResumeToken::valid(&"a".repeat(65)) && !ResumeToken::valid(&format!("{TOKEN}:")));
    }

    /// The vector is Codex's own format (terminal_resume.rs `publish`): `sha256("<body>:<token>")` in lowercase hex.
    #[test]
    fn the_mac_is_sha256_of_body_colon_token() {
        let body = "pid=42:time=1700000000:clear=1";
        let expected = hex(&Sha256::digest(format!("{body}:{TOKEN}").as_bytes()));
        assert_eq!(mac(body, &token()), expected);
        let report = format!("7577;{body}:mac={expected}");
        assert_eq!(verify_report(&report, &token()), Some(Verified { pid: 42, time: 1_700_000_000, report: Report::Clear }));
    }

    #[test]
    fn a_registration_reads_back_with_and_without_its_folder_and_flag() {
        let mut sent = command("/opt/installed cli/codex");
        let encoded = encode_report(7, 9, &Report::Register(sent.clone()), &token());
        assert!(encoded.len() <= REPORT_LIMIT);
        let argv = [abs("/opt/installed cli/codex").as_str(), "resume", &sent.thread_id].map(|a| STANDARD.encode(a)).join(",");
        assert!(encoded.contains(&format!(":argv={argv}:cwd=")), "{encoded}");
        let read = verify_report(payload(&encoded), &token()).unwrap();
        assert_eq!(read, Verified { pid: 7, time: 9, report: Report::Register(sent.clone()) });
        sent.no_daemon = true;
        sent.cwd = None;
        let encoded = encode_report(7, 10, &Report::Register(sent.clone()), &token());
        assert_eq!(verify_report(payload(&encoded), &token()).unwrap().report, Report::Register(sent));
    }

    #[test]
    fn a_report_with_another_token_a_bad_mac_or_odd_fields_is_refused() {
        let good = encode_report(1, 2, &Report::Register(command("/opt/codex")), &token());
        let good = payload(&good).to_string();
        assert!(verify_report(&good, &token()).is_some());
        assert!(verify_report(&good, &ResumeToken::parse("another-pane-token-000000").unwrap()).is_none(), "another pane's token");
        let flipped = format!("{}{}", &good[..good.len() - 1], if good.ends_with('0') { '1' } else { '0' });
        assert!(verify_report(&flipped, &token()).is_none(), "one hex digit off");
        assert!(verify_report(&good.to_uppercase(), &token()).is_none());
        assert!(verify_report(&format!("{good}0"), &token()).is_none(), "a longer mac");
        let signed = |body: &str| format!("7577;{body}:mac={}", mac(body, &token()));
        let b = |t: &str| STANDARD.encode(t);
        for body in [
            "pid=1:time=0:clear=1".to_string(),
            "pid=x:time=2:clear=1".into(),
            "time=2:pid=1:clear=1".into(),
            "pid=1:time=2:clear=1:extra=1".into(),
            format!("pid=1:time=2:argv={},{},{}", b("codex"), b("resume"), b("id")),
            format!("pid=1:time=2:argv={},{},{}", b(&abs("/opt/codex")), b("exec"), b("id")),
            format!("pid=1:time=2:argv={},{},{}", b(&abs("/opt/codex")), b("resume"), b("id;rm -rf ~")),
            format!("pid=1:time=2:argv={},{},{}", b(&abs("/opt/codex")), b("resume"), b("--help")),
            format!("pid=1:time=2:argv={},{},{},{}", b(&abs("/opt/codex")), b("resume"), b("id"), b("--yolo")),
            format!("pid=1:time=2:argv={},{},{}:cwd=???", b(&abs("/opt/codex")), b("resume"), b("id")),
        ] {
            assert!(verify_report(&signed(&body), &token()).is_none(), "{body}");
        }
        let oversize = signed(&format!("pid=1:time=2:clear=1{}", "x".repeat(PAYLOAD_LIMIT)));
        assert!(verify_report(&oversize, &token()).is_none(), "over 2048 bytes");
        let relative = signed(&format!("pid=1:time=2:argv={},{},{}:cwd={}", b(&abs("/opt/codex")), b("resume"), b("id"), b("rel")));
        assert_eq!(
            verify_report(&relative, &token()).map(|v| v.report),
            Some(Report::Register(ResumeCommand {
                program: abs("/opt/codex").into(),
                thread_id: "id".into(),
                no_daemon: false,
                cwd: None
            })),
            "a relative folder is left out, the chat still identified"
        );
    }

    #[test]
    fn thread_ids_and_names_are_strict() {
        assert!(valid_thread_id("0199a213-81c0-7800-8aa1-bbab2a035a53"));
        for bad in ["", "-x", "a b", "a'b", "a\nb", "ä"] {
            assert!(!valid_thread_id(bad), "{bad:?}");
        }
        assert!(!valid_thread_id(&"a".repeat(129)));
        assert!(codex_name("codex") && codex_name("codex-aarch64-apple-darwin"));
        for bad in ["codex-", "codexx", "sh", "codex-a b", "node"] {
            assert!(!codex_name(bad), "{bad}");
        }
    }

    #[test]
    fn quoting_survives_quotes_and_spaces() {
        assert_eq!(shell_quote("/opt/it's here/codex"), r"'/opt/it'\''s here/codex'");
        assert_eq!(shell_quote("$(rm -rf ~)"), "'$(rm -rf ~)'");
        // The program path is typed into the shell too: a newline or a backslash in it refuses the restore, as in the cwd.
        assert!(!typable("/opt/co\ndex/codex") && !typable(r"/opt/a\b/codex") && typable("/opt/it's here/codex"));
    }

    #[cfg(unix)]
    mod files {
        use super::*;
        use std::os::unix::fs::PermissionsExt;

        /// A private folder (0700) under the temp dir, canonical (`/var` is `/private/var` on the Mac).
        fn folder(name: &str) -> (tempfile::TempDir, PathBuf) {
            let dir = tempfile::Builder::new()
                .prefix(&format!("mighty-resume-{name}-"))
                .permissions(std::fs::Permissions::from_mode(0o700))
                .tempdir()
                .unwrap();
            let path = dir.path().canonicalize().unwrap();
            (dir, path)
        }

        fn executable(dir: &Path, name: &str, body: &str) -> PathBuf {
            let path = dir.join(name);
            std::fs::write(&path, body).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            path
        }

        /// The temp dir's own ancestors may be world-writable (`/tmp`); these checks need a folder whose chain is not.
        fn private_chain(dir: &Path) -> bool {
            dir.ancestors().all(|d| std::fs::metadata(d).is_ok_and(|m| m.permissions().mode() & 0o002 == 0))
        }

        #[test]
        fn a_program_is_checked_hashed_and_its_restore_line_quoted() {
            let (_bin, bin) = folder("bin");
            if !private_chain(&bin) {
                mighty_test_skip::skipped!("a folder over the temporary one is writable by everyone");
                return;
            }
            let program = executable(&bin, "codex", "#!/bin/sh\n");
            let (_project, project) = folder("project");
            let work = project.join("it's here");
            std::fs::create_dir_all(&work).unwrap();
            let sent = ResumeCommand {
                program: program.clone(),
                thread_id: "0199a213-81c0-7800".into(),
                no_daemon: true,
                cwd: Some(work.clone()),
            };
            let registration = register(sent.clone(), Some(&project)).unwrap();
            assert_eq!(registration.sha256, file_sha256(&program).unwrap());
            assert_eq!(registration.sha256.len(), 64);
            let line = restore_line(&registration, Some(&project), Path::new("/bin/zsh")).unwrap();
            assert_eq!(
                line,
                format!(
                    "cd {} && {} resume '0199a213-81c0-7800' --no-daemon",
                    shell_quote(work.to_str().unwrap()),
                    shell_quote(program.to_str().unwrap())
                )
            );
            assert_eq!(restore_line(&registration, Some(&project), Path::new("/usr/bin/nu")), Err(Refusal::Shell));

            // The folder gone: the chat still opens, in the shell's own folder.
            let mut gone = registration.clone();
            gone.command.cwd = Some(project.join("gone"));
            assert!(!restore_line(&gone, Some(&project), Path::new("/bin/bash")).unwrap().starts_with("cd "));

            // A saved registration is not trusted: a folder that would end the typed line early is left out, a thread id is checked again.
            let mut broken = registration.clone();
            let split = project.join("two\nlines");
            std::fs::create_dir_all(&split).unwrap();
            broken.command.cwd = Some(split);
            let line = restore_line(&broken, Some(&project), Path::new("/bin/zsh")).unwrap();
            assert!(!line.starts_with("cd ") && !line.contains('\n'), "{line}");
            broken.command.thread_id = "--last\nrm".into();
            assert_eq!(restore_line(&broken, Some(&project), Path::new("/bin/zsh")), Err(Refusal::Text));

            // The binary replaced after it was registered: nothing runs.
            std::fs::write(&program, "#!/bin/sh\necho other\n").unwrap();
            assert_eq!(restore_line(&registration, Some(&project), Path::new("/bin/zsh")), Err(Refusal::Changed));
            std::fs::remove_file(&program).unwrap();
            assert_eq!(restore_line(&registration, Some(&project), Path::new("/bin/zsh")), Err(Refusal::Missing));
        }

        #[test]
        fn programs_inside_the_project_or_writable_or_odd_are_refused() {
            let (_project, project) = folder("inside");
            if !private_chain(&project) {
                mighty_test_skip::skipped!("a folder over the temporary one is writable by everyone");
                return;
            }
            std::fs::create_dir_all(project.join(".git")).unwrap();
            std::fs::create_dir_all(project.join("sub/bin")).unwrap();
            let inside = executable(&project.join("sub/bin"), "codex", "x");
            assert_eq!(check_program(&inside, &[project.join("sub")]), Err(Refusal::InProject), "inside the git work tree");

            let reported = ResumeCommand {
                program: inside.clone(),
                thread_id: "0199a213-81c0-7800".into(),
                no_daemon: false,
                cwd: Some(project.join("sub")),
            };
            assert_eq!(register(reported, None), Err(Refusal::InProject), "the folder the report names is a project too");

            let (_bin, bin) = folder("odd");
            let named = executable(&bin, "not-codex", "x");
            assert_eq!(check_program(&named, &[]), Err(Refusal::Name));
            let plain = bin.join("codex");
            std::fs::write(&plain, "x").unwrap();
            assert_eq!(check_program(&plain, &[]), Err(Refusal::NotExecutable));
            std::fs::remove_file(&plain).unwrap();
            let target = executable(&bin, "codex-real", "x");
            let (_link, link_dir) = folder("link");
            std::os::unix::fs::symlink(&target, link_dir.join("codex")).unwrap();
            assert_eq!(check_program(&link_dir.join("codex"), &[]), Err(Refusal::NotCanonical));
            assert_eq!(check_program(Path::new("codex"), &[]), Err(Refusal::NotAbsolute));
            assert_eq!(check_program(&bin.join("codex-missing"), &[]), Err(Refusal::Missing));

            let (_open, open) = folder("open");
            let program = executable(&open, "codex", "x");
            std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o777)).unwrap();
            assert_eq!(check_program(&program, &[]), Err(Refusal::WritableFolder));
            std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o700)).unwrap();
            assert_eq!(check_program(&program, &[]), Ok(()));
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o757)).unwrap();
            assert_eq!(check_program(&program, &[]), Err(Refusal::WritableFolder), "anyone may rewrite the program itself");
        }
    }

    #[test]
    fn a_registration_saves_without_any_token() {
        let registration = Registration { command: command("/opt/codex"), sha256: "ab".repeat(32) };
        let json = serde_json::to_string(&registration).unwrap();
        assert!(!json.contains(TOKEN) && json.contains("\"threadId\"") && json.contains("\"sha256\""), "{json}");
        assert_eq!(serde_json::from_str::<Registration>(&json).unwrap(), registration);
    }
}
