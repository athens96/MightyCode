//! The files a pane names, as transcript clicks and the final-result file list resolve them (C# `ReferencePreview`,
//! ReferencePreview.cs): one policy, so a path never leaves the workspace, a final link never escapes, and a web address's suffix is
//! never a local file. Resolution is `ResultFiles.LocalPath` and `ResultFiles.Resolve` (mighty-graph's `result_files`).

use std::path::Path;
use std::sync::LazyLock;

use mighty_core::workspace_files;
use mighty_graph::result_files::{self, ResultFileLookup, StdFiles};
use regex::Regex;

pub use mighty_core::normalize::bubble_size;

/// C# `ReferencePreview.BubbleDefaultWidth`, `BubbleMinimumWidth`, `BubbleMinimumHeight`.
pub const BUBBLE_DEFAULT_WIDTH: f64 = 420.0;
pub const BUBBLE_MINIMUM_WIDTH: f64 = 300.0;
pub const BUBBLE_MINIMUM_HEIGHT: f64 = 200.0;

/// C# `ReferencePreview.Target`: the file relative to the real root ('/' separated) and the line asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub relative_path: String,
    pub line: Option<i32>,
}

/// `int.TryParse` of a line number (white space and a sign allowed, as .NET's default number style takes them).
fn line_number(text: &str) -> Option<i32> {
    text.trim().parse::<i32>().ok()
}

/// C# `ReferencePreview.Resolve`: a path (or `file:` destination) a pane named, with a `:line` suffix read when no line was given,
/// resolved to an existing regular file inside `root`; None otherwise. A plain path is the file's own name and is not
/// percent-decoded (the page decoded the link it came from, MC-423).
pub fn resolve(path: &str, root: &str, line: Option<i32>) -> Option<Target> {
    resolve_named(path, root, line, true)
}

/// An automatic preview must name the actual file. Only a user's click can search the tree by suffix.
pub fn resolve_exact(path: &str, root: &str) -> Option<Target> {
    resolve_named(path, root, None, false)
}

fn resolve_named(path: &str, root: &str, line: Option<i32>, search: bool) -> Option<Target> {
    let mut local = result_files::named_path(path)?;
    let mut line = line;
    if line.is_none()
        && let Some(colon) = local.rfind(':')
        && local[..colon].encode_utf16().count() > 1
        && let Some(parsed) = line_number(&local[colon + 1..]).filter(|n| *n > 0)
    {
        line = Some(parsed);
        local.truncate(colon);
    }
    let files = StdFiles { ignores_case: std::path::MAIN_SEPARATOR == '\\' };
    // A reply often names a file from a folder below the workspace (`src/a.ts` for `app/src/a.ts`): the one file whose path ends so.
    let resolved = match files.resolve(&local, root) {
        Some(found) => found,
        None if search => files.resolve(&ending_in(&local, Path::new(root))?, root)?,
        None => return None,
    };
    let real_root = workspace_files::real_path(Path::new(root))?;
    let relative = workspace_files::relative(Path::new(&resolved), &real_root)?.replace('\\', "/");
    Some(Target { relative_path: relative, line: line.filter(|l| *l > 0) })
}

static LINE_SUFFIX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?::(\d{1,7})(?::\d{1,7})?|#L(\d{1,7})(?:C\d+)?(?:-L?\d+(?:C\d+)?)?)$").expect("regex"));

/// MC-490: an absolute path a reply named (Codex links every file it writes by its full path), as the file it names and the line a
/// `:12`, `:12:3` or `#L12` suffix asks for; None for a relative path, a web address or a host's `file:` link.
pub fn absolute_named(path: &str) -> Option<(String, Option<i32>)> {
    let mut local = result_files::named_path(path)?;
    let mut line = None;
    if let Some(found) = LINE_SUFFIX.captures(&local)
        && let Some(whole) = found.get(0)
        && whole.start() > 1
    {
        line = found.get(1).or(found.get(2)).and_then(|n| line_number(n.as_str())).filter(|n| *n > 0);
        local.truncate(whole.start());
    }
    Path::new(&local).is_absolute().then_some((local, line))
}

/// Whether `text` names `path` as a whole path (not a longer one it starts): as written, with its spaces percent-encoded, as a
/// `file://` link (which holds the path itself), or percent-encoded in any other way (a Korean name, `(1)`), since the page decodes
/// a link before it asks.
pub fn mentions(text: &str, path: &str) -> bool {
    let encoded = path.replace(' ', "%20");
    let names = |text: &str| {
        [path, encoded.as_str()]
            .into_iter()
            .filter(|p| !p.is_empty())
            .any(|wanted| text.match_indices(wanted).any(|(at, _)| !continues_path(&text[at + wanted.len()..])))
    };
    names(text) || (text.contains('%') && names(&percent_encoding::percent_decode_str(text).decode_utf8_lossy()))
}

/// Whether `rest` carries on the path just before it (`a.html` in `a.html.bak` or `a.html2`), rather than ending it with a
/// parenthesis, a space, a line suffix or a sentence's full stop.
fn continues_path(rest: &str) -> bool {
    let mut chars = rest.chars();
    match chars.next() {
        None => false,
        Some('.') => chars.next().is_some_and(|c| c.is_alphanumeric() || c == '_'),
        Some(c) => c.is_alphanumeric() || matches!(c, '_' | '-' | '/' | '\\' | '%'),
    }
}

/// Folders below the home folder whose files are never shown from outside a workspace, whoever named them: keys, tokens and the
/// app's own data.
const PRIVATE: [&str; 9] = [
    ".ssh",
    ".gnupg",
    ".aws",
    ".config/mightycode",
    ".mcp-auth",
    ".netrc",
    "Library/Keychains",
    "Library/Application Support/MightyCode",
    "Library/Cookies",
];

/// A file outside the pane's folder: the real folder it is in and its name there, which the workspace readers take as a root and a
/// relative path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outside {
    pub folder: String,
    pub name: String,
}

/// MC-490: `local` (an absolute path [`absolute_named`] read) when it is an existing regular file the reference bubble and the
/// answer's tiles may show from outside the pane's folder: never under `home`'s [`PRIVATE`] folders, never in the home or root
/// folder itself (an HTML page's frame serves its folder). The caller has checked the pane's own transcript names it.
pub fn outside_file(local: &str, home: Option<&Path>) -> Option<Outside> {
    let real = workspace_files::real_path(Path::new(local))?;
    if !std::fs::metadata(&real).ok()?.is_file() {
        return None;
    }
    let folder = real.parent()?;
    // By what each folder is on disk, not how the path spells it: a volume that ignores letter case (macOS, Windows) and macOS's
    // `/System/Volumes/Data` name the same folders other ways.
    let ident = |path: &Path| identity(path);
    if folder.parent().is_none() || [Path::new("/"), Path::new("/System/Volumes/Data")].iter().any(|root| same(ident(root), ident(folder)))
    {
        return None;
    }
    if let Some(home) = home.and_then(workspace_files::real_path) {
        if same(ident(&home), ident(folder)) {
            return None;
        }
        let private: Vec<Identity> = PRIVATE.iter().filter_map(|p| ident(&home.join(p))).collect();
        if real.ancestors().filter_map(ident).any(|seen| private.contains(&seen)) {
            return None;
        }
    }
    Some(Outside { folder: folder.to_string_lossy().into_owned(), name: real.file_name()?.to_string_lossy().into_owned() })
}

/// What a file or folder is on disk, however a path names it: its device and inode on Unix; elsewhere its real path with letters
/// folded (Windows' volumes ignore letter case).
#[cfg(unix)]
type Identity = (u64, u64);
#[cfg(not(unix))]
type Identity = String;

#[cfg(unix)]
fn identity(path: &Path) -> Option<Identity> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.dev(), meta.ino()))
}

#[cfg(not(unix))]
fn identity(path: &Path) -> Option<Identity> {
    Some(workspace_files::real_path(path)?.to_string_lossy().to_lowercase())
}

/// Whether two identities are known and the same.
fn same(a: Option<Identity>, b: Option<Identity>) -> bool {
    a.is_some() && a == b
}

/// Folders never searched for a file a reply named: tools' caches, dependencies and build output (hidden folders too).
const SKIPPED: [&str; 12] =
    ["node_modules", "target", "dist", "build", "venv", "__pycache__", "Pods", "DerivedData", "coverage", "obj", "out", "vendor"];
/// The most entries a search for a named file reads, so a huge workspace answers quickly (as not found).
const SEARCH_LIMIT: usize = 120_000;

/// The workspace-relative path of the one file below `root` whose path ends with `named` (a relative path of at least a folder
/// and a name, or a file name), shortest first when several do; None when none does, when `named` is absolute or climbs out, or when
/// the search reads too much.
fn ending_in(named: &str, root: &Path) -> Option<String> {
    let wanted: Vec<&str> = named.split(['/', '\\']).filter(|p| !p.is_empty() && *p != ".").collect();
    if wanted.is_empty() || named.starts_with(['/', '\\']) || wanted.contains(&"..") || named.contains(':') {
        return None;
    }
    let mut folders = vec![root.to_path_buf()];
    let mut read = 0usize;
    let mut found: Vec<String> = vec![];
    while let Some(folder) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else { continue };
        for entry in entries.flatten() {
            read += 1;
            if read > SEARCH_LIMIT {
                return None;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                if !SKIPPED.contains(&name.as_str()) && !name.starts_with('.') {
                    folders.push(entry.path());
                }
            } else if kind.is_file() && name == *wanted.last()? {
                let Ok(relative) = entry.path().strip_prefix(root).map(|r| r.to_string_lossy().replace('\\', "/")) else { continue };
                let parts: Vec<&str> = relative.split('/').collect();
                if parts.len() >= wanted.len() && parts[parts.len() - wanted.len()..] == wanted[..] {
                    found.push(relative);
                }
            }
        }
    }
    found.sort_by_key(|p| (p.matches('/').count(), p.clone()));
    found.into_iter().next()
}

static REFERENCE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^((?:[A-Za-z]:[\\/]|\.{1,2}[\\/]|/)?(?:[\p{L}\p{N}_.@-]+[\\/])*[\p{L}\p{N}_.@-]+\.[A-Za-z0-9]{1,12})(?::(\d{1,6}))?")
        .expect("regex")
});
static PARENTHESIZED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[^()<>\r\n]+\.[A-Za-z0-9]{1,12}(?::\d{1,6})?$").expect("regex"));

/// `(?<![\p{L}\p{N}_])`: no letter, digit or underscore right before.
fn may_start(line: &str, at: usize) -> bool {
    !line[..at].chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_')
}

/// C# `ReferencePreview.TextTargetAt`: the file-like text under a click at `position` (a UTF-16 offset into `text`); resolution still
/// checks the workspace boundary. Only the clicked line is looked at.
pub fn text_target_at(text: &str, position: usize) -> Option<(String, Option<i32>)> {
    let units: Vec<u16> = text.encode_utf16().collect();
    if position >= units.len() {
        return None;
    }
    let is_break = |u: &u16| *u == b'\r' as u16 || *u == b'\n' as u16;
    let start = units[..=position].iter().rposition(is_break).map_or(0, |at| at + 1);
    let end = units[position..].iter().position(is_break).map_or(units.len(), |at| at + position);
    if end - start > 16_384 {
        return None;
    }
    let line = String::from_utf16_lossy(&units[start..end]);
    // The click as a byte offset into the line.
    let offset_units = position - start;
    let mut click = line.len();
    let mut counted = 0;
    for (at, c) in line.char_indices() {
        if counted + c.len_utf16() > offset_units {
            click = at;
            break;
        }
        counted += c.len_utf16();
    }
    // Markdown destinations are shown in parentheses by the transcript renderer; keep spaces in those names instead of treating
    // only the last word as a path.
    let clicked = line[click..].chars().next().map_or(0, char::len_utf8);
    let open = line[..click + clicked].rfind('(');
    let close = line[click..].find(')').map(|at| at + click);
    if let (Some(open), Some(close)) = (open, close)
        && close > open
        && click > open
    {
        let candidate = &line[open + 1..close];
        if !candidate.contains("://") && PARENTHESIZED.is_match(candidate) {
            if let Some(colon) = candidate.rfind(':')
                && candidate[..colon].encode_utf16().count() > 1
                && let Some(number) = line_number(&candidate[colon + 1..])
            {
                return Some((candidate[..colon].to_string(), Some(number)));
            }
            return Some((candidate.to_string(), None));
        }
    }
    let mut at = 0;
    while at < line.len() {
        let Some(c) = line[at..].chars().next() else { break };
        if may_start(&line, at)
            && let Some(found) = REFERENCE.captures(&line[at..])
        {
            let whole = found.get(0).expect("the match");
            let (match_start, match_end) = (at, at + whole.end());
            if click >= match_start && click < match_end {
                // Never a web address's suffix as a local file.
                let token_start = line[..match_start].rfind([' ', '\t']).map_or(0, |s| s + 1);
                let token_end = line[match_start..].find([' ', '\t']).map_or(line.len(), |e| e + match_start);
                if line[token_start..token_end].contains("://") {
                    return None;
                }
                let path = found.get(1).expect("the path").as_str().to_string();
                return Some((path, found.get(2).and_then(|n| n.as_str().parse().ok())));
            }
            at = match_end.max(at + c.len_utf8());
            continue;
        }
        at += c.len_utf8();
    }
    None
}

#[cfg(test)]
mod ending_tests {
    use super::*;

    #[test]
    fn answer_previews_use_exact_workspace_files_even_when_a_click_could_find_a_suffix() {
        let base = std::env::temp_dir().join(format!("mc-preview-{}", mighty_core::wire::new_id()));
        let root = base.join("project");
        let folder = root.join("artifacts/MC-418");
        std::fs::create_dir_all(&folder).unwrap();
        let image = folder.join("안드로이드 시안.png");
        std::fs::write(&image, "sample").unwrap();
        let outside = base.join("outside.png");
        std::fs::write(&outside, "outside").unwrap();
        let exact = |s: &str| resolve_exact(s, &root.to_string_lossy()).map(|target| target.relative_path);
        let name = "artifacts/MC-418/안드로이드 시안.png";
        assert_eq!(exact(&image.to_string_lossy()).as_deref(), Some(name));
        // MC-423: the page decoded the link already; a second decode would name another file.
        assert_eq!(exact("artifacts/MC-418/안드로이드%20시안.png"), None);
        std::fs::write(folder.join("a%20b.png"), "literal").unwrap();
        std::fs::write(folder.join("a b.png"), "spaced").unwrap();
        assert_eq!(exact("artifacts/MC-418/a%20b.png").as_deref(), Some("artifacts/MC-418/a%20b.png"));
        assert_eq!(exact("artifacts/MC-418/a b.png").as_deref(), Some("artifacts/MC-418/a b.png"));
        // A link to the literal name, as an answer writes it, reaches that file through the one decode where the link is read.
        let linked = mighty_graph::result_files::local_path("artifacts/MC-418/a%2520b.png").unwrap();
        assert_eq!(exact(&linked).as_deref(), Some("artifacts/MC-418/a%20b.png"));
        #[cfg(unix)]
        {
            let address = format!("file://{}", folder.join("a%2520b.png").to_string_lossy());
            assert_eq!(exact(&address).as_deref(), Some("artifacts/MC-418/a%20b.png"));
        }
        assert_eq!(exact("안드로이드 시안.png"), None);
        assert!(resolve("안드로이드 시안.png", &root.to_string_lossy(), None).is_some());
        assert_eq!(exact("../outside.png"), None);
        assert_eq!(exact(&outside.to_string_lossy()), None);
        assert_eq!(exact("https://example.org/logo.png"), None);
        assert_eq!(exact("file://example.org/logo.png"), None);
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&outside, root.join("linked.png")).unwrap();
            assert_eq!(exact("linked.png"), None);
        }
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn a_file_named_from_a_folder_below_the_workspace_is_found_by_its_ending() {
        let root = std::env::temp_dir().join(format!("mc-ref-{}", mighty_core::wire::new_id()));
        std::fs::create_dir_all(root.join("app/src/composer")).unwrap();
        std::fs::create_dir_all(root.join("node_modules/x/src/composer")).unwrap();
        std::fs::create_dir_all(root.join(".build/src/composer")).unwrap();
        std::fs::write(root.join(".build/src/composer/Toolbar.tsx"), "x").unwrap();
        std::fs::write(root.join("app/src/composer/Toolbar.tsx"), "x").unwrap();
        std::fs::write(root.join("node_modules/x/src/composer/Toolbar.tsx"), "x").unwrap();
        let target = resolve("src/composer/Toolbar.tsx:12", &root.to_string_lossy(), None).expect("found by its ending");
        assert_eq!(target.relative_path, "app/src/composer/Toolbar.tsx");
        assert_eq!(target.line, Some(12));
        assert!(resolve("src/other/Missing.tsx", &root.to_string_lossy(), None).is_none());
        assert!(resolve("../outside.tsx", &root.to_string_lossy(), None).is_none());
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
mod outside_tests {
    use super::*;

    #[test]
    fn an_absolute_link_names_its_file_and_the_line_any_suffix_asks_for() {
        let named = |s: &str| absolute_named(s);
        // `/tmp/a` is absolute only where a path needs no drive letter.
        #[cfg(unix)]
        {
            assert_eq!(named("/tmp/a/index.html"), Some(("/tmp/a/index.html".into(), None)));
            assert_eq!(named("/tmp/a/main.rs:218"), Some(("/tmp/a/main.rs".into(), Some(218))));
            assert_eq!(named("/tmp/a/main.rs:12:3"), Some(("/tmp/a/main.rs".into(), Some(12))));
            assert_eq!(named("/tmp/a/main.rs#L12"), Some(("/tmp/a/main.rs".into(), Some(12))));
            assert_eq!(named("/tmp/a/main.rs#L12-L20"), Some(("/tmp/a/main.rs".into(), Some(12))));
            assert_eq!(named("/tmp/a/main.rs:0"), Some(("/tmp/a/main.rs".into(), None)));
            assert_eq!(named("file:///tmp/a/b.png"), Some(("/tmp/a/b.png".into(), None)));
        }
        assert_eq!(named("src/main.rs:12"), None);
        assert_eq!(named("https://example.com/a.html"), None);
    }

    #[test]
    fn a_transcript_names_a_path_only_where_the_path_ends() {
        let text = "보세요: [시안](/tmp/mock/index.html). 그리고 `/tmp/mock/a b.png`, /tmp/mock/c%20d.png 도.";
        assert!(mentions(text, "/tmp/mock/index.html"));
        assert!(mentions(text, "/tmp/mock/a b.png"));
        assert!(mentions(text, "/tmp/mock/c d.png"));
        assert!(!mentions(text, "/tmp/mock/index.htm"));
        assert!(!mentions(text, "/tmp/mock"));
        assert!(!mentions("/tmp/mock/index.html.bak", "/tmp/mock/index.html"));
        assert!(!mentions("/tmp/mock/index.html-old", "/tmp/mock/index.html"));
        assert!(mentions("(/tmp/mock/index.html)", "/tmp/mock/index.html"));
        assert!(mentions("/tmp/mock/index.html:12", "/tmp/mock/index.html"));
        assert!(!mentions("anything", ""));
    }

    #[test]
    fn a_link_percent_encoded_names_the_path_the_page_decodes() {
        let said = "Done: [preview](file:///tmp/mock/%EC%8B%9C%EC%95%88.html) and ![shot](/tmp/mock/shot%20%281%29.png)";
        assert!(mentions(said, "/tmp/mock/시안.html"));
        assert!(mentions(said, "/tmp/mock/shot (1).png"));
        assert!(!mentions("[old](/tmp/mock/%EC%8B%9C%EC%95%88.html.bak)", "/tmp/mock/시안.html"), "a longer path is not this one");
        assert!(!mentions(said, "/tmp/mock/other.html"));
    }

    #[test]
    fn only_an_existing_file_outside_home_and_its_private_folders_is_offered() {
        let base = std::env::temp_dir().join(format!("mc-outside-{}", mighty_core::wire::new_id()));
        let home = base.join("home");
        let mock = home.join("work/mockups");
        std::fs::create_dir_all(&mock).unwrap();
        std::fs::create_dir_all(home.join(".ssh")).unwrap();
        std::fs::write(mock.join("index.html"), "<p>시안</p>").unwrap();
        std::fs::write(home.join(".ssh/id_ed25519"), "key").unwrap();
        std::fs::write(home.join("notes.txt"), "home").unwrap();
        let outside = |p: &std::path::Path| outside_file(&p.to_string_lossy(), Some(&home));
        let real_mock = workspace_files::real_path(&mock).unwrap();
        assert_eq!(
            outside(&mock.join("index.html")),
            Some(Outside { folder: real_mock.to_string_lossy().into_owned(), name: "index.html".into() })
        );
        assert_eq!(outside(&mock), None, "a folder is not a file");
        assert_eq!(outside(&mock.join("missing.html")), None);
        assert_eq!(outside(&home.join(".ssh/id_ed25519")), None, "never a private folder");
        for private in PRIVATE {
            let nested = home.join(private).join("deeper/still");
            std::fs::create_dir_all(&nested).unwrap();
            std::fs::write(nested.join("secret.txt"), "key").unwrap();
            assert_eq!(outside(&nested.join("secret.txt")), None, "nor below {private}");
        }
        assert_eq!(outside(&home.join("notes.txt")), None, "never the home folder itself");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(home.join(".ssh/id_ed25519"), mock.join("link.txt")).unwrap();
            assert_eq!(outside(&mock.join("link.txt")), None, "a link is judged by the file it reaches");
        }
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn a_private_folder_spelled_another_way_is_still_refused() {
        let base = std::env::temp_dir().join(format!("mc-outside-case-{}", mighty_core::wire::new_id()));
        let home = base.join("home");
        let mock = home.join("work/mockups");
        std::fs::create_dir_all(&mock).unwrap();
        std::fs::create_dir_all(home.join(".ssh")).unwrap();
        std::fs::create_dir_all(home.join("Library/Keychains")).unwrap();
        std::fs::write(mock.join("index.html"), "<p>시안</p>").unwrap();
        std::fs::write(home.join(".ssh/id_ed25519"), "key").unwrap();
        std::fs::write(home.join("Library/Keychains/login.db"), "db").unwrap();
        std::fs::write(home.join(".netrc"), "machine x").unwrap();
        let outside = |p: &std::path::Path| outside_file(&p.to_string_lossy(), Some(&home));
        let real_home = workspace_files::real_path(&home).unwrap();
        let other_home = real_home.parent().unwrap().join("HOME");
        // On a volume that tells letter case apart these files do not exist, which refuses them too.
        assert_eq!(outside(&home.join(".SSH/id_ed25519")), None, "a private folder in capitals");
        assert_eq!(outside(&home.join("library/keychains/login.db")), None, "a private folder in small letters");
        assert_eq!(outside(&other_home.join(".netrc")), None, "home itself in capitals");
        assert_eq!(outside(&other_home.join(".ssh/id_ed25519")), None, "a private folder under home in capitals");
        #[cfg(target_os = "macos")]
        {
            let data = std::path::Path::new("/System/Volumes/Data").join(real_home.strip_prefix("/").unwrap());
            if data.exists() {
                assert_eq!(outside(&data.join(".ssh/id_ed25519")), None, "a private folder through the data volume");
                assert_eq!(outside(&data.join(".netrc")), None, "home through the data volume");
            } else {
                mighty_test_skip::skipped!("the data volume part: this Mac has none");
            }
        }
        assert!(outside(&mock.join("index.html")).is_some(), "an ordinary file outside is still offered");
        std::fs::remove_dir_all(&base).unwrap();
    }
}
