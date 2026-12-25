//! Bridge between Rust and the Android Kotlin plugin (`RecorderPlugin`) plus
//! Android-ready TLS client configuration (rustls + Mozilla root certificates).

use anyhow::{Context, Result, anyhow};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
use tauri::{AppHandle, Manager, Runtime};

struct AndroidPlugin<R: Runtime>(PluginHandle<R>);

#[derive(Deserialize, Default)]
struct Empty {}

#[derive(Serialize)]
struct SaveArgs<'a> {
    name: &'a str,
    contents: &'a str,
}

#[derive(Deserialize)]
struct SaveResp {
    path: String,
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("katip-android")
        .setup(|app, api| {
            let handle = api.register_android_plugin("com.numan.notes", "RecorderPlugin")?;
            app.manage(AndroidPlugin(handle));
            Ok(())
        })
        .build()
}

/// Requests microphone permission (if needed) and starts the foreground recording service.
pub fn start_foreground(app: &AppHandle) -> Result<()> {
    let plugin = app
        .try_state::<AndroidPlugin<tauri::Wry>>()
        .context("Android kayıt eklentisi başlatılamadı")?;
    plugin
        .0
        .run_mobile_plugin::<Empty>("startForeground", ())
        .map_err(|e| anyhow!("{e}"))?;
    Ok(())
}

/// Stops the foreground recording service and dismisses its notification.
pub fn stop_foreground(app: &AppHandle) -> Result<()> {
    let plugin = app
        .try_state::<AndroidPlugin<tauri::Wry>>()
        .context("Android kayıt eklentisi başlatılamadı")?;
    plugin
        .0
        .run_mobile_plugin::<Empty>("stopForeground", ())
        .map_err(|e| anyhow!("{e}"))?;
    Ok(())
}

/// Writes an exported file into the public Downloads directory via Android MediaStore.
pub fn save_to_downloads(app: &AppHandle, name: &str, contents: &str) -> Result<String> {
    let plugin = app
        .try_state::<AndroidPlugin<tauri::Wry>>()
        .context("Android kayıt eklentisi başlatılamadı")?;
    let resp = plugin
        .0
        .run_mobile_plugin::<SaveResp>("saveToDownloads", SaveArgs { name, contents })
        .map_err(|e| anyhow!("{e}"))?;
    Ok(resp.path)
}

/// Ends the process without running C++ exit handlers. After the activity is destroyed (swiped
/// from recents) tao calls `exit()`, which crashes in WebView threads that are still running.
pub fn exit_now() -> ! {
    unsafe extern "C" {
        fn _exit(code: i32) -> !;
    }
    unsafe { _exit(0) }
}

/// HTTPS client using rustls (ring) + bundled webpki root CAs, avoiding OpenSSL
/// cross-compilation and Android platform-verifier JNI requirements.
pub fn http_client() -> reqwest::Client {
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let mut tls = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("rustls protocol versions")
        .with_root_certificates(roots)
        .with_no_client_auth();
    tls.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    reqwest::Client::builder()
        .tls_backend_preconfigured(tls)
        .build()
        .expect("android http client")
}
