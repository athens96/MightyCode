//! An HTML file shown as a page in the files pane or a reference bubble (C# `htmlFrame`, `WebHtmlAddress`; MainWindow.WebShell.cs:84-262,
//! WebShell.cs:36-42): its folder is served under a host name of its own, `h<random>.html.mighty.invalid`, for the page's frame
//! (sandboxed to scripts only), so the css, scripts and pictures beside it load and nothing else. C# maps the folder as a WebView2
//! virtual host; here the host's custom protocol asks [`FrameHosts::serve`] for each request. Past [`MAXIMUM_HOSTS`] folders the least
//! recently addressed mapping goes, so a mapping lives while its folder is among the recently previewed ones. Answer tiles address
//! every HTML file they show, so the limit is well above C#'s eight and a folder asked for again moves to the back.
//!
//! A mapping keeps the workspace (or run folder) it was made under and the folder's place in it, and every request is read through
//! that root again: a folder on the way swapped for a link later serves nothing outside the root.

use std::path::{Path, PathBuf};

use mighty_core::workspace_files;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};

/// C# `WebShell.HtmlHostSuffix`.
pub const HOST_SUFFIX: &str = ".html.mighty.invalid";
/// C#'s `MaximumHtmlHosts` was 8. Answer tiles now take a host for every HTML folder a conversation shows (MC-420), and an evicted host
/// answers 404 to the open page's later requests, so more are kept. A mapping is a few paths and a name.
pub const MAXIMUM_HOSTS: usize = 64;
/// The largest file a frame is served (C#'s virtual host streams any size; here a file is read whole, so at most 16 MiB, and the host
/// reads few at once).
pub const MAXIMUM_ASSET_BYTES: usize = 16 * 1024 * 1024;

/// The most one answer to a `Range` request of a film or a sound carries (MC-562): the webviews ask again for the rest, so a film of any
/// size plays without being held in memory.
pub const MAXIMUM_PART_BYTES: u64 = 2 * 1024 * 1024;
/// The largest film or sound served whole: WebKit asks for a WebM with no `Range`. A larger one does not play in the page.
pub const MAXIMUM_WHOLE_MEDIA_BYTES: usize = 64 * 1024 * 1024;

/// What `Uri.EscapeDataString` leaves as it is: the unreserved characters.
const DATA_STRING: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'.').remove(b'_').remove(b'~');

/// C# `Uri.EscapeDataString`.
pub fn escape_data_string(value: &str) -> String {
    utf8_percent_encode(value, DATA_STRING).to_string()
}

fn same_folder(a: &Path, b: &Path) -> bool {
    mighty_core::normalize::ordinal_ignore_case(&a.to_string_lossy(), &b.to_string_lossy()).is_eq()
}

/// One served file: its bytes and its media type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Served {
    pub bytes: Vec<u8>,
    pub media_type: &'static str,
    /// A film's or a sound's answer: which bytes of the file these are.
    pub part: Option<Part>,
}

/// Where a served part starts and how long its file is; `whole` for a request that named no range.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Part {
    pub start: u64,
    pub total: u64,
    pub whole: bool,
}

impl Served {
    /// The answer's `Content-Range`, for a part of the file.
    pub fn content_range(&self) -> Option<String> {
        let part = self.part.filter(|p| !p.whole)?;
        Some(format!("bytes {}-{}/{}", part.start, part.start + (self.bytes.len() as u64).saturating_sub(1), part.total))
    }
}

/// The bytes a `Range` header asks of a file of `total` bytes: its first and last (`bytes=a-b`, `bytes=a-`, `bytes=-n`). None for
/// several ranges, another unit, words that are no numbers and a range past the end.
fn requested(range: &str, total: u64) -> Option<(u64, u64)> {
    let (first, last) = range.trim().strip_prefix("bytes=")?.split_once('-')?;
    let end = total.checked_sub(1)?;
    let digits = |text: &str| text.bytes().all(|b| b.is_ascii_digit()).then(|| text.parse::<u64>().ok()).flatten();
    let (start, last) = match (first, last) {
        ("", suffix) => (total.saturating_sub(digits(suffix).filter(|n| *n > 0)?), end),
        (first, "") => (digits(first)?, end),
        (first, last) => (digits(first)?, digits(last)?.min(end)),
    };
    (start <= last).then_some((start, last))
}

/// A served folder: the root it was resolved under, its place there ('/' separated, "" for the root itself) and its host.
#[derive(Debug, Clone)]
struct Mapping {
    root: PathBuf,
    folder: String,
    /// The folder's real path when it was mapped (folders compare by it, ignoring case).
    real: PathBuf,
    host: String,
}

/// The folders served and their hosts, least recently addressed first (C# `htmlHosts`, an ordered dictionary with folders compared ignoring case).
#[derive(Debug, Default)]
pub struct FrameHosts {
    hosts: Vec<Mapping>,
}

impl FrameHosts {
    /// C# `WebHtmlAddress`: the host serving the folder of `file` (a file `WorkspaceFiles.Resolve` found under `root`; a new host,
    /// dropping the least recently addressed past [`MAXIMUM_HOSTS`]), and the file's address under `origin` (the custom protocol's start for a host:
    /// `http://mightyhtml.<host>` on Windows), the name escaped. None when the file is not under the root.
    pub fn address(&mut self, root: &Path, file: &Path, origin: impl Fn(&str) -> String) -> Option<String> {
        let real = file.parent()?.to_path_buf();
        let name = file.file_name()?.to_string_lossy().into_owned();
        let real_root = workspace_files::real_path(root)?;
        let folder = workspace_files::relative(&real, &real_root)?.replace('\\', "/");
        let host = match self.hosts.iter().position(|m| same_folder(&m.real, &real)) {
            Some(index) => {
                // Asked for again: it moves to the back, after the folders that would go first.
                let mapping = self.hosts.remove(index);
                let host = mapping.host.clone();
                self.hosts.push(mapping);
                host
            }
            None => {
                if self.hosts.len() >= MAXIMUM_HOSTS {
                    self.hosts.remove(0);
                }
                let host = format!("h{}{HOST_SUFFIX}", uuid::Uuid::new_v4().simple());
                self.hosts.push(Mapping { root: root.to_path_buf(), folder, real, host: host.clone() });
                host
            }
        };
        Some(format!("{}/{}", origin(&host), escape_data_string(&name)))
    }

    /// The root and folder a host serves, if it still does.
    pub fn folder(&self, host: &str) -> Option<(PathBuf, String)> {
        self.hosts.iter().find(|m| m.host.eq_ignore_ascii_case(host)).map(|m| (m.root.clone(), m.folder.clone()))
    }

    pub fn len(&self) -> usize {
        self.hosts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.hosts.is_empty()
    }
}

/// A request's file under the folder a host serves (`folder` under `root`, as [`FrameHosts::folder`] says): GET only; the path
/// decoded, with no `..` or `.` segment, no backslash and no empty name; read through the files pane's open under the root (no link
/// out of it, the handle checked) and only when it is still inside the folder as the folder resolves now, at most
/// [`MAXIMUM_ASSET_BYTES`]. A film or a sound (MC-562) is answered by the `range` asked for, [`MAXIMUM_PART_BYTES`] at a time. None for
/// anything else (the protocol answers 404).
pub fn serve(root: &Path, folder: &str, method: &str, raw_path: &str, range: Option<&str>) -> Option<Served> {
    if method != "GET" {
        return None;
    }
    let raw = raw_path.split(['?', '#']).next().unwrap_or("").trim_start_matches('/');
    let path = percent_encoding::percent_decode_str(raw).decode_utf8().ok()?.into_owned();
    if path.is_empty() || path.contains('\\') || path.split('/').any(|segment| matches!(segment, "" | "." | "..")) {
        return None;
    }
    let real_folder = workspace_files::resolve(folder, root).filter(|f| f.is_dir())?;
    let relative = if folder.is_empty() { path } else { format!("{folder}/{path}") };
    let media = media_type(Path::new(&relative));
    if media.starts_with("video/") || media.starts_with("audio/") {
        return serve_media(root, &real_folder, &relative, range);
    }
    let (opened, bytes) = mighty_composer::files::read_under(&relative, root, MAXIMUM_ASSET_BYTES + 1).ok()?;
    if bytes.len() > MAXIMUM_ASSET_BYTES || !workspace_files::contains(&opened, &real_folder) {
        return None;
    }
    Some(Served { bytes, media_type: media_type(&opened), part: None })
}

/// A film or a sound: the bytes asked for, read through the same checked open.
fn serve_media(root: &Path, real_folder: &Path, relative: &str, range: Option<&str>) -> Option<Served> {
    use std::io::{Read, Seek, SeekFrom};
    let mut opened = mighty_composer::files::open_file(relative, root, mighty_composer::files::file_handles().as_ref()).ok()?;
    if !workspace_files::contains(&opened.path, real_folder) {
        return None;
    }
    let total = opened.size;
    let (start, length) = match range {
        Some(range) => {
            let (start, last) = requested(range, total)?;
            (start, (last - start + 1).min(MAXIMUM_PART_BYTES))
        }
        None if total <= MAXIMUM_WHOLE_MEDIA_BYTES as u64 => (0, total),
        None => return None,
    };
    opened.file.seek(SeekFrom::Start(start)).ok()?;
    let mut bytes = Vec::with_capacity(length as usize);
    opened.file.take(length).read_to_end(&mut bytes).ok()?;
    // Cut short since its size was read: the lengths told would be wrong.
    if bytes.len() as u64 != length {
        return None;
    }
    Some(Served { bytes, media_type: media_type(&opened.path), part: Some(Part { start, total, whole: range.is_none() }) })
}

/// The media type a file is served as, by its extension (WebView2's virtual host reads the system's; these are the ones a page uses).
/// Text goes without a charset, as the virtual host sends it: a page's own `<meta charset>` (EUC-KR, CP949) or BOM decides.
pub fn media_type(path: &Path) -> &'static str {
    let extension = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    match extension.as_str() {
        "html" | "htm" => "text/html",
        "css" => "text/css",
        "js" | "mjs" | "cjs" => "text/javascript",
        "json" | "map" => "application/json",
        "txt" | "md" | "csv" => "text/plain",
        "xml" => "application/xml",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "wasm" => "application/wasm",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
}
