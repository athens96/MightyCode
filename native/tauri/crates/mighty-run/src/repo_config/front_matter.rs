//! MC-606: whether the front matter of a skill, a command or an agent holds a key that starts something.
//!
//! YAML writes one key in many ways (an escape, a tag, an anchor, a merge, a flow mapping, a folded line), so spellings are not looked for.
//! It is the other way round: front matter holds none of the keys only when that can be shown, and everything else counts as found.
//! - Without the key's letters anywhere, and without a `\` or a tag (`!!binary`) that could write them, no reader can make the key of it.
//! - With the letters there ("React hooks" in a description), [`Lines`] has to read every line as one of a few plain forms: a plain or
//!   simply quoted key, a value of one kind, a list, a block of text. What it does not know is not plain.
//!
//! A reader of this subset and no YAML library: Claude Code 2.1.355 reads front matter that is not valid YAML too (`description: Use
//! when: ...`, common in real skills) by quoting its values line by line and reading it again, where a library only has an error, and
//! where text inside a quoted value can become a key. Tried with agents' names in the CLI alone.
//!
//! The same bytes are judged here and for an SSH machine: [`candidate`] and [`end`] are what its script does as well (mighty-core
//! `ssh::repo_config`), and it sends what they pick.

/// How far into a file the closing line may be.
pub(super) const LIMIT: usize = 64 * 1024;

/// What a file's beginning is.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Front<'a> {
    /// No front matter, or one that was read whole and holds none of the keys.
    Nothing,
    /// Front matter that holds one of the keys, or may.
    Matter(&'a str),
    /// Front matter without an end, or in no text this reads: all of the file counts.
    Whole,
}

/// Whether the file may begin with front matter: its first character that can be seen (in ASCII) is a `-`, with another after it or, as in
/// UTF-16, a zero. So is one that shows none in all of [`LIMIT`].
pub(super) fn candidate(bytes: &[u8]) -> bool {
    match bytes.iter().take(LIMIT).position(|byte| (0x21..=0x7e).contains(byte)) {
        Some(at) => bytes[at] == b'-' && matches!(bytes.get(at + 1), Some(b'-' | 0)),
        None => bytes.len() >= LIMIT,
    }
}

/// Where the closing line of `bytes` ends: the second one that is `---` and nothing else. None without one in the first [`LIMIT`].
pub(super) fn end(bytes: &[u8]) -> Option<usize> {
    let mut at = 0;
    let mut opened = false;
    for line in bytes[..bytes.len().min(LIMIT)].split_inclusive(|byte| *byte == b'\n') {
        at += line.len();
        let text = line.strip_suffix(b"\n").unwrap_or(line);
        let text = text.strip_suffix(b"\r").unwrap_or(text);
        // A line the limit cut may go on.
        let whole = line.ends_with(b"\n") || bytes.len() <= LIMIT;
        if opened && whole && text == b"---" {
            return Some(at);
        }
        opened = opened || text.contains(&b'-');
    }
    None
}

/// `keys`: what starts something. `lists`: what does so unless it is a plain list of names.
pub(super) fn front<'a>(bytes: &'a [u8], keys: &[&str], lists: &[&str]) -> Front<'a> {
    if !candidate(bytes) {
        return Front::Nothing;
    }
    let end = end(bytes);
    let Ok(text) = std::str::from_utf8(&bytes[..end.unwrap_or(bytes.len())]) else {
        // Text of another kind with nothing in it that is `---` is not front matter in any reading, UTF-16 aside.
        return if bytes.contains(&0) || end.is_some() { Front::Whole } else { opening_or(bytes) };
    };
    let text = text.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    let (first, rest) = text.split_once('\n').unwrap_or((text, ""));
    let Some(after) = first.strip_prefix("---") else {
        return if text.contains('\0') { Front::Whole } else { Front::Nothing };
    };
    if after.starts_with('-') && after.trim_end().bytes().all(|byte| byte == b'-') {
        return Front::Nothing;
    }
    if end.is_none() || text.contains('\0') {
        return Front::Whole;
    }
    let rest = rest.strip_suffix('\n').unwrap_or(rest);
    let rest = rest.strip_suffix('\r').unwrap_or(rest);
    let matter = rest.strip_suffix("---").unwrap_or(rest);
    if after.trim().is_empty() && holds_none(matter, keys, lists) {
        Front::Nothing
    } else {
        Front::Matter(text.strip_prefix("---").unwrap_or(text).trim_end().strip_suffix("---").unwrap_or(text).trim())
    }
}

/// For bytes that are no UTF-8 and have no closing line: whether they open as front matter all the same.
fn opening_or(bytes: &[u8]) -> Front<'static> {
    let first = bytes.iter().position(|byte| (0x21..=0x7e).contains(byte)).unwrap_or(0);
    if bytes[first..].starts_with(b"---") { Front::Whole } else { Front::Nothing }
}

fn folded(text: &str) -> String {
    // Up and down again, so that a letter which only looks like another (a long s) is that one.
    text.to_uppercase().to_lowercase()
}

fn holds_none(matter: &str, keys: &[&str], lists: &[&str]) -> bool {
    let words: Vec<String> = keys.iter().chain(lists).map(|key| folded(key)).collect();
    let text = folded(matter);
    if !text.contains(['\\', '!']) && words.iter().all(|word| !text.contains(word.as_str())) {
        return true;
    }
    let lists: Vec<String> = lists.iter().map(|key| folded(key)).collect();
    // Another reader's line breaks, and characters that cannot be seen.
    let odd = |c: char| c.is_control() && !matches!(c, '\n' | '\t') || matches!(c, '\u{2028}' | '\u{2029}' | '\u{feff}');
    let matter = matter.replace("\r\n", "\n");
    !matter.contains(odd) && Lines { words: &words, lists: &lists }.plain(&matter)
}

/// The reader of the plain subset.
struct Lines<'a> {
    words: &'a [String],
    lists: &'a [String],
}

/// What the lines after a value belong to while they are indented by more than the number (from -1).
#[derive(Clone, Copy)]
enum Open {
    /// A plain value that goes on.
    Text(isize),
    /// A block of text (`|`, `>`), with its first line's indentation once it is known.
    Block(isize, Option<isize>),
    /// A quoted value, to its closing quote.
    Quoted(isize, char),
}

impl Lines<'_> {
    fn plain(&self, matter: &str) -> bool {
        let mut open: Option<Open> = None;
        // The indentation of a key whose list may only hold names, while its list goes on.
        let mut names: Option<isize> = None;
        for line in matter.split('\n') {
            let body = line.trim_start_matches(' ');
            let indent = (line.len() - body.len()) as isize;
            if body.trim().is_empty() {
                continue;
            }
            match open {
                Some(Open::Quoted(outer, quote)) => {
                    // Less indented, it can become a key once the values are quoted again.
                    if indent <= outer || self.begins_with_a_key(body) {
                        return false;
                    }
                    match closing(body, quote) {
                        None => {}
                        Some(rest) if only_comment(rest) => open = None,
                        Some(_) => return false,
                    }
                    continue;
                }
                Some(Open::Block(outer, inner)) if indent > outer => {
                    if inner.is_some_and(|inner| indent < inner) || self.begins_with_a_key(body) {
                        return false;
                    }
                    open = Some(Open::Block(outer, Some(inner.unwrap_or(indent))));
                    continue;
                }
                Some(Open::Text(outer)) if indent > outer => {
                    if self.begins_with_a_key(body) || !self.only_text(body) {
                        return false;
                    }
                    continue;
                }
                _ => open = None,
            }
            if body.starts_with('#') {
                continue;
            }
            if body.starts_with('\t') || line.starts_with("---") || line.starts_with("...") {
                return false;
            }
            // `- - key: value`: each dash is an indentation of its own.
            let (mut rest, mut column, mut listed) = (body, indent, false);
            while let Some(after) = rest.strip_prefix('-').filter(|after| after.is_empty() || after.starts_with(' ')) {
                let next = after.trim_start_matches(' ');
                column += (rest.len() - next.len()) as isize;
                (rest, listed) = (next, true);
            }
            if names.is_some_and(|key| indent < key || indent == key && !listed) {
                names = None;
            }
            if rest.is_empty() {
                continue;
            }
            let outer = if listed { column - 1 } else { indent - 1 };
            let (value, outer) = match key(rest) {
                Some(_) if names.is_some() => return false,
                Some((key, value)) => {
                    let key = folded(key);
                    if self.lists.contains(&key) {
                        // An empty value: its list follows.
                        if !value.trim().is_empty() && !value.trim_start().starts_with('[') {
                            return false;
                        }
                        names = value.trim().is_empty().then_some(column);
                    } else if self.words.contains(&key) {
                        return false;
                    }
                    (value.trim_start_matches([' ', '\t']), column)
                }
                // A value on a line of its own: of a list, or under its key.
                // A colon in it would be of a key this does not know.
                None if (listed || indent > 0) && !has_colon(rest) => (rest, outer),
                None => return false,
            };
            match self.value(value, outer) {
                Some(next) => open = next,
                None => return false,
            }
        }
        !matches!(open, Some(Open::Quoted(..)))
    }

    /// What a value leaves open; None for one that is not plain.
    fn value(&self, value: &str, outer: isize) -> Option<Option<Open>> {
        let mut characters = value.chars();
        match characters.next() {
            None | Some('#') => Some(None),
            Some(quote @ ('"' | '\'')) => match closing(characters.as_str(), quote) {
                None => Some(Some(Open::Quoted(outer, quote))),
                Some(rest) => only_comment(rest).then_some(None),
            },
            Some('|' | '>') => {
                let rest = characters.as_str();
                only_comment(rest.strip_prefix(['-', '+']).unwrap_or(rest)).then_some(Some(Open::Block(outer, None)))
            }
            Some('[') => plain_list(characters.as_str()).then_some(None),
            Some('{' | '}' | ']' | '&' | '*' | '!' | '%' | '@' | '`' | ',') => None,
            Some('?' | '-') if characters.as_str().is_empty() || characters.as_str().starts_with([' ', '\t']) => None,
            Some(_) => self.only_text(value).then_some(Some(Open::Text(outer))),
        }
    }

    /// Whether a plain value is text in every reading. One with a colon in it (`Use when: ...`) is no YAML, but some readers take what
    /// follows for a mapping, so nothing in it may be one of the keys or write one.
    fn only_text(&self, value: &str) -> bool {
        if colon(value).is_none() {
            return true;
        }
        // What a value or a key of its own could begin with after a colon.
        let marked = |(at, _): (usize, &str)| {
            let next = value[at + 1..].trim_start_matches([' ', '\t']);
            next.len() < value.len() - at - 1 && next.starts_with(['&', '*', '!', '{', '[', '?', '<'])
        };
        let mut words = value.char_indices().filter(|(at, _)| *at == 0 || !value[..*at].ends_with(|c: char| c.is_alphanumeric()));
        !value.contains('\\') && !value.match_indices(':').any(marked) && !words.any(|(at, _)| self.begins_with_a_key(&value[at..]))
    }

    /// Whether text of a value begins as one of the keys would: no reader of YAML takes it for one there, but it is not plain either.
    fn begins_with_a_key(&self, body: &str) -> bool {
        let start = folded(body.trim_start_matches(|c: char| !c.is_alphanumeric() && c != '_'));
        self.words.iter().any(|word| {
            start.strip_prefix(word.as_str()).is_some_and(|rest| rest.trim_start_matches(['"', '\'', ' ', '\t']).starts_with(':'))
        })
    }
}

fn ends(rest: &str) -> bool {
    rest.is_empty() || rest.starts_with([' ', '\t'])
}

/// Where the first colon is that ends a plain key.
fn colon(line: &str) -> Option<usize> {
    Some(line.match_indices(':').find(|(at, _)| ends(&line[at + 1..]))?.0)
}

/// Whether text on a line of its own has a colon after it that would make a key of it. One inside quotes does not.
fn has_colon(text: &str) -> bool {
    match text.chars().next().filter(|c| matches!(c, '"' | '\'')) {
        Some(quote) => closing(&text[1..], quote).is_some_and(|rest| colon(rest).is_some()),
        None => colon(text).is_some(),
    }
}

/// The key a line begins with and what follows its colon; None for a line without a plain or simply quoted one.
fn key(line: &str) -> Option<(&str, &str)> {
    if let Some(quote) = line.chars().next().filter(|c| matches!(c, '"' | '\'')) {
        let (key, rest) = line[1..].split_once(quote)?;
        let value = rest.trim_start_matches([' ', '\t']).strip_prefix(':')?;
        return (!key.contains(['\\', '"', '\'']) && ends(value)).then_some((key, value));
    }
    let at = colon(line)?;
    let key = line[..at].trim_end();
    let plain = |c: char| c.is_alphanumeric() || " _-./$()+@".contains(c);
    let begins = key.starts_with(|c: char| c.is_alphanumeric() || matches!(c, '_' | '$' | '.' | '/'));
    (begins && key.chars().all(plain)).then_some((key, &line[at + 1..]))
}

/// What follows the closing quote of a quoted value; None when it goes on past `text`.
fn closing(text: &str, quote: char) -> Option<&str> {
    let mut characters = text.char_indices();
    while let Some((at, c)) = characters.next() {
        if c == '\\' && quote == '"' {
            characters.next();
        } else if c == quote {
            let rest = &text[at + 1..];
            if quote == '\'' && rest.starts_with('\'') {
                characters.next();
            } else {
                return Some(rest);
            }
        }
    }
    None
}

fn only_comment(rest: &str) -> bool {
    let after = rest.trim_start_matches([' ', '\t']);
    after.is_empty() || after.starts_with('#') && after.len() < rest.len()
}

/// `a, b(c:*), "d"]`: a list on one line with nothing in it but plain and simply quoted words.
fn plain_list(text: &str) -> bool {
    let mut rest = text;
    loop {
        rest = rest.trim_start_matches([' ', '\t']);
        if let Some(after) = rest.strip_prefix(']') {
            return only_comment(after);
        }
        rest = match rest.chars().next() {
            Some(quote @ ('"' | '\'')) => match closing(&rest[1..], quote) {
                Some(after) => after,
                None => return false,
            },
            Some(c) if c.is_alphanumeric() || matches!(c, '_' | '/' | '.' | '$' | '<' | '(') => {
                let stop = rest.find([',', '[', ']', '{', '}', '"', '#']).unwrap_or(rest.len());
                let word = rest[..stop].trim_end();
                if word.contains(": ") || word.contains(":\t") || word.ends_with(':') {
                    return false;
                }
                &rest[stop..]
            }
            _ => return false,
        };
        rest = rest.trim_start_matches([' ', '\t']);
        match rest.strip_prefix(',') {
            Some(after) => rest = after,
            None if rest.starts_with(']') => {}
            None => return false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEYS: [&str; 1] = ["hooks"];
    const LISTS: [&str; 1] = ["mcpServers"];

    fn nothing(matter: &str) -> bool {
        front(format!("---\n{matter}\n---\nbody").as_bytes(), &KEYS, &LISTS) == Front::Nothing
    }

    #[test]
    fn a_key_is_seen_however_yaml_writes_it() {
        for matter in [
            "hooks:\n  Stop: []",
            "hooks:",
            "Hooks: {}",
            "'hooks' : {}",
            "name: a\n\"hooks\":\n  Stop: []",
            "{name: a, hooks: {}}",
            "# c\n{name: s, hooks: {}}",
            "name: s\n&a hooks:\n  Stop: []",
            "name: s\n!!str hooks:\n  Stop: []",
            "name: s\n!!binary aG9va3M=:\n  Stop: []",
            "\"\\x68ooks\": {}",
            "\"\\u0068ooks\": {}",
            "\"\\U00000068ooks\": {}",
            "? hooks\n: {}",
            "? \"ho\\\n  oks\"\n: {}",
            "x: &h {hooks: {}}\n<<: *h",
            "x: &h\n  hooks: {}\n<<: *h",
            "x: {<<: {hooks: {}}}",
            "- hooks: {}",
            "a:\n  - - hooks: {}",
            "a: [hooks: {}]",
            "a: [{hooks: {}}]",
            "a: [x,\n  hooks: {}]",
            "a: b\rhooks: {}",
            "a: b\u{85}hooks: {}",
            "a: b\u{2028}hooks: {}",
            "a: b\n...\nhooks: {}",
            "a: b\n--- \nhooks: {}",
            "a: b\n--- {hooks: {}}",
            "\thooks: {}",
            // A value that Claude Code quotes again, which leaves the next line a key.
            "description: a: b\nz: \"q {\nhooks:\n  Stop: []\ny: r\"",
            "z: \"q\n\\\"hooks: x\"",
            "a: |2\n  x\nb: hooks",
            "a: |\n    x\n  hooks: {}",
            "a*b: {hooks: {}}",
            "a: \"b\" hooks: {}",
            "a: b: hooks: {}",
            "a: b: \"\\x68ooks\": {}",
            "a: b: !!binary aG9va3M=: {}",
            "a: b: {c: d, x: hooks}",
            "a:\n  b\n  <<: \"\\x68ooks\": {}",
            "mcpServers:\n  own:\n    command: x",
            "mcpServers: {own: {command: x}}",
            "mcpServers:\n  - github\n  - own:\n      command: x",
            "mcpServers:\n- github\n- {own: {command: x}}",
            "mcpServers:\n  - github\n  - \"own\":\n      command: x",
            "mcpServers: [github, {own: {command: x}}]",
            "mcpServers: *own",
        ] {
            assert!(!nothing(matter), "{matter}");
            assert!(!nothing(&matter.replace('\n', "\r\n")), "{matter}");
        }
    }

    #[test]
    fn ordinary_front_matter_is_no_question() {
        for matter in [
            "",
            "name: a\ndescription: about git hooks",
            "description: Use when: a \"hook\" & hooks are asked for, *now*!\npath: C:\\hooks\\it",
            "name: a # hooks\n# hooks here\nallowed-tools: Bash(git:*), Read",
            "allowed-tools: [Bash(git:*), \"Read\", 'hooks'] # c\nargument-hint: <a> [b]\nx: y",
            "description: >-\n  React hooks and\n\n    more\nname: a",
            "description: |\n  React hooks\nname: a",
            "description: \"React hooks\n  over two lines\"\nname: 'it''s hooks'",
            "description:\n  React hooks on their own line\n  and one more\nname: a",
            "description: React hooks\n  that go on\nname: a",
            "tags:\n  - hooks\n  - \"react\"\nmetadata:\n  on: [hooks, x]\n  b:\n  - c: hooks\n    d: e",
            "mcpServers:\n  - github\n  - 'files'\nname: hooks",
            "mcpServers:\n- github\nname: a",
            "mcpServers: [github, files]",
            "mcpServers:",
        ] {
            assert!(nothing(matter), "{matter}");
            assert!(nothing(&matter.replace('\n', "\r\n")), "{matter}");
        }
        for text in
            ["", "hooks: {}", "- a\n- b\n", "-----\nhooks: {}\n-----\n", "한글\n\n---\nhooks: {}\n---\n", "# T\n\n---\nhooks\n---\n"]
        {
            assert_eq!(front(text.as_bytes(), &KEYS, &LISTS), Front::Nothing, "{text}");
        }
    }

    #[test]
    fn what_was_not_read_to_its_closing_line_counts_whole() {
        let utf16 = |bytes: fn(u16) -> [u8; 2], mark: &[u8]| {
            [mark, &"---\nname: a\n---\n".encode_utf16().flat_map(bytes).collect::<Vec<u8>>()].concat()
        };
        for bytes in [
            utf16(u16::to_le_bytes, b"\xff\xfe"),
            utf16(u16::to_be_bytes, b"\xfe\xff"),
            utf16(u16::to_le_bytes, b""),
            b"---\nname: a\n".to_vec(),
            b"---\rname: a\r---\r".to_vec(),
            b"---\nname: \xff\n---\n".to_vec(),
            b"---\nname: \0\n---\n".to_vec(),
            format!("---\nname: {}\n---\n", "a".repeat(LIMIT)).into_bytes(),
            format!("{}---\nhooks: {{}}\n---\n", " ".repeat(LIMIT)).into_bytes(),
        ] {
            assert_eq!(front(&bytes, &KEYS, &LISTS), Front::Whole, "{:?}", String::from_utf8_lossy(&bytes[..12]));
        }
        assert!(matches!(front(b"\xef\xbb\xbf\n---  \nhooks: {}\n---", &KEYS, &LISTS), Front::Matter("hooks: {}")));
        // The closing line counts to the limit's last byte and not past it.
        let ends_at = |size: usize| format!("---\n{}\n---\n", "a".repeat(size - 9)).into_bytes();
        assert_eq!((end(&ends_at(LIMIT)), end(&ends_at(LIMIT + 1))), (Some(LIMIT), None));
    }
}
