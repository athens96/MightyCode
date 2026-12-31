//! Account usage, `usageRefresh` and `usageDirect` (C# MainWindow.AccountUsage.cs, MainWindow.WebShell.Shell.cs:422-452, :508-511).
//! Owner: W6-C.
//!
//! The window's `AccountUsageStatus` (mighty-accounts): the frame model reads it on every pass ([`shell`], with the state locked) —
//! the status bar's chips, the usage popover and the dashboard's bars — and each pass gives it the state (`Update`), which queues one
//! read when the providers with an AI pane changed; a clock ([`tick`]) asks again every few minutes, at a window's reset and around runs. A read runs off the state's lock, one at a time (`QueueAccountUsageRefresh`), and
//! never in a smoke. Codex is asked through its app-server and Antigravity through `agy -p /usage` (`ProcessHost`); Claude only once
//! the user switched the direct lookup on, through the HTTPS GET port behind mighty-accounts' guard (`api.anthropic.com`, redirects
//! refused).

use std::sync::Arc;

use mighty_accounts::usage::{self, AccountUsageService, AccountUsageStatus, ClaudeResetEntitlements, Finder, RuntimeProbe, copy};
use mighty_core::model::AppSnapshot;
use mighty_core::shell::{
    UsageBar, UsageBars, UsageCard, UsageChip, UsageDetails, UsageDirect, UsageForecast, UsageModel, UsageReset, UsageResetRow,
    UsageWindowRow, UsageWord,
};
use mighty_run::{providers, strings};
use tauri::Manager as _;

use crate::host::Host;

/// The window's account usage (C# `usage`).
pub struct Usage {
    pub status: AccountUsageStatus,
}

/// The app's probe (C# `AccountUsageRuntime.Probe`): the CLIs found through the run engine's catalog, its CLI environment, the user's
/// home, the temporary folder, the host's processes and the HTTPS GET port, each looked up when a read starts.
fn probe(host: &Host) -> usage::InteractiveProbe {
    let app = host.app.clone();
    let find: Finder = {
        let app = app.clone();
        Arc::new(move |provider: String| {
            let catalog = app.try_state::<Arc<Host>>().and_then(|h| h.runs().map(|r| r.catalog.clone()));
            Box::pin(async move {
                match catalog {
                    Some(catalog) => catalog.find(&provider).await,
                    None => None,
                }
            })
        })
    };
    let environment = {
        let app = app.clone();
        Arc::new(move || {
            app.try_state::<Arc<Host>>()
                .and_then(|h| h.runs().map(|r| r.catalog.environment().current().values))
                .unwrap_or_else(|| std::env::vars().collect())
        })
    };
    // The Mac's Claude sign-in in the Keychain (M-J; never a smoke's, which must not touch the runner's Keychain): the Keychain may
    // ask only in a read the user asked for (`queue`'s `interactive`).
    let keychain = crate::platform::claude_credentials().filter(|_| host.smoke.is_none()).map(usage::ClaudeKeychain::new);
    usage::runtime_probe_with_keychain(
        RuntimeProbe {
            find,
            environment,
            home: Arc::new(crate::accounts::home),
            working_directory: std::env::temp_dir(),
            processes: host.processes.clone(),
            http: Arc::new(AppHttps(app)),
        },
        keychain,
    )
}

/// The HTTPS GET port as the app manages it, looked up when a read asks: the ports are managed after the frame's clocks first read
/// the usage. None yet: refused, so nothing leaves.
struct AppHttps(crate::host::AppHandle);

impl mighty_platform::HttpsSend for AppHttps {
    fn get(
        &self,
        request: mighty_platform::http::HttpsRequest,
        max_body: usize,
    ) -> mighty_platform::BoxFuture<'_, mighty_platform::Result<mighty_platform::http::HttpsResponse>> {
        let https = self.0.try_state::<crate::platform::Ports>().map(|ports| ports.https.clone());
        Box::pin(async move {
            match https {
                Some(https) => https.get(request, max_body).await,
                None => Err(mighty_platform::PlatformError::unsupported("https", "get")),
            }
        })
    }
}

/// The window's usage, made on first use.
pub fn of(host: &Host) -> Arc<Usage> {
    if let Some(usage) = host.app.try_state::<Arc<Usage>>() {
        return usage.inner().clone();
    }
    let clock = usage::system_clock();
    let service = AccountUsageService::with_interactive_probe(probe(host), clock.clone());
    // Managed once: a second maker (two passes at once) leaves the first one's in place.
    host.app.manage(Arc::new(Usage { status: AccountUsageStatus::new(service, clock) }));
    host.app.state::<Arc<Usage>>().inner().clone()
}

fn heading(text: Option<String>, warning: bool) -> Option<UsageForecast> {
    text.map(|text| UsageForecast { text, warning })
}

/// The frame model's usage parts (C# `RenderAccountUsage` then `status.chips`, `WebUsageDetails` and the dashboard's bars), with the
/// state locked: the state given to the usage first (`Update`), a read queued when its providers changed.
pub fn shell(host: &Host, snapshot: &AppSnapshot) -> Option<UsageModel> {
    // The frame pass also keeps the sign-in cards' retries to live panes (accounts.rs, C# `RefreshLoginCards`).
    crate::accounts::prune(host, snapshot);
    let usage = of(host);
    if usage.status.update(snapshot) {
        queue(host, &usage, None, false, false);
    }
    let status = &usage.status;
    let providers_shown = status.providers();
    let chips = (!providers_shown.is_empty()).then(|| {
        status
            .chips()
            .into_iter()
            .map(|chip| {
                let words: Vec<UsageWord> = chip
                    .words
                    .into_iter()
                    .map(|w| UsageWord { text: w.text, warning: w.warning, forecast: heading(w.forecast, w.forecast_warning) })
                    .collect();
                let spoken: Vec<&str> = words
                    .iter()
                    .flat_map(|w| std::iter::once(w.text.as_str()).chain(w.forecast.as_ref().map(|f| f.text.as_str())))
                    .collect();
                UsageChip { name: format!("{} {}", providers::name(&chip.provider), spoken.join(" ")), words, provider: chip.provider }
            })
            .collect()
    });
    let reset_rows = status.reset_rows();
    let cards = status
        .cards()
        .into_iter()
        .map(|card| UsageCard {
            name: strings::provider_label(&card.provider).to_string(),
            title: card.title,
            beta: providers::is_beta(&card.provider),
            account: card.account,
            windows: card
                .windows
                .into_iter()
                .map(|w| UsageWindowRow {
                    label: w.label,
                    used: w.used,
                    fraction: w.fraction,
                    reset: w.reset,
                    forecast: heading(w.forecast, w.forecast_warning),
                    warning: w.warning,
                })
                .collect(),
            detail: card.detail,
            note: card.note,
            checked_at: card.checked_at,
            reset: (card.provider == "claude" && !reset_rows.is_empty()).then(|| UsageReset {
                title: ClaudeResetEntitlements::title(),
                rows: reset_rows
                    .iter()
                    .map(|r| UsageResetRow { program: r.program.clone(), label: r.label.clone(), text: r.text.clone() })
                    .collect(),
                link: ClaudeResetEntitlements::link_label(),
                url: ClaudeResetEntitlements::LINK_TARGET.to_string(),
            }),
            provider: card.provider,
        })
        .collect();
    let details = UsageDetails {
        title: copy::title(),
        refreshing: status.refreshing(),
        refresh_label: copy::refresh_accessibility_label(),
        refresh_tooltip: copy::refresh_tooltip(),
        cards,
        direct: providers_shown.iter().any(|p| p == "claude").then(|| UsageDirect {
            label: copy::toggle_label(),
            description: copy::toggle_description(),
            on: status.direct_claude_lookup_enabled(),
        }),
        shared: copy::shared_limits_note(),
    };
    let bars = status
        .leading_bars()
        .into_iter()
        .map(|row| UsageBars {
            name: strings::provider_label(&row.provider).to_string(),
            provider: row.provider,
            bars: row
                .bars
                .into_iter()
                .map(|b| UsageBar { label: b.label, percent: b.percent, fraction: b.fraction, warning: b.warning })
                .collect(),
        })
        .collect();
    Some(UsageModel { chips, details, bars })
}

/// `QueueAccountUsageRefresh`: one read of every target at a time, off the state's lock; none in a smoke, or with nothing to ask
/// (Claude is among the targets only once the direct lookup is on). Only one the user asked for shows as under way, one asked for
/// during another read too (MC-601); the frame is told when it starts and when any read ends.
fn queue(host: &Host, usage: &Arc<Usage>, only: Option<Vec<String>>, force: bool, interactive: bool) {
    if host.smoke.is_some() || host.closing() {
        return;
    }
    let targets = only.unwrap_or_else(|| usage.status.targets());
    let begun = usage.status.begin(&targets, interactive);
    if interactive {
        host.shell_dirty();
    }
    if !begun {
        return;
    }
    let (usage, app) = (usage.clone(), host.app.clone());
    tauri::async_runtime::spawn(async move {
        usage.status.run(targets, force, interactive).await;
        if let Some(host) = app.try_state::<Arc<Host>>() {
            host.shell_dirty();
        }
    });
}

/// The clock's look every ten seconds (host.rs `bridge-poll`; MC-564): asks the providers whose time has come
/// ([`AccountUsageStatus::due`]). Forced, because `due` spaces the reads and a value read just before a reset must not stand in for the
/// one after it; the service still keeps a provider's own back-off, and nothing here may show the Keychain's dialog.
pub fn tick(host: &Host) {
    if host.smoke.is_some() || !host.is_ready() {
        return;
    }
    let usage = of(host);
    let hidden = host.is_page_hidden();
    let due = usage.status.due(&host.view().snapshot, hidden);
    if !due.is_empty() {
        queue(host, &usage, Some(due), true, false);
    }
}

/// `usageRefresh{force}`: C# `QueueAccountUsageRefresh(force)` (the popover opening, its refresh button).
/// A forced refresh is the user's (the popover's refresh button): it may show the Keychain's dialog and lifts a `permission`
/// back-off (Swift `refresh(force: true, interactive: true)`; on Windows nothing asks).
pub fn refresh(host: &Arc<Host>, force: bool) {
    queue(host, &of(host), None, force, force);
}

/// `usageDirect{on}`: C# `SetUsageDirectLookup(on)` — the direct HTTPS lookup switched: the status told, the state saved (written only
/// with `--allow-state-write`), and read at once when on.
pub async fn direct(host: &Arc<Host>, on: bool) -> Result<(), String> {
    let usage = of(host);
    if usage.status.direct_claude_lookup_enabled() == on {
        return Ok(());
    }
    usage.status.set_direct_claude_lookup(on);
    host.view().update(|state| state.claude_direct_usage_lookup_enabled = on)?;
    host.schedule();
    if on {
        queue(host, &usage, None, true, true);
    }
    Ok(())
}

/// `ShutdownAccountUsageAsync`: closing the app cancels the pending reads and drops every value.
pub async fn shutdown(host: &Host) {
    if let Some(usage) = host.app.try_state::<Arc<Usage>>().map(|u| u.inner().clone()) {
        usage.status.close().await;
    }
}
