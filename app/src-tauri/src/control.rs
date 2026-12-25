//! Start/stop recording from any entry point (UI, tray, global shortcut), plus the
//! floating recorder pill and the tray icon that reflect the recording state.

use crate::state::{ActiveRecording, AppState};
use crate::{db, recorder};
use anyhow::{bail, Result};
use serde::Serialize;
use std::sync::atomic::Ordering;
#[cfg(desktop)]
use tauri::menu::{Menu, MenuItem};
#[cfg(desktop)]
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager};
#[cfg(desktop)]
use tauri::{WebviewUrl, WebviewWindowBuilder};

#[cfg(desktop)]
pub const SHORTCUT: &str = "CommandOrControl+Shift+Alt+R";
#[cfg(desktop)]
const TRAY_ID: &str = "tray";
#[cfg(desktop)]
const PILL: &str = "pill";
/// RMS above this counts as someone talking (about -40 dBFS).
const VOICE_LEVEL: f32 = 0.01;

#[derive(Serialize, Clone)]
struct LevelsEvent {
    mic: f32,
    system: f32,
}

pub fn start(app: &AppHandle, source: &str) -> Result<String> {
    let state = app.state::<AppState>();
    if state.recording.lock().unwrap().is_some() {
        bail!("zaten kayıt yapılıyor");
    }
    #[cfg(target_os = "android")]
    crate::android::start_foreground(app)?;

    let res = start_inner(app, source);
    if res.is_err() {
        #[cfg(target_os = "android")]
        let _ = crate::android::stop_foreground(app);
    }
    res
}

fn start_inner(app: &AppHandle, source: &str) -> Result<String> {
    let state = app.state::<AppState>();
    let mut active = state.recording.lock().unwrap();
    if active.is_some() {
        bail!("zaten kayıt yapılıyor");
    }
    let source = if cfg!(target_os = "android") || source == "in_person" {
        "in_person"
    } else {
        "online"
    };
    let id = db::new_id();
    let dir = state.data_dir.join("recordings");
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{id}.wav"));
    let settings = state.settings.lock().unwrap().clone();
    let emitter = app.clone();
    state.last_voice_ms.store(db::now_ms(), Ordering::Relaxed);
    let recording = recorder::Recording::start(
        path.clone(),
        if cfg!(target_os = "android") {
            None
        } else {
            settings.mic_id.clone()
        },
        !cfg!(target_os = "android") && source == "online" && settings.system_audio,
        move |l| {
            if l.mic > VOICE_LEVEL || l.system > VOICE_LEVEL {
                emitter.state::<AppState>().last_voice_ms.store(db::now_ms(), Ordering::Relaxed);
            }
            let _ = emitter.emit("recording:levels", LevelsEvent { mic: l.mic, system: l.system });
        },
    )?;
    db::create_meeting(&state.db.lock().unwrap(), &id, source, &path.to_string_lossy())?;
    *active = Some(ActiveRecording { meeting_id: id.clone(), recording });
    drop(active);
    let _ = app.emit("recording:changed", &id);
    #[cfg(desktop)]
    {
        crate::detect::close_prompt(app);
        show_pill(app);
        update_tray(app, true);
    }
    watch(app.clone(), id.clone());
    Ok(id)
}

/// The capture thread can end mid-meeting (mic unplugged, disk full): stop the recording
/// the normal way, so what was captured gets processed, and say why.
fn watch(app: AppHandle, id: String) {
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_secs(2));
        let died = match app.state::<AppState>().recording.lock().unwrap().as_ref() {
            Some(a) if a.meeting_id == id => a.recording.died(),
            _ => return,
        };
        if died {
            let why = stop(&app).err().map(|e| format!("{e:#}")).unwrap_or_default();
            let _ = app.emit("app:error", format!("Kayıt durdu ({why}). O ana kadar kaydedilen işleniyor."));
            return;
        }
    });
}

pub fn stop(app: &AppHandle) -> Result<Option<String>> {
    let state = app.state::<AppState>();
    let Some(active) = state.recording.lock().unwrap().take() else {
        #[cfg(target_os = "android")]
        let _ = crate::android::stop_foreground(app);
        return Ok(None);
    };
    let id = active.meeting_id.clone();
    let result = active.recording.stop();
    #[cfg(target_os = "android")]
    let _ = crate::android::stop_foreground(app);
    db::finish_recording(&state.db.lock().unwrap(), &id)?;
    let _ = state.queue.send(id.clone());
    let _ = app.emit("recording:changed", &id);
    #[cfg(desktop)]
    {
        if let Some(w) = app.get_webview_window(PILL) {
            let _ = w.close();
        }
        update_tray(app, false);
    }
    result?;
    Ok(Some(id))
}

/// The app was swiped away while recording: finalize the WAV and queue the meeting, which is
/// processed on the next start. The service dies with the process, and the activity its plugin
/// needs is already gone, so `stop` cannot be used here.
#[cfg(target_os = "android")]
pub fn finish_on_exit(app: &AppHandle) {
    let state = app.state::<AppState>();
    let active = state.recording.lock().unwrap().take();
    if let Some(active) = active {
        let _ = active.recording.stop();
        let _ = db::finish_recording(&state.db.lock().unwrap(), &active.meeting_id);
    }
}

#[cfg(desktop)]
pub fn toggle(app: &AppHandle) -> Result<()> {
    let recording = app.state::<AppState>().recording.lock().unwrap().is_some();
    if recording {
        stop(app)?;
    } else {
        start(app, "online")?;
    }
    Ok(())
}

pub fn show_main(app: &AppHandle) {
    #[cfg(desktop)]
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
    #[cfg(not(desktop))]
    let _ = app;
}

/// Small always-on-top window with timer, levels and Stop, near the top-right corner.
#[cfg(desktop)]
fn show_pill(app: &AppHandle) {
    if app.get_webview_window(PILL).is_some() {
        return;
    }
    let mut b = WebviewWindowBuilder::new(app, PILL, WebviewUrl::App("index.html?view=pill".into()))
        .title("Katip kayıt")
        .inner_size(300.0, 56.0)
        .resizable(false)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false);
    if let Ok(Some(m)) = app.primary_monitor() {
        let scale = m.scale_factor();
        let w = m.size().width as f64 / scale;
        b = b.position(w - 320.0, 16.0);
    }
    if let Err(e) = b.build() {
        eprintln!("pill window: {e}");
    }
}

#[cfg(desktop)]
pub fn setup_tray(app: &AppHandle) -> Result<()> {
    let toggle = MenuItem::with_id(app, "toggle", "Kaydı başlat", true, None::<&str>)?;
    let open = MenuItem::with_id(app, "open", "Katip'i aç", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Çıkış", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&toggle, &open, &quit])?;
    TrayIconBuilder::with_id(TRAY_ID)
        .icon(app.default_window_icon().cloned().expect("app icon"))
        .tooltip("Katip")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, e| match e.id.as_ref() {
            "toggle" => {
                if let Err(err) = toggle_and_report(app) {
                    eprintln!("{err:#}");
                }
            }
            "open" => show_main(app),
            "quit" => {
                let _ = stop(app); // never lose a recording on quit
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, e| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                show_main(tray.app_handle());
            }
        })
        .build(app)?;
    // keep the item handle so its label can follow the state
    app.manage(TrayToggle(toggle));
    Ok(())
}

#[cfg(desktop)]
struct TrayToggle(MenuItem<tauri::Wry>);

#[cfg(desktop)]
fn update_tray(app: &AppHandle, recording: bool) {
    if let Some(t) = app.tray_by_id(TRAY_ID) {
        let _ = t.set_tooltip(Some(if recording { "Katip – kaydediliyor" } else { "Katip" }));
    }
    if let Some(item) = app.try_state::<TrayToggle>() {
        let _ = item.0.set_text(if recording { "Kaydı durdur" } else { "Kaydı başlat" });
    }
}

#[cfg(desktop)]
pub fn toggle_and_report(app: &AppHandle) -> Result<()> {
    let r = toggle(app);
    if let Err(e) = &r {
        let _ = app.emit("app:error", format!("{e:#}"));
    }
    r
}
