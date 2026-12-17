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
    stages::run(&cx, id).await?;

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

/// Signed in: send the finished recording (and the notes typed during it) to the server,
/// which transcribes and summarizes it; then drop the local copy.
async fn upload(app: &AppHandle, id: &str, server: &str, token: &str) -> Result<()> {
    let state = app.state::<AppState>();
    let (path, m) = {
        let conn = state.db.lock().unwrap();
        db::set_status(&conn, id, "processing", None)?;
        (db::audio_path(&conn, id)?.context("kayıt dosyası yok")?, db::get_meeting(&conn, id)?.context("toplantı yok")?)
    };
    let _ = app.emit("meeting:status", id);
    let client = reqwest::Client::new();
    let file = tokio::fs::File::open(&path).await.context("kayıt açılamadı")?;
    let url = reqwest::Url::parse_with_params(
        &format!("{server}/api/upload"),
        &[("ext", "wav"), ("source", m.source.as_str()), ("started_at", &m.row.started_at.to_string())],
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
                if let Some(p) = db::audio_path(&conn, id)? {
                    let _ = crate::wav::repair(p.as_ref());
                }
                db::finish_recording(&conn, id)?;
            }
        }
        list
    };
    for (id, _) in pending {
        let _ = state.queue.send(id);
    }
    Ok(())
}
