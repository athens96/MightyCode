//! MC-185: the credential vault of sandboxed runs. The person keeps a secret (an API token) in the OS keychain and binds it to the
//! hosts it may go to and, optionally, the header it goes in (`Authorization: Bearer {secret}`). A sandboxed run never sees the
//! secret: its environment carries only a placeholder ([`placeholder`], under [`env_name`]) and the address of the proxy's relay
//! ([`url_env_name`]). The run's allow-list proxy puts the real secret in on the way out, and only toward the bound hosts:
//!
//! - **Plain-HTTP requests through the proxy** (`GET http://host:port/…`, absolute form): to a bound host the placeholder is replaced
//!   in the header values, the header is set and `Host` is made the bound host's (a shared server's other site never gets it).
//!   Toward any other host nothing is replaced (a warning without the secret is logged). A host rule's port is 443 unless the person
//!   wrote another, so a plain-HTTP request gets the secret only when the person bound `host:80` (or another port) on purpose.
//! - **The relay** (`http://127.0.0.1:<proxy port>/vault/<run key>/<name>/<path>`): the proxy itself sends the request on over TLS
//!   to the entry's first named host (`https://<host>/<path>`), with the placeholder replaced in the header values and the header
//!   set. This is the way to use a secret with an HTTPS API: point the tool's base URL at `$MIGHTY_VAULT_<NAME>_URL`. The run key is
//!   random per run and only in the run's environment, so another program on this computer cannot use the relay.
//!
//! A placeholder in the request line (a query string) is never replaced: a URL is what a server logs, stores and shows back, so the
//! run could read the secret back another way. An API that takes its key in the URL is not supported; a header is.
//! - **HTTPS through `CONNECT`**: the tunnel is encrypted end to end and the proxy does not intercept TLS, so nothing can be put in;
//!   a placeholder sent that way reaches the server as the placeholder (useless to anyone who catches it).
//!
//! What comes back on an injected request or the relay has every copy of the secret masked (`*`, the same length, so lengths and
//! framing hold), and the request asks for an uncompressed answer so the mask can see it. Request bodies are sent on as they came:
//! only the headers are rewritten. The mask is a second line, not a promise: a host that stores or transforms what it is sent could
//! still hand the secret back, so bind a secret only to the API that needs it.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use super::hosts::{HostRule, Target};

/// What a placeholder starts with: `mighty-vault-placeholder-<name>`.
pub const PLACEHOLDER_PREFIX: &str = "mighty-vault-placeholder-";
/// The relay's path prefix on the proxy's own port.
pub const RELAY_PREFIX: &str = "/vault/";
/// The most entries the vault keeps.
pub const MAX_ENTRIES: usize = 32;
/// The longest entry name.
pub const NAME_LIMIT: usize = 32;
/// The most hosts one entry may name.
pub const MAX_HOSTS: usize = 16;
/// The shortest and longest secret the vault takes (a short one would mask ordinary text in answers).
pub const SECRET_MIN: usize = 8;
pub const SECRET_MAX: usize = 8 * 1024;
/// What stands in the header template for the secret.
pub const SECRET_MARK: &str = "{secret}";

/// One entry of the vault as settings keep it: never the secret itself (that is in the OS keychain under [`secret_item`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultEntry {
    /// `[a-z0-9][a-z0-9_-]*`, at most [`NAME_LIMIT`] characters.
    pub name: String,
    /// Allow-list entries (`api.github.com`, `*.example.com`, `intranet.local:80`): the only hosts the secret goes to.
    #[serde(default)]
    pub hosts: Vec<String>,
    /// `Header-Name: value with {secret}`; None for placeholder substitution only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header: Option<String>,
    /// When it was made (RFC 3339).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
}

/// Why an entry or a secret is refused (the page's words are the app's, by this code).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryError {
    Name,
    NoHosts,
    Host,
    TooManyHosts,
    Header,
    Secret,
}

impl EntryError {
    pub fn code(self) -> &'static str {
        match self {
            EntryError::Name => "name",
            EntryError::NoHosts => "noHosts",
            EntryError::Host => "host",
            EntryError::TooManyHosts => "tooManyHosts",
            EntryError::Header => "header",
            EntryError::Secret => "secret",
        }
    }
}

/// Whether `name` is an entry name.
pub fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && name.len() <= NAME_LIMIT
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

/// The value the run's environment carries in place of the secret.
pub fn placeholder(name: &str) -> String {
    format!("{PLACEHOLDER_PREFIX}{name}")
}

/// `MIGHTY_VAULT_<NAME>`: the placeholder's variable.
pub fn env_name(name: &str) -> String {
    format!("MIGHTY_VAULT_{}", name.to_ascii_uppercase().replace('-', "_"))
}

/// `MIGHTY_VAULT_<NAME>_URL`: the relay's address for the entry.
pub fn url_env_name(name: &str) -> String {
    format!("{}_URL", env_name(name))
}

/// The keychain item of an entry's secret.
pub fn secret_item(name: &str) -> String {
    format!("vault.{name}")
}

/// Headers the vault never sets: they frame the request or name its target.
const FRAMING_HEADERS: [&str; 8] =
    ["host", "content-length", "transfer-encoding", "connection", "proxy-connection", "keep-alive", "upgrade", "te"];

fn is_token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(c)
}

/// A header template read: its name and its value with [`SECRET_MARK`] once. None for one that is not a header line.
pub fn parse_header(template: &str) -> Option<(String, String)> {
    let (name, value) = template.split_once(':')?;
    let (name, value) = (name.trim(), value.trim());
    if name.is_empty()
        || name.len() > 64
        || !name.chars().all(is_token_char)
        || FRAMING_HEADERS.contains(&name.to_ascii_lowercase().as_str())
    {
        return None;
    }
    if value.matches(SECRET_MARK).count() != 1 || value.len() > 512 || value.chars().any(|c| c.is_control()) {
        return None;
    }
    Some((name.to_string(), value.to_string()))
}

/// Whether a secret may be kept: [`SECRET_MIN`] to [`SECRET_MAX`] bytes, no control character (it goes into a header line), not a
/// placeholder.
pub fn valid_secret(secret: &str) -> bool {
    (SECRET_MIN..=SECRET_MAX).contains(&secret.len())
        && !secret.chars().any(|c| c.is_control())
        && !secret.contains(PLACEHOLDER_PREFIX)
        && secret.trim() == secret
}

impl VaultEntry {
    /// The entry checked: its name, hosts (each an allow-list entry, at least one) and header.
    pub fn check(&self) -> Result<(), EntryError> {
        if !valid_name(&self.name) {
            return Err(EntryError::Name);
        }
        if self.hosts.is_empty() {
            return Err(EntryError::NoHosts);
        }
        if self.hosts.len() > MAX_HOSTS {
            return Err(EntryError::TooManyHosts);
        }
        if self.hosts.iter().any(|h| HostRule::parse(h).is_none()) {
            return Err(EntryError::Host);
        }
        if self.header.as_deref().is_some_and(|h| parse_header(h).is_none()) {
            return Err(EntryError::Header);
        }
        Ok(())
    }

    pub fn rules(&self) -> Vec<HostRule> {
        self.hosts.iter().filter_map(|h| HostRule::parse(h)).collect()
    }

    /// Where the relay sends the entry's requests: its first host that is a name, not a wildcard.
    pub fn relay_target(&self) -> Option<Target> {
        self.rules().into_iter().find(|r| !r.wildcard).map(|r| Target { host: r.host, port: r.port })
    }
}

/// The vault's file (`<data>/sandbox/vault.json`): the entries, never a secret.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultFile {
    #[serde(default)]
    pub entries: Vec<VaultEntry>,
}

impl VaultFile {
    /// The file's text read; entries that do not check out are dropped.
    pub fn parse(text: &str) -> VaultFile {
        let mut file: VaultFile = serde_json::from_str(text).unwrap_or_default();
        let mut seen = std::collections::HashSet::new();
        let mut seen_envs = std::collections::HashSet::new();
        file.entries.retain(|e| e.check().is_ok() && seen.insert(e.name.clone()) && seen_envs.insert(env_name(&e.name)));
        file.entries.truncate(MAX_ENTRIES);
        file
    }

    pub fn text(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".into())
    }
}

/// A secret in memory: its `Debug` never shows it.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(text: &str) -> Option<Secret> {
        valid_secret(text).then(|| Secret(text.to_string()))
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(…)")
    }
}

/// One entry with its secret, as a run's proxy holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    pub name: String,
    pub placeholder: String,
    secret: Secret,
    rules: Vec<HostRule>,
    /// The rules written with their port (`host:80`): only these take the secret in a plain-HTTP request.
    plain_rules: Vec<HostRule>,
    header: Option<(String, String)>,
    relay: Option<Target>,
}

impl Binding {
    /// None when the entry does not check out or the secret is not one the vault takes.
    pub fn new(entry: &VaultEntry, secret: &str) -> Option<Binding> {
        entry.check().ok()?;
        Some(Binding {
            name: entry.name.clone(),
            placeholder: placeholder(&entry.name),
            secret: Secret::new(secret)?,
            rules: entry.rules(),
            plain_rules: entry.hosts.iter().filter(|h| port_written(h)).filter_map(|h| HostRule::parse(h)).collect(),
            header: entry.header.as_deref().and_then(parse_header),
            relay: entry.relay_target(),
        })
    }

    /// Whether the secret may go to `target`.
    pub fn allows(&self, target: &Target) -> bool {
        self.rules.iter().any(|r| r.matches(target))
    }

    /// Whether the secret may go to `target` in a plain-HTTP request: only to a host the person listed with that port on purpose
    /// (a host written without one means HTTPS, port 443).
    pub fn allows_plain(&self, target: &Target) -> bool {
        self.plain_rules.iter().any(|r| r.matches(target))
    }

    fn header_line(&self) -> Option<(String, String)> {
        self.header.as_ref().map(|(name, value)| (name.clone(), value.replace(SECRET_MARK, self.secret.expose())))
    }
}

/// Whether a host rule as typed names its port (`example.com:80`, `[::1]:8080`), rather than taking HTTPS's 443.
fn port_written(text: &str) -> bool {
    let text = text.trim();
    Target::parse(text.strip_prefix("*.").unwrap_or(text), 0).is_some()
}

/// Where a warning goes (the app's log); it is never given a secret.
pub type Warn = Arc<dyn Fn(&str) + Send + Sync>;

/// The vault of one run: its bindings, the relay's key and where its warnings go.
#[derive(Clone, Default)]
pub struct VaultSet {
    bindings: Vec<Binding>,
    /// Random per run: the relay's path carries it (only the run's environment has it).
    key: String,
    warn: Option<Warn>,
}

impl std::fmt::Debug for VaultSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VaultSet").field("bindings", &self.bindings).finish_non_exhaustive()
    }
}

impl PartialEq for VaultSet {
    fn eq(&self, other: &VaultSet) -> bool {
        self.bindings == other.bindings
    }
}

impl Eq for VaultSet {}

/// What rewriting a request head came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rewritten {
    pub head: Vec<u8>,
    /// The entries whose secret went in.
    pub injected: Vec<String>,
}

/// A relay request: the target and the head to send it over TLS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Relay {
    pub name: String,
    pub target: Target,
    pub head: Vec<u8>,
}

/// Why a relay request is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelayRefusal {
    /// No entry of that name in this run's vault.
    Unknown,
    /// The entry names only wildcards: there is no host to send to.
    NoHost,
    /// The head could not be read.
    Bad,
}

/// A head split into its request line and header lines (text only; None for a head that is not UTF-8, has bare CR/LF, or invalid headers).
fn split_head(head: &[u8]) -> Option<(String, Vec<String>)> {
    let text = std::str::from_utf8(head).ok()?;
    let text = text.strip_suffix("\r\n\r\n")?;
    let mut lines = text.split("\r\n");
    let first = lines.next()?;
    if first.contains(['\r', '\n']) {
        return None;
    }
    let mut headers = Vec::new();
    for line in lines {
        if line.contains(['\r', '\n']) {
            return None;
        }
        let (name, value) = line.split_once(':')?;
        if name.is_empty() || !name.chars().all(is_token_char) {
            return None;
        }
        if value.chars().any(|c| c.is_control() && c != '\t') {
            return None;
        }
        headers.push(line.to_string());
    }
    Some((first.to_string(), headers))
}

fn header_name(line: &str) -> Option<String> {
    line.split_once(':').map(|(name, _)| name.trim().to_ascii_lowercase())
}

fn join_head(first: &str, headers: &[String]) -> Vec<u8> {
    let mut out = String::with_capacity(first.len() + headers.iter().map(|h| h.len() + 2).sum::<usize>() + 4);
    out.push_str(first);
    out.push_str("\r\n");
    for header in headers {
        out.push_str(header);
        out.push_str("\r\n");
    }
    out.push_str("\r\n");
    out.into_bytes()
}

impl VaultSet {
    pub fn new(bindings: Vec<Binding>) -> VaultSet {
        let mut bytes = [0u8; 16];
        let key = if getrandom::fill(&mut bytes).is_ok() {
            bytes.iter().map(|b| format!("{b:02x}")).collect()
        } else {
            // No randomness: no relay (an empty key matches no path).
            String::new()
        };
        VaultSet { bindings, key, warn: None }
    }

    /// The relay's base address of `name` on the proxy's `port`.
    pub fn relay_url(&self, port: u16, name: &str) -> String {
        format!("http://127.0.0.1:{port}{RELAY_PREFIX}{}/{name}", self.key)
    }

    pub fn with_warn(mut self, warn: Warn) -> VaultSet {
        self.warn = Some(warn);
        self
    }

    pub fn is_empty(&self) -> bool {
        self.bindings.is_empty()
    }

    pub fn names(&self) -> Vec<String> {
        self.bindings.iter().map(|b| b.name.clone()).collect()
    }

    fn warn(&self, message: &str) {
        if let Some(warn) = &self.warn {
            warn(message);
        }
    }

    /// The run's environment: each entry's placeholder and the relay's address on the proxy's `port`. Never a secret.
    pub fn environment(&self, port: u16) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for binding in &self.bindings {
            out.push((env_name(&binding.name), binding.placeholder.clone()));
            out.push((url_env_name(&binding.name), self.relay_url(port, &binding.name)));
        }
        out
    }

    /// Whether any entry's secret may go to `target` (its answers are then masked).
    pub fn covers(&self, target: &Target) -> bool {
        self.bindings.iter().any(|b| b.allows(target))
    }

    /// The secrets, for masking answers.
    pub fn secrets(&self) -> Vec<Vec<u8>> {
        self.bindings.iter().map(|b| b.secret.expose().as_bytes().to_vec()).collect()
    }

    /// A placeholder seen on its way to `target`, not one of its entry's hosts: logged without the secret, left as it is.
    pub fn note_unbound(&self, head: &[u8], target: &Target) {
        for binding in &self.bindings {
            if !binding.allows(target) && contains_placeholder(head, binding.placeholder.as_bytes()) {
                self.warn(&format!(
                    "vault: the placeholder of '{}' was sent toward {}, which is not one of its hosts; it was left as it is",
                    binding.name,
                    target.label()
                ));
            }
        }
    }

    /// Puts the secrets of the entries bound to `target` into the header values of `head` (never its request line); any other
    /// placeholder stays (and is logged). Toward a bound host the request asks for an uncompressed answer, names that host in `Host`
    /// and closes the connection after the answer. `default_port`: the scheme's (80 for plain HTTP, 443 for the relay's TLS).
    /// When `only_header_of` is `Some(name)`, only that entry's configured `header` is injected so same-host entries cannot overwrite it.
    /// `plain`: a plain-HTTP request, where a secret goes only to a host listed with that port ([`Binding::allows_plain`]).
    fn rewrite(
        &self,
        first: String,
        headers: Vec<String>,
        target: &Target,
        default_port: u16,
        only_header_of: Option<&str>,
        plain: bool,
    ) -> (String, Vec<String>, Vec<String>) {
        let mut headers = headers;
        let mut injected = Vec::new();
        let mut order: Vec<&Binding> = self.bindings.iter().collect();
        order.sort_by_key(|b| std::cmp::Reverse(b.name.len()));
        for binding in order {
            let needle = binding.placeholder.as_bytes();
            let in_line = contains_placeholder(first.as_bytes(), needle);
            let in_headers = headers.iter().any(|h| contains_placeholder(h.as_bytes(), needle));
            let allowed = if plain { binding.allows_plain(target) } else { binding.allows(target) };
            if (in_line || in_headers) && !allowed {
                self.warn(&format!(
                    "vault: the placeholder of '{}' was sent toward {}, which is not one of its hosts; it was left as it is",
                    binding.name,
                    target.label()
                ));
            } else if in_line {
                self.warn(&format!(
                    "vault: the placeholder of '{}' was in the request line toward {}, where it is never replaced",
                    binding.name,
                    target.label()
                ));
            }
            if !allowed {
                continue;
            }
            if in_headers {
                for header in headers.iter_mut() {
                    if let Some((name, value)) = header.split_once(':') {
                        *header = format!("{name}:{}", replace_placeholder(value, &binding.placeholder, binding.secret.expose()));
                    }
                }
            }
            let present = in_headers;
            let inject_header = only_header_of.is_none_or(|n| n == binding.name);
            if inject_header && let Some((name, value)) = binding.header_line() {
                let lower = name.to_ascii_lowercase();
                headers.retain(|h| header_name(h).as_deref() != Some(lower.as_str()));
                headers.push(format!("{name}: {value}"));
            }
            if present || (inject_header && binding.header.is_some()) {
                injected.push(binding.name.clone());
            }
        }
        if self.covers(target) {
            headers.retain(|h| {
                !matches!(
                    header_name(h).as_deref(),
                    Some("host" | "accept-encoding" | "connection" | "proxy-connection" | "keep-alive" | "proxy-authorization")
                )
            });
            let host = if target.port == default_port {
                if target.host.contains(':') { format!("[{}]", target.host) } else { target.host.clone() }
            } else {
                target.label()
            };
            headers.insert(0, format!("Host: {host}"));
            headers.push("Accept-Encoding: identity".into());
            headers.push("Connection: close".into());
        }
        (first, headers, injected)
    }

    /// A plain-HTTP request's head (absolute form) on its way to `target`, with the secrets bound to it put in. A head that cannot
    /// be read as text is sent as it came (nothing is put in).
    pub fn rewrite_forward(&self, head: &[u8], target: &Target) -> Rewritten {
        if self.bindings.is_empty() {
            return Rewritten { head: head.to_vec(), injected: vec![] };
        }
        let Some((first, headers)) = split_head(head) else {
            self.note_unbound(head, target);
            return Rewritten { head: head.to_vec(), injected: vec![] };
        };
        let (first, headers, injected) = self.rewrite(first, headers, target, 80, None, true);
        Rewritten { head: join_head(&first, &headers), injected }
    }

    /// A relay request's head (`METHOD /vault/<run key>/<name>/<path> HTTP/1.x`, origin form, or the same path on an absolute
    /// `http://127.0.0.1:<port>` URL): the entry's host and the head to send there, its `Host` that host's. A wrong key is an unknown
    /// entry.
    pub fn relay(&self, head: &[u8]) -> Result<Relay, RelayRefusal> {
        let (first, headers) = split_head(head).ok_or(RelayRefusal::Bad)?;
        let mut parts = first.split(' ');
        let (method, uri, version) = (parts.next(), parts.next(), parts.next());
        let (Some(method), Some(uri), Some(version), None) = (method, uri, version, parts.next()) else {
            return Err(RelayRefusal::Bad);
        };
        if !matches!(version, "HTTP/1.0" | "HTTP/1.1") || method.is_empty() || !method.chars().all(|c| c.is_ascii_uppercase()) {
            return Err(RelayRefusal::Bad);
        }
        let path = relay_path(uri).ok_or(RelayRefusal::Bad)?;
        let rest = path.strip_prefix(RELAY_PREFIX).ok_or(RelayRefusal::Bad)?;
        let rest = match rest.split_once('/') {
            Some((key, rest)) if !self.key.is_empty() && key == self.key => rest,
            _ => return Err(RelayRefusal::Unknown),
        };
        let (name, tail) = match rest.find(['/', '?']) {
            Some(at) => (&rest[..at], &rest[at..]),
            None => (rest, ""),
        };
        let binding = self.bindings.iter().find(|b| b.name == name).ok_or(RelayRefusal::Unknown)?;
        let target = binding.relay.clone().ok_or(RelayRefusal::NoHost)?;
        let tail = if tail.is_empty() {
            "/".to_string()
        } else if tail.starts_with('?') {
            format!("/{tail}")
        } else {
            tail.to_string()
        };
        if tail.contains(' ') || tail.chars().any(char::is_control) || tail.starts_with("//") {
            return Err(RelayRefusal::Bad);
        }
        let (first, headers, _) = self.rewrite(format!("{method} {tail} HTTP/1.1"), headers, &target, 443, Some(&binding.name), false);
        Ok(Relay { name: binding.name.clone(), target, head: join_head(&first, &headers) })
    }
}

/// The path of a relay request's target: origin form as it is, an absolute `http://127.0.0.1:…` or `http://localhost:…` URL's path.
fn relay_path(uri: &str) -> Option<&str> {
    if uri.starts_with('/') {
        return Some(uri);
    }
    let rest = uri.strip_prefix("http://127.0.0.1:").or_else(|| uri.strip_prefix("http://localhost:"))?;
    let at = rest.find('/')?;
    rest[..at].parse::<u16>().ok()?;
    Some(&rest[at..])
}

/// Whether `head`'s first line asks for the relay (origin form under [`RELAY_PREFIX`], or that path on the proxy's own address).
pub fn is_relay_line(line: &str, own_port: u16) -> bool {
    let mut parts = line.split(' ');
    let (_, Some(uri)) = (parts.next(), parts.next()) else { return false };
    if uri.starts_with(RELAY_PREFIX) {
        return true;
    }
    let own = [format!("http://127.0.0.1:{own_port}{RELAY_PREFIX}"), format!("http://localhost:{own_port}{RELAY_PREFIX}")];
    own.iter().any(|prefix| uri.starts_with(prefix.as_str()))
}

fn is_name_byte(b: u8) -> bool {
    b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_')
}

fn contains_placeholder(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || haystack.len() < needle.len() {
        return false;
    }
    let mut at = 0;
    while let Some(pos) = haystack[at..].windows(needle.len()).position(|w| w == needle) {
        let start = at + pos;
        if haystack.get(start + needle.len()).is_none_or(|b| !is_name_byte(*b)) {
            return true;
        }
        at = start + 1;
    }
    false
}

fn replace_placeholder(text: &str, placeholder: &str, secret: &str) -> String {
    let bytes = text.as_bytes();
    let needle = placeholder.as_bytes();
    if needle.is_empty() || bytes.len() < needle.len() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    let mut i = 0;
    while i + needle.len() <= bytes.len() {
        if &bytes[i..i + needle.len()] == needle && bytes.get(i + needle.len()).is_none_or(|b| !is_name_byte(*b)) {
            out.push_str(&text[last..i]);
            out.push_str(secret);
            i += needle.len();
            last = i;
        } else {
            i += 1;
        }
    }
    out.push_str(&text[last..]);
    out
}

/// Masks every copy of the secrets in a stream as it passes: each byte of a copy becomes `*` (the same length, so a
/// `Content-Length` or a chunk's size still holds). A copy split across two reads is caught: the last bytes of each read wait for
/// the next one.
pub struct Masker {
    secrets: Vec<Vec<u8>>,
    held: Vec<u8>,
    keep: usize,
}

impl Masker {
    pub fn new(secrets: Vec<Vec<u8>>) -> Masker {
        let secrets: Vec<Vec<u8>> = secrets.into_iter().filter(|s| !s.is_empty()).collect();
        let keep = secrets.iter().map(Vec::len).max().unwrap_or(1).saturating_sub(1);
        Masker { secrets, held: Vec::new(), keep }
    }

    fn mask(&self, bytes: &mut [u8]) {
        for secret in &self.secrets {
            let mut at = 0;
            while at + secret.len() <= bytes.len() {
                if &bytes[at..at + secret.len()] == secret.as_slice() {
                    bytes[at..at + secret.len()].fill(b'*');
                    at += secret.len();
                } else {
                    at += 1;
                }
            }
        }
    }

    /// How many of the last bytes of `bytes` could be the start of a secret (held back for the next read).
    fn pending(&self, bytes: &[u8]) -> usize {
        let longest = self.keep.min(bytes.len());
        (1..=longest).rev().find(|k| self.secrets.iter().any(|s| s.len() > *k && bytes[bytes.len() - k..] == s[..*k])).unwrap_or(0)
    }

    /// The bytes that may go on now, `chunk` taken in. Only a tail that could still become a secret waits, so a stream (an answer
    /// sent in events) is not held up.
    pub fn push(&mut self, chunk: &[u8]) -> Vec<u8> {
        self.held.extend_from_slice(chunk);
        let mut all = std::mem::take(&mut self.held);
        self.mask(&mut all);
        let cut = all.len() - self.pending(&all);
        self.held = all.split_off(cut);
        all
    }

    /// What was held back, at the stream's end.
    pub fn finish(&mut self) -> Vec<u8> {
        let mut rest = std::mem::take(&mut self.held);
        self.mask(&mut rest);
        rest
    }
}

/// Copies `from` to `to`, masking the secrets ([`Masker`]); ends when `from` does.
pub async fn copy_masked<R, W>(from: &mut R, to: &mut W, secrets: Vec<Vec<u8>>) -> std::io::Result<u64>
where
    R: AsyncRead + Unpin + ?Sized,
    W: AsyncWrite + Unpin + ?Sized,
{
    let mut masker = Masker::new(secrets);
    let mut buffer = vec![0u8; 16 * 1024];
    let mut total = 0u64;
    loop {
        let read = from.read(&mut buffer).await?;
        if read == 0 {
            let rest = masker.finish();
            to.write_all(&rest).await?;
            total += rest.len() as u64;
            to.flush().await?;
            let _ = to.shutdown().await;
            return Ok(total);
        }
        let out = masker.push(&buffer[..read]);
        to.write_all(&out).await?;
        total += out.len() as u64;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A dummy value, never a real token.
    const DUMMY: &str = "dummy-token-0123456789";

    fn entry(name: &str, hosts: &[&str], header: Option<&str>) -> VaultEntry {
        VaultEntry {
            name: name.into(),
            hosts: hosts.iter().map(|h| h.to_string()).collect(),
            header: header.map(str::to_string),
            created_at: None,
        }
    }

    fn t(text: &str) -> Target {
        Target::parse(text, 443).unwrap()
    }

    #[test]
    fn a_plain_http_request_gets_the_secret_only_on_a_port_the_person_wrote() {
        // `api.github.com` (no port) means HTTPS: a plain-HTTP request aimed at port 443 must not carry the secret.
        let https =
            VaultSet::new(vec![Binding::new(&entry("gh", &["api.github.com"], Some("Authorization: Bearer {secret}")), DUMMY).unwrap()]);
        let head = format!("GET http://api.github.com:443/user HTTP/1.1\r\nHost: api.github.com\r\nX-Token: {}\r\n\r\n", placeholder("gh"));
        let wire = https.rewrite_forward(head.as_bytes(), &t("api.github.com:443"));
        assert!(!String::from_utf8(wire.head).unwrap().contains(DUMMY) && wire.injected.is_empty());
        // `example.com:80`, written on purpose: plain HTTP to port 80 gets it.
        let plain =
            VaultSet::new(vec![Binding::new(&entry("ex", &["example.com:80"], Some("Authorization: Bearer {secret}")), DUMMY).unwrap()]);
        let head = "GET http://example.com/x HTTP/1.1\r\nHost: example.com\r\n\r\n";
        let wire = plain.rewrite_forward(head.as_bytes(), &t("example.com:80"));
        assert!(String::from_utf8(wire.head).unwrap().contains(DUMMY) && wire.injected == ["ex"]);
        assert!(port_written("*.example.com:8080") && port_written("[::1]:80") && !port_written("api.github.com"));
    }

    #[test]
    fn entries_names_and_headers_are_checked() {
        assert!(valid_name("github") && valid_name("open-ai_2") && !valid_name("GitHub") && !valid_name("-x") && !valid_name(""));
        assert!(!valid_name(&"a".repeat(NAME_LIMIT + 1)));
        assert_eq!(env_name("open-ai"), "MIGHTY_VAULT_OPEN_AI");
        assert_eq!(url_env_name("gh"), "MIGHTY_VAULT_GH_URL");
        assert_eq!(placeholder("gh"), "mighty-vault-placeholder-gh");
        assert_eq!(parse_header("Authorization: Bearer {secret}"), Some(("Authorization".into(), "Bearer {secret}".into())));
        for bad in ["Authorization: Bearer", "Host: {secret}", "Content-Length: {secret}", "Bad Name: {secret}", "X: {secret}{secret}", "X"]
        {
            assert_eq!(parse_header(bad), None, "{bad}");
        }
        assert_eq!(parse_header("X-Key: {secret}\r\nEvil: 1"), None, "no second header line");
        assert_eq!(entry("gh", &[], None).check(), Err(EntryError::NoHosts));
        assert_eq!(entry("gh", &["not a host"], None).check(), Err(EntryError::Host));
        assert_eq!(entry("gh", &["api.github.com"], Some("Authorization: x")).check(), Err(EntryError::Header));
        assert_eq!(entry("gh", &["api.github.com"], Some("Authorization: Bearer {secret}")).check(), Ok(()));
        assert!(valid_secret(DUMMY) && !valid_secret("short") && !valid_secret("dummy-token\r\nX: y") && !valid_secret(&placeholder("x")));
        assert_eq!(entry("w", &["*.example.com", "api.example.com:8443"], None).relay_target(), Some(t("api.example.com:8443")));
        assert_eq!(entry("w", &["*.example.com"], None).relay_target(), None);
        let file = VaultFile::parse(
            r#"{"entries":[{"name":"gh","hosts":["api.github.com"]},{"name":"BAD","hosts":["x.com"]},{"name":"gh","hosts":["y.com"]}]}"#,
        );
        assert_eq!(file.entries.len(), 1, "a bad entry and a second of the same name are dropped");
        assert!(!file.text().contains("secret"), "the file never has a secret field");
    }

    #[test]
    fn a_secret_never_shows_in_debug() {
        let binding = Binding::new(&entry("gh", &["api.github.com"], None), DUMMY).unwrap();
        let set = VaultSet::new(vec![binding.clone()]);
        assert!(!format!("{binding:?}").contains(DUMMY));
        assert!(!format!("{set:?}").contains(DUMMY));
        assert!(Binding::new(&entry("gh", &["api.github.com"], None), "bad\nvalue-long").is_none());
    }

    #[test]
    fn the_environment_carries_only_placeholders() {
        let set = VaultSet::new(vec![Binding::new(&entry("gh", &["api.github.com"], None), DUMMY).unwrap()]);
        let env = set.environment(4100);
        assert_eq!(
            env,
            vec![
                ("MIGHTY_VAULT_GH".to_string(), "mighty-vault-placeholder-gh".to_string()),
                ("MIGHTY_VAULT_GH_URL".to_string(), set.relay_url(4100, "gh")),
            ]
        );
        assert_eq!(set.key.len(), 32, "a random key per run");
        assert!(set.relay_url(4100, "gh").starts_with("http://127.0.0.1:4100/vault/") && set.relay_url(4100, "gh").ends_with("/gh"));
        assert!(env.iter().all(|(k, v)| !k.contains(DUMMY) && !v.contains(DUMMY)));
    }

    #[test]
    fn the_mask_catches_a_copy_split_across_reads() {
        let mut masker = Masker::new(vec![DUMMY.as_bytes().to_vec()]);
        let text = format!("{{\"echo\":\"{DUMMY}\"}}");
        let (a, b) = text.split_at(14);
        let mut out = masker.push(a.as_bytes());
        out.extend(masker.push(b.as_bytes()));
        out.extend(masker.finish());
        let out = String::from_utf8(out).unwrap();
        assert_eq!(out.len(), text.len(), "the same length");
        assert!(!out.contains(DUMMY) && out.contains(&"*".repeat(DUMMY.len())), "{out}");
    }

    #[test]
    fn the_mask_holds_back_only_what_could_still_become_a_secret() {
        let mut masker = Masker::new(vec![DUMMY.as_bytes().to_vec()]);
        assert_eq!(masker.push(b"data: hello\n\n"), b"data: hello\n\n".to_vec(), "a stream is not held up");
        assert_eq!(masker.push(b"tail dummy-to"), b"tail ".to_vec(), "a start of the secret waits");
        assert_eq!(masker.push(b"day"), b"dummy-today".to_vec(), "and goes on once it is not one");
        assert!(masker.finish().is_empty());
    }
}
