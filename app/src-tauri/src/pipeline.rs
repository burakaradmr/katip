//! After a recording stops, one worker runs the stages (see stages.rs), one meeting at a time.

use crate::state::{AppState, Settings};
use crate::{db, llm, stages};
use anyhow::{Context, Result};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::mpsc;

pub fn spawn_worker(app: AppHandle) -> mpsc::UnboundedSender<String> {
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
    tauri::async_runtime::spawn(async move {
        while let Some(id) = rx.recv().await {
            let _ = process(&app, &id).await;
        }
    });
    tx
}

async fn process(app: &AppHandle, id: &str) -> Result<()> {
    let state = app.state::<AppState>();
    let settings: Settings = state.settings.lock().unwrap().clone();
    if let (Some(server), Some(token)) = (settings.server.clone(), crate::secrets::get("session")) {
        let r = upload(app, id, &server, &token).await;
        if let Err(e) = &r {
            let _ = db::set_status(&state.db.lock().unwrap(), id, "failed", Some(&format!("Sunucuya yüklenemedi: {e:#}")));
            let _ = app.emit("app:error", format!("Kayıt sunucuya yüklenemedi, bu bilgisayarda duruyor: {e:#}"));
        }
        let _ = app.emit("meeting:status", id);
        return r;
    }
    let notify = || {
        let _ = app.emit("meeting:status", id);
    };
    let cx = stages::Ctx {
        db: &state.db,
        llm: llm_mode(&settings),
        settings: settings.clone(),
        deepgram_key: crate::secrets::get("deepgram"),
        notify: &notify,
        match_voices: None,
    };
    let r = stages::run(&cx, id).await;
    let row = db::get_meeting(&state.db.lock().unwrap(), id).ok().flatten().map(|m| m.row);
    if let Some(row) = row {
        notify_done(app, &row.title, row.short_summary.as_deref(), r.as_ref().err().map(|e| format!("{e:#}")).as_deref());
    }
    r?;

    // "Beyne ekleme modu": add finished meetings to the Obsidian vault once.
    // Demo transcripts stay out of the brain.
    let auto = settings.brain_auto && settings.brain_vault.is_some();
    let eligible = {
        let conn = state.db.lock().unwrap();
        db::get_meeting(&conn, id)?
            .map(|m| m.brain_source.is_none() && m.stt_provider.as_deref() != Some("demo"))
            .unwrap_or(false)
    };
    if auto && eligible {
        let (app2, id2) = (app.clone(), id.to_string());
        let r = tokio::task::spawn_blocking(move || add_to_brain(&app2, &id2)).await;
        if let Ok(Err(e)) = r {
            let _ = app.emit("app:error", format!("Beyne eklenemedi: {e:#}"));
        }
    }
    Ok(())
}

/// A notification when a meeting's notes are ready (or it failed), unless Katip is in front.
fn notify_done(app: &AppHandle, meeting: &str, summary: Option<&str>, err: Option<&str>) {
    use tauri_plugin_notification::NotificationExt;
    #[cfg(desktop)]
    if app.get_webview_window("main").and_then(|w| w.is_focused().ok()).unwrap_or(false) {
        return;
    }
    let (title, body) = match err {
        None => ("Notlar hazır", format!("{meeting}\n{}", summary.unwrap_or_default())),
        Some(e) => ("Toplantı işlenemedi", format!("{meeting}\n{e}")),
    };
    let _ = app.notification().builder().title(title).body(body.trim()).show();
}

/// Signed in, the server does the work: look in on the uploaded meeting until it is done.
/// shortcut: polls every 20 s for up to 2 hours; the desktop has no event stream from the server.
async fn notify_when_ready(app: AppHandle, server: String, token: String, id: String) {
    let client = crate::http_client();
    for _ in 0..360 {
        tokio::time::sleep(std::time::Duration::from_secs(20)).await;
        // Signed out or into another account: not ours to report any more.
        if crate::secrets::get("session").as_deref() != Some(token.as_str()) {
            return;
        }
        let m = async {
            let r = client.post(format!("{server}/api/rpc/get_meeting")).bearer_auth(&token).json(&serde_json::json!({ "id": id }));
            r.timeout(std::time::Duration::from_secs(20)).send().await?.error_for_status()?.json::<serde_json::Value>().await
        };
        let Ok(m) = m.await else { continue };
        let title = m["title"].as_str().unwrap_or_default();
        match m["status"].as_str() {
            Some("ready") => return notify_done(&app, title, m["short_summary"].as_str(), None),
            Some("failed") => return notify_done(&app, title, None, Some(m["error"].as_str().unwrap_or("bilinmeyen hata"))),
            Some(_) => {}
            None => return, // deleted on the server
        }
    }
}

/// Signed in: send the finished recording (and the notes typed during it) to the server,
/// which transcribes and summarizes it; then drop the local copy.
async fn upload(app: &AppHandle, id: &str, server: &str, token: &str) -> Result<()> {
    let state = app.state::<AppState>();
    let (path, m) = {
        let conn = state.db.lock().unwrap();
        // Queued twice (at sign-in and at launch): the first run already moved it.
        let Some(m) = db::get_meeting(&conn, id)? else { return Ok(()) };
        db::set_status(&conn, id, "processing", None)?;
        (db::audio_path(&conn, id)?.context("kayıt dosyası yok")?, m)
    };
    let _ = app.emit("meeting:status", id);
    let client = crate::http_client();
    let file = tokio::fs::File::open(&path).await.context("kayıt açılamadı")?;
    let url = reqwest::Url::parse_with_params(
        &format!("{server}/api/upload"),
        // Our id: a retry after a lost reply finds the meeting instead of making a second one.
        &[("id", id), ("ext", "wav"), ("source", m.source.as_str()), ("started_at", &m.row.started_at.to_string())],
    )?;
    let resp = client
        .post(url)
        .bearer_auth(token)
        .body(reqwest::Body::from(file))
        .timeout(std::time::Duration::from_secs(60 * 60))
        .send()
        .await?;
    let status = resp.status();
    let body = resp.text().await?;
    anyhow::ensure!(status.is_success(), "{status}: {}", body.chars().take(300).collect::<String>());
    let server_id: String = serde_json::from_str(&body)?;
    for (field, value) in [("scratchpad_md", &m.scratchpad_md), ("title", &m.row.title)] {
        if field == "title" && value == "Yeni toplantı" || value.trim().is_empty() {
            continue;
        }
        client
            .post(format!("{server}/api/rpc/update_meeting"))
            .bearer_auth(token)
            .json(&serde_json::json!({ "id": server_id, "field": field, "value": value }))
            .send()
            .await?
            .error_for_status()?;
    }
    db::delete_meeting(&state.db.lock().unwrap(), id)?;
    let _ = std::fs::remove_file(&path);
    let _ = app.emit("meeting:uploaded", serde_json::json!({ "from": id, "to": server_id }));
    tauri::async_runtime::spawn(notify_when_ready(app.clone(), server.into(), token.into(), server_id));
    Ok(())
}

/// Signed in: move what is still in this computer's library to the account. Finished meetings go
/// as they are (transcript, names, notes, tasks, audio); failed ones go through `upload` for the
/// server to process. A local copy is deleted only once the server has it. Runs at sign-in and
/// at every launch, so an interrupted move continues.
pub async fn move_library(app: AppHandle) {
    static MOVING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if MOVING.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    if let Err(e) = move_finished(&app).await {
        let _ = app.emit("app:error", format!("Toplantılar hesaba taşınamadı, sonra yeniden denenecek: {e:#}"));
    }
    MOVING.store(false, std::sync::atomic::Ordering::SeqCst);
}

async fn move_finished(app: &AppHandle) -> Result<()> {
    let state = app.state::<AppState>();
    let server = state.settings.lock().unwrap().server.clone();
    let (Some(server), Some(token)) = (server, crate::secrets::get("session")) else { return Ok(()) };
    let local = db::list_meetings(&state.db.lock().unwrap(), None, None, i64::MAX)?;
    let client = crate::http_client();
    // One meeting that cannot move (too big, refused) must not hold back the rest.
    let mut first_err = None;
    for m in local {
        let transcribed = db::stage_status(&state.db.lock().unwrap(), &m.id, "transcript").ok().as_deref() == Some("done");
        match m.status.as_str() {
            "ready" => {}
            // Failed after its transcript: move what the user may have fixed, the server redoes the rest.
            "failed" if transcribed => {}
            "failed" => {
                let _ = state.queue.send(m.id);
                continue;
            }
            _ => continue, // recording, or already queued: `process` uploads it when it gets there
        }
        if let Err(e) = move_one(app, &client, &server, &token, &m.id, m.status == "failed").await {
            first_err.get_or_insert(e.context(m.title.clone()));
        }
    }
    first_err.map_or(Ok(()), Err)
}

async fn move_one(app: &AppHandle, client: &reqwest::Client, server: &str, token: &str, id: &str, failed: bool) -> Result<()> {
    let state = app.state::<AppState>();
    let (ex, path) = {
        let conn = state.db.lock().unwrap();
        (db::export_meeting(&conn, id)?, db::audio_path(&conn, id)?)
    };
    client
        .post(format!("{server}/api/rpc/import_meeting"))
        .bearer_auth(token)
        .json(&serde_json::json!({ "meeting": ex }))
        .send()
        .await?
        .error_for_status()?;
    if let Some(p) = path.as_deref().filter(|p| std::path::Path::new(p).exists()) {
        let file = tokio::fs::File::open(p).await.context("kayıt açılamadı")?;
        client
            .post(reqwest::Url::parse_with_params(&format!("{server}/api/import_audio"), &[("id", id)])?)
            .bearer_auth(token)
            .body(reqwest::Body::from(file))
            .timeout(std::time::Duration::from_secs(60 * 60))
            .send()
            .await?
            .error_for_status()?;
    }
    if failed {
        // From its first unfinished stage, once the audio is there.
        client
            .post(format!("{server}/api/rpc/rerun"))
            .bearer_auth(token)
            .json(&serde_json::json!({ "id": id }))
            .send()
            .await?
            .error_for_status()?;
    }
    db::delete_meeting(&state.db.lock().unwrap(), id)?;
    if let Some(p) = path {
        let _ = std::fs::remove_file(p);
    }
    let _ = app.emit("meeting:uploaded", serde_json::json!({ "from": id, "to": id }));
    Ok(())
}

/// Writes the meeting into the configured Obsidian vault and remembers where.
pub fn add_to_brain(app: &AppHandle, id: &str) -> Result<String> {
    let state = app.state::<AppState>();
    let settings = state.settings.lock().unwrap().clone();
    let vault = settings.brain_vault.context("Ayarlar'dan Obsidian kasası seçilmedi")?;
    let note = {
        let conn = state.db.lock().unwrap();
        if let Some(existing) = db::get_meeting(&conn, id)?.and_then(|m| m.brain_source) {
            anyhow::bail!("zaten beyinde: {existing}");
        }
        db::brain_note(&conn, id)?
    };
    let source = crate::brain::add(std::path::Path::new(&vault), &settings.brain_folder, &note)?;
    db::set_brain_source(&state.db.lock().unwrap(), id, &source)?;
    let _ = app.emit("meeting:status", id);
    Ok(source)
}

pub fn llm_mode(s: &Settings) -> llm::Mode {
    match s.llm_mode.as_str() {
        "subscription" => llm::Mode::Subscription,
        _ => match crate::secrets::get("anthropic") {
            Some(k) => llm::Mode::Api(k),
            None => llm::Mode::Demo,
        },
    }
}

/// On launch: fix recordings cut off by a crash and queue everything not finished.
pub fn resume(app: &AppHandle) -> Result<()> {
    let state = app.state::<AppState>();
    let pending = {
        let conn = state.db.lock().unwrap();
        let list = db::unfinished(&conn)?;
        for (id, status) in &list {
            if status == "recording" {
                db::finish_recording(&conn, id)?;
                if let Some(p) = db::audio_path(&conn, id)? {
                    let _ = crate::wav::repair(p.as_ref());
                    // The app stopped mid-recording (a crash, a shutdown): the meeting ended where
                    // its audio does, not at this launch, maybe a day later.
                    if let Ok(ms) = crate::wav::duration_ms(p.as_ref()) {
                        db::set_duration(&conn, id, ms as i64)?;
                    }
                }
            }
        }
        list
    };
    for (id, _) in pending {
        let _ = state.queue.send(id);
    }
    Ok(())
}
