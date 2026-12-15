//! MC-169 / MC-172: Bundled computer-use tool & skill catalog, strict closed decoder, multi-agent
//! skill installer (Claude, Codex, Gemini/agy), safety config generation, passive macOS TCC status
//! probing, and existing-user one-time upgrade offer state.
//!
//! Kept in its own bundled catalog (`computer-use-catalog.json`) so existing `setup-catalog.json`
//! contract invariants remain intact while Settings › 구성 요소 and first-run setup present
//! computer-use CLIs + skills with full metadata, pinned versions (zero `@latest`), and
//! Windows scriptless skill installation.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use mighty_platform::{PrefValue, PrefsStore};
use mighty_run::strings;
use serde_json::{Map, Value};
use url::Url;

use crate::setup::catalog::{CatalogError, SetupPlatform};
use crate::setup::mac::{self, CURL};
use crate::setup::probe::SetupProbeState;
use crate::setup::script::{self, SetupScriptStep};

/// Prefs key recording that an existing user has already seen/dismissed the v0.7.1 computer-use offer.
pub const PREF_OFFER_SEEN: &str = "setup.computerUseOfferSeen";

/// Agent skill roots where every computer-use skill (`SKILL.md`) is installed so Claude, Codex,
/// and Gemini (agy) panes can all use the installed skills without duplicating setup.
pub const AGENT_SKILL_ROOTS: [&str; 3] = [".claude/skills", ".codex/skills", ".gemini/skills"];

/// Hosts permitted inside `computer-use-catalog.json`.
pub const ALLOWED_HOSTS: [&str; 3] = ["cua.ai", "github.com", "raw.githubusercontent.com"];

/// GitHub repositories permitted inside `computer-use-catalog.json`.
pub const ALLOWED_REPOSITORIES: [&str; 4] =
    ["trycua/cua", "vercel-labs/agent-desktop", "vercel-labs/agent-browser", "microsoft/playwright-cli"];

/// Allowed locale keys for catalog items (closed catalog validation & locale usage tracking).
pub const KNOWN_KEYS: [&str; 14] = [
    "computerUse.item.cuaDriver.title",
    "computerUse.item.cuaDriver.detail",
    "computerUse.item.agentDesktop.title",
    "computerUse.item.agentDesktop.detail",
    "computerUse.item.agentBrowser.title",
    "computerUse.item.agentBrowser.detail",
    "computerUse.item.playwrightCli.title",
    "computerUse.item.playwrightCli.detail",
    "computerUse.meta.permissionTargetCuaDriver",
    "computerUse.meta.permissionTargetHostApp",
    "computerUse.meta.permissionTargetNone",
    "computerUse.meta.telemetryDisabled",
    "computerUse.meta.telemetryNone",
    "computerUse.meta.boundaryDisclaimer",
];

/// Relative path under `$HOME` where the default-deny bounded capability manifest is written.
pub const MANIFEST_RELATIVE_PATH: &str = ".config/mightycode/computer-use-manifest.json";

/// Embedded bundled computer-use catalog.
const BUNDLED: &str = include_str!("../../../../../contracts/fixtures/computer-use-catalog.json");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ToolRole {
    Screen,
    Browser,
}

impl ToolRole {
    pub fn as_str(self) -> &'static str {
        match self {
            ToolRole::Screen => "screen",
            ToolRole::Browser => "browser",
        }
    }

    pub fn label_key(self) -> &'static str {
        match self {
            ToolRole::Screen => "computerUse.role.screen",
            ToolRole::Browser => "computerUse.role.browser",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillSource {
    pub repository: Url,
    pub commit: String,
    pub subpath: String,
    pub folder: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutableProbe {
    pub name: String,
    pub minimum_version: String,
}

impl ExecutableProbe {
    /// npm's package.json holds a version, not free-form --version output.
    pub fn package_version(&self, version: Option<&str>) -> SetupProbeState {
        match version.filter(|version| is_valid_semver(version)) {
            Some(version) if super::probe::meets(version, &self.minimum_version) => SetupProbeState::Installed,
            Some(_) => SetupProbeState::Outdated,
            None => SetupProbeState::Unverified,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComputerUseRecipe {
    OfficialScript { url: Url, shell: String, version_pin: String },
    NpmGlobal { package: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComputerUsePlatformEntry {
    pub probe: ExecutableProbe,
    pub install: ComputerUseRecipe,
    pub prerequisites: Vec<String>,
    pub source: Url,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComputerUseItem {
    pub id: String,
    pub role: ToolRole,
    pub default_install: bool,
    pub license: String,
    pub pinned_version: String,
    pub title_key: String,
    pub description_key: String,
    pub permission_target_key: String,
    pub telemetry_key: String,
    pub boundary_key: String,
    pub skill: SkillSource,
    pub platforms: Vec<(SetupPlatform, ComputerUsePlatformEntry)>,
}

impl ComputerUseItem {
    pub fn entry(&self, platform: SetupPlatform) -> Option<&ComputerUsePlatformEntry> {
        self.platforms.iter().find(|(p, _)| *p == platform).map(|(_, entry)| entry)
    }

    pub fn title(&self) -> String {
        strings::get(&self.title_key)
    }

    pub fn description(&self) -> String {
        strings::get(&self.description_key)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComputerUseCatalog {
    pub items: Vec<ComputerUseItem>,
}

/// Passive macOS TCC permission snapshot (never triggers an OS permission prompt).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MacScreenPermissions {
    pub applicable: bool,
    pub accessibility: bool,
    pub screen_recording: bool,
}

impl MacScreenPermissions {
    pub fn not_applicable() -> Self {
        Self { applicable: false, accessibility: true, screen_recording: true }
    }

    pub fn granted(self) -> bool {
        !self.applicable || (self.accessibility && self.screen_recording)
    }
}

/// Probe result for a single computer-use tool & multi-agent skill set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComputerUseProbeResult {
    pub id: String,
    pub state: SetupProbeState,
    pub cli_found: bool,
    pub skills_found: usize,
    pub skills_expected: usize,
    pub version: Option<String>,
    pub attention_key: Option<&'static str>,
}

impl ComputerUseProbeResult {
    pub fn missing(id: &str) -> Self {
        Self {
            id: id.to_string(),
            state: SetupProbeState::Missing,
            cli_found: false,
            skills_found: 0,
            skills_expected: AGENT_SKILL_ROOTS.len(),
            version: None,
            attention_key: None,
        }
    }

    /// A complete agent-browser CLI and skills can still lack the browser used on macOS.
    pub fn check_testing_browser(mut self, available: bool) -> Self {
        if self.id == "agent-browser" && self.state == SetupProbeState::Installed && !available {
            self.state = SetupProbeState::NeedsAttention;
            self.attention_key = Some("browser.installMac");
        }
        self
    }
}

impl ComputerUseCatalog {
    /// Returns the validated, OnceLock-cached bundled computer-use catalog.
    pub fn bundled() -> Arc<ComputerUseCatalog> {
        static CACHE: OnceLock<Arc<ComputerUseCatalog>> = OnceLock::new();
        CACHE.get_or_init(|| Arc::new(Self::decode(BUNDLED).expect("bundled computer-use-catalog.json must be valid"))).clone()
    }

    pub fn item(&self, id: &str) -> Option<&ComputerUseItem> {
        self.items.iter().find(|item| item.id == id)
    }

    pub fn items_for(&self, platform: SetupPlatform) -> Vec<&ComputerUseItem> {
        self.items.iter().filter(|item| item.entry(platform).is_some()).collect()
    }

    /// Default-install tool IDs for `platform` (at most one screen hand and one browser hand).
    pub fn default_ids_for(&self, platform: SetupPlatform) -> Vec<String> {
        self.items.iter().filter(|item| item.default_install && item.entry(platform).is_some()).map(|item| item.id.clone()).collect()
    }

    /// Strictly decodes `computer-use-catalog.json`, enforcing pinned versions (zero `@latest`),
    /// allowlisted hosts/repositories, valid 40-hex commit SHAs, safe subpaths, and at most one
    /// default tool per role (`screen` / `browser`).
    pub fn decode(raw: &str) -> Result<ComputerUseCatalog, CatalogError> {
        let root: Value = serde_json::from_str(raw).map_err(|e| err(format!("invalid JSON: {e}")))?;
        let obj = as_object(&root, "root")?;
        check_keys(obj, &["schemaVersion", "items"], "root")?;
        if obj.get("schemaVersion").and_then(Value::as_u64) != Some(1) {
            return Err(err("schemaVersion must be 1"));
        }
        let items_val = obj.get("items").and_then(Value::as_array).ok_or_else(|| err("items must be an array"))?;
        if items_val.is_empty() {
            return Err(err("items must not be empty"));
        }

        let mut items = Vec::with_capacity(items_val.len());
        let mut seen_ids = HashSet::new();
        let mut defaults_by_role: HashMap<ToolRole, String> = HashMap::new();

        for (idx, val) in items_val.iter().enumerate() {
            let item = decode_item(val, idx)?;
            if !seen_ids.insert(item.id.clone()) {
                return Err(err(format!("duplicate item id '{}'", item.id)));
            }
            if item.default_install
                && let Some(prev) = defaults_by_role.insert(item.role, item.id.clone())
            {
                return Err(err(format!("multiple defaultInstall items for role '{}': '{}' and '{}'", item.role.as_str(), prev, item.id)));
            }
            items.push(item);
        }

        Ok(ComputerUseCatalog { items })
    }
}

fn err(msg: impl Into<String>) -> CatalogError {
    CatalogError(format!("computer-use-catalog.json: {}", msg.into()))
}

fn as_object<'a>(val: &'a Value, ctx: &str) -> Result<&'a Map<String, Value>, CatalogError> {
    val.as_object().ok_or_else(|| err(format!("{ctx} must be an object")))
}

fn check_keys(obj: &Map<String, Value>, allowed: &[&str], ctx: &str) -> Result<(), CatalogError> {
    for key in obj.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(err(format!("{ctx}: unknown key '{key}'")));
        }
    }
    Ok(())
}

fn has_unsafe_chars(s: &str) -> bool {
    s.chars().any(|c| {
        c.is_control()
            || matches!(
                c,
                '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}'
            )
    })
}

fn req_str<'a>(obj: &'a Map<String, Value>, key: &str, ctx: &str) -> Result<&'a str, CatalogError> {
    let text = obj
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| err(format!("{ctx}.{key} must be a non-empty string")))?;
    if has_unsafe_chars(text) {
        return Err(err(format!("{ctx}.{key} contains forbidden control or format characters")));
    }
    Ok(text)
}

fn is_valid_semver(s: &str) -> bool {
    let parts: Vec<&str> = s.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.len() <= 8 && (p.len() == 1 || !p.starts_with('0')) && p.bytes().all(|b| b.is_ascii_digit()))
}

fn is_valid_sha40(s: &str) -> bool {
    let bytes = s.as_bytes();
    bytes.len() == 40 && bytes.iter().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()) && !bytes.iter().all(|&b| b == bytes[0])
}

fn is_safe_ident(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !s.starts_with('-')
        && !s.ends_with('-')
}

fn is_safe_subpath(s: &str) -> bool {
    if s.is_empty() || s.len() > 128 || s.starts_with('/') || s.ends_with('/') || s.contains('\\') || s.contains("..") {
        return false;
    }
    s.split('/').all(|seg| {
        !seg.is_empty() && seg != "." && seg != ".." && seg.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    })
}

fn decode_https_url(raw: &str, ctx: &str, require_github_repo: bool) -> Result<Url, CatalogError> {
    let url = Url::parse(raw).map_err(|e| err(format!("{ctx}: invalid URL '{raw}': {e}")))?;
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() || url.port().is_some() {
        return Err(err(format!("{ctx}: URL must be plain https without credentials or custom port")));
    }
    let host = url.host_str().ok_or_else(|| err(format!("{ctx}: missing host")))?;
    if !ALLOWED_HOSTS.contains(&host) {
        return Err(err(format!("{ctx}: host '{host}' is not allowlisted")));
    }
    if host == "github.com" || require_github_repo {
        if host != "github.com" {
            return Err(err(format!("{ctx}: skill repository must live on github.com")));
        }
        let segs: Vec<&str> = url.path().trim_start_matches('/').split('/').collect();
        if segs.len() < 2 {
            return Err(err(format!("{ctx}: GitHub URL missing owner/repo")));
        }
        let repo = format!("{}/{}", segs[0], segs[1].strip_suffix(".git").unwrap_or(segs[1]));
        if !ALLOWED_REPOSITORIES.contains(&repo.as_str()) {
            return Err(err(format!("{ctx}: GitHub repository '{repo}' is not allowlisted")));
        }
    }
    Ok(url)
}

fn decode_pinned_npm_package(pkg: &str, ctx: &str) -> Result<String, CatalogError> {
    let lower = pkg.to_ascii_lowercase();
    if lower.contains("@latest")
        || lower.contains("@next")
        || lower.contains("@canary")
        || pkg.contains('*')
        || pkg.contains('^')
        || pkg.contains('~')
    {
        return Err(err(format!("{ctx}: npm package '{pkg}' must be pinned to an exact semver, never @latest or a range")));
    }
    let (name, version) = if let Some(rest) = pkg.strip_prefix('@') {
        let at = rest.find('@').ok_or_else(|| err(format!("{ctx}: scoped npm package '{pkg}' must include @x.y.z pin")))?;
        (&pkg[..at + 1], &rest[at + 1..])
    } else {
        let at = pkg.find('@').ok_or_else(|| err(format!("{ctx}: npm package '{pkg}' must include @x.y.z pin")))?;
        (&pkg[..at], &pkg[at + 1..])
    };
    if name.is_empty()
        || !name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'@' | b'/' | b'-' | b'_' | b'.'))
        || !is_valid_semver(version)
    {
        return Err(err(format!("{ctx}: invalid pinned npm package '{pkg}'")));
    }
    Ok(pkg.to_string())
}

fn decode_item(val: &Value, idx: usize) -> Result<ComputerUseItem, CatalogError> {
    let ctx = format!("items[{idx}]");
    let obj = as_object(val, &ctx)?;
    check_keys(
        obj,
        &[
            "id",
            "role",
            "defaultInstall",
            "license",
            "pinnedVersion",
            "titleKey",
            "descriptionKey",
            "permissionTargetKey",
            "telemetryKey",
            "boundaryKey",
            "skill",
            "platforms",
        ],
        &ctx,
    )?;
    let id = req_str(obj, "id", &ctx)?;
    if !is_safe_ident(id) {
        return Err(err(format!("{ctx}.id '{id}' is invalid")));
    }
    let role = match req_str(obj, "role", &ctx)? {
        "screen" => ToolRole::Screen,
        "browser" => ToolRole::Browser,
        other => return Err(err(format!("{ctx}.role '{other}' must be 'screen' or 'browser'"))),
    };
    let default_install =
        obj.get("defaultInstall").and_then(Value::as_bool).ok_or_else(|| err(format!("{ctx}.defaultInstall must be a boolean")))?;
    let license = req_str(obj, "license", &ctx)?.to_string();
    let pinned_version = req_str(obj, "pinnedVersion", &ctx)?;
    if !is_valid_semver(pinned_version) {
        return Err(err(format!("{ctx}.pinnedVersion '{pinned_version}' must be exact x.y.z semver")));
    }

    let skill_obj = as_object(obj.get("skill").ok_or_else(|| err(format!("{ctx}.skill missing")))?, &format!("{ctx}.skill"))?;
    check_keys(skill_obj, &["repository", "commit", "subpath", "folder"], &format!("{ctx}.skill"))?;
    let repository =
        decode_https_url(req_str(skill_obj, "repository", &format!("{ctx}.skill"))?, &format!("{ctx}.skill.repository"), true)?;
    let commit = req_str(skill_obj, "commit", &format!("{ctx}.skill"))?;
    if !is_valid_sha40(commit) {
        return Err(err(format!("{ctx}.skill.commit must be a 40-char lowercase hex SHA")));
    }
    let subpath = req_str(skill_obj, "subpath", &format!("{ctx}.skill"))?;
    if !is_safe_subpath(subpath) {
        return Err(err(format!("{ctx}.skill.subpath '{subpath}' is unsafe")));
    }
    let folder = req_str(skill_obj, "folder", &format!("{ctx}.skill"))?;
    if !is_safe_ident(folder) {
        return Err(err(format!("{ctx}.skill.folder '{folder}' is invalid")));
    }

    let plats_obj = as_object(obj.get("platforms").ok_or_else(|| err(format!("{ctx}.platforms missing")))?, &format!("{ctx}.platforms"))?;
    check_keys(plats_obj, &["macos", "windows"], &format!("{ctx}.platforms"))?;
    let mut platforms = Vec::new();
    for (name, plat) in [("macos", SetupPlatform::MacOS), ("windows", SetupPlatform::Windows)] {
        if let Some(entry_val) = plats_obj.get(name) {
            platforms.push((plat, decode_platform_entry(entry_val, plat, &format!("{ctx}.platforms.{name}"))?));
        }
    }
    if platforms.is_empty() {
        return Err(err(format!("{ctx}.platforms must define at least one platform")));
    }

    let known_key = |field: &str| -> Result<String, CatalogError> {
        let key = req_str(obj, field, &ctx)?;
        if !KNOWN_KEYS.contains(&key) {
            return Err(err(format!("{ctx}.{field} '{key}' is not a known locale key")));
        }
        Ok(key.to_string())
    };

    Ok(ComputerUseItem {
        id: id.to_string(),
        role,
        default_install,
        license,
        pinned_version: pinned_version.to_string(),
        title_key: known_key("titleKey")?,
        description_key: known_key("descriptionKey")?,
        permission_target_key: known_key("permissionTargetKey")?,
        telemetry_key: known_key("telemetryKey")?,
        boundary_key: known_key("boundaryKey")?,
        skill: SkillSource { repository, commit: commit.to_string(), subpath: subpath.to_string(), folder: folder.to_string() },
        platforms,
    })
}

fn decode_platform_entry(val: &Value, platform: SetupPlatform, ctx: &str) -> Result<ComputerUsePlatformEntry, CatalogError> {
    let obj = as_object(val, ctx)?;
    check_keys(obj, &["probe", "install", "prerequisites", "source"], ctx)?;

    let probe_obj = as_object(obj.get("probe").ok_or_else(|| err(format!("{ctx}.probe missing")))?, &format!("{ctx}.probe"))?;
    check_keys(probe_obj, &["kind", "name", "minimumVersion"], &format!("{ctx}.probe"))?;
    if req_str(probe_obj, "kind", &format!("{ctx}.probe"))? != "executable" {
        return Err(err(format!("{ctx}.probe.kind must be 'executable'")));
    }
    let name = req_str(probe_obj, "name", &format!("{ctx}.probe"))?;
    if !is_safe_ident(name) {
        return Err(err(format!("{ctx}.probe.name '{name}' is invalid")));
    }
    let min_ver = req_str(probe_obj, "minimumVersion", &format!("{ctx}.probe"))?;
    if !is_valid_semver(min_ver) {
        return Err(err(format!("{ctx}.probe.minimumVersion must be exact semver")));
    }

    let inst_obj = as_object(obj.get("install").ok_or_else(|| err(format!("{ctx}.install missing")))?, &format!("{ctx}.install"))?;
    let install = match req_str(inst_obj, "kind", &format!("{ctx}.install"))? {
        "officialScript" => {
            check_keys(inst_obj, &["kind", "url", "shell", "versionPin"], &format!("{ctx}.install"))?;
            let url = decode_https_url(req_str(inst_obj, "url", &format!("{ctx}.install"))?, &format!("{ctx}.install.url"), false)?;
            let shell = req_str(inst_obj, "shell", &format!("{ctx}.install"))?;
            let expected_shell = match platform {
                SetupPlatform::MacOS => "bash",
                SetupPlatform::Windows => "powershell",
            };
            if shell != expected_shell {
                return Err(err(format!("{ctx}.install.shell must be '{expected_shell}' on this platform")));
            }
            let version_pin = req_str(inst_obj, "versionPin", &format!("{ctx}.install"))?;
            if !is_valid_semver(version_pin) {
                return Err(err(format!("{ctx}.install.versionPin must be exact semver")));
            }
            ComputerUseRecipe::OfficialScript { url, shell: shell.to_string(), version_pin: version_pin.to_string() }
        }
        "npmGlobal" => {
            check_keys(inst_obj, &["kind", "package"], &format!("{ctx}.install"))?;
            let pkg =
                decode_pinned_npm_package(req_str(inst_obj, "package", &format!("{ctx}.install"))?, &format!("{ctx}.install.package"))?;
            ComputerUseRecipe::NpmGlobal { package: pkg }
        }
        other => return Err(err(format!("{ctx}.install.kind '{other}' is unsupported"))),
    };

    let prereqs_arr =
        obj.get("prerequisites").and_then(Value::as_array).ok_or_else(|| err(format!("{ctx}.prerequisites must be an array")))?;
    let mut prerequisites = Vec::with_capacity(prereqs_arr.len());
    for prereq in prereqs_arr {
        let p = prereq.as_str().ok_or_else(|| err(format!("{ctx}.prerequisites entries must be strings")))?;
        if !matches!(p, "git" | "node") {
            return Err(err(format!("{ctx}.prerequisites contains unknown prerequisite '{p}'")));
        }
        prerequisites.push(p.to_string());
    }

    let source = decode_https_url(req_str(obj, "source", ctx)?, &format!("{ctx}.source"), false)?;
    Ok(ComputerUsePlatformEntry {
        probe: ExecutableProbe { name: name.to_string(), minimum_version: min_ver.to_string() },
        install,
        prerequisites,
        source,
    })
}

/// Returns the 3 multi-agent skill paths (`~/.claude/skills/<folder>`, `~/.codex/skills/<folder>`, `~/.gemini/skills/<folder>`).
pub fn skill_directories(home: &Path, folder: &str) -> Vec<PathBuf> {
    AGENT_SKILL_ROOTS
        .iter()
        .map(|root| {
            let mut p = home.to_path_buf();
            for part in root.split('/') {
                p.push(part);
            }
            p.push(folder);
            p
        })
        .collect()
}

/// Checks how many of the 3 agent skill folders contain `SKILL.md` for `item` under `home`.
pub fn count_installed_skills(home: &Path, item: &ComputerUseItem) -> usize {
    if !home.is_absolute() {
        return 0;
    }
    skill_directories(home, &item.skill.folder).into_iter().filter(|dir| dir.join("SKILL.md").is_file()).count()
}

/// Fast O(1)-ish check used at run start to determine whether any bundled computer-use skill is installed.
pub fn any_skill_installed(home: &Path) -> bool {
    let catalog = ComputerUseCatalog::bundled();
    catalog.items.iter().any(|item| count_installed_skills(home, item) > 0)
}

/// Evaluates the probe state of a computer-use item given whether its CLI binary exists on PATH,
/// its home folder (for checking `.claude`/`.codex`/`.gemini` `SKILL.md`), platform, and passive
/// macOS TCC screen permissions.
pub fn evaluate_probe(
    item: &ComputerUseItem,
    platform: SetupPlatform,
    cli_found: bool,
    version: Option<String>,
    home: &Path,
    mac_permissions: MacScreenPermissions,
) -> ComputerUseProbeResult {
    let skills_expected = AGENT_SKILL_ROOTS.len();
    let skills_found = count_installed_skills(home, item);

    if !cli_found && skills_found == 0 {
        return ComputerUseProbeResult {
            id: item.id.clone(),
            state: SetupProbeState::Missing,
            cli_found: false,
            skills_found: 0,
            skills_expected,
            version: None,
            attention_key: None,
        };
    }

    if !cli_found {
        return ComputerUseProbeResult {
            id: item.id.clone(),
            state: SetupProbeState::Missing,
            cli_found: false,
            skills_found,
            skills_expected,
            version: None,
            attention_key: Some("computerUse.status.cliMissing"),
        };
    }

    if skills_found < skills_expected {
        return ComputerUseProbeResult {
            id: item.id.clone(),
            state: SetupProbeState::NeedsAttention,
            cli_found: true,
            skills_found,
            skills_expected,
            version,
            attention_key: Some("computerUse.status.skillsMissing"),
        };
    }

    // MC-172: Screen-hand tools on macOS show `확인 필요` until both Accessibility & Screen Recording are granted.
    if item.role == ToolRole::Screen && platform == SetupPlatform::MacOS && !mac_permissions.granted() {
        return ComputerUseProbeResult {
            id: item.id.clone(),
            state: SetupProbeState::NeedsAttention,
            cli_found: true,
            skills_found,
            skills_expected,
            version,
            attention_key: Some("computerUse.status.macPermissionsNeeded"),
        };
    }

    ComputerUseProbeResult {
        id: item.id.clone(),
        state: SetupProbeState::Installed,
        cli_found: true,
        skills_found,
        skills_expected,
        version,
        attention_key: None,
    }
}

/// Returns a copy of `env` whose `PATH` also includes the official install directories for
/// computer-use CLIs (`~/.local/bin` on macOS, `%LOCALAPPDATA%\Programs\Cua\cua-driver\bin`
/// and `%APPDATA%\npm` on Windows) and a configured global npm prefix. The probe never runs npm.
pub fn probe_environment(platform: SetupPlatform, env: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut enriched = env.clone();
    let npm_prefix = super::windows::variable(env, "npm_config_prefix");
    match platform {
        SetupPlatform::MacOS => {
            let home = mac::home(env);
            let current = env.get("PATH").map(String::as_str).unwrap_or("");
            let mut parts: Vec<String> = current.split(':').filter(|p| !p.is_empty()).map(str::to_string).collect();
            let absolute = |root: &str| root.starts_with('/') && !root.contains([':', '\0']);
            if absolute(&home) {
                let local = format!("{}/.local/bin", home.trim_end_matches('/'));
                if !parts.contains(&local) {
                    parts.insert(0, local);
                }
            }
            if let Some(prefix) = npm_prefix.filter(|s| absolute(s)) {
                let bin = format!("{}/bin", prefix.trim_end_matches('/'));
                if !parts.contains(&bin) {
                    parts.push(bin);
                }
            }
            enriched.insert("PATH".to_string(), parts.join(":"));
        }
        SetupPlatform::Windows => {
            let mut extras = Vec::new();
            if let Some(local) = super::windows::variable(env, "LOCALAPPDATA")
                && super::windows::fully_qualified(local)
            {
                extras.push(super::windows::combine_all(local, &["Programs", "Cua", "cua-driver", "bin"]));
            }
            if let Some(appdata) = super::windows::variable(env, "APPDATA")
                && super::windows::fully_qualified(appdata)
            {
                extras.push(super::windows::combine(appdata, "npm"));
            }
            if let Some(prefix) = npm_prefix
                && super::windows::fully_qualified(prefix)
                && !prefix.contains([';', '\0'])
            {
                extras.push(prefix.to_string());
            }
            if !extras.is_empty() {
                let current = super::windows::variable(&enriched, "PATH").unwrap_or("").to_string();
                let mut parts: Vec<String> = current.split(';').filter(|p| !p.is_empty()).map(str::to_string).collect();
                for dir in extras {
                    if !parts.iter().any(|p| p.eq_ignore_ascii_case(&dir)) {
                        parts.push(dir);
                    }
                }
                super::windows::set_variable(&mut enriched, "PATH", &parts.join(";"));
            }
        }
    }
    enriched
}

/// Only the install command, never browser auto-discovery. An executable override
/// may name regular Chrome or a deleted file and cannot stand in for this install.
pub fn mac_browser_install(installed: Option<&str>) -> String {
    let program = installed.map(mac::quote).unwrap_or_else(|| r#""$(npm prefix -g)/bin/agent-browser""#.into());
    format!("( unset AGENT_BROWSER_EXECUTABLE_PATH && DO_NOT_TRACK=1 {program} install )")
}

/// Builds the macOS bash step body for installing a computer-use CLI, copying its pinned skill
/// into all 3 agent skill directories (`~/.claude/skills`, `~/.codex/skills`, `~/.gemini/skills`),
/// disabling telemetry, and writing the default-deny capability manifest with `0600` permissions.
pub fn mac_step_body(item: &ComputerUseItem) -> Option<String> {
    let entry = item.entry(SetupPlatform::MacOS)?;
    let cli_cmd = match &entry.install {
        ComputerUseRecipe::OfficialScript { url, version_pin, .. } => {
            format!(
                "CUA_DRIVER_RS_TELEMETRY_ENABLED='false' CUA_TELEMETRY='0' DO_NOT_TRACK='1' \
                 CUA_DRIVER_RS_VERSION={} CUA_DRIVER_NO_CONNECT='1' CUA_DRIVER_NO_TEST='1' \
                 bash -c \"$({CURL} {})\"",
                mac::quote(version_pin),
                mac::quote(url.as_str()),
            )
        }
        ComputerUseRecipe::NpmGlobal { package } => {
            format!("DO_NOT_TRACK='1' npm install -g {}", mac::quote(package),)
        }
    };

    let repo = mac::quote(item.skill.repository.as_str());
    let sha = mac::quote(&item.skill.commit);
    let subpath = mac::quote(&item.skill.subpath);
    let folder = mac::quote(&item.skill.folder);

    let mut copy_cmds = Vec::with_capacity(AGENT_SKILL_ROOTS.len());
    for root in AGENT_SKILL_ROOTS {
        // Check every ancestor segment under $HOME (e.g. `.claude`, `.claude/skills`, `.claude/skills/<folder>`)
        // so a pre-existing symlink on any parent directory cannot redirect writes outside $HOME.
        let mut checks = Vec::new();
        let mut prefix = String::new();
        for seg in root.split('/') {
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(seg);
            let seg_q = mac::quote(&prefix);
            checks.push(format!("[ ! -L \"$HOME\"/{seg_q} ]"));
        }
        let root_q = mac::quote(root);
        checks.push(format!("[ ! -L \"$HOME\"/{root_q}/{folder} ]"));
        copy_cmds.push(format!(
            "{} && mkdir -p \"$HOME\"/{root_q}/{folder} && cp -R \"$mighty_src\"/. \"$HOME\"/{root_q}/{folder}/",
            checks.join(" && "),
        ));
    }
    let skill_cmd = format!(
        "mighty_tmp=\"$(mktemp -d)\" && ( trap 'rm -rf \"$mighty_tmp\"' EXIT; \
         git init -q \"$mighty_tmp/repo\" && \
         git -C \"$mighty_tmp/repo\" fetch -q --depth 1 {repo} {sha} && \
         git -C \"$mighty_tmp/repo\" checkout -q FETCH_HEAD -- {subpath} && \
         mighty_src=\"$mighty_tmp/repo\"/{subpath} && [ -f \"$mighty_src/SKILL.md\" ] && \
         [ -z \"$(find \"$mighty_src\" -type l | head -n 1)\" ] && {} )",
        copy_cmds.join(" && ")
    );

    let mut parts = vec![cli_cmd];
    if item.id == "agent-browser" {
        parts.push(mac_browser_install(None));
    }
    parts.push(skill_cmd);
    if item.role == ToolRole::Screen {
        let manifest_json = mighty_run::computer_use::default_capability_manifest_json();
        let manifest_rel = mac::quote(MANIFEST_RELATIVE_PATH);
        let config_dir = mac::quote(".config");
        let manifest_dir = mac::quote(".config/mightycode");
        // Refuse symlinks on `.config`, `.config/mightycode`, and the manifest itself (including dangling symlinks,
        // which `[ ! -f ... ]` would otherwise follow and overwrite).
        parts.push(format!(
            "( umask 077 && [ ! -L \"$HOME\"/{config_dir} ] && [ ! -L \"$HOME\"/{manifest_dir} ] && \
             [ ! -L \"$HOME\"/{manifest_rel} ] && mkdir -p \"$HOME\"/{manifest_dir} && \
             if [ ! -e \"$HOME\"/{manifest_rel} ]; then printf '%s' {} > \"$HOME\"/{manifest_rel}; fi )",
            mac::quote(&manifest_json),
        ));
    }

    Some(parts.join(" && "))
}

/// Builds the Windows PowerShell step body for installing a computer-use CLI, copying its pinned
/// skill files into `.claude\skills`, `.codex\skills`, `.gemini\skills` WITHOUT executing any bash
/// scripts, disabling telemetry, and writing the default-deny capability manifest.
pub fn windows_step_body(item: &ComputerUseItem) -> Option<String> {
    let entry = item.entry(SetupPlatform::Windows)?;
    let cli_cmd = match &entry.install {
        ComputerUseRecipe::OfficialScript { url, version_pin, .. } => {
            format!(
                "$env:CUA_DRIVER_RS_TELEMETRY_ENABLED = 'false'; $env:CUA_TELEMETRY = '0'; $env:DO_NOT_TRACK = '1'; \
                 $env:CUA_DRIVER_RS_VERSION = {}; $env:CUA_DRIVER_NO_CONNECT = '1'; $env:CUA_DRIVER_NO_TEST = '1'; \
                 Invoke-MightyScript {} -ScriptArguments @('-NoAutoStart', '-NoConnect', '-NoTest')",
                script::quote(version_pin),
                script::quote(url.as_str()),
            )
        }
        ComputerUseRecipe::NpmGlobal { package } => {
            // A successful git fetch would otherwise mask the failed npm step's exit code.
            format!(
                "$env:DO_NOT_TRACK = '1'; npm install -g {}; if ($LASTEXITCODE -ne 0) {{ throw ('npm install failed: ' + $LASTEXITCODE) }}",
                script::quote(package)
            )
        }
    };

    let repo = script::quote(item.skill.repository.as_str());
    let sha = script::quote(&item.skill.commit);
    let subpath_git = script::quote(&item.skill.subpath);
    let subpath_win = item.skill.subpath.replace('/', "\\");
    let subpath = script::quote(&subpath_win);
    let folder = script::quote(&item.skill.folder);

    let mut copy_stmts = Vec::with_capacity(AGENT_SKILL_ROOTS.len());
    for root in AGENT_SKILL_ROOTS {
        let mut guards = Vec::new();
        let mut prefix = String::new();
        for seg in root.split('/') {
            if !prefix.is_empty() {
                prefix.push('\\');
            }
            prefix.push_str(seg);
            let seg_win = script::quote(&prefix);
            guards.push(format!(
                "$chk = Join-Path $HOME {seg_win}; if ((Test-Path -LiteralPath $chk) -and ((Get-Item -LiteralPath $chk -Force).Attributes -band [IO.FileAttributes]::ReparsePoint)) {{ throw ('refusing symlink: ' + $chk) }}"
            ));
        }
        let root_win = script::quote(&root.replace('/', "\\"));
        copy_stmts.push(format!(
            "{}; $dst = Join-Path (Join-Path $HOME {root_win}) {folder}; \
             if ((Test-Path -LiteralPath $dst) -and ((Get-Item -LiteralPath $dst -Force).Attributes -band [IO.FileAttributes]::ReparsePoint)) {{ throw ('refusing symlink: ' + $dst) }}; \
             New-Item -ItemType Directory -Force -Path $dst | Out-Null; Copy-Item -Path (Join-Path $src '*') -Destination $dst -Recurse -Force",
            guards.join("; "),
        ));
    }
    let skill_cmd = format!(
        "$tmp = Join-Path ([IO.Path]::GetTempPath()) ('mighty-skill-' + [Guid]::NewGuid().ToString('N')); \
         try {{ git init -q (Join-Path $tmp 'repo'); if ($LASTEXITCODE -ne 0) {{ throw 'git init failed' }}; \
         git -C (Join-Path $tmp 'repo') fetch -q --depth 1 {repo} {sha}; if ($LASTEXITCODE -ne 0) {{ throw 'git fetch failed' }}; \
         git -C (Join-Path $tmp 'repo') checkout -q FETCH_HEAD -- {subpath_git}; if ($LASTEXITCODE -ne 0) {{ throw 'git checkout failed' }}; \
         $src = Join-Path (Join-Path $tmp 'repo') {subpath}; if (-not (Test-Path -LiteralPath (Join-Path $src 'SKILL.md'))) {{ throw ('missing SKILL.md: ' + $src) }}; \
         if (Get-ChildItem -LiteralPath $src -Recurse -Force | Where-Object {{ $_.Attributes -band [IO.FileAttributes]::ReparsePoint }}) {{ throw ('refusing symlink in skill source: ' + $src) }}; \
         {} }} finally {{ Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue }}",
        copy_stmts.join("; ")
    );

    let mut parts = vec![cli_cmd, skill_cmd];
    if item.role == ToolRole::Screen {
        let manifest_json = mighty_run::computer_use::default_capability_manifest_json();
        let config_dir = script::quote(".config");
        let manifest_dir = script::quote(".config\\mightycode");
        let manifest_rel = script::quote(&MANIFEST_RELATIVE_PATH.replace('/', "\\"));
        parts.push(format!(
            "$cfgRoot = Join-Path $HOME {config_dir}; if ((Test-Path -LiteralPath $cfgRoot) -and ((Get-Item -LiteralPath $cfgRoot -Force).Attributes -band [IO.FileAttributes]::ReparsePoint)) {{ throw ('refusing symlink: ' + $cfgRoot) }}; \
             $cfgDir = Join-Path $HOME {manifest_dir}; if ((Test-Path -LiteralPath $cfgDir) -and ((Get-Item -LiteralPath $cfgDir -Force).Attributes -band [IO.FileAttributes]::ReparsePoint)) {{ throw ('refusing symlink: ' + $cfgDir) }}; \
             New-Item -ItemType Directory -Force -Path $cfgDir | Out-Null; \
             $manifestFile = Join-Path $HOME {manifest_rel}; if ((Test-Path -LiteralPath $manifestFile) -and ((Get-Item -LiteralPath $manifestFile -Force).Attributes -band [IO.FileAttributes]::ReparsePoint)) {{ throw ('refusing symlink: ' + $manifestFile) }}; \
             if (-not (Test-Path -LiteralPath $manifestFile)) {{ [IO.File]::WriteAllText($manifestFile, {}, [Text.UTF8Encoding]::new($false)) }}",
            script::quote(&manifest_json),
        ));
    }

    Some(parts.join("; "))
}

/// Builds `SetupScriptStep`s for the requested computer-use item IDs on `platform`, preserving order.
pub fn script_steps(ids: &[String], platform: SetupPlatform, catalog: &ComputerUseCatalog) -> Vec<SetupScriptStep> {
    ids.iter()
        .filter_map(|id| {
            let item = catalog.item(id)?;
            let body = match platform {
                SetupPlatform::MacOS => mac_step_body(item)?,
                SetupPlatform::Windows => windows_step_body(item)?,
            };
            Some(SetupScriptStep { item_id: item.id.clone(), title: item.title(), body, waits_outside: false })
        })
        .collect()
}

/// Returns whether an existing user should see the one-time v0.7.1 upgrade notice offering to install
/// default computer-use tools (never installs silently).
pub fn should_show_upgrade_offer(
    prefs: &dyn PrefsStore,
    existing_user: bool,
    platform: SetupPlatform,
    results: &BTreeMap<String, ComputerUseProbeResult>,
) -> bool {
    if !existing_user || matches!(prefs.get(PREF_OFFER_SEEN), Ok(Some(val)) if val.is_on()) {
        return false;
    }
    let catalog = ComputerUseCatalog::bundled();
    let defaults = catalog.default_ids_for(platform);
    defaults
        .iter()
        .any(|id| results.get(id).is_none_or(|r| !matches!(r.state, SetupProbeState::Installed | SetupProbeState::NeedsAttention)))
}

/// Persists that the user has seen or dismissed the one-time upgrade offer.
pub fn mark_upgrade_offer_seen(prefs: &dyn PrefsStore) -> mighty_platform::Result<()> {
    prefs.set(PREF_OFFER_SEEN, PrefValue::Int(1))
}
