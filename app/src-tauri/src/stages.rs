//! The processing stages after a recording: transcript -> speakers -> notes (summary + tasks).
//! Shared by the desktop app and the server. Each stage records its status, so a crash
//! or a failure resumes at the stage that did not finish.

use crate::settings::Settings;
use crate::{db, llm, stt};
use anyhow::{Context, Result};
use rusqlite::Connection;
use std::sync::Mutex;

pub struct Ctx<'a> {
    pub db: &'a Mutex<Connection>,
    pub settings: Settings,
    pub deepgram_key: Option<String>,
    pub llm: llm::Mode,
    /// Called whenever a stage changes, so the UI can refresh.
    pub notify: &'a (dyn Fn() + Sync),
    /// Names speakers by their voice (server only). A failure here never fails the meeting.
    pub match_voices: Option<&'a (dyn Fn(&str) -> Result<()> + Sync)>,
}

fn stage_done(cx: &Ctx, id: &str, stage: &str) -> Result<bool> {
    let conn = cx.db.lock().unwrap();
    let s = db::stage_status(&conn, id, stage)?;
    if s == "done" || s == "skipped" {
        return Ok(true);
    }
    db::set_stage(&conn, id, stage, "running")?;
    drop(conn);
    (cx.notify)();
    Ok(false)
}

fn mark(cx: &Ctx, id: &str, stage: &str) -> Result<()> {
    db::finish_stage(&cx.db.lock().unwrap(), id, stage)?;
    (cx.notify)();
    Ok(())
}

/// Runs every unfinished stage; on error marks the running stage and the meeting failed.
pub async fn run(cx: &Ctx<'_>, id: &str) -> Result<()> {
    let r = run_inner(cx, id).await;
    if let Err(e) = &r {
        let conn = cx.db.lock().unwrap();
        for stage in db::STAGES {
            if db::stage_status(&conn, id, stage).ok().as_deref() == Some("running") {
                let _ = db::set_stage(&conn, id, stage, "failed");
            }
        }
        let _ = db::set_status(&conn, id, "failed", Some(&format!("{e:#}")));
    }
    (cx.notify)();
    r
}

async fn run_inner(cx: &Ctx<'_>, id: &str) -> Result<()> {
    let settings = &cx.settings;
    db::set_status(&cx.db.lock().unwrap(), id, "processing", None)?;

    if !stage_done(cx, id, "transcript")? {
        let (path, vocab, online) = {
            let conn = cx.db.lock().unwrap();
            let online = conn.query_row("SELECT source = 'online' FROM meetings WHERE id = ?1", [id], |r| r.get(0))?;
            (db::audio_path(&conn, id)?.context("kayıt dosyası yok")?, db::vocabulary(&conn)?, online)
        };
        let t = stt::transcribe(cx.deepgram_key.as_deref(), path.as_ref(), &settings.language, &vocab, online).await?;
        if t.segments.is_empty() {
            anyhow::bail!("kayıtta konuşma bulunamadı");
        }
        db::replace_transcript(&mut cx.db.lock().unwrap(), id, t.provider, t.language.as_deref(), &t.segments)?;
        mark(cx, id, "transcript")?;
    }

    if !stage_done(cx, id, "speakers")? {
        db::auto_match_speakers(&cx.db.lock().unwrap(), id)?;
        if let Some(f) = cx.match_voices {
            if let Err(e) = f(id) {
                eprintln!("ses izi eşleşmedi {id}: {e:#}");
            }
        }
        mark(cx, id, "speakers")?;
    }

    // Both checked (each marks itself running), so both can be marked done below.
    let summary_done = stage_done(cx, id, "summary")?;
    let tasks_done = stage_done(cx, id, "tasks")?;
    if !summary_done || !tasks_done {
        let prompt = {
            let conn = cx.db.lock().unwrap();
            let segs = db::transcript(&conn, id)?;
            let (_, scratchpad, started_at) = db::meeting_for_prompt(&conn, id)?;
            let (date, weekday) = db::local_date(&conn, started_at)?;
            const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
            let meeting_date = format!("{date}, {}", DAYS[weekday.rem_euclid(7) as usize]);
            let mut names: Vec<String> = segs.iter().map(|s| s.speaker_name.clone()).collect();
            names.sort();
            names.dedup();
            let template = db::meeting_template(&conn, id)?.map(|t| llm::Template {
                title: t.title,
                sections: t.sections.into_iter().map(|s| (s.title, s.instructions)).collect(),
            });
            llm::notes_prompt(&llm::format_transcript(&segs), &scratchpad, template.as_ref(), &settings.summary_language, &names, &meeting_date)
        };
        let notes = llm::write_notes(&cx.llm, &prompt).await?;
        db::save_notes(
            &mut cx.db.lock().unwrap(),
            id,
            &notes.title,
            &notes.short_summary,
            &notes.summary_md,
            &notes.new_tasks(),
        )?;
        let names: Vec<_> = notes.speaker_names.iter().map(|n| (n.label.clone(), n.name.clone())).collect();
        db::suggest_speaker_names(&cx.db.lock().unwrap(), id, &names)?;
        let chapters = notes.chapter_list(); // before the lock: nothing the model wrote runs under it
        db::save_chapters(&cx.db.lock().unwrap(), id, &chapters)?;
        mark(cx, id, "summary")?;
        mark(cx, id, "tasks")?;
    }

    db::finish_processing(&cx.db.lock().unwrap(), id)?;
    Ok(())
}
