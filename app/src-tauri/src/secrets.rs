//! API keys in Windows Credential Manager, never in files or the webview.

const SERVICE: &str = "Katip";
/// "session": the Katip account token, when signed in to a server.
pub const PROVIDERS: [&str; 3] = ["deepgram", "anthropic", "session"];

pub fn get(provider: &str) -> Option<String> {
    keyring::Entry::new(SERVICE, provider)
        .ok()?
        .get_password()
        .ok()
        .filter(|k| !k.trim().is_empty())
}

pub fn set(provider: &str, key: &str) -> anyhow::Result<()> {
    anyhow::ensure!(
        PROVIDERS.contains(&provider),
        "bilinmeyen sağlayıcı {provider}"
    );
    let entry = keyring::Entry::new(SERVICE, provider)?;
    if key.trim().is_empty() {
        let _ = entry.delete_credential();
    } else {
        entry.set_password(key.trim())?;
    }
    Ok(())
}
