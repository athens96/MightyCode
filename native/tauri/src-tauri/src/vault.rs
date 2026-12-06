//! MC-185: the credential vault's app side. Its entries (name, the hosts the secret may go to, the header it goes in) are kept in
//! `<data>/sandbox/vault.json` (only with `--allow-state-write`; in memory otherwise) and never hold a secret; each secret is in the
//! OS keychain (`SecretVault`, item `vault.<name>`). A sandboxed run with the allow list on gets the entries with their secrets in its
//! proxy ([`run_set`], mighty-run `sandbox::vault`) and only placeholders in its environment.
//!
//! The page's methods: `vaultGet` (the entries, each with whether its secret is kept), `vaultSave` (an entry made or changed; its
//! secret replaced only when one is given), `vaultDelete`. No answer, log line or error ever carries a secret.

use std::sync::{Arc, Mutex};

use mighty_run::sandbox::vault::{self, Binding, VaultEntry, VaultFile, VaultSet};
use serde_json::{Value, json};

use crate::host::{Host, Registry};
use crate::methods::text;

/// The entries as last read or saved (None until first read).
static ENTRIES: Mutex<Option<VaultFile>> = Mutex::new(None);
/// Serializes vault mutations (`vaultSave`, `vaultDelete`) across async Keychain I/O.
static WRITE_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn secret_vault(host: &Arc<Host>) -> Arc<dyn mighty_platform::SecretVault> {
    #[cfg(target_os = "macos")]
    if host.writes() && host.smoke.is_none() {
        return Arc::new(mighty_platform_macos::secrets::KeychainVault::credentials());
    }
    crate::remote::secret_vault(host)
}

fn entries_lock() -> std::sync::MutexGuard<'static, Option<VaultFile>> {
    ENTRIES.lock().unwrap_or_else(|p| p.into_inner())
}

fn path(host: &Host) -> std::path::PathBuf {
    host.data_dir.join("sandbox").join("vault.json")
}

/// The vault's entries.
pub fn entries(host: &Host) -> Vec<VaultEntry> {
    let mut held = entries_lock();
    if held.is_none() {
        let file = std::fs::read_to_string(path(host)).map(|t| VaultFile::parse(&t)).unwrap_or_default();
        *held = Some(file);
    }
    held.as_ref().map(|f| f.entries.clone()).unwrap_or_default()
}

fn keep(host: &Host, entries: Vec<VaultEntry>) -> Result<(), String> {
    let file = VaultFile { entries };
    if host.writes() && host.smoke.is_none() {
        mighty_core::automation::write_atomic(&path(host), file.text().as_bytes()).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(path(host), std::fs::Permissions::from_mode(0o600));
        }
    }
    *entries_lock() = Some(file);
    Ok(())
}

/// The vault of one sandboxed run: every entry whose secret is kept, its warnings to the app's log (never with a secret).
pub fn run_set(host: &Arc<Host>) -> VaultSet {
    let entries = entries(host);
    if entries.is_empty() {
        return VaultSet::default();
    }
    let secrets = secret_vault(host);
    let bindings: Vec<Binding> =
        entries.iter().filter_map(|entry| secrets.load(&vault::secret_item(&entry.name)).and_then(|s| Binding::new(entry, &s))).collect();
    let weak = Arc::downgrade(host);
    VaultSet::new(bindings).with_warn(Arc::new(move |line: &str| {
        if let Some(host) = weak.upgrade() {
            host.log.line(&format!("sandbox {line}"));
        }
    }))
}

fn error_words(host: &Host, code: &str) -> String {
    host.locale.get(&format!("vault.error.{code}"))
}

fn hosts_of(args: &Value) -> Vec<String> {
    let items: Vec<String> = match args.get("hosts") {
        Some(Value::Array(items)) => items.iter().filter_map(Value::as_str).map(str::to_string).collect(),
        Some(Value::String(text)) => text.lines().map(str::to_string).collect(),
        _ => vec![],
    };
    let mut out: Vec<String> = Vec::new();
    for item in items.iter().map(|i| i.trim()).filter(|i| !i.is_empty()) {
        let shown = mighty_run::sandbox::hosts::HostRule::parse(item).map(|r| r.text()).unwrap_or_else(|| item.to_string());
        if !out.contains(&shown) {
            out.push(shown);
        }
    }
    out
}

/// The entries as the page shows them: never a secret, whether one is kept.
async fn listing(host: &Arc<Host>) -> Result<Value, String> {
    let entries = entries(host);
    let secrets = secret_vault(host);
    let names: Vec<String> = entries.iter().map(|e| e.name.clone()).collect();
    let kept: Vec<bool> = tauri::async_runtime::spawn_blocking(move || {
        names.iter().map(|n| secrets.load(&vault::secret_item(n)).is_some_and(|s| !s.is_empty())).collect()
    })
    .await
    .map_err(|e| e.to_string())?;
    let shown: Vec<Value> = entries
        .iter()
        .zip(kept)
        .map(|(e, has)| {
            json!({
                "name": e.name,
                "hosts": e.hosts,
                "header": e.header,
                "createdAt": e.created_at,
                "hasSecret": has,
                "placeholder": vault::placeholder(&e.name),
                "envName": vault::env_name(&e.name),
                "urlEnvName": vault::url_env_name(&e.name),
            })
        })
        .collect();
    Ok(json!({ "entries": shown, "max": vault::MAX_ENTRIES }))
}

pub fn register(methods: &mut Registry) {
    methods.add("vaultGet", |host: Arc<Host>, _args| async move { listing(&host).await });
    methods.add("vaultSave", |host: Arc<Host>, args| async move {
        let _write_guard = WRITE_LOCK.lock().await;
        let name = text(&args, "name").map(str::trim).unwrap_or_default().to_string();
        let header = text(&args, "header").map(str::trim).filter(|h| !h.is_empty()).map(str::to_string);
        let secret = text(&args, "secret").filter(|s| !s.is_empty()).map(str::to_string);
        let mut current = entries(&host);
        let existing = current.iter().position(|e| e.name == name);
        let created_at = existing.and_then(|i| current[i].created_at.clone()).or_else(|| Some(mighty_core::time::now_o()));
        let entry = VaultEntry { name: name.clone(), hosts: hosts_of(&args), header, created_at };
        entry.check().map_err(|e| error_words(&host, e.code()))?;
        if existing.is_none() && current.iter().any(|e| vault::env_name(&e.name) == vault::env_name(&name)) {
            return Err(error_words(&host, "name"));
        }
        if existing.is_none() && current.len() >= vault::MAX_ENTRIES {
            return Err(error_words(&host, "tooMany"));
        }
        if existing.is_none() && secret.is_none() {
            return Err(error_words(&host, "secretNeeded"));
        }
        if secret.as_deref().is_some_and(|s| !vault::valid_secret(s)) {
            return Err(error_words(&host, "secret"));
        }
        if let Some(secret) = secret {
            let secrets = secret_vault(&host);
            let item = vault::secret_item(&name);
            tauri::async_runtime::spawn_blocking(move || secrets.save(&item, &secret))
                .await
                .map_err(|e| e.to_string())?
                .map_err(|e| e.to_string())?;
        }
        match existing {
            Some(i) => current[i] = entry,
            None => current.push(entry),
        }
        keep(&host, current)?;
        host.log.line(&format!("sandbox: vault entry '{name}' saved"));
        listing(&host).await
    });
    methods.add("vaultDelete", |host: Arc<Host>, args| async move {
        let _write_guard = WRITE_LOCK.lock().await;
        let name = text(&args, "name").map(str::trim).unwrap_or_default().to_string();
        let mut current = entries(&host);
        current.retain(|e| e.name != name);
        keep(&host, current)?;
        if vault::valid_name(&name) {
            let secrets = secret_vault(&host);
            let item = vault::secret_item(&name);
            match tauri::async_runtime::spawn_blocking(move || secrets.delete(&item)).await {
                Ok(Ok(())) => {}
                Ok(Err(e)) => host.log.line(&format!("sandbox: vault entry '{name}' keychain delete failed ({e})")),
                Err(e) => host.log.line(&format!("sandbox: vault entry '{name}' keychain delete task failed ({e})")),
            }
            host.log.line(&format!("sandbox: vault entry '{name}' removed"));
        }
        listing(&host).await
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_are_read_as_allow_list_entries_each_once() {
        let args = json!({ "hosts": "API.GitHub.com\n\n api.github.com \nexample.com:8080\nnot a host" });
        assert_eq!(hosts_of(&args), ["api.github.com", "example.com:8080", "not a host"]);
        let entry = VaultEntry { name: "gh".into(), hosts: hosts_of(&args), header: None, created_at: None };
        assert_eq!(entry.check().map_err(|e| e.code()), Err("host"), "a bad host is refused, not dropped");
    }
}
