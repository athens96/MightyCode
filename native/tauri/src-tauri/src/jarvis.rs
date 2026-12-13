//! MC-363: the dashboard's read-only local measurements and the main window's native full-screen state.
//! Only the trusted main page reaches this registry. No paths, device identifiers or window labels come from the page.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tauri::Manager;

use crate::host::{Registry, WINDOW, lock};
use crate::platform;

fn system() -> Value {
    // A rapid re-mount or duplicate request should not measure a near-zero CPU interval. Keep only the last response in memory.
    static CACHE: Mutex<Option<(Instant, Value)>> = Mutex::new(None);
    let mut cache = lock(&CACHE);
    if let Some((at, response)) = cache.as_ref()
        && at.elapsed() < Duration::from_secs(1)
    {
        return response.clone();
    }
    let response = json!(platform::system_usage());
    *cache = Some((Instant::now(), response.clone()));
    response
}

fn fullscreen(
    args: &Value,
    read: impl FnOnce() -> tauri::Result<bool>,
    set: impl FnOnce(bool) -> tauri::Result<()>,
) -> Result<Value, String> {
    // On macOS the transition is animated. A successful set acknowledges the desired state. A query reads the actual window.
    let enabled = match args.get("enabled") {
        None => read().map_err(|error| error.to_string())?,
        Some(Value::Bool(enabled)) => {
            set(*enabled).map_err(|error| error.to_string())?;
            *enabled
        }
        Some(_) => return Err("Expected a boolean for enabled".into()),
    };
    Ok(json!({ "supported": true, "enabled": enabled }))
}

pub fn register(methods: &mut Registry) {
    methods.add("jarvisSystem", |_, _| async { tauri::async_runtime::spawn_blocking(system).await.map_err(|error| error.to_string()) });
    // A media reading belongs to this question alone. No cache, periodic sample or telemetry.
    methods.add("jarvisNowPlaying", |_, _| async {
        let snapshot = tauri::async_runtime::spawn_blocking(platform::now_playing).await.unwrap_or_default();
        Ok(json!(snapshot))
    });
    methods.add("jarvisFullscreen", |host, args| async move {
        let window = host.app.get_webview_window(WINDOW);
        if let Some(window) = window.filter(|_| platform::profile().os == mighty_platform::Os::Macos) {
            fullscreen(&args, || window.is_fullscreen(), |enabled| window.set_fullscreen(enabled))
        } else {
            Ok(json!({ "supported": false, "enabled": false }))
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dashboard_calls_are_registered() {
        let methods = crate::methods::registry().names();
        assert!(methods.contains("jarvisSystem") && methods.contains("jarvisFullscreen") && methods.contains("jarvisNowPlaying"));
    }

    #[test]
    fn unsupported_media_reports_no_playback_state() {
        assert_eq!(
            json!(platform::NowPlaying::default()),
            json!({
                "supported": false, "playing": null, "title": null, "artist": null,
                "appName": null, "elapsedSeconds": null, "durationSeconds": null
            })
        );
    }

    #[test]
    fn unavailable_readings_are_null_not_zero() {
        assert_eq!(
            json!(platform::SystemUsage::default()),
            json!({
                "cpuPercent": null, "memoryUsedBytes": null, "memoryTotalBytes": null,
                "diskFreeBytes": null, "diskTotalBytes": null, "uptimeSeconds": null,
                "batteryPercent": null, "charging": null
            })
        );
    }

    #[test]
    fn querying_never_changes_fullscreen_and_setting_acknowledges_the_request() {
        let response = |enabled: bool| json!({ "supported": true, "enabled": enabled });
        let query = fullscreen(&json!({}), || Ok(true), |_| panic!("must not set")).unwrap();
        assert_eq!(query, response(true));
        for enabled in [true, false] {
            let mut request = None;
            let answer = fullscreen(
                &json!({"enabled":enabled}),
                || panic!("asynchronous transition"),
                |value| {
                    request = Some(value);
                    Ok(())
                },
            )
            .unwrap();
            assert_eq!(answer, response(enabled));
            assert_eq!(request, Some(enabled));
        }
        assert!(fullscreen(&json!({"enabled":"false"}), || panic!(), |_| panic!()).is_err());
        let failed = fullscreen(&json!({"enabled":true}), || panic!(), |_| Err(std::io::Error::other("closed").into()));
        assert!(failed.is_err());
    }
}
