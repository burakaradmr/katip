//! User settings, shared by the desktop app and the server.

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    /// Transcription language (BCP-47) or "auto".
    pub language: String,
    /// Language the notes are written in, or "auto" (= transcript language).
    pub summary_language: String,
    /// "api" (Anthropic API key) or "subscription" (Claude Code CLI).
    pub llm_mode: String,
    pub mic_id: Option<String>,
    pub system_audio: bool,
    /// Offer to record when a meeting app starts using the mic; hint when a meeting seems over.
    pub detect_meetings: bool,
    /// Obsidian vault folder for "Beyne ekle"; None = not connected.
    pub brain_vault: Option<String>,
    /// Folder inside the vault for meeting notes.
    pub brain_folder: String,
    /// Add every finished meeting to the vault automatically.
    pub brain_auto: bool,
    /// Katip server URL when signed in (desktop): recordings are uploaded there, not processed here.
    pub server: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: "tr".into(),
            summary_language: "tr".into(),
            llm_mode: "api".into(),
            mic_id: None,
            system_audio: true,
            detect_meetings: true,
            brain_vault: None,
            brain_folder: "notes/toplantilar".into(),
            brain_auto: false,
            server: None,
        }
    }
}

impl Settings {
    pub fn load(path: &std::path::Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &std::path::Path) -> std::io::Result<()> {
        std::fs::write(path, serde_json::to_string_pretty(self)?)
    }
}
