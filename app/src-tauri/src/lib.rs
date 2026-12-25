#[cfg(target_os = "android")]
mod android;
mod brain;
mod control;
mod db;
#[cfg(desktop)]
mod detect;
mod import;
mod llm;
pub mod mcp;
mod pipeline;
#[cfg_attr(any(not(windows), katip_cpal), path = "recorder_cpal.rs")]
mod recorder;
mod remind;
mod secrets;
mod settings;
mod stages;
mod state;
mod stt;
mod wav;

use serde::Serialize;
use state::{AppState, Settings};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, State};

pub(crate) fn http_client() -> reqwest::Client {
    #[cfg(target_os = "android")]
    {
        android::http_client()
    }
    #[cfg(not(target_os = "android"))]
    {
        reqwest::Client::new()
    }
}

type CmdResult<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn anyerr(e: anyhow::Error) -> String {
    format!("{e:#}")
}

#[derive(Serialize)]
struct SetupStatus {
    deepgram_key: bool,
    anthropic_key: bool,
    llm_mode: String,
}

#[tauri::command]
fn setup_status(state: State<AppState>) -> SetupStatus {
    SetupStatus {
        deepgram_key: secrets::get("deepgram").is_some(),
        anthropic_key: secrets::get("anthropic").is_some(),
        llm_mode: state.settings.lock().unwrap().llm_mode.clone(),
    }
}

#[tauri::command]
fn set_api_key(provider: String, key: String) -> CmdResult<()> {
    secrets::set(&provider, &key).map_err(anyerr)
}

#[tauri::command]
fn get_settings(state: State<AppState>) -> Settings {
    state.settings.lock().unwrap().clone()
}

#[tauri::command]
fn save_settings(state: State<AppState>, settings: Settings) -> CmdResult<()> {
    settings
        .save(&state.data_dir.join("settings.json"))
        .map_err(err)?;
    *state.settings.lock().unwrap() = settings;
    Ok(())
}

/// Signs the desktop in to a Katip server (or out, with None): recordings then go there.
#[tauri::command]
fn set_account(app: AppHandle, state: State<AppState>, server: Option<String>, token: Option<String>) -> CmdResult<()> {
    secrets::set("session", token.as_deref().unwrap_or("")).map_err(anyerr)?;
    {
        let mut s = state.settings.lock().unwrap();
        s.server = server.filter(|_| token.is_some());
        s.save(&state.data_dir.join("settings.json")).map_err(err)?;
    }
    // This computer's meetings move to the account too.
    tauri::async_runtime::spawn(pipeline::move_library(app));
    Ok(())
}

#[tauri::command]
async fn check_claude_cli() -> CmdResult<String> {
    let out = llm::run_claude_cli("Reply with the single word: ok")
        .await
        .map_err(anyerr)?;
    let v: serde_json::Value = serde_json::from_str(&out).map_err(err)?;
    Ok(v["result"].as_str().unwrap_or_default().to_string())
}

/// Only Katip's own export names: no Windows device names (CON, NUL), no paths, no other file types.
fn export_name_ok(name: &str) -> bool {
    let stem = name.strip_prefix("katip-").and_then(|n| n.strip_suffix(".json").or_else(|| n.strip_suffix(".ics"))).unwrap_or("");
    !stem.is_empty() && stem.len() <= 60 && stem.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

#[test]
fn export_names() {
    assert!(export_name_ok("katip-2026-12-18.json"));
    assert!(export_name_ok("katip-gorevler-2026-12-19.ics"));
    for bad in ["CON.json", "katip-.json", "katip-../x.json", "katip-a.bat", "katip-a.json.", "../katip-a.json", "katip-a b.json"] {
        assert!(!export_name_ok(bad), "{bad}");
    }
}

/// Writes a text file into the user's Downloads folder (the webview holds back repeated
/// downloads it starts itself). Only a Katip export name is accepted. Returns the full path.
#[tauri::command]
fn save_to_downloads(app: AppHandle, name: String, contents: String) -> CmdResult<String> {
    if !export_name_ok(&name) {
        return Err("geçersiz dosya adı".into());
    }
    #[cfg(target_os = "android")]
    {
        android::save_to_downloads(&app, &name, &contents).map_err(anyerr)
    }
    #[cfg(not(target_os = "android"))]
    {
        let path = app.path().download_dir().map_err(err)?.join(name);
        std::fs::write(&path, contents).map_err(err)?;
        Ok(path.display().to_string())
    }
}

/// The command that adds Katip's MCP server to Claude Code.
#[tauri::command]
fn mcp_command(state: State<AppState>) -> CmdResult<String> {
    let exe = std::env::current_exe().map_err(err)?;
    Ok(format!(
        "claude mcp add katip -s user -- \"{}\" --mcp \"{}\"",
        exe.display(),
        state.data_dir.join("katip.db").display()
    ))
}

#[tauri::command]
fn list_microphones() -> CmdResult<Vec<recorder::Device>> {
    recorder::list_microphones().map_err(anyerr)
}

// async: creating the pill window from a sync command deadlocks WebView2 on Windows,
// and on Android requesting microphone permission blocks until the user responds.
#[tauri::command]
async fn start_recording(app: AppHandle, source: String) -> CmdResult<String> {
    #[cfg(target_os = "android")]
    {
        tauri::async_runtime::spawn_blocking(move || control::start(&app, &source))
            .await
            .map_err(err)?
            .map_err(anyerr)
    }
    #[cfg(not(target_os = "android"))]
    {
        control::start(&app, &source).map_err(anyerr)
    }
}

#[tauri::command]
async fn stop_recording(app: AppHandle) -> CmdResult<Option<String>> {
    control::stop(&app).map_err(anyerr)
}

#[tauri::command]
fn show_main_window(app: AppHandle) {
    control::show_main(&app);
}

#[derive(Serialize)]
struct RecordingState {
    meeting_id: String,
    elapsed_ms: u128,
}

#[tauri::command]
fn recording_state(state: State<AppState>) -> Option<RecordingState> {
    state
        .recording
        .lock()
        .unwrap()
        .as_ref()
        .map(|a| RecordingState {
            meeting_id: a.meeting_id.clone(),
            elapsed_ms: a.recording.started.elapsed().as_millis(),
        })
}

#[tauri::command]
fn switch_microphone(state: State<AppState>, mic_id: String) {
    if let Some(a) = state.recording.lock().unwrap().as_ref() {
        a.recording.switch_mic(mic_id);
    }
}

#[tauri::command]
fn list_meetings(
    state: State<AppState>,
    query: Option<String>,
    tag_id: Option<String>,
) -> CmdResult<Vec<db::MeetingRow>> {
    db::list_meetings(&state.db.lock().unwrap(), query.as_deref(), tag_id.as_deref(), 500).map_err(anyerr)
}

#[tauri::command]
fn get_meeting(state: State<AppState>, id: String) -> CmdResult<Option<db::MeetingDetail>> {
    db::get_meeting(&state.db.lock().unwrap(), &id).map_err(anyerr)
}

#[tauri::command]
fn get_transcript(state: State<AppState>, id: String) -> CmdResult<Vec<db::SegmentRow>> {
    db::transcript(&state.db.lock().unwrap(), &id).map_err(anyerr)
}

#[tauri::command]
fn get_speaker_clip(state: State<AppState>, speaker_id: String) -> CmdResult<tauri::ipc::Response> {
    let (path, channel, a, b) =
        db::clip_info(&state.db.lock().unwrap(), &speaker_id).map_err(anyerr)?;
    let bytes =
        wav::extract_clip(path.as_ref(), channel as u16, a as u64, b as u64).map_err(err)?;
    Ok(tauri::ipc::Response::new(bytes))
}

/// The meeting's recording on this computer, for the player (served by the asset protocol,
/// which only reaches the recordings folder).
#[tauri::command]
fn meeting_audio_path(state: State<AppState>, id: String) -> CmdResult<Option<String>> {
    let path = db::audio_path(&state.db.lock().unwrap(), &id).map_err(anyerr)?;
    Ok(path.filter(|p| std::path::Path::new(p).is_file()))
}

#[tauri::command]
fn set_task_assignee(state: State<AppState>, id: String, name: Option<String>) -> CmdResult<()> {
    db::set_task_assignee(&state.db.lock().unwrap(), &id, name.as_deref()).map_err(anyerr)
}

#[tauri::command]
fn set_segment_speaker(state: State<AppState>, meeting_id: String, segment_id: i64, speaker_id: Option<String>) -> CmdResult<String> {
    db::set_segment_speaker(&mut state.db.lock().unwrap(), &meeting_id, segment_id, speaker_id.as_deref()).map_err(anyerr)
}

#[tauri::command]
fn name_speaker(state: State<AppState>, speaker_id: String, name: String) -> CmdResult<()> {
    db::name_speaker(&state.db.lock().unwrap(), &speaker_id, &name).map_err(anyerr)
}

#[tauri::command]
fn list_people(state: State<AppState>) -> CmdResult<Vec<String>> {
    db::people(&state.db.lock().unwrap()).map_err(anyerr)
}

#[tauri::command]
fn search_snippets(state: State<AppState>, query: String) -> CmdResult<std::collections::HashMap<String, String>> {
    db::search_snippets(&state.db.lock().unwrap(), &query).map_err(anyerr)
}

#[tauri::command]
fn people_overview(state: State<AppState>) -> CmdResult<Vec<db::PersonRow>> {
    db::people_overview(&state.db.lock().unwrap()).map_err(anyerr)
}

#[tauri::command]
fn rename_person(state: State<AppState>, from: String, to: String) -> CmdResult<String> {
    db::rename_person(&mut state.db.lock().unwrap(), &from, &to).map(|(_, name)| name).map_err(anyerr)
}

#[tauri::command]
fn person_meetings(state: State<AppState>, name: String) -> CmdResult<Vec<db::MeetingRow>> {
    db::person_meetings(&state.db.lock().unwrap(), &name).map_err(anyerr)
}

#[tauri::command]
fn update_meeting(
    state: State<AppState>,
    id: String,
    field: String,
    value: String,
) -> CmdResult<()> {
    db::update_text_field(&state.db.lock().unwrap(), &id, &field, &value).map_err(anyerr)
}

#[tauri::command]
fn add_task(state: State<AppState>, meeting_id: String, text: String) -> CmdResult<String> {
    db::add_task(&state.db.lock().unwrap(), &meeting_id, &text).map_err(anyerr)
}

#[tauri::command]
fn set_task_due(state: State<AppState>, id: String, due: Option<String>) -> CmdResult<()> {
    db::set_task_due(&state.db.lock().unwrap(), &id, due.as_deref()).map_err(anyerr)
}

#[tauri::command]
fn edit_task(state: State<AppState>, id: String, text: String) -> CmdResult<()> {
    db::edit_task(&state.db.lock().unwrap(), &id, &text).map_err(anyerr)
}

#[tauri::command]
fn set_task_done(state: State<AppState>, id: String, done: bool) -> CmdResult<()> {
    db::set_task_done(&state.db.lock().unwrap(), &id, done).map_err(anyerr)
}

/// Reruns the pipeline from the first failed stage, or from `stage` when given.
#[tauri::command]
fn rerun(
    app: AppHandle,
    state: State<AppState>,
    id: String,
    stage: Option<String>,
) -> CmdResult<()> {
    {
        let conn = state.db.lock().unwrap();
        let from = match stage {
            Some(s) => s,
            None => db::STAGES
                .iter()
                .find(|s| {
                    db::stage_status(&conn, &id, s)
                        .map(|v| v != "done")
                        .unwrap_or(false)
                })
                .unwrap_or(&"summary")
                .to_string(),
        };
        db::reset_from(&conn, &id, &from).map_err(anyerr)?;
    }
    state.queue.send(id.clone()).map_err(err)?;
    let _ = app.emit("meeting:status", &id);
    Ok(())
}

/// Replace text across a meeting; optionally remember the corrected word for future transcriptions.
#[tauri::command]
fn replace_in_meeting(
    state: State<AppState>,
    id: String,
    find: String,
    replace: String,
    add_to_vocabulary: bool,
) -> CmdResult<usize> {
    let mut conn = state.db.lock().unwrap();
    let n = db::replace_in_meeting(&mut conn, &id, &find, &replace).map_err(anyerr)?;
    if add_to_vocabulary && !replace.trim().is_empty() {
        db::add_vocabulary(&conn, &replace).map_err(anyerr)?;
    }
    Ok(n)
}

#[tauri::command]
fn all_tasks(state: State<AppState>, include_done: bool) -> CmdResult<Vec<db::TaskWithMeeting>> {
    db::all_tasks(&state.db.lock().unwrap(), include_done).map_err(anyerr)
}

#[tauri::command]
fn get_vocabulary(state: State<AppState>) -> CmdResult<Vec<String>> {
    db::vocabulary(&state.db.lock().unwrap()).map_err(anyerr)
}

#[tauri::command]
fn set_vocabulary(state: State<AppState>, term: String, present: bool) -> CmdResult<()> {
    let conn = state.db.lock().unwrap();
    if present {
        db::add_vocabulary(&conn, &term)
    } else {
        db::remove_vocabulary(&conn, &term)
    }
    .map_err(anyerr)
}

#[tauri::command]
fn list_vaults() -> Vec<brain::Vault> {
    brain::detect_vaults()
}

#[tauri::command]
fn check_vault(path: String) -> CmdResult<brain::Vault> {
    let p = std::path::Path::new(path.trim());
    if !p.is_dir() {
        return Err("klasör bulunamadı".into());
    }
    Ok(brain::vault_info(p))
}

#[tauri::command]
async fn add_to_brain(app: AppHandle, id: String) -> CmdResult<String> {
    tauri::async_runtime::spawn_blocking(move || pipeline::add_to_brain(&app, &id))
        .await
        .map_err(err)?
        .map_err(anyerr)
}

#[tauri::command]
fn list_templates(state: State<AppState>) -> CmdResult<Vec<db::TemplateRow>> {
    db::templates(&state.db.lock().unwrap()).map_err(anyerr)
}

#[tauri::command]
fn save_template(state: State<AppState>, template: db::TemplateRow) -> CmdResult<String> {
    db::save_template(&state.db.lock().unwrap(), &template).map_err(anyerr)
}

#[tauri::command]
fn delete_template(state: State<AppState>, id: String) -> CmdResult<()> {
    db::delete_template(&state.db.lock().unwrap(), &id).map_err(anyerr)
}

/// Sets the meeting's template (None = default structure) and rewrites the notes.
#[tauri::command]
fn apply_template(app: AppHandle, state: State<AppState>, meeting_id: String, template_id: Option<String>) -> CmdResult<()> {
    {
        let conn = state.db.lock().unwrap();
        db::set_meeting_template(&conn, &meeting_id, template_id.as_deref()).map_err(anyerr)?;
        db::reset_from(&conn, &meeting_id, "summary").map_err(anyerr)?;
    }
    state.queue.send(meeting_id.clone()).map_err(err)?;
    let _ = app.emit("meeting:status", &meeting_id);
    Ok(())
}

#[tauri::command]
fn list_tags(state: State<AppState>) -> CmdResult<Vec<db::Tag>> {
    db::tags(&state.db.lock().unwrap()).map_err(anyerr)
}

#[tauri::command]
fn tag_meeting(state: State<AppState>, meeting_id: String, name: String) -> CmdResult<()> {
    db::tag_meeting(&state.db.lock().unwrap(), &meeting_id, &name, "teal").map_err(anyerr)
}

#[tauri::command]
fn untag_meeting(state: State<AppState>, meeting_id: String, tag_id: String) -> CmdResult<()> {
    db::untag_meeting(&state.db.lock().unwrap(), &meeting_id, &tag_id).map_err(anyerr)
}

#[tauri::command]
fn delete_tag(state: State<AppState>, tag_id: String) -> CmdResult<()> {
    db::delete_tag(&state.db.lock().unwrap(), &tag_id).map_err(anyerr)
}

/// Sends a question; creates the chat on the first message. Returns the chat id.
#[tauri::command]
async fn chat_send(
    state: State<'_, AppState>,
    chat_id: Option<String>,
    meeting_id: Option<String>,
    text: String,
    effort: Option<String>,
) -> CmdResult<String> {
    let text = text.trim().to_string();
    if text.is_empty() {
        return Err("mesaj boş".into());
    }
    let settings = state.settings.lock().unwrap().clone();
    let (chat_id, system, history) = {
        let conn = state.db.lock().unwrap();
        let chat_id = match chat_id {
            Some(c) => c,
            None => db::create_chat(&conn, meeting_id.as_deref(), &text).map_err(anyerr)?,
        };
        let scope = db::chat_meeting(&conn, &chat_id).map_err(anyerr)?;
        let context = match &scope {
            Some(m) => db::meeting_context(&conn, m),
            None => db::library_context(&conn, &text, 50),
        }
        .map_err(anyerr)?;
        db::add_chat_message(&conn, &chat_id, "user", &text).map_err(anyerr)?;
        let history: Vec<(String, String)> = db::chat_messages(&conn, &chat_id)
            .map_err(anyerr)?
            .into_iter()
            .map(|m| (m.role, m.text))
            .collect();
        (
            chat_id,
            llm::chat_system(&context, &settings.summary_language),
            history,
        )
    };
    let answer = llm::chat(&pipeline::llm_mode(&settings), &system, &history, effort.as_deref().unwrap_or("low"))
        .await
        .unwrap_or_else(|e| format!("⚠ {e:#}"));
    db::add_chat_message(&state.db.lock().unwrap(), &chat_id, "assistant", &answer)
        .map_err(anyerr)?;
    Ok(chat_id)
}

#[tauri::command]
fn list_chats(state: State<AppState>, meeting_id: Option<String>) -> CmdResult<Vec<db::ChatRow>> {
    db::list_chats(&state.db.lock().unwrap(), meeting_id.as_deref()).map_err(anyerr)
}

#[tauri::command]
fn get_chat(state: State<AppState>, chat_id: String) -> CmdResult<Vec<db::ChatMessage>> {
    db::chat_messages(&state.db.lock().unwrap(), &chat_id).map_err(anyerr)
}

/// A recording made elsewhere becomes a meeting, processed like one recorded here. The raw
/// body is the file; `x-ext` its extension, `x-ended-at` when it was saved (ms), roughly the
/// end of the recording.
#[tauri::command]
async fn import_audio(app: AppHandle, request: tauri::ipc::Request<'_>) -> CmdResult<String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("dosya gelmedi".into());
    };
    let header = |k: &str| request.headers().get(k).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let ended_at = header("x-ended-at").parse::<i64>().ok();
    import_from(&app, Box::new(std::io::Cursor::new(bytes.clone())), header("x-ext").to_lowercase(), ended_at).await
}

fn upload_id_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

#[test]
fn upload_ids() {
    assert!(upload_id_ok("550e8400-e29b-41d4-a716-446655440000"));
    assert!(upload_id_ok("up_12345"));
    for bad in ["", "../x", "a/b", "a\\b", "a b", "x.part"] {
        assert!(!upload_id_ok(bad), "{bad}");
    }
}

fn chunk_bytes(body: &tauri::ipc::InvokeBody) -> Option<Vec<u8>> {
    use base64::Engine;
    let tauri::ipc::InvokeBody::Json(v) = body else { return None };
    base64::engine::general_purpose::STANDARD.decode(v.get("data")?.as_str()?).ok()
}

#[test]
fn chunk_is_base64_in_json() {
    let body = |v| tauri::ipc::InvokeBody::Json(v);
    assert_eq!(chunk_bytes(&body(serde_json::json!({ "data": "AAH/" }))), Some(vec![0, 1, 255]));
    assert_eq!(chunk_bytes(&body(serde_json::json!({ "data": "" }))), Some(vec![]));
    assert_eq!(chunk_bytes(&body(serde_json::json!({ "data": "?" }))), None);
    assert_eq!(chunk_bytes(&body(serde_json::json!([0, 1]))), None);
}

/// Chunked upload used on Android so large audio files do not sit in WebView memory all at once.
/// Each call carries up to 1 MB as base64 in `data` (Android's WebView cannot send a raw body);
/// `x-done: 1` decodes the assembled file from disk.
#[tauri::command]
async fn import_audio_chunk(app: AppHandle, request: tauri::ipc::Request<'_>) -> CmdResult<Option<String>> {
    use std::io::Write;
    let header = |k: &str| request.headers().get(k).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let upload_id = header("x-upload-id");
    if !upload_id_ok(&upload_id) {
        return Err("geçersiz yükleme kimliği".into());
    }
    let state = app.state::<AppState>();
    let dir = state.data_dir.join("imports");
    let part = dir.join(format!("{upload_id}.part"));

    if header("x-abort") == "1" {
        let _ = std::fs::remove_file(&part);
        return Ok(None);
    }

    let bytes = chunk_bytes(request.body()).ok_or("dosya parçası gelmedi")?;
    let index: u64 = header("x-index").parse().map_err(|_| "geçersiz parça sırası")?;
    let done = header("x-done") == "1";

    std::fs::create_dir_all(&dir).map_err(err)?;
    let write_res = (|| -> std::io::Result<()> {
        let mut f = if index == 0 {
            std::fs::OpenOptions::new().create(true).write(true).truncate(true).open(&part)?
        } else {
            std::fs::OpenOptions::new().append(true).open(&part)?
        };
        f.write_all(&bytes)?;
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = std::fs::remove_file(&part);
        return Err(err(e));
    }

    if !done {
        return Ok(None);
    }

    let ext = header("x-ext").to_lowercase();
    let ended_at = header("x-ended-at").parse::<i64>().ok();
    let file = match std::fs::File::open(&part) {
        Ok(f) => f,
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            return Err(format!("dosya açılamadı: {e}"));
        }
    };
    let res = import_from(&app, Box::new(file), ext, ended_at).await;
    let _ = std::fs::remove_file(&part);
    res.map(Some)
}

/// The same for a file dropped on the window: read from disk as it decodes, not held in memory.
#[tauri::command]
async fn import_audio_path(app: AppHandle, path: String) -> CmdResult<String> {
    // Only a plain local file: a network path (\\host\x.mp3) would make Windows send the user's
    // credentials to that host.
    if path.starts_with("\\\\") || path.starts_with("//") {
        return Err("ağ yolundaki dosyalar içe aktarılamaz; önce bilgisayara kopyala".into());
    }
    let path = std::path::PathBuf::from(path);
    if !path.is_file() {
        return Err("dosya bulunamadı".into());
    }
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    if !["mp3", "m4a", "mp4", "aac", "wav", "flac", "ogg", "oga", "opus", "webm", "mov"].contains(&ext.as_str()) {
        return Err("bu bir ses dosyası değil".into());
    }
    let file = std::fs::File::open(&path).map_err(|e| format!("dosya açılamadı: {e}"))?;
    let ended_at = file.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64);
    import_from(&app, Box::new(file), ext, ended_at).await
}

async fn import_from(app: &AppHandle, src: Box<dyn symphonia::core::io::MediaSource>, ext: String, ended_at: Option<i64>) -> CmdResult<String> {
    let state = app.state::<AppState>();
    let id = db::new_id();
    let dir = state.data_dir.join("recordings");
    std::fs::create_dir_all(&dir).map_err(err)?;
    let path = dir.join(format!("{id}.wav"));
    let dst = path.clone();
    let ms = tokio::task::spawn_blocking(move || import::decode_to_wav(src, &ext, &dst))
        .await
        .map_err(err)?
        .map_err(anyerr)?;
    // A clock or a file time from nowhere (0, the future) would date it before 1970 or ahead.
    let now = db::now_ms();
    let ended_at = ended_at.map(|t| t.min(now)).filter(|&t| t > ms).unwrap_or(now);
    let saved = {
        let conn = state.db.lock().unwrap();
        db::create_meeting(&conn, &id, "in_person", &path.to_string_lossy())
            .and_then(|_| db::finish_recording(&conn, &id))
            .and_then(|_| db::set_times(&conn, &id, ended_at - ms, ended_at))
    };
    if let Err(e) = saved {
        let _ = db::delete_meeting(&state.db.lock().unwrap(), &id);
        let _ = std::fs::remove_file(&path);
        return Err(anyerr(e));
    }
    // Signed in, the queue sends it to the server like a recording made here.
    state.queue.send(id.clone()).map_err(err)?;
    let _ = app.emit("meeting:status", &id);
    Ok(id)
}

#[tauri::command]
fn delete_meeting(state: State<AppState>, id: String) -> CmdResult<()> {
    if state
        .recording
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|a| a.meeting_id == id)
    {
        return Err("kayıt sürerken silinemez".into());
    }
    if let Some(path) = db::delete_meeting(&state.db.lock().unwrap(), &id).map_err(anyerr)? {
        let _ = std::fs::remove_file(path);
    }
    Ok(())
}

/// Tauri sets only the small window icon, so the taskbar falls back to Windows' icon
/// cache, which can keep showing an old icon. Give it the big one from the exe itself.
#[cfg(windows)]
fn set_taskbar_icon(window: &tauri::WebviewWindow) {
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let Ok(hwnd) = window.hwnd() else { return };
    // 32512: the id tauri-build gives the app icon resource.
    unsafe {
        let icon = LoadImageW(GetModuleHandleW(std::ptr::null()), 32512 as _, IMAGE_ICON, GetSystemMetrics(SM_CXICON), GetSystemMetrics(SM_CYICON), LR_DEFAULTCOLOR);
        if !icon.is_null() {
            SendMessageW(hwnd.0 as _, WM_SETICON, ICON_BIG as usize, icon as isize);
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init());

    #[cfg(target_os = "android")]
    let builder = builder.plugin(android::init());

    #[cfg(desktop)]
    let builder = builder
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state == tauri_plugin_global_shortcut::ShortcutState::Pressed {
                        let _ = control::toggle_and_report(app);
                    }
                })
                .build(),
        )
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .on_window_event(|window, event| {
            // Closing the main window while recording hides it; the recording keeps going in the tray.
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let recording = window.state::<AppState>().recording.lock().unwrap().is_some();
                if window.label() == "main" && recording {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        });

    builder
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            // Clean up any partial chunked imports left behind by an earlier crash.
            if let Ok(entries) = std::fs::read_dir(data_dir.join("imports")) {
                for entry in entries.flatten() {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
            // The app was called Tutanak before; carry its database over once.
            if !data_dir.join("katip.db").exists() && data_dir.join("tutanak.db").exists() {
                for ext in ["db", "db-wal", "db-shm"] {
                    let _ = std::fs::rename(data_dir.join(format!("tutanak.{ext}")), data_dir.join(format!("katip.{ext}")));
                }
            }
            let conn = db::open(&data_dir.join("katip.db"))?;
            let settings = Settings::load(&data_dir.join("settings.json"));
            let queue = pipeline::spawn_worker(app.handle().clone());
            app.manage(AppState {
                db: Mutex::new(conn),
                settings: Mutex::new(settings),
                recording: Mutex::new(None),
                queue,
                last_voice_ms: std::sync::atomic::AtomicI64::new(0),
                data_dir,
            });
            pipeline::resume(app.handle())?;
            tauri::async_runtime::spawn(pipeline::move_library(app.handle().clone()));
            remind::spawn(app.handle().clone());
            #[cfg(desktop)]
            {
                control::setup_tray(app.handle())?;
                #[cfg(windows)]
                if let Some(w) = app.get_webview_window("main") {
                    set_taskbar_icon(&w);
                }
                detect::spawn(app.handle().clone());
                use tauri_plugin_global_shortcut::GlobalShortcutExt;
                // Another app may own the combo; the app must still start.
                if let Err(e) = app.global_shortcut().register(control::SHORTCUT) {
                    eprintln!("kısayol {} kaydedilemedi: {e}", control::SHORTCUT);
                }
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            setup_status,
            set_api_key,
            get_settings,
            save_settings,
            set_account,
            check_claude_cli,
            mcp_command,
            save_to_downloads,
            list_microphones,
            start_recording,
            stop_recording,
            recording_state,
            show_main_window,
            switch_microphone,
            list_meetings,
            get_meeting,
            get_transcript,
            get_speaker_clip,
            meeting_audio_path,
            name_speaker,
            list_people,
            people_overview,
            search_snippets,
            person_meetings,
            rename_person,
            update_meeting,
            set_task_done,
            add_task,
            edit_task,
            set_task_due,
            rerun,
            replace_in_meeting,
            all_tasks,
            get_vocabulary,
            set_vocabulary,
            list_vaults,
            check_vault,
            add_to_brain,
            list_templates,
            save_template,
            delete_template,
            apply_template,
            list_tags,
            tag_meeting,
            untag_meeting,
            delete_tag,
            chat_send,
            list_chats,
            get_chat,
            import_audio,
            import_audio_chunk,
            import_audio_path,
            set_segment_speaker,
            set_task_assignee,
            delete_meeting,
        ])
        .build(tauri::generate_context!())
        .expect("error while running tauri application")
        .run(|_app, _event| {
            #[cfg(target_os = "android")]
            if let tauri::RunEvent::Exit = _event {
                control::finish_on_exit(_app);
                android::exit_now();
            }
        });
}
