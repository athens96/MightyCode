//! v0.7.1 (MC-169 / MC-172): Computer-use catalog invariants, zero @latest enforcement,
//! single-default-per-role invariant, multi-agent skill paths (.claude/.codex/.gemini),
//! macOS bash (`bash -n`) & Windows scriptless PowerShell scripts, passive macOS TCC probing,
//! one-time upgrade offer state, and Settings › 구성 요소 rendering.

// `bash -n` checks the rendered install script directly, outside the app's ProcessHost.
#![allow(clippy::disallowed_methods)]

use std::collections::BTreeMap;
use std::path::PathBuf;
#[cfg(target_os = "macos")]
use std::process::Command;
use std::sync::{Arc, Mutex};

use mighty_accounts::view::{AccountActions, AccountsModel};
use mighty_core::locale::Locale;
use mighty_core::text_appearance::TextAppearance;
use mighty_native::surface::{SurfaceModel, Surfaces};
use mighty_native::tokens::Theme;
use mighty_native::ui::{Env, Ui};
use mighty_native::view::{Place, View};
use mighty_platform::{PrefValue, PrefsStore, Result as PlatformResult};
use mighty_tools::setup::catalog::SetupPlatform;
use mighty_tools::setup::computer_use::{
    self, AGENT_SKILL_ROOTS, ComputerUseCatalog, ComputerUseProbeResult, MacScreenPermissions, PREF_OFFER_SEEN, ToolRole, evaluate_probe,
    mac_step_body, mark_upgrade_offer_seen, script_steps, should_show_upgrade_offer, skill_directories, windows_step_body,
};
use mighty_tools::setup::mac::{self, MacScriptLabels};
use mighty_tools::setup::probe::SetupProbeState;
use mighty_tools::setup::screen::SetupScreen;
use mighty_tools::setup::script::{self, SetupScriptLabels};
use mighty_tools::view::components::{
    self, ComponentActions, ComponentsActions, ComponentsModel, ComponentsView, ComputerUseActions, ComputerUseSection,
};
use mighty_updates::view::{CliUpdateActions, CliUpdateBox};
use serde_json::Value;

#[derive(Default)]
struct MemPrefs(Mutex<BTreeMap<String, PrefValue>>);

impl PrefsStore for MemPrefs {
    fn get(&self, key: &str) -> PlatformResult<Option<PrefValue>> {
        Ok(self.0.lock().unwrap().get(key).cloned())
    }
    fn set(&self, key: &str, value: PrefValue) -> PlatformResult<()> {
        self.0.lock().unwrap().insert(key.to_string(), value);
        Ok(())
    }
    fn remove(&self, key: &str) -> PlatformResult<()> {
        self.0.lock().unwrap().remove(key);
        Ok(())
    }
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let path = std::env::temp_dir().join(format!("mighty-cu-test-{name}-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn bundled_catalog_pins_versions_and_has_one_default_per_role() {
    let catalog = ComputerUseCatalog::bundled();
    assert_eq!(catalog.items.len(), 4);

    let screen_defaults: Vec<_> = catalog.items.iter().filter(|i| i.role == ToolRole::Screen && i.default_install).collect();
    let browser_defaults: Vec<_> = catalog.items.iter().filter(|i| i.role == ToolRole::Browser && i.default_install).collect();
    assert_eq!(screen_defaults.len(), 1);
    assert_eq!(browser_defaults.len(), 1);
    assert_eq!(screen_defaults[0].id, "cua-driver");
    assert_eq!(browser_defaults[0].id, "agent-browser");

    for plat in [SetupPlatform::MacOS, SetupPlatform::Windows] {
        assert_eq!(catalog.default_ids_for(plat), vec!["cua-driver".to_string(), "agent-browser".to_string()]);
    }

    for item in &catalog.items {
        assert_eq!(item.skill.commit.len(), 40, "commit SHA must be 40 chars for {}", item.id);
        assert!(!item.pinned_version.contains("latest"));
        for (_, entry) in &item.platforms {
            if let computer_use::ComputerUseRecipe::NpmGlobal { package } = &entry.install {
                assert!(!package.contains("@latest"), "npm package must never use @latest: {package}");
            }
        }
    }
}

#[test]
fn decoder_rejects_latest_unallowlisted_hosts_path_traversal_and_duplicate_defaults() {
    let raw = include_str!("../../../../contracts/fixtures/computer-use-catalog.json");

    // 1. Reject @latest
    let with_latest = raw.replace("agent-browser@0.45.1", "agent-browser@latest");
    assert!(ComputerUseCatalog::decode(&with_latest).is_err());

    // 2. Reject unpinned npm package
    let unpinned = raw.replace("agent-browser@0.45.1", "agent-browser");
    assert!(ComputerUseCatalog::decode(&unpinned).is_err());

    // 3. Reject duplicate defaultInstall in the same role
    let dup_default = raw.replacen("\"defaultInstall\": false", "\"defaultInstall\": true", 1);
    assert!(ComputerUseCatalog::decode(&dup_default).is_err());

    // 4. Reject unallowlisted host
    let bad_host = raw.replace("https://cua.ai/driver/install.sh", "https://evil.example/driver/install.sh");
    assert!(ComputerUseCatalog::decode(&bad_host).is_err());

    // 5. Reject path traversal in skill subpath
    let traversal = raw.replace("libs/cua-driver/rust/Skills/cua-driver", "../outside");
    assert!(ComputerUseCatalog::decode(&traversal).is_err());

    // 6. Reject bash shell on Windows
    let win_bash = raw.replace("\"shell\": \"powershell\"", "\"shell\": \"bash\"");
    assert!(ComputerUseCatalog::decode(&win_bash).is_err());

    // 7. Reject unknown locale key
    let bad_key = raw.replace("computerUse.meta.telemetryNone", "unknown.locale.key");
    assert!(ComputerUseCatalog::decode(&bad_key).is_err());

    // 8. Reject all-zero placeholder SHA
    let zero_sha = raw.replace("425ad526dd812ea49e3447dcb2b2136f379aa4d5", &"0".repeat(40));
    assert!(ComputerUseCatalog::decode(&zero_sha).is_err());
}

/// What a changed catalog may not do to the person's computer, each refused for its own reason.
#[test]
fn decoder_names_what_it_refuses_in_a_changed_catalog() {
    let raw = include_str!("../../../../contracts/fixtures/computer-use-catalog.json");
    let install = "https://cua.ai/driver/install.sh";
    for (from, to, reason) in [
        ("https://github.com/trycua/cua.git", "https://github.com/someone/cua.git", "repository 'someone/cua' is not allowlisted"),
        (install, "https://evil.example/driver/install.sh", "host 'evil.example' is not allowlisted"),
        (install, "http://cua.ai/driver/install.sh", "plain https"),
        (install, "https://user:pass@cua.ai/driver/install.sh", "without credentials"),
        (install, "https://cua.ai:8443/driver/install.sh", "custom port"),
        ("\"license\": \"MIT\"", "\"license\": \"MIT\\u202e\"", "forbidden control or format characters"),
        ("\"license\": \"MIT\"", "\"license\": \"MIT\", \"postInstall\": \"x\"", "unknown key 'postInstall'"),
        ("libs/cua-driver/rust/Skills/cua-driver", "../outside", "subpath '../outside' is unsafe"),
    ] {
        assert!(raw.contains(from), "{from} left the catalog");
        let refused = ComputerUseCatalog::decode(&raw.replace(from, to)).unwrap_err().to_string();
        assert!(refused.contains(reason), "{to}: {refused}");
    }
}

#[test]
fn macos_and_windows_install_scripts_place_multi_agent_skills_safely_without_latest() {
    let catalog = ComputerUseCatalog::bundled();
    let ids = catalog.default_ids_for(SetupPlatform::MacOS);

    // macOS script
    let mac_steps = script_steps(&ids, SetupPlatform::MacOS, &catalog);
    assert_eq!(mac_steps.len(), 2);
    let rendered_mac = mac::render(&mac_steps, &MacScriptLabels::localized(), "/Users/tester", "/tmp/started", "/tmp/done");
    assert!(!rendered_mac.contains("@latest"));
    assert!(rendered_mac.contains(r#""$(npm prefix -g)/bin/agent-browser" install"#));
    assert!(rendered_mac.contains("AGENT_BROWSER_EXECUTABLE_PATH"));
    assert!(rendered_mac.contains("https://cua.ai/driver/install.sh"));
    assert!(rendered_mac.contains("CUA_DRIVER_RS_VERSION='0.73.1'"));
    assert!(rendered_mac.contains("CUA_DRIVER_NO_CONNECT='1'"));
    assert!(rendered_mac.contains("CUA_DRIVER_NO_TEST='1'"));
    assert!(rendered_mac.contains("CUA_DRIVER_RS_TELEMETRY_ENABLED='false'"));
    assert!(rendered_mac.contains("CUA_TELEMETRY='0'"));
    assert!(rendered_mac.contains("DO_NOT_TRACK='1'"));
    // A partial clone fetched by URL has no remote to fetch its blobs from, so `checkout -- <subpath>` failed with
    // "unable to read sha1 file" and no skill was installed: the skill fetch takes the blobs of its one commit.
    assert!(rendered_mac.contains("fetch -q --depth 1 "));
    assert!(!rendered_mac.contains("--filter=blob:none"));
    assert!(rendered_mac.contains("libs/cua-driver/rust/Skills/cua-driver"));
    assert!(rendered_mac.contains("SKILL.md"));
    assert!(rendered_mac.contains("umask 077"));
    assert!(rendered_mac.contains("computer-use-manifest.json"));
    assert!(rendered_mac.contains("[ ! -L "));
    for root in AGENT_SKILL_ROOTS {
        assert!(rendered_mac.contains(root), "macOS script missing agent skill root {root}");
    }
    #[cfg(target_os = "macos")]
    {
        let status = Command::new("/bin/bash").arg("-n").arg("-c").arg(&rendered_mac).status().expect("bash -n runs on macOS");
        assert!(status.success(), "macOS install script failed bash -n syntax validation:\n{rendered_mac}");
    }

    // Windows PowerShell script (strictly scriptless skill copy — ZERO bash invocations)
    let win_steps = script_steps(&ids, SetupPlatform::Windows, &catalog);
    assert_eq!(win_steps.len(), 2);
    let env = BTreeMap::from([("USERPROFILE".into(), r"C:\Users\tester".into())]);
    let rendered_win = script::render(&win_steps, &SetupScriptLabels::localized(), &env, r"C:\Temp\started", r"C:\Temp\done");
    assert!(!rendered_win.contains("@latest"));
    assert!(!rendered_win.contains("/bin/bash"), "Windows script must never call bash");
    assert!(!rendered_win.contains(".sh'"), "Windows script must never invoke .sh installer");
    assert!(
        rendered_win.contains(
            "Invoke-MightyScript 'https://cua.ai/driver/install.ps1' -ScriptArguments @('-NoAutoStart', '-NoConnect', '-NoTest')"
        )
    );
    assert!(rendered_win.contains("$env:CUA_DRIVER_RS_VERSION = '0.73.1'"));
    assert!(rendered_win.contains("CUA_DRIVER_RS_TELEMETRY_ENABLED = 'false'"));
    assert!(rendered_win.contains("CUA_TELEMETRY = '0'"));
    // A partial clone fetched by URL has no remote to fetch its blobs from, so `checkout -- <subpath>` failed with
    // "unable to read sha1 file" and no skill was installed: the skill fetch takes the blobs of its one commit.
    assert!(rendered_win.contains("fetch -q --depth 1 "));
    assert!(!rendered_win.contains("--filter=blob:none"));
    assert!(rendered_win.contains("SKILL.md"));
    assert!(rendered_win.contains("ReparsePoint"), "Windows script must guard against symlink/reparse points");
    assert!(rendered_win.contains(".claude\\skills"));
    assert!(rendered_win.contains(".codex\\skills"));
    assert!(rendered_win.contains(".gemini\\skills"));
    assert!(rendered_win.contains("computer-use-manifest.json"));

    // agent-desktop is macOS-only upstream (macOS Accessibility API); playwright-cli supports both platforms.
    let agent_desktop = catalog.item("agent-desktop").unwrap();
    assert!(mac_step_body(agent_desktop).is_some_and(|b| b.contains("agent-desktop@1.4.0")));
    assert!(windows_step_body(agent_desktop).is_none());
    let playwright = catalog.item("playwright-cli").unwrap();
    assert!(mac_step_body(playwright).is_some_and(|b| b.contains("@playwright/cli@0.1.26")));
    assert!(windows_step_body(playwright).is_some_and(|b| b.contains("@playwright/cli@0.1.26")));

    // Probe environment includes official install dirs on macOS (~/.local/bin) and Windows (%LOCALAPPDATA%\Programs\Cua\cua-driver\bin).
    let mac_env = BTreeMap::from([("HOME".into(), "/Users/tester".into()), ("PATH".into(), "/usr/bin:/bin".into())]);
    let mac_probe = computer_use::probe_environment(SetupPlatform::MacOS, &mac_env);
    assert!(mac_probe.get("PATH").unwrap().contains("/Users/tester/.local/bin"));
    let win_env = BTreeMap::from([
        ("LOCALAPPDATA".into(), r"C:\Users\tester\AppData\Local".into()),
        ("APPDATA".into(), r"C:\Users\tester\AppData\Roaming".into()),
        ("PATH".into(), r"C:\Windows\System32".into()),
    ]);
    let win_probe = computer_use::probe_environment(SetupPlatform::Windows, &win_env);
    let win_path = win_probe.get("PATH").unwrap();
    assert!(win_path.contains(r"C:\Users\tester\AppData\Local\Programs\Cua\cua-driver\bin"));
    assert!(win_path.contains(r"C:\Users\tester\AppData\Roaming\npm"));
}

#[test]
fn playwright_setup_checks_npm_before_git_can_overwrite_the_exit_code() {
    let catalog = ComputerUseCatalog::bundled();
    let playwright = catalog.item("playwright-cli").unwrap();
    let win = windows_step_body(playwright).unwrap();
    let before_git = win.split_once("git init").unwrap().0;
    assert!(before_git.contains("npm install -g '@playwright/cli@0.1.26'; if ($LASTEXITCODE"), "{before_git}");
}

#[test]
fn computer_use_finds_custom_global_npm_prefixes_without_running_npm() {
    let env = BTreeMap::from([
        ("HOME".into(), "/Users/tester".into()),
        ("PATH".into(), "/usr/bin".into()),
        ("npm_config_prefix".into(), "/Users/tester/npm tools".into()),
    ]);
    let mac = computer_use::probe_environment(SetupPlatform::MacOS, &env);
    assert!(mac["PATH"].split(':').any(|dir| dir == "/Users/tester/npm tools/bin"));

    let env = BTreeMap::from([("Path".into(), r"C:\Windows".into()), ("NPM_CONFIG_PREFIX".into(), r"D:\npm tools".into())]);
    let windows = computer_use::probe_environment(SetupPlatform::Windows, &env);
    assert!(windows["Path"].split(';').any(|dir| dir == r"D:\npm tools"));

    for (platform, prefix) in [
        (SetupPlatform::MacOS, "./project"),
        (SetupPlatform::MacOS, "/opt/npm:/project"),
        (SetupPlatform::Windows, r"C:project"),
        (SetupPlatform::Windows, r"D:\npm;C:\project"),
    ] {
        let env = BTreeMap::from([
            ("HOME".into(), "relative".into()),
            ("PATH".into(), "safe".into()),
            ("NPM_CONFIG_PREFIX".into(), prefix.into()),
        ]);
        assert_eq!(computer_use::probe_environment(platform, &env)["PATH"], "safe");
    }
}

#[test]
fn probe_requires_all_three_agent_skills_and_macos_tcc_permissions_for_screen_hand() {
    let temp = TempDir::new("probe");
    let catalog = ComputerUseCatalog::bundled();
    let cua = catalog.item("cua-driver").unwrap();
    let browser = catalog.item("agent-browser").unwrap();

    let no_mac_perms = MacScreenPermissions { applicable: true, accessibility: false, screen_recording: false };
    let granted_mac_perms = MacScreenPermissions { applicable: true, accessibility: true, screen_recording: true };

    // Missing when neither CLI nor skills exist
    let r = evaluate_probe(cua, SetupPlatform::MacOS, false, None, &temp.0, no_mac_perms);
    assert_eq!(r.state, SetupProbeState::Missing);

    // Partial skills (only 1 of 3 agent folders) -> NeedsAttention(skillsMissing)
    let dirs = skill_directories(&temp.0, &cua.skill.folder);
    assert_eq!(dirs.len(), 3);
    std::fs::create_dir_all(&dirs[0]).unwrap();
    std::fs::write(dirs[0].join("SKILL.md"), "# cua-driver").unwrap();
    let r = evaluate_probe(cua, SetupPlatform::MacOS, true, Some("0.1.6".into()), &temp.0, granted_mac_perms);
    assert_eq!(r.state, SetupProbeState::NeedsAttention);
    assert_eq!(r.attention_key, Some("computerUse.status.skillsMissing"));

    // All 3 skills present, macOS TCC missing -> NeedsAttention(macPermissionsNeeded)
    for d in &dirs {
        std::fs::create_dir_all(d).unwrap();
        std::fs::write(d.join("SKILL.md"), "# cua-driver").unwrap();
    }
    let r = evaluate_probe(cua, SetupPlatform::MacOS, true, Some("0.1.6".into()), &temp.0, no_mac_perms);
    assert_eq!(r.state, SetupProbeState::NeedsAttention);
    assert_eq!(r.attention_key, Some("computerUse.status.macPermissionsNeeded"));

    // macOS TCC granted -> Installed
    let r = evaluate_probe(cua, SetupPlatform::MacOS, true, Some("0.1.6".into()), &temp.0, granted_mac_perms);
    assert_eq!(r.state, SetupProbeState::Installed);

    // Windows screen hand does not need macOS TCC -> Installed
    let r = evaluate_probe(cua, SetupPlatform::Windows, true, Some("0.1.6".into()), &temp.0, MacScreenPermissions::not_applicable());
    assert_eq!(r.state, SetupProbeState::Installed);

    // Browser hand on macOS does NOT require macOS screen TCC -> Installed even when screen perms are false
    for d in skill_directories(&temp.0, &browser.skill.folder) {
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("SKILL.md"), "# agent-browser").unwrap();
    }
    let r = evaluate_probe(browser, SetupPlatform::MacOS, true, Some("0.25.0".into()), &temp.0, no_mac_perms);
    assert_eq!(r.state, SetupProbeState::Installed);
    let partial = r.check_testing_browser(false);
    assert_eq!(partial.state, SetupProbeState::NeedsAttention);
    assert_eq!(partial.attention_key, Some("browser.installMac"));
    assert!(partial.cli_found);
}

#[test]
fn mac_browser_repair_only_runs_the_installed_browser_installer() {
    let command = computer_use::mac_browser_install(Some("/path with spaces/agent-browser"));
    assert!(command.contains("'/path with spaces/agent-browser' install"));
    assert!(command.contains("unset AGENT_BROWSER_EXECUTABLE_PATH"));
    assert!(!command.contains("npm") && !command.contains("git"));
}

#[test]
fn upgrade_offer_shows_once_for_existing_users_and_never_for_new_or_already_installed() {
    let prefs = MemPrefs::default();
    let empty = BTreeMap::new();

    // New user -> false (pre-checked in first-run setup instead)
    assert!(!should_show_upgrade_offer(&prefs, false, SetupPlatform::MacOS, &empty));
    // Existing user missing defaults -> true
    assert!(should_show_upgrade_offer(&prefs, true, SetupPlatform::MacOS, &empty));

    // Dismissed once -> false forever
    mark_upgrade_offer_seen(&prefs).unwrap();
    assert_eq!(prefs.get(PREF_OFFER_SEEN).unwrap(), Some(PrefValue::Int(1)));
    assert!(!should_show_upgrade_offer(&prefs, true, SetupPlatform::MacOS, &empty));

    // Fresh prefs where defaults are already installed -> false
    let fresh = MemPrefs::default();
    let installed = BTreeMap::from([
        (
            "cua-driver".into(),
            ComputerUseProbeResult {
                id: "cua-driver".into(),
                state: SetupProbeState::Installed,
                cli_found: true,
                skills_found: 3,
                skills_expected: 3,
                version: Some("0.1.6".into()),
                attention_key: None,
            },
        ),
        (
            "agent-browser".into(),
            ComputerUseProbeResult {
                id: "agent-browser".into(),
                state: SetupProbeState::Installed,
                cli_found: true,
                skills_found: 3,
                skills_expected: 3,
                version: Some("0.25.0".into()),
                attention_key: None,
            },
        ),
    ]);
    assert!(!should_show_upgrade_offer(&fresh, true, SetupPlatform::MacOS, &installed));
}

struct NoopComp;
impl ComponentActions for NoopComp {
    fn install(&self, _: &str) {}
    fn update(&self) {}
    fn open_page(&self, _: &str) {}
    fn recheck(&self) {}
    fn abandon(&self) {}
    fn toggle(&self, _: &str) {}
    fn show_problems(&self, _: bool) {}
}

struct NoopAcc;
impl AccountActions for NoopAcc {
    fn change(&self, _: &str) {}
    fn logout(&self, _: &str) {}
    fn sign_in(&self, _: &str, _: mighty_accounts::accounts::CliLoginOption) {}
    fn cancel_wait(&self, _: &str) {}
    fn reset_models(&self) {}
    fn reset_bedrock(&self) {}
    fn refresh(&self, _: &str) {}
    fn auto_login(&self, _: bool) {}
}

struct NoopCu;
impl ComputerUseActions for NoopCu {
    fn install_item(&self, _: &str) {}
    fn install_defaults(&self) {}
    fn dismiss_offer(&self) {}
    fn open_mac_permissions(&self) {}
}

fn collect_aids(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::Object(obj) => {
            if let Some(aid) = obj.get("aid").and_then(Value::as_str) {
                out.push(aid.to_string());
            }
            for child in obj.values() {
                collect_aids(child, out);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_aids(item, out);
            }
        }
        _ => {}
    }
}

struct TabSurface {
    screen: SetupScreen,
    accounts: AccountsModel,
    updates: CliUpdateBox,
    view: ComponentsView,
    results: BTreeMap<String, ComputerUseProbeResult>,
}

impl SurfaceModel for TabSurface {
    fn view(&mut self, ui: &mut Ui) -> View {
        let catalog = ComputerUseCatalog::bundled();
        let body = components::components_tab_with_computer_use(
            ui,
            &ComponentsModel { screen: &self.screen, accounts: &self.accounts, updates: &self.updates, view: &self.view },
            &ComponentsActions { components: Arc::new(NoopComp), accounts: Arc::new(NoopAcc), updates: CliUpdateActions::none() },
            &ComputerUseSection { catalog: catalog.as_ref(), results: &self.results, offer_visible: true, running: false },
            &(Arc::new(NoopCu) as Arc<dyn ComputerUseActions>),
        );
        View::Companion { title: "components".into(), body: Some(ui.section_body(body)) }
    }
}

#[test]
fn components_tab_renders_computer_use_rows_metadata_and_upgrade_offer() {
    let mut screen = SetupScreen::for_platform(SetupPlatform::MacOS);
    screen.load_catalog();
    let results = BTreeMap::from([(
        "cua-driver".into(),
        ComputerUseProbeResult {
            id: "cua-driver".into(),
            state: SetupProbeState::NeedsAttention,
            cli_found: true,
            skills_found: 3,
            skills_expected: 3,
            version: Some("0.1.6".into()),
            attention_key: Some("computerUse.status.macPermissionsNeeded"),
        },
    )]);
    let surfaces = Surfaces::new();
    surfaces.open(
        "cu-components",
        Place::Surface,
        Box::new(TabSurface {
            screen,
            accounts: AccountsModel { rows: vec![], reading: false, auto_login: false },
            updates: CliUpdateBox::default(),
            view: ComponentsView { all_open: true, ..ComponentsView::default() },
            results,
        }),
    );
    let env = Env { theme: Theme::Dark, text: TextAppearance::default(), locale: Locale::new("ko") };
    let rendered: Value = serde_json::from_str(&surfaces.render("cu-components", &env).expect("rendered")).unwrap();
    let mut aids = Vec::new();
    collect_aids(&rendered, &mut aids);
    for expected in [
        "components-computer-use-offer",
        "components-cu-offer-install",
        "components-cu-offer-dismiss",
        "components-row-cua-driver",
        "components-row-agent-desktop",
        "components-row-agent-browser",
        "components-row-playwright-cli",
        "components-mac-perms-cua-driver",
    ] {
        assert!(aids.iter().any(|a| a == expected), "missing element aid '{expected}' in {aids:?}");
    }
}
