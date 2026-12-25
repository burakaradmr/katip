//! Meeting detection: offer to record when a meeting app opens the mic, and hint when a meeting seems over.
//! Uses WASAPI audio sessions on capture devices: an active session = a process recording from
//! a microphone right now. (The CapabilityAccessManager registry was tried first; on this Windows
//! build it was not updated for current mic use, so it is not reliable.)

#[cfg(desktop)]
use crate::state::AppState;
#[cfg(desktop)]
use std::time::Duration;
#[cfg(desktop)]
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

/// (substring of the exe or package name, label shown to the user)
const MEETING_APPS: &[(&str, &str)] = &[
    ("zoom", "Zoom"),
    ("teams", "Teams"),
    ("webex", "Webex"),
    ("slack", "Slack"),
    ("voovmeeting", "VooV"),
    ("whatsapp", "WhatsApp"),
    ("discord", "Discord"),
    ("skype", "Skype"),
    ("chrome", "Chrome"),
    ("msedge", "Edge"),
    ("firefox", "Firefox"),
    ("brave", "Brave"),
    ("arc.exe", "Arc"),
    ("opera", "Opera"),
];
const SILENCE_AFTER_APP_LEFT_MS: i64 = 30_000;
const SILENCE_FAILSAFE_MS: i64 = 10 * 60_000;

pub fn label(name: &str) -> Option<&'static str> {
    let n = name.to_lowercase();
    if n.contains("webview") {
        return None; // embedded browsers inside other apps (Tauri, Electron), not a meeting
    }
    MEETING_APPS.iter().find(|(k, _)| n.contains(k)).map(|(_, l)| *l)
}

/// Meeting apps among the given process names, deduplicated, in a stable order.
pub fn active_meeting_apps(names: &[String]) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = names.iter().filter_map(|n| label(n)).collect();
    out.sort();
    out.dedup();
    out
}

/// Exe (or package) name from a session identifier such as
/// `{0.0.1.00000000}.{guid}|\Device\HarddiskVolume3\Program Files\Zoom\bin\Zoom.exe%b{guid}`.
pub fn exe_from_session_id(id: &str) -> String {
    let after_pipe = id.split('|').nth(1).unwrap_or(id);
    let path = after_pipe.split('%').next().unwrap_or(after_pipe);
    path.rsplit('\\').next().unwrap_or(path).to_string()
}

/// Meeting detection reads WASAPI sessions; elsewhere it stays off.
#[cfg(not(windows))]
pub fn mic_users() -> Vec<String> {
    vec![]
}

/// Names of processes (other than this app) with an active session on any capture device.
#[cfg(windows)]
pub fn mic_users() -> Vec<String> {
    let _ = wasapi::initialize_mta();
    let mut out = vec![];
    let me = std::process::id();
    let Ok(en) = wasapi::DeviceEnumerator::new() else { return out };
    let Ok(devices) = en.get_device_collection(wasapi::Direction::Capture) else { return out };
    for dev in &devices {
        let Ok(dev) = dev else { continue };
        let Ok(manager) = dev.get_iaudiosessionmanager() else { continue };
        let Ok(sessions) = manager.get_audiosessionenumerator() else { continue };
        for control in &sessions {
            let Ok(c) = control else { continue };
            if c.get_state().ok() != Some(wasapi::SessionState::Active) || c.get_process_id().ok() == Some(me) {
                continue;
            }
            if let Ok(id) = c.get_session_identifier() {
                out.push(exe_from_session_id(&id));
            }
        }
    }
    out
}

#[derive(Debug, PartialEq)]
pub enum Action {
    None,
    Prompt(String),
    ClosePrompt,
    MaybeEnded,
}

/// Decides what to show, one tick at a time.
#[derive(Default)]
pub struct Watch {
    prev_apps: bool,
    app_seen_while_recording: bool,
    warned: bool,
}

impl Watch {
    pub fn step(&mut self, recording: bool, apps: &[&str], silence_ms: i64) -> Action {
        let has_apps = !apps.is_empty();
        let rising = has_apps && !self.prev_apps;
        self.prev_apps = has_apps;
        if !recording {
            self.app_seen_while_recording = false;
            self.warned = false;
            return if rising {
                Action::Prompt(apps.join(", "))
            } else if !has_apps {
                Action::ClosePrompt
            } else {
                Action::None
            };
        }
        self.app_seen_while_recording |= has_apps;
        let left = self.app_seen_while_recording && !has_apps && silence_ms >= SILENCE_AFTER_APP_LEFT_MS;
        if !self.warned && (left || silence_ms >= SILENCE_FAILSAFE_MS) {
            self.warned = true;
            return Action::MaybeEnded;
        }
        if silence_ms < 5_000 {
            self.warned = false; // talking again: a later silence may warn again
        }
        Action::None
    }
}

#[cfg(desktop)]
pub fn spawn(app: AppHandle) {
    std::thread::Builder::new()
        .name("meeting-detect".into())
        .spawn(move || {
            let mut watch = Watch::default();
            loop {
                std::thread::sleep(Duration::from_secs(3));
                let state = app.state::<AppState>();
                if !state.settings.lock().unwrap().detect_meetings {
                    continue;
                }
                let recording = state.recording.lock().unwrap().is_some();
                let apps = active_meeting_apps(&mic_users());
                let silence = crate::db::now_ms() - state.last_voice_ms.load(std::sync::atomic::Ordering::Relaxed);
                match watch.step(recording, &apps, silence) {
                    Action::Prompt(label) => show_prompt(&app, &label),
                    Action::ClosePrompt => close_prompt(&app),
                    Action::MaybeEnded => {
                        let _ = app.emit("recording:maybe-ended", ());
                    }
                    Action::None => {}
                }
            }
        })
        .expect("spawn detector");
}

#[cfg(desktop)]
pub fn close_prompt(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("prompt") {
        let _ = w.close();
    }
}

#[cfg(desktop)]
fn show_prompt(app: &AppHandle, label: &str) {
    if app.get_webview_window("prompt").is_some() || app.get_webview_window("pill").is_some() {
        return;
    }
    let url = format!("index.html?view=prompt&app={}", urlencode(label));
    let mut b = WebviewWindowBuilder::new(app, "prompt", WebviewUrl::App(url.into()))
        .title("Toplantı algılandı")
        .inner_size(360.0, 64.0)
        .resizable(false)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false);
    if let Ok(Some(m)) = app.primary_monitor() {
        let w = m.size().width as f64 / m.scale_factor();
        b = b.position(w - 380.0, 16.0);
    }
    let _ = b.build();
}

fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_meeting_apps_count() {
        let names: Vec<String> = ["Zoom.exe", "ms-teams.exe", "VALORANT.exe", "msedgewebview2.exe", "zoom.exe"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(active_meeting_apps(&names), vec!["Teams", "Zoom"]);
    }

    #[test]
    fn exe_from_identifier() {
        let id = r"{0.0.1.00000000}.{0c005b2a}|\Device\HarddiskVolume3\Program Files\Zoom\bin\Zoom.exe%b{00000000-0000}";
        assert_eq!(exe_from_session_id(id), "Zoom.exe");
        assert_eq!(exe_from_session_id("plain"), "plain");
    }

    #[test]
    fn prompts_once_and_warns_when_meeting_ends() {
        let mut w = Watch::default();
        assert_eq!(w.step(false, &[], 0), Action::ClosePrompt);
        assert_eq!(w.step(false, &["Zoom"], 0), Action::Prompt("Zoom".into()));
        assert_eq!(w.step(false, &["Zoom"], 0), Action::None); // no repeat
        // recording; the call ends, silence follows
        assert_eq!(w.step(true, &["Zoom"], 0), Action::None);
        assert_eq!(w.step(true, &[], 10_000), Action::None);
        assert_eq!(w.step(true, &[], 31_000), Action::MaybeEnded);
        assert_eq!(w.step(true, &[], 40_000), Action::None); // warned once
        // in-person recording with no app: only the long failsafe warns
        let mut w = Watch::default();
        assert_eq!(w.step(true, &[], 5 * 60_000), Action::None);
        assert_eq!(w.step(true, &[], 11 * 60_000), Action::MaybeEnded);
    }

    #[test]
    fn urlencode_turkish() {
        assert_eq!(urlencode("Zoom, Çağrı"), "Zoom%2C%20%C3%87a%C4%9Fr%C4%B1");
    }

    /// Real devices: `cargo test -- --ignored lists_mic_users --nocapture`.
    #[test]
    #[ignore]
    fn lists_mic_users() {
        let users = mic_users();
        println!("mic users: {users:?} -> meeting apps {:?}", active_meeting_apps(&users));
    }
}
