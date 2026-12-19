//! The desktop app's commands over HTTP: same names, same (camelCase) arguments, same
//! results, so the UI calls one API whether it runs in Tauri or in a browser.

use crate::{db, llm, wav, ApiError, Server, User};
use anyhow::{bail, Context, Result};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};
use std::sync::Arc;

fn arg<T: DeserializeOwned>(args: &Value, key: &str) -> Result<T> {
    serde_json::from_value(args.get(key).cloned().unwrap_or(Value::Null)).with_context(|| format!("geçersiz argüman: {key}"))
}

fn ok<T: Serialize>(v: T) -> Result<Response, ApiError> {
    Ok(Json(serde_json::to_value(v).map_err(anyhow::Error::from)?).into_response())
}

pub async fn call(srv: &Server, user: &Arc<User>, cmd: &str, a: &Value) -> Result<Response, ApiError> {
    // Async commands first: they must not hold the db lock across an await.
    if cmd == "chat_send" {
        return ok(chat_send(srv, user, a).await?);
    }
    // A panic while holding this lock must not lock the account out until a restart.
    user.db.clear_poison();
    let conn = user.db.lock().unwrap();
    match cmd {
        "setup_status" => ok(json!({
            "deepgram_key": user.key("deepgram").is_some(),
            "anthropic_key": user.key("anthropic").is_some(),
            // The key fields show only the account's own keys, not the server's.
            "deepgram_own": !user.on_server_key("deepgram") && user.key("deepgram").is_some(),
            "anthropic_own": !user.on_server_key("anthropic") && user.key("anthropic").is_some(),
            "llm_mode": "api",
            // This month's allowance, when the account runs on the server's own keys.
            "usage": if user.on_server_key("deepgram") || user.on_server_key("anthropic") {
                let u = crate::accounts::usage(&srv.accounts.lock().unwrap(), &user.id)?;
                json!({
                    "minutes": u.audio_ms / 60_000, "minutes_limit": user.on_server_key("deepgram").then_some(u.minutes_limit),
                    "chats": u.chats, "chats_limit": user.on_server_key("anthropic").then_some(u.chats_limit),
                })
            } else {
                Value::Null
            },
        })),
        "set_api_key" => {
            let (provider, key): (String, String) = (arg(a, "provider")?, arg(a, "key")?);
            if !matches!(provider.as_str(), "deepgram" | "anthropic") {
                return Err(anyhow::anyhow!("bilinmeyen sağlayıcı").into());
            }
            let path = user.dir.join("keys.json");
            let mut keys: Value = std::fs::read_to_string(&path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(json!({}));
            keys[provider] = json!(key.trim());
            std::fs::write(&path, keys.to_string()).map_err(anyhow::Error::from)?;
            ok(())
        }
        "get_settings" => ok(user.settings.lock().unwrap().clone()),
        "save_settings" => {
            let s: crate::settings::Settings = arg(a, "settings")?;
            s.save(&user.dir.join("settings.json")).map_err(anyhow::Error::from)?;
            *user.settings.lock().unwrap() = s;
            ok(())
        }
        "list_meetings" => ok(db::list_meetings(
            &conn,
            arg::<Option<String>>(a, "query")?.as_deref(),
            arg::<Option<String>>(a, "tagId")?.as_deref(),
            500,
        )?),
        "get_meeting" => ok(db::get_meeting(&conn, &arg::<String>(a, "id")?)?),
        // The whole library as JSON for the user to keep: notes, transcripts, speakers, tasks, tags.
        // Not the audio (too big for one download) and not server file paths.
        "export_library" => {
            let mut meetings = Vec::new();
            for m in db::list_meetings(&conn, None, None, i64::MAX)? {
                let mut ex = db::export_meeting(&conn, &m.id)?;
                if let Some(row) = ex["meeting"].as_object_mut() {
                    row.remove("audio_path");
                }
                meetings.push(ex);
            }
            ok(json!({ "exported_at": db::now_ms(), "meetings": meetings }))
        }
        "get_transcript" => ok(db::transcript(&conn, &arg::<String>(a, "id")?)?),
        "set_task_assignee" => ok(db::set_task_assignee(&conn, &arg::<String>(a, "id")?, arg::<Option<String>>(a, "name")?.as_deref())?),
        "set_segment_speaker" => {
            let mut conn = conn;
            let (meeting, segment): (String, i64) = (arg(a, "meetingId")?, arg(a, "segmentId")?);
            // The voice that loses the line had it in its sample; people named by hand in this
            // meeting get their voiceprints rebuilt from what is left.
            let before: Option<String> = conn
                .query_row("SELECT speaker_id FROM segments WHERE id = ?1 AND meeting_id = ?2", rusqlite::params![segment, meeting], |r| r.get(0))
                .ok()
                .flatten();
            let people: Vec<String> = conn
                .prepare("SELECT DISTINCT person_id FROM speakers WHERE meeting_id = ?1 AND person_id IS NOT NULL AND match = 'manual'")
                .and_then(|mut st| st.query_map([&meeting], |r| r.get(0))?.collect())
                .map_err(anyhow::Error::from)?;
            let to = db::set_segment_speaker(&mut conn, &meeting, segment, arg::<Option<String>>(a, "speakerId")?.as_deref())?;
            if let Some(old) = before.filter(|o| *o != to) {
                conn.execute("UPDATE speakers SET embedding = NULL WHERE id = ?1", [&old]).map_err(anyhow::Error::from)?;
            }
            for p in people {
                if let Err(e) = crate::voice::rebuild(&conn, &p) {
                    eprintln!("[{}] ses izi yeniden kurulamadı: {e:#}", user.id);
                }
            }
            ok(to)
        }
        "get_speaker_clip" => {
            let (path, ch, s, e) = db::clip_info(&conn, &arg::<String>(a, "speakerId")?)?;
            let bytes = wav::extract_clip(path.as_ref(), ch as u16, s as u64, e as u64).map_err(anyhow::Error::from)?;
            Ok(([("content-type", "application/octet-stream")], bytes).into_response())
        }
        "name_speaker" => {
            let speaker: String = arg(a, "speakerId")?;
            let before: Option<String> = conn
                .query_row("SELECT person_id FROM speakers WHERE id = ?1", [&speaker], |r| r.get(0))
                .ok()
                .flatten();
            db::name_speaker(&conn, &speaker, &arg::<String>(a, "name")?)?;
            // Learn this voice for the next meetings (and drop it from a wrong earlier name).
            crate::voice::enroll(&conn, &speaker, before.as_deref())?;
            ok(())
        }
        "list_people" => ok(db::people(&conn)?),
        "people_overview" => ok(db::people_overview(&conn)?),
        "search_snippets" => ok(db::search_snippets(&conn, &arg::<String>(a, "query")?)?),
        "rename_person" => {
            let mut conn = conn;
            let (kept, name) = db::rename_person(&mut conn, &arg::<String>(a, "from")?, &arg::<String>(a, "to")?)?;
            // A merge brings the other's named voices: one voiceprint from all of them. The rename
            // is already saved, so a failed rebuild is logged, not reported as a failed rename.
            if let Err(e) = crate::voice::rebuild(&conn, &kept) {
                eprintln!("[{}] ses izi yeniden kurulamadı: {e:#}", user.id);
            }
            ok(name)
        }
        "person_meetings" => ok(db::person_meetings(&conn, &arg::<String>(a, "name")?)?),
        "update_meeting" => ok(db::update_text_field(&conn, &arg::<String>(a, "id")?, &arg::<String>(a, "field")?, &arg::<String>(a, "value")?)?),
        "add_task" => ok(db::add_task(&conn, &arg::<String>(a, "meetingId")?, &arg::<String>(a, "text")?)?),
        "edit_task" => ok(db::edit_task(&conn, &arg::<String>(a, "id")?, &arg::<String>(a, "text")?)?),
        "set_task_due" => ok(db::set_task_due(&conn, &arg::<String>(a, "id")?, arg::<Option<String>>(a, "due")?.as_deref())?),
        "set_task_done" => ok(db::set_task_done(&conn, &arg::<String>(a, "id")?, arg(a, "done")?)?),
        "rerun" => {
            let id: String = arg(a, "id")?;
            let from = match arg::<Option<String>>(a, "stage")? {
                Some(s) => s,
                None => db::STAGES
                    .iter()
                    .find(|s| db::stage_status(&conn, &id, s).map(|v| v != "done").unwrap_or(false))
                    .unwrap_or(&"summary")
                    .to_string(),
            };
            db::reset_from(&conn, &id, &from)?;
            drop(conn);
            srv.enqueue(user, &id);
            ok(())
        }
        // A finished meeting moved from the desktop's own library; its audio follows via /api/import_audio.
        "import_meeting" => {
            let mut conn = conn;
            let ex: Value = arg(a, "meeting")?;
            let added = db::import_meeting(&mut conn, &ex, &user.dir.join("audio"))?.is_some();
            // Keeps its id: a share left from an earlier copy must not come back.
            if let (true, Some(id)) = (added, ex["meeting"]["id"].as_str()) {
                crate::accounts::set_shared(&srv.accounts.lock().unwrap(), &user.id, id, false)?;
            }
            drop(conn);
            if added {
                srv.emit(user, "meeting:status", ex["meeting"]["id"].clone());
            }
            ok(added)
        }
        "replace_in_meeting" => {
            let mut conn = conn;
            let replace: String = arg(a, "replace")?;
            let n = db::replace_in_meeting(&mut conn, &arg::<String>(a, "id")?, &arg::<String>(a, "find")?, &replace)?;
            if arg::<Option<bool>>(a, "addToVocabulary")?.unwrap_or(false) && !replace.trim().is_empty() {
                db::add_vocabulary(&conn, &replace)?;
            }
            ok(n)
        }
        "all_tasks" => ok(db::all_tasks(&conn, arg::<Option<bool>>(a, "includeDone")?.unwrap_or(false))?),
        "get_vocabulary" => ok(db::vocabulary(&conn)?),
        "set_vocabulary" => {
            let term: String = arg(a, "term")?;
            if arg(a, "present")? {
                db::add_vocabulary(&conn, &term)?
            } else {
                db::remove_vocabulary(&conn, &term)?
            }
            ok(())
        }
        "list_templates" => ok(db::templates(&conn)?),
        "save_template" => ok(db::save_template(&conn, &arg(a, "template")?)?),
        "delete_template" => ok(db::delete_template(&conn, &arg::<String>(a, "id")?)?),
        "apply_template" => {
            let id: String = arg(a, "meetingId")?;
            db::set_meeting_template(&conn, &id, arg::<Option<String>>(a, "templateId")?.as_deref())?;
            db::reset_from(&conn, &id, "summary")?;
            drop(conn);
            srv.enqueue(user, &id);
            ok(())
        }
        // A read-only link to the meeting's notes (not its transcript or audio).
        "media_key" => ok(crate::accounts::media_key(&srv.accounts.lock().unwrap(), &user.id)?),
        "revoke_mcp" => ok(crate::accounts::revoke_mcp(&srv.accounts.lock().unwrap(), &user.id)?),
        "get_share" => ok(crate::accounts::share_token(&srv.accounts.lock().unwrap(), &user.id, &arg::<String>(a, "id")?)?),
        "share_meeting" => {
            let id: String = arg(a, "id")?;
            if db::get_meeting(&conn, &id)?.is_none() {
                return Err(anyhow::anyhow!("toplantı yok").into());
            }
            ok(crate::accounts::set_shared(&srv.accounts.lock().unwrap(), &user.id, &id, arg(a, "on")?)?)
        }
        "list_tags" => ok(db::tags(&conn)?),
        "tag_meeting" => ok(db::tag_meeting(&conn, &arg::<String>(a, "meetingId")?, &arg::<String>(a, "name")?, "teal")?),
        "untag_meeting" => ok(db::untag_meeting(&conn, &arg::<String>(a, "meetingId")?, &arg::<String>(a, "tagId")?)?),
        "delete_tag" => ok(db::delete_tag(&conn, &arg::<String>(a, "tagId")?)?),
        "list_chats" => ok(db::list_chats(&conn, arg::<Option<String>>(a, "meetingId")?.as_deref())?),
        "get_chat" => ok(db::chat_messages(&conn, &arg::<String>(a, "chatId")?)?),
        "delete_meeting" => {
            let id = arg::<String>(a, "id")?;
            // A meeting moved in again later keeps its id: its old public link must not come back.
            crate::accounts::set_shared(&srv.accounts.lock().unwrap(), &user.id, &id, false)?;
            if let Some(path) = db::delete_meeting(&conn, &id)? {
                // Only files inside the user's own folder.
                if std::path::Path::new(&path).starts_with(&user.dir) {
                    let _ = std::fs::remove_file(path);
                }
            }
            ok(())
        }
        // "Sil" on a phone's unsent recording: the meeting goes only if its audio never arrived
        // (an upload whose reply was lost did arrive, and that meeting stays).
        "discard_recording" => {
            let id = arg::<String>(a, "id")?;
            let audio = db::audio_path(&conn, &id).ok().flatten().filter(|p| !p.is_empty());
            if audio.is_none() {
                db::delete_meeting(&conn, &id)?;
            }
            ok(audio.is_none())
        }
        // A browser recording: the meeting exists (for live notes) before its audio is uploaded.
        "start_recording" => {
            if user.on_server_key("deepgram") && !crate::accounts::minutes_left(&srv.accounts.lock().unwrap(), &user.id)? {
                return Err(anyhow::anyhow!("Bu ayki kayıt hakkın doldu. Ayarlar'dan kendi Deepgram anahtarını ekleyebilir ya da ay başını bekleyebilirsin.").into());
            }
            let source = if arg::<Option<String>>(a, "source")?.as_deref() == Some("online") { "online" } else { "in_person" };
            let id = db::new_id();
            db::create_meeting(&conn, &id, source, "")?;
            ok(id)
        }
        // Desktop-only features: empty answers so shared screens still render.
        "list_microphones" | "list_vaults" => ok(Vec::<Value>::new()),
        "recording_state" => ok(Value::Null),
        _ => Err(anyhow::anyhow!("bu komut sunucuda yok: {cmd}").into()),
    }
}

async fn chat_send(srv: &Server, user: &User, a: &Value) -> Result<String> {
    let text = arg::<String>(a, "text")?.trim().to_string();
    if text.is_empty() {
        bail!("mesaj boş");
    }
    let metered = user.on_server_key("anthropic");
    if metered {
        crate::accounts::charge_chat(&srv.accounts.lock().unwrap(), &user.id)?;
    }
    let settings = user.settings.lock().unwrap().clone();
    let (chat_id, system, history) = {
        let conn = user.db.lock().unwrap();
        let chat_id = match arg::<Option<String>>(a, "chatId")? {
            Some(c) => c,
            None => db::create_chat(&conn, arg::<Option<String>>(a, "meetingId")?.as_deref(), &text)?,
        };
        let context = match db::chat_meeting(&conn, &chat_id)? {
            Some(m) => db::meeting_context(&conn, &m),
            None => db::library_context(&conn, &text, 50),
        }?;
        db::add_chat_message(&conn, &chat_id, "user", &text)?;
        let history = db::chat_messages(&conn, &chat_id)?.into_iter().map(|m| (m.role, m.text)).collect::<Vec<_>>();
        (chat_id, llm::chat_system(&context, &settings.summary_language), history)
    };
    let effort = arg::<Option<String>>(a, "effort")?.unwrap_or_else(|| "low".into());
    let answer = match llm::chat(&user.llm_mode(), &system, &history, &effort).await {
        Ok(a) => a,
        Err(e) => {
            if metered {
                crate::accounts::refund_chat(&srv.accounts.lock().unwrap(), &user.id)?;
            }
            format!("⚠ {e:#}")
        }
    };
    db::add_chat_message(&user.db.lock().unwrap(), &chat_id, "assistant", &answer)?;
    Ok(chat_id)
}
