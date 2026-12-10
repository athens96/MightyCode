//! App-managed GGML Whisper model catalog, HTTPS downloader, SHA-256 verifier, and local `whisper-cli` discovery (`MC-292`).
//!
//! Downloads official `whisper.cpp` GGML binaries from Hugging Face (`https://huggingface.co/ggerganov/whisper.cpp/resolve/main/`)
//! into `~/.mightycode/models/`, using a `.part` filename until the pinned SHA-256 digest matches on a background thread.
//! Once verified, a small `<model>.verified` JSON sidecar (`{"sha256", "len", "mtime_ns"}`) is written atomically so subsequent
//! status/render/start checks validate `(sha256, len, mtime_ns)` in O(1) without ever re-hashing gigabyte model files synchronously.
//! Existing `MIGHTY_WHISPER_BIN` / `MIGHTY_WHISPER_MODEL` overrides and `~/.cache/whisper/` paths keep working.

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};

use mighty_platform::{DownloadRequest, UpdateTransport};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tauri::Manager;

use crate::host::{Host, lock};

/// Fixed Hugging Face repository base URL for official whisper.cpp GGML models.
pub const WHISPER_REPO_BASE: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main";
const MAX_REDIRECT_HOPS: usize = 5;
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(30 * 60);
const MAX_SIDECAR_BYTES: u64 = 4096;

/// One managed Whisper model entry with pinned file size and SHA-256 digest from `ggerganov/whisper.cpp`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WhisperModelSpec {
    pub id: &'static str,
    pub filename: &'static str,
    pub size_bytes: u64,
    pub size_label: &'static str,
    pub sha256: &'static str,
    pub korean_recommended: bool,
}

pub const WHISPER_MODELS: &[WhisperModelSpec] = &[
    WhisperModelSpec {
        id: "base",
        filename: "ggml-base.bin",
        size_bytes: 147_951_465,
        size_label: "142 MB",
        sha256: "60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe",
        korean_recommended: false,
    },
    WhisperModelSpec {
        id: "small",
        filename: "ggml-small.bin",
        size_bytes: 487_601_967,
        size_label: "466 MB",
        sha256: "1be3a9b2063867b937e64e2ec7483364a79917e157fa98c5d94b5c1fffea987b",
        korean_recommended: true,
    },
    WhisperModelSpec {
        id: "large-v3-turbo",
        filename: "ggml-large-v3-turbo.bin",
        size_bytes: 1_624_555_275,
        size_label: "1.6 GB",
        sha256: "1fc70f774d38eb169993ac391eea357ef47c88757ef72ee5943879b7e8e2bc69",
        korean_recommended: true,
    },
];

pub fn spec_by_id(id: &str) -> Option<&'static WhisperModelSpec> {
    WHISPER_MODELS.iter().find(|m| m.id == id)
}

pub fn model_download_url(spec: &WhisperModelSpec) -> String {
    format!("{WHISPER_REPO_BASE}/{}", spec.filename)
}

fn user_home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).filter(|v| !v.is_empty()).map(PathBuf::from)
}

pub fn models_dir() -> Option<PathBuf> {
    user_home_dir().map(|h| h.join(".mightycode").join("models"))
}

pub fn model_path_in(dir: &Path, spec: &WhisperModelSpec) -> PathBuf {
    dir.join(spec.filename)
}

pub fn partial_path_in(dir: &Path, spec: &WhisperModelSpec) -> PathBuf {
    dir.join(format!("{}.part", spec.filename))
}

/// Sidecar path storing the verified SHA-256 and file metadata for `model_path` (`<model file>.verified`).
pub fn sidecar_path_for(model_path: &Path) -> PathBuf {
    let mut os = model_path.as_os_str().to_os_string();
    os.push(".verified");
    PathBuf::from(os)
}

pub fn sidecar_path_in(dir: &Path, spec: &WhisperModelSpec) -> PathBuf {
    sidecar_path_for(&model_path_in(dir, spec))
}

fn sidecar_tmp_path_for(model_path: &Path) -> PathBuf {
    let mut os = model_path.as_os_str().to_os_string();
    os.push(".verified.tmp");
    PathBuf::from(os)
}

/// Discovers the local `whisper-cli` (or `whisper-cpp`) binary if installed.
pub fn find_whisper_cli() -> Option<PathBuf> {
    if let Some(env_bin) = std::env::var_os("MIGHTY_WHISPER_BIN").map(PathBuf::from).filter(|p| p.is_file()) {
        return Some(env_bin);
    }
    #[cfg(not(windows))]
    for candidate in
        ["/opt/homebrew/bin/whisper-cli", "/usr/local/bin/whisper-cli", "/opt/homebrew/bin/whisper-cpp", "/usr/local/bin/whisper-cpp"]
    {
        let path = PathBuf::from(candidate);
        if path.is_file() {
            return Some(path);
        }
    }
    let path_var = std::env::var_os("PATH")?;
    let names: &[&str] =
        if cfg!(windows) { &["whisper-cli.exe", "whisper-cpp.exe", "whisper.exe"] } else { &["whisper-cli", "whisper-cpp"] };
    for dir in std::env::split_paths(&path_var) {
        for name in names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Computes lowercase hex SHA-256 of `path`. Called ONLY on background threads during download or explicit verification.
pub fn sha256_file(path: &Path) -> std::io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(hex, "{b:02x}");
    }
    Ok(hex)
}

/// Cheap metadata snapshot of a model file on disk (size + modification time in nanoseconds since UNIX epoch).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileStamp {
    pub len: u64,
    pub mtime_ns: u128,
}

/// Persisted `<model>.verified` sidecar written once after a model passes SHA-256 verification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifiedSidecar {
    pub sha256: String,
    pub len: u64,
    pub mtime_ns: u128,
}

/// Reads `(len, mtime_ns)` for a regular file without reading its bytes.
pub fn file_stamp(path: &Path) -> Option<FileStamp> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let mtime_ns = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_nanos();
    Some(FileStamp { len: meta.len(), mtime_ns })
}

/// Pure metadata + sidecar check: never opens or hashes the model file.
pub fn sidecar_matches_stamp(expected_sha256: &str, stamp: FileStamp, sidecar: &VerifiedSidecar) -> bool {
    sidecar.sha256.eq_ignore_ascii_case(expected_sha256) && sidecar.len == stamp.len && sidecar.mtime_ns == stamp.mtime_ns
}

/// Reads and parses `<model>.verified` (capped to [`MAX_SIDECAR_BYTES`]).
pub fn read_sidecar(model_path: &Path) -> Option<VerifiedSidecar> {
    let sidecar_path = sidecar_path_for(model_path);
    let meta = std::fs::metadata(&sidecar_path).ok()?;
    if !meta.is_file() || meta.len() > MAX_SIDECAR_BYTES {
        return None;
    }
    let text = std::fs::read_to_string(&sidecar_path).ok()?;
    serde_json::from_str(&text).ok()
}

/// Atomically writes `<model>.verified` (via temp file + rename, `0600` on Unix) recording the verified hash, length, and mtime.
pub fn write_sidecar(model_path: &Path, sha256: &str) -> Result<PathBuf, String> {
    let stamp = file_stamp(model_path).ok_or_else(|| "could not stat finalized model file".to_string())?;
    let record = VerifiedSidecar { sha256: sha256.to_ascii_lowercase(), len: stamp.len, mtime_ns: stamp.mtime_ns };
    let json_bytes = serde_json::to_vec(&record).map_err(|e| format!("could not encode verification sidecar: {e}"))?;
    let tmp_path = sidecar_tmp_path_for(model_path);
    let final_path = sidecar_path_for(model_path);
    let _ = std::fs::remove_file(&tmp_path);

    let write_res: std::io::Result<()> = (|| {
        let mut opts = OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            opts.mode(0o600);
        }
        let mut f = opts.open(&tmp_path)?;
        f.write_all(&json_bytes)?;
        f.sync_all()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&tmp_path, std::fs::Permissions::from_mode(0o600))?;
        }
        Ok(())
    })();

    if let Err(e) = write_res {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(format!("could not write verification sidecar: {e}"));
    }

    if final_path.exists() {
        let _ = std::fs::remove_file(&final_path);
    }
    std::fs::rename(&tmp_path, &final_path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp_path);
        format!("could not finalize verification sidecar: {e}")
    })?;
    Ok(final_path)
}

/// Cheap O(1) verification check safe for render, status, and voice-start paths:
/// stats `path`, reads `<path>.verified`, and compares `(sha256, len, mtime_ns)` without ever hashing the model file.
pub fn is_model_verified(path: &Path, expected_sha256: &str) -> bool {
    let Some(stamp) = file_stamp(path) else {
        return false;
    };
    let Some(sidecar) = read_sidecar(path) else {
        return false;
    };
    sidecar_matches_stamp(expected_sha256, stamp, &sidecar)
}

/// Resolves the best verified local Whisper model path for transcription without hashing on this path.
/// Honours `MIGHTY_WHISPER_MODEL` first, then the user's preferred managed model (verified via sidecar), then any verified
/// managed model preferring larger ones (`large-v3-turbo` > `small` > `base`), then legacy `~/.cache/whisper/` files.
pub fn resolve_verified_model(preferred_id: Option<&str>) -> Option<(String, PathBuf)> {
    if let Some(env_model) = std::env::var_os("MIGHTY_WHISPER_MODEL").map(PathBuf::from).filter(|p| p.is_file()) {
        let label = env_model.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "custom".into());
        return Some((label, env_model));
    }
    if let Some(dir) = models_dir() {
        if let Some(pref) = preferred_id
            && let Some(spec) = spec_by_id(pref)
        {
            let path = model_path_in(&dir, spec);
            if is_model_verified(&path, spec.sha256) {
                return Some((spec.id.to_string(), path));
            }
        }
        // Prefer larger models first (Korean works best on small or large-v3-turbo).
        for spec in WHISPER_MODELS.iter().rev() {
            let path = model_path_in(&dir, spec);
            if is_model_verified(&path, spec.sha256) {
                return Some((spec.id.to_string(), path));
            }
        }
    }
    if let Some(home) = user_home_dir() {
        for (id, rel) in [
            ("large-v3-turbo", ".cache/whisper/ggml-large-v3-turbo.bin"),
            ("small", ".cache/whisper/ggml-small.bin"),
            ("base", ".cache/whisper/ggml-base.bin"),
        ] {
            let candidate = home.join(rel);
            if candidate.is_file() {
                return Some((id.to_string(), candidate));
            }
        }
    }
    None
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelDownloadPhase {
    Idle,
    Downloading { downloaded: u64, total: u64 },
    Verifying,
    Failed(String),
}

struct ActiveDownload {
    cancel: Arc<AtomicBool>,
    downloaded: Arc<AtomicU64>,
    total: u64,
    verifying: Arc<AtomicBool>,
}

#[derive(Default)]
struct DownloadManager {
    active: HashMap<String, ActiveDownload>,
    errors: HashMap<String, String>,
}

static MANAGER: LazyLock<Mutex<DownloadManager>> = LazyLock::new(|| Mutex::new(DownloadManager::default()));

#[derive(Debug, Clone)]
pub struct ModelStatus {
    pub spec: &'static WhisperModelSpec,
    pub installed: bool,
    pub verified: bool,
    pub phase: ModelDownloadPhase,
}

/// Snapshot of all managed models (fast: O(1) stat + sidecar check only, never hashes model files).
pub fn list_statuses() -> Vec<ModelStatus> {
    let dir = models_dir();
    let mgr = lock(&MANAGER);
    WHISPER_MODELS
        .iter()
        .map(|spec| {
            let path = dir.as_ref().map(|d| model_path_in(d, spec));
            let installed = path.as_ref().is_some_and(|p| p.is_file());
            let verified = installed && path.as_ref().is_some_and(|p| is_model_verified(p, spec.sha256));
            let phase = if let Some(active) = mgr.active.get(spec.id) {
                if active.verifying.load(Ordering::Acquire) {
                    ModelDownloadPhase::Verifying
                } else {
                    ModelDownloadPhase::Downloading { downloaded: active.downloaded.load(Ordering::Relaxed), total: active.total }
                }
            } else if let Some(err) = mgr.errors.get(spec.id) {
                ModelDownloadPhase::Failed(err.clone())
            } else {
                ModelDownloadPhase::Idle
            };
            ModelStatus { spec, installed, verified, phase }
        })
        .collect()
}

pub fn statuses_json(preferred: Option<&str>) -> Value {
    let cli = find_whisper_cli();
    let active = resolve_verified_model(preferred);
    let models: Vec<Value> = list_statuses()
        .into_iter()
        .map(|st| {
            let (state, downloaded, total, error) = match st.phase {
                ModelDownloadPhase::Idle => ("idle", 0u64, st.spec.size_bytes, None),
                ModelDownloadPhase::Downloading { downloaded, total } => ("downloading", downloaded, total, None),
                ModelDownloadPhase::Verifying => ("verifying", st.spec.size_bytes, st.spec.size_bytes, None),
                ModelDownloadPhase::Failed(e) => ("failed", 0u64, st.spec.size_bytes, Some(e)),
            };
            json!({
                "id": st.spec.id,
                "filename": st.spec.filename,
                "sizeBytes": st.spec.size_bytes,
                "sizeLabel": st.spec.size_label,
                "koreanRecommended": st.spec.korean_recommended,
                "installed": st.installed,
                "verified": st.verified,
                "state": state,
                "downloadedBytes": downloaded,
                "totalBytes": total,
                "error": error,
            })
        })
        .collect();
    json!({
        "whisperCliInstalled": cli.is_some(),
        "whisperCliPath": cli.map(|p| p.to_string_lossy().into_owned()),
        "activeModelId": active.map(|(id, _)| id),
        "models": models,
    })
}

/// Resolves a redirect `Location` against `current_url`, permitting only `https://` destinations.
pub fn resolve_https_redirect(current_url: &str, location: &str) -> Result<String, String> {
    let loc = location.trim();
    if loc.is_empty() {
        return Err("empty redirect location".into());
    }
    if loc.starts_with("https://") {
        return Ok(loc.to_string());
    }
    if loc.starts_with("http://") || loc.contains("://") {
        return Err("non-HTTPS redirect refused".into());
    }
    // Relative path redirect on the same HTTPS origin.
    let rest = current_url.strip_prefix("https://").ok_or_else(|| "current URL is not HTTPS".to_string())?;
    let host_end = rest.find(['/', '?']).unwrap_or(rest.len());
    let origin = &rest[..host_end];
    if origin.is_empty() {
        return Err("missing origin for relative redirect".into());
    }
    if loc.starts_with('/') { Ok(format!("https://{origin}{loc}")) } else { Ok(format!("https://{origin}/{loc}")) }
}

/// Core downloader (testable with [`mighty_platform::fake::FakeUpdateTransport`]).
/// Hashes `.part` once on a blocking thread, renames `.part` to `.bin` only on SHA-256 match, and writes `<model>.verified`.
pub async fn download_to_dir(
    transport: Arc<dyn UpdateTransport>,
    dir: &Path,
    spec: &'static WhisperModelSpec,
    cancel: Arc<AtomicBool>,
    on_progress: Arc<dyn Fn(u64) + Send + Sync>,
    on_verifying: impl Fn() + Send + Sync,
) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("could not create models folder: {e}"))?;
    let part_path = partial_path_in(dir, spec);
    let final_path = model_path_in(dir, spec);
    let sidecar_path = sidecar_path_in(dir, spec);
    let _ = std::fs::remove_file(&part_path);
    let _ = std::fs::remove_file(&sidecar_path);

    let max_bytes = spec.size_bytes.saturating_add(16 * 1024 * 1024);
    let mut url = model_download_url(spec);
    let mut ok = false;

    for _hop in 0..=MAX_REDIRECT_HOPS {
        if cancel.load(Ordering::Acquire) {
            let _ = std::fs::remove_file(&part_path);
            return Err("cancelled".into());
        }
        let downloaded = transport
            .download(DownloadRequest {
                url: url.clone(),
                destination: part_path.clone(),
                limit: max_bytes,
                timeout: DOWNLOAD_TIMEOUT,
                progress: on_progress.clone(),
                cancel: cancel.clone(),
            })
            .await
            .map_err(|e| {
                let _ = std::fs::remove_file(&part_path);
                if cancel.load(Ordering::Acquire) { "cancelled".into() } else { e.to_string() }
            })?;

        if (200..300).contains(&downloaded.status) {
            ok = true;
            break;
        }
        if matches!(downloaded.status, 301 | 302 | 303 | 307 | 308) {
            let _ = std::fs::remove_file(&part_path);
            let loc = downloaded.location.ok_or_else(|| "redirect missing Location header".to_string())?;
            url = resolve_https_redirect(&url, &loc)?;
            continue;
        }
        let _ = std::fs::remove_file(&part_path);
        return Err(format!("download failed (HTTP {})", downloaded.status));
    }

    if !ok {
        let _ = std::fs::remove_file(&part_path);
        return Err("too many redirects".into());
    }
    if cancel.load(Ordering::Acquire) {
        let _ = std::fs::remove_file(&part_path);
        return Err("cancelled".into());
    }

    on_verifying();
    let hash_path = part_path.clone();
    let expected = spec.sha256;
    let verified = tokio::task::spawn_blocking(move || sha256_file(&hash_path).map(|actual| actual.eq_ignore_ascii_case(expected)))
        .await
        .map_err(|e| {
            let _ = std::fs::remove_file(&part_path);
            format!("checksum task failed: {e}")
        })?
        .map_err(|e| {
            let _ = std::fs::remove_file(&part_path);
            format!("checksum read failed: {e}")
        })?;

    if !verified {
        let _ = std::fs::remove_file(&part_path);
        return Err("SHA-256 checksum mismatch".into());
    }

    if final_path.exists() {
        let _ = std::fs::remove_file(&final_path);
    }
    std::fs::rename(&part_path, &final_path).map_err(|e| {
        let _ = std::fs::remove_file(&part_path);
        format!("could not finalize model file: {e}")
    })?;
    write_sidecar(&final_path, spec.sha256)?;
    Ok(final_path)
}

/// Verifies an existing model file in `dir` off-thread and writes its `.verified` sidecar when its SHA-256 matches `spec.sha256`.
pub async fn verify_existing_in_dir(dir: &Path, spec: &'static WhisperModelSpec) -> Result<PathBuf, String> {
    let model_path = model_path_in(dir, spec);
    if !model_path.is_file() {
        return Err("model file not found".into());
    }
    let sidecar_path = sidecar_path_for(&model_path);
    let _ = std::fs::remove_file(&sidecar_path);
    let hash_path = model_path.clone();
    let expected = spec.sha256;
    let verified = tokio::task::spawn_blocking(move || sha256_file(&hash_path).map(|actual| actual.eq_ignore_ascii_case(expected)))
        .await
        .map_err(|e| format!("checksum task failed: {e}"))?
        .map_err(|e| format!("checksum read failed: {e}"))?;
    if !verified {
        return Err("SHA-256 checksum mismatch".into());
    }
    write_sidecar(&model_path, spec.sha256)?;
    Ok(model_path)
}

/// Removes a model's `.bin`, `.part`, `.verified`, and `.verified.tmp` files inside `dir`.
pub fn remove_model_in(dir: &Path, spec: &WhisperModelSpec) -> Result<(), String> {
    let final_path = model_path_in(dir, spec);
    let part_path = partial_path_in(dir, spec);
    let sidecar_path = sidecar_path_in(dir, spec);
    let sidecar_tmp = sidecar_tmp_path_for(&final_path);
    let _ = std::fs::remove_file(&part_path);
    let _ = std::fs::remove_file(&sidecar_path);
    let _ = std::fs::remove_file(&sidecar_tmp);
    if final_path.exists() {
        std::fs::remove_file(&final_path).map_err(|e| format!("could not delete model: {e}"))?;
    }
    Ok(())
}

/// Starts downloading `model_id` in the background; refreshes the Settings surface as progress arrives.
pub fn start_download(host: &Arc<Host>, model_id: &str) -> Result<(), String> {
    if !host.may_change_machine() {
        return Err("downloads are disabled in read-only mode".into());
    }
    let spec = spec_by_id(model_id).ok_or_else(|| format!("unknown model: {model_id}"))?;
    let dir = models_dir().ok_or_else(|| "home folder is unavailable".to_string())?;
    let transport = host
        .app
        .try_state::<Arc<dyn UpdateTransport>>()
        .map(|s| s.inner().clone())
        .ok_or_else(|| "download transport is unavailable".to_string())?;

    let cancel = Arc::new(AtomicBool::new(false));
    let downloaded = Arc::new(AtomicU64::new(0));
    let verifying = Arc::new(AtomicBool::new(false));
    {
        let mut mgr = lock(&MANAGER);
        if mgr.active.contains_key(spec.id) {
            return Ok(());
        }
        mgr.errors.remove(spec.id);
        mgr.active.insert(
            spec.id.to_string(),
            ActiveDownload { cancel: cancel.clone(), downloaded: downloaded.clone(), total: spec.size_bytes, verifying: verifying.clone() },
        );
    }
    crate::native::render(host, crate::settings::SURFACE);

    let host_bg = host.clone();
    let last_render = Arc::new(Mutex::new(Instant::now()));
    let progress_host = host.clone();
    let progress_counter = downloaded.clone();
    let progress_render = last_render.clone();
    let on_progress: Arc<dyn Fn(u64) + Send + Sync> = Arc::new(move |bytes| {
        progress_counter.store(bytes, Ordering::Relaxed);
        let mut guard = lock(&progress_render);
        if guard.elapsed() >= Duration::from_millis(250) {
            *guard = Instant::now();
            drop(guard);
            crate::native::render(&progress_host, crate::settings::SURFACE);
        }
    });

    let verify_host = host.clone();
    let verify_flag = verifying.clone();
    let on_verifying = move || {
        verify_flag.store(true, Ordering::Release);
        crate::native::render(&verify_host, crate::settings::SURFACE);
    };

    tauri::async_runtime::spawn(async move {
        let result = download_to_dir(transport, &dir, spec, cancel, on_progress, on_verifying).await;
        {
            let mut mgr = lock(&MANAGER);
            mgr.active.remove(spec.id);
            match result {
                Ok(_) => {
                    mgr.errors.remove(spec.id);
                }
                Err(err) if err == "cancelled" => {
                    mgr.errors.remove(spec.id);
                }
                Err(err) => {
                    mgr.errors.insert(spec.id.to_string(), err);
                }
            }
        }
        crate::native::render(&host_bg, crate::settings::SURFACE);
    });
    Ok(())
}

/// Starts verifying an already-present unverified model file (e.g. copied in by the user) on a background task.
pub fn start_verify(host: &Arc<Host>, model_id: &str) -> Result<(), String> {
    if !host.may_change_machine() {
        return Err("verification is disabled in read-only mode".into());
    }
    let spec = spec_by_id(model_id).ok_or_else(|| format!("unknown model: {model_id}"))?;
    let dir = models_dir().ok_or_else(|| "home folder is unavailable".to_string())?;
    let cancel = Arc::new(AtomicBool::new(false));
    let downloaded = Arc::new(AtomicU64::new(spec.size_bytes));
    let verifying = Arc::new(AtomicBool::new(true));
    {
        let mut mgr = lock(&MANAGER);
        if mgr.active.contains_key(spec.id) {
            return Ok(());
        }
        mgr.errors.remove(spec.id);
        mgr.active.insert(spec.id.to_string(), ActiveDownload { cancel, downloaded, total: spec.size_bytes, verifying });
    }
    crate::native::render(host, crate::settings::SURFACE);

    let host_bg = host.clone();
    tauri::async_runtime::spawn(async move {
        let result = verify_existing_in_dir(&dir, spec).await;
        {
            let mut mgr = lock(&MANAGER);
            mgr.active.remove(spec.id);
            match result {
                Ok(_) => {
                    mgr.errors.remove(spec.id);
                }
                Err(err) => {
                    mgr.errors.insert(spec.id.to_string(), err);
                }
            }
        }
        crate::native::render(&host_bg, crate::settings::SURFACE);
    });
    Ok(())
}

/// Cancels an in-flight model download.
pub fn cancel_download(host: &Arc<Host>, model_id: &str) {
    let mut mgr = lock(&MANAGER);
    if let Some(active) = mgr.active.get(model_id) {
        active.cancel.store(true, Ordering::Release);
    }
    mgr.errors.remove(model_id);
    drop(mgr);
    crate::native::render(host, crate::settings::SURFACE);
}

/// Deletes an installed managed model and its verification sidecar (and cancels any active download for it).
pub fn remove_model(host: &Arc<Host>, model_id: &str) -> Result<(), String> {
    if !host.may_change_machine() {
        return Err("removing models is disabled in read-only mode".into());
    }
    let spec = spec_by_id(model_id).ok_or_else(|| format!("unknown model: {model_id}"))?;
    cancel_download(host, model_id);
    if let Some(dir) = models_dir() {
        remove_model_in(&dir, spec)?;
    }
    // Clear selected model preference if it pointed at the deleted model.
    let clear = host.view().snapshot.voice_whisper_model.as_deref() == Some(model_id);
    if clear {
        let _ = host.view().update(|state| state.voice_whisper_model = None);
    }
    crate::native::render(host, crate::settings::SURFACE);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mighty_platform::fake::{FakeRoute, FakeUpdateTransport};

    fn test_spec(bytes: &[u8]) -> &'static WhisperModelSpec {
        let mut hasher = Sha256::new();
        hasher.update(bytes);
        let digest = hasher.finalize();
        let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
        Box::leak(Box::new(WhisperModelSpec {
            id: "test-model",
            filename: "ggml-test.bin",
            size_bytes: bytes.len() as u64,
            size_label: "1 KB",
            sha256: Box::leak(hex.into_boxed_str()),
            korean_recommended: true,
        }))
    }

    #[test]
    fn model_catalog_uses_fixed_huggingface_https_urls_and_pinned_hashes() {
        assert_eq!(WHISPER_MODELS.len(), 3);
        for spec in WHISPER_MODELS {
            let url = model_download_url(spec);
            assert!(url.starts_with("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-"));
            assert!(url.ends_with(".bin"));
            assert_eq!(spec.sha256.len(), 64, "{}", spec.id);
            assert!(spec.sha256.bytes().all(|b| b.is_ascii_hexdigit()));
        }
    }

    #[test]
    fn redirect_resolver_allows_https_and_refuses_http() {
        assert_eq!(
            resolve_https_redirect(
                "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.bin",
                "https://cdn-lfs.hf.co/blobs/abc"
            )
            .unwrap(),
            "https://cdn-lfs.hf.co/blobs/abc"
        );
        assert_eq!(resolve_https_redirect("https://huggingface.co/a/b", "/c/d").unwrap(), "https://huggingface.co/c/d");
        assert!(resolve_https_redirect("https://huggingface.co/a", "http://evil.test/x").is_err());
    }

    #[test]
    fn sidecar_matches_stamp_is_pure_and_rejects_wrong_sha_len_or_mtime() {
        let stamp = FileStamp { len: 487_601_967, mtime_ns: 1_700_000_000_000_000_000 };
        let good = VerifiedSidecar {
            sha256: "1BE3A9B2063867B937E64E2EC7483364A79917E157FA98C5D94B5C1FFFEA987B".into(),
            len: stamp.len,
            mtime_ns: stamp.mtime_ns,
        };
        assert!(sidecar_matches_stamp("1be3a9b2063867b937e64e2ec7483364a79917e157fa98c5d94b5c1fffea987b", stamp, &good));

        // Wrong SHA-256 -> false
        assert!(!sidecar_matches_stamp("0000000000000000000000000000000000000000000000000000000000000000", stamp, &good));

        // Wrong len -> false
        let bad_len = VerifiedSidecar { len: stamp.len + 1, ..good.clone() };
        assert!(!sidecar_matches_stamp(&good.sha256, stamp, &bad_len));

        // Wrong mtime_ns -> false
        let bad_mtime = VerifiedSidecar { mtime_ns: stamp.mtime_ns + 1, ..good.clone() };
        assert!(!sidecar_matches_stamp(&good.sha256, stamp, &bad_mtime));
    }

    #[test]
    fn model_without_sidecar_or_with_mismatched_sidecar_is_not_verified() {
        let payload = b"manually-copied-model-bytes";
        let spec = test_spec(payload);
        let dir = std::env::temp_dir().join(format!("mighty-whisper-nosidecar-{}", mighty_core::wire::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let model_path = model_path_in(&dir, spec);
        std::fs::write(&model_path, payload).unwrap();

        // No sidecar -> false (never hashes inline).
        assert!(!sidecar_path_for(&model_path).exists());
        assert!(!is_model_verified(&model_path, spec.sha256));

        // Write a sidecar with wrong hash -> false.
        write_sidecar(&model_path, "deadbeef").unwrap();
        assert!(!is_model_verified(&model_path, spec.sha256));

        // Write a matching sidecar -> true, then changing file length invalidates it.
        write_sidecar(&model_path, spec.sha256).unwrap();
        assert!(is_model_verified(&model_path, spec.sha256));
        std::fs::write(&model_path, b"modified-different-length").unwrap();
        assert!(!is_model_verified(&model_path, spec.sha256));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn download_writes_verified_sidecar_and_remove_deletes_both() {
        let payload = b"official-whisper-ggml-test-payload";
        let spec = test_spec(payload);
        let dir = std::env::temp_dir().join(format!("mighty-whisper-ok-{}", mighty_core::wire::new_id()));
        let transport = Arc::new(FakeUpdateTransport::default());
        let initial = model_download_url(spec);
        let cdn = "https://cdn-lfs.hf.co/objects/ggml-test.bin";
        transport.route(&initial, FakeRoute::redirect(302, cdn));
        transport.route(cdn, FakeRoute::ok(payload.to_vec()));

        let cancel = Arc::new(AtomicBool::new(false));
        let seen_bytes = Arc::new(AtomicU64::new(0));
        let seen_clone = seen_bytes.clone();
        let path =
            download_to_dir(transport, &dir, spec, cancel, Arc::new(move |n| seen_clone.store(n, Ordering::Relaxed)), || {}).await.unwrap();

        assert_eq!(path, model_path_in(&dir, spec));
        assert!(path.is_file());
        assert!(!partial_path_in(&dir, spec).exists(), ".part file must be renamed away");
        let sidecar_path = sidecar_path_for(&path);
        assert!(sidecar_path.is_file(), ".verified sidecar must exist after verified download");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&sidecar_path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "sidecar permissions should be 0600");
        }
        assert!(is_model_verified(&path, spec.sha256));
        assert_eq!(seen_bytes.load(Ordering::Relaxed), payload.len() as u64);

        remove_model_in(&dir, spec).unwrap();
        assert!(!path.exists(), "remove_model_in must delete model file");
        assert!(!sidecar_path.exists(), "remove_model_in must delete sidecar file");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn download_rejects_checksum_mismatch_and_leaves_no_sidecar() {
        let expected_payload = b"expected-good-bytes";
        let spec = test_spec(expected_payload);
        let dir = std::env::temp_dir().join(format!("mighty-whisper-bad-{}", mighty_core::wire::new_id()));
        let transport = Arc::new(FakeUpdateTransport::default());
        transport.route(&model_download_url(spec), FakeRoute::ok(b"tampered-corrupt-bytes".to_vec()));

        let err = download_to_dir(transport, &dir, spec, Arc::new(AtomicBool::new(false)), Arc::new(|_| {}), || {}).await.unwrap_err();
        assert!(err.contains("SHA-256"), "{err}");
        assert!(!model_path_in(&dir, spec).exists(), "corrupt file must never become .bin");
        assert!(!partial_path_in(&dir, spec).exists(), ".part file must be deleted on mismatch");
        assert!(!sidecar_path_in(&dir, spec).exists(), "failed download must leave no sidecar");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn download_respects_cancel_and_leaves_no_sidecar() {
        let payload = b"some-model-bytes";
        let spec = test_spec(payload);
        let dir = std::env::temp_dir().join(format!("mighty-whisper-cancel-{}", mighty_core::wire::new_id()));
        let transport = Arc::new(FakeUpdateTransport::default());
        transport.route(&model_download_url(spec), FakeRoute::ok(payload.to_vec()));

        let cancel = Arc::new(AtomicBool::new(true));
        let err = download_to_dir(transport, &dir, spec, cancel, Arc::new(|_| {}), || {}).await.unwrap_err();
        assert_eq!(err, "cancelled");
        assert!(!model_path_in(&dir, spec).exists());
        assert!(!partial_path_in(&dir, spec).exists());
        assert!(!sidecar_path_in(&dir, spec).exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn background_verify_existing_writes_sidecar_only_on_hash_match() {
        let payload = b"user-copied-valid-whisper-model";
        let spec = test_spec(payload);
        let dir = std::env::temp_dir().join(format!("mighty-whisper-verify-{}", mighty_core::wire::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = model_path_in(&dir, spec);

        std::fs::write(&path, b"wrong-bytes").unwrap();
        let err = verify_existing_in_dir(&dir, spec).await.unwrap_err();
        assert!(err.contains("SHA-256"), "{err}");
        assert!(!sidecar_path_for(&path).exists());
        assert!(!is_model_verified(&path, spec.sha256));

        std::fs::write(&path, payload).unwrap();
        verify_existing_in_dir(&dir, spec).await.unwrap();
        assert!(sidecar_path_for(&path).exists());
        assert!(is_model_verified(&path, spec.sha256));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
