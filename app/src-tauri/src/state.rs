use crate::recorder::Recording;
use rusqlite::Connection;
pub use crate::settings::Settings;
use std::path::PathBuf;
use std::sync::Mutex;
use tokio::sync::mpsc::UnboundedSender;

pub struct ActiveRecording {
    pub meeting_id: String,
    pub recording: Recording,
}

pub struct AppState {
    pub db: Mutex<Connection>,
    pub settings: Mutex<Settings>,
    pub recording: Mutex<Option<ActiveRecording>>,
    pub queue: UnboundedSender<String>,
    /// Last time (unix ms) the recorder heard sound on either channel.
    pub last_voice_ms: std::sync::atomic::AtomicI64,
    pub data_dir: PathBuf,
}
