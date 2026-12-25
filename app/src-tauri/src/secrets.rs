//! API keys in the OS credential store (Windows Credential Manager, macOS Keychain,
//! Android Keystore), never in plain files or the webview.

const SERVICE: &str = "Katip";
/// "session": the Katip account token, when signed in to a server.
pub const PROVIDERS: [&str; 3] = ["deepgram", "anthropic", "session"];

#[cfg(target_os = "android")]
fn android_entry(provider: &str) -> anyhow::Result<keyring_core::Entry> {
    use keyring_core::api::CredentialStoreApi;
    use std::sync::{Arc, OnceLock};

    static STORE: OnceLock<Arc<android_native_keyring_store::Store>> = OnceLock::new();
    let store = match STORE.get() {
        Some(s) => s.clone(),
        None => {
            let s = android_native_keyring_store::Store::new()?;
            let _ = STORE.set(s.clone());
            s
        }
    };
    Ok(store.build(SERVICE, provider, None)?)
}

pub fn get(provider: &str) -> Option<String> {
    #[cfg(target_os = "android")]
    {
        android_entry(provider)
            .ok()?
            .get_password()
            .ok()
            .filter(|k| !k.trim().is_empty())
    }
    #[cfg(not(target_os = "android"))]
    {
        keyring::Entry::new(SERVICE, provider)
            .ok()?
            .get_password()
            .ok()
            .filter(|k| !k.trim().is_empty())
    }
}

pub fn set(provider: &str, key: &str) -> anyhow::Result<()> {
    anyhow::ensure!(
        PROVIDERS.contains(&provider),
        "bilinmeyen sağlayıcı {provider}"
    );
    #[cfg(target_os = "android")]
    {
        let entry = android_entry(provider)?;
        if key.trim().is_empty() {
            let _ = entry.delete_credential();
        } else {
            entry.set_password(key.trim())?;
        }
        Ok(())
    }
    #[cfg(not(target_os = "android"))]
    {
        let entry = keyring::Entry::new(SERVICE, provider)?;
        if key.trim().is_empty() {
            let _ = entry.delete_credential();
        } else {
            entry.set_password(key.trim())?;
        }
        Ok(())
    }
}
