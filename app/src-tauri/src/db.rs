//! SQLite access. One connection behind a mutex; every function takes `&Connection`.

use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::path::Path;

const MIGRATIONS: &[&str] = &[
    include_str!("../migrations/0001_init.sql"),
    include_str!("../migrations/0002_builtin_templates.sql"),
    include_str!("../migrations/0003_brain.sql"),
    include_str!("../migrations/0004_voice.sql"),
    include_str!("../migrations/0005_task_due.sql"),
    include_str!("../migrations/0006_speaker_suggestion.sql"),
    include_str!("../migrations/0007_task_assignee_name.sql"),
    include_str!("../migrations/0008_chapters.sql"),
];

pub fn open(path: &Path) -> Result<Connection> {
    let conn = Connection::open(path).with_context(|| format!("open db {}", path.display()))?;
    // The app and `katip --mcp` share the file: wait for the other's write instead of failing.
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    init(&conn)?;
    Ok(conn)
}

/// Lower case for names, Turkish-aware: SQLite's NOCASE only folds ASCII. I, İ, ı and i are all one
/// letter here, so "İsmail", "Ismail" and "ismail" (typed or transcribed either way) are one person.
pub fn tr_fold(s: &str) -> String {
    s.chars()
        .flat_map(|c| match c {
            'İ' | 'I' | 'ı' => vec!['i'],
            c => c.to_lowercase().collect(),
        })
        .collect()
}

pub fn init(conn: &Connection) -> Result<()> {
    // Person names compare with COLLATE TR (see tr_fold). Libraries from before it may hold "irem" and
    // "İrem" as two people (NOCASE let both in), so lookups put the exact spelling first.
    conn.create_collation("TR", |a, b| tr_fold(a).cmp(&tr_fold(b)))?;
    conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL;")?;
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(version as usize) {
        conn.execute_batch(&format!(
            "BEGIN; {sql}; PRAGMA user_version = {}; COMMIT;",
            i + 1
        ))?;
    }
    Ok(())
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn new_id() -> String {
    uuid::Uuid::now_v7().to_string()
}

#[derive(Serialize, Clone, Debug)]
pub struct MeetingRow {
    pub id: String,
    pub title: String,
    pub started_at: i64,
    pub ended_at: Option<i64>,
    pub status: String,
    pub short_summary: Option<String>,
}

#[derive(Serialize, Debug)]
pub struct Speaker {
    pub id: String,
    pub channel: i64,
    pub label: i64,
    pub name: String,
    pub named: bool,
    pub clip_start_ms: Option<i64>,
    pub clip_end_ms: Option<i64>,
    /// A name heard for this speaker in the meeting, while unnamed.
    pub suggested: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Task {
    pub id: String,
    pub text: String,
    pub done: bool,
    pub assignee: Option<String>,
    /// Local date, YYYY-MM-DD.
    #[serde(default)]
    pub due: Option<String>,
}

#[derive(Serialize, Debug)]
pub struct MeetingDetail {
    #[serde(flatten)]
    pub row: MeetingRow,
    pub source: String,
    pub language: Option<String>,
    pub summary_md: Option<String>,
    pub scratchpad_md: String,
    pub transcript_status: String,
    pub speakers_status: String,
    pub summary_status: String,
    pub tasks_status: String,
    pub error: Option<String>,
    pub stt_provider: Option<String>,
    pub template_id: Option<String>,
    pub brain_source: Option<String>,
    pub speakers: Vec<Speaker>,
    pub tasks: Vec<Task>,
    pub tags: Vec<Tag>,
    pub chapters: Vec<Chapter>,
}

/// A topic of the meeting and where in the recording it starts.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Chapter {
    pub title: String,
    pub start_ms: i64,
}

#[derive(Serialize, Debug)]
pub struct SegmentRow {
    pub id: i64,
    pub speaker_id: Option<String>,
    pub speaker_name: String,
    pub channel: Option<i64>,
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
}

/// Transcript as produced by a speech-to-text provider, before it is stored.
#[derive(Debug, Clone, PartialEq)]
pub struct RawSegment {
    pub channel: i64,
    pub speaker: i64,
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
}

pub const STAGES: [&str; 4] = ["transcript", "speakers", "summary", "tasks"];

pub fn create_meeting(conn: &Connection, id: &str, source: &str, audio_path: &str) -> Result<()> {
    let now = now_ms();
    conn.execute(
        "INSERT INTO meetings (id, title, started_at, source, audio_path, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?3, ?3)",
        params![id, default_title(now), now, source, audio_path],
    )?;
    Ok(())
}

fn default_title(_now: i64) -> String {
    "Yeni toplantı".into()
}

pub fn finish_recording(conn: &Connection, id: &str) -> Result<()> {
    let now = now_ms();
    conn.execute(
        "UPDATE meetings SET ended_at = ?2, status = 'queued', updated_at = ?2
         WHERE id = ?1 AND status = 'recording'",
        params![id, now],
    )?;
    Ok(())
}

/// Replaces the meeting's topic sections (none: the column is cleared).
pub fn save_chapters(conn: &Connection, id: &str, chapters: &[Chapter]) -> Result<()> {
    let json = (!chapters.is_empty()).then(|| serde_json::to_string(chapters)).transpose()?;
    conn.execute("UPDATE meetings SET chapters = ?2 WHERE id = ?1", params![id, json])?;
    Ok(())
}

pub fn set_times(conn: &Connection, id: &str, started_at: i64, ended_at: i64) -> Result<()> {
    conn.execute("UPDATE meetings SET started_at = ?2, ended_at = ?3 WHERE id = ?1", params![id, started_at, ended_at])?;
    Ok(())
}

pub fn set_duration(conn: &Connection, id: &str, ms: i64) -> Result<()> {
    conn.execute("UPDATE meetings SET ended_at = started_at + ?2 WHERE id = ?1", params![id, ms])?;
    Ok(())
}

pub fn set_status(conn: &Connection, id: &str, status: &str, error: Option<&str>) -> Result<()> {
    conn.execute(
        "UPDATE meetings SET status = ?2, error = ?3, updated_at = ?4 WHERE id = ?1",
        params![id, status, error, now_ms()],
    )?;
    Ok(())
}

pub fn set_stage(conn: &Connection, id: &str, stage: &str, status: &str) -> Result<()> {
    anyhow::ensure!(STAGES.contains(&stage), "unknown stage {stage}");
    conn.execute(
        &format!("UPDATE meetings SET {stage}_status = ?2, updated_at = ?3 WHERE id = ?1"),
        params![id, status, now_ms()],
    )?;
    Ok(())
}

/// A stage finished: done, unless it was reset (a rerun asked for) while it ran, in which
/// case the queued rerun does it again.
pub fn finish_stage(conn: &Connection, id: &str, stage: &str) -> Result<()> {
    anyhow::ensure!(STAGES.contains(&stage), "unknown stage {stage}");
    conn.execute(
        &format!("UPDATE meetings SET {stage}_status = 'done', updated_at = ?2 WHERE id = ?1 AND {stage}_status = 'running'"),
        params![id, now_ms()],
    )?;
    Ok(())
}

/// All stages ran: ready, unless a rerun was queued meanwhile (status 'queued').
pub fn finish_processing(conn: &Connection, id: &str) -> Result<()> {
    conn.execute(
        "UPDATE meetings SET status = 'ready', error = NULL, updated_at = ?2 WHERE id = ?1 AND status = 'processing'",
        params![id, now_ms()],
    )?;
    Ok(())
}

pub fn stage_status(conn: &Connection, id: &str, stage: &str) -> Result<String> {
    anyhow::ensure!(STAGES.contains(&stage), "unknown stage {stage}");
    Ok(conn.query_row(
        &format!("SELECT {stage}_status FROM meetings WHERE id = ?1"),
        [id],
        |r| r.get(0),
    )?)
}

/// Marks a stage and every later one as pending, so the pipeline reruns from there.
pub fn reset_from(conn: &Connection, id: &str, stage: &str) -> Result<()> {
    let from = STAGES
        .iter()
        .position(|s| *s == stage)
        .context("unknown stage")?;
    for s in &STAGES[from..] {
        set_stage(conn, id, s, "pending")?;
    }
    set_status(conn, id, "queued", None)
}

pub fn audio_path(conn: &Connection, id: &str) -> Result<Option<String>> {
    Ok(
        conn.query_row("SELECT audio_path FROM meetings WHERE id = ?1", [id], |r| {
            r.get(0)
        })?,
    )
}

/// Home list. `query` searches transcripts (FTS), titles and summaries; `tag_id` filters by tag.
pub fn list_meetings(
    conn: &Connection,
    query: Option<&str>,
    tag_id: Option<&str>,
    limit: i64,
) -> Result<Vec<MeetingRow>> {
    let q = query.map(str::trim).filter(|q| !q.is_empty());
    let mut sql = String::from(
        "SELECT m.id, m.title, m.started_at, m.ended_at, m.status, m.short_summary FROM meetings m
         WHERE (?3 IS NULL OR m.id IN (SELECT meeting_id FROM meeting_tags WHERE tag_id = ?3))",
    );
    if q.is_some() {
        sql.push_str(
            " AND (m.id IN (SELECT s.meeting_id FROM segments s JOIN segments_fts f ON f.rowid = s.id
                            WHERE segments_fts MATCH ?1)
                   OR m.title LIKE ?2 OR m.summary_md LIKE ?2)",
        );
    }
    sql.push_str(" ORDER BY m.started_at DESC LIMIT ?4");
    let mut st = conn.prepare(&sql)?;
    let fts = q.map(fts_query).unwrap_or_default();
    let like = q.map(|q| format!("%{q}%")).unwrap_or_default();
    let rows = st.query_map(params![fts, like, tag_id, limit], |r| {
        Ok(MeetingRow {
            id: r.get(0)?,
            title: r.get(1)?,
            started_at: r.get(2)?,
            ended_at: r.get(3)?,
            status: r.get(4)?,
            short_summary: r.get(5)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// For a search: per meeting, the best matching bit of its transcript (a few words around the hit).
pub fn search_snippets(conn: &Connection, query: &str) -> Result<std::collections::HashMap<String, String>> {
    let q = query.trim();
    let mut out = std::collections::HashMap::new();
    // One letter matches nearly every segment: costly on each keystroke and no help to read.
    if q.chars().count() < 2 {
        return Ok(out);
    }
    let mut st = conn.prepare(
        "SELECT s.meeting_id, snippet(segments_fts, 0, '', '', '…', 12) FROM segments_fts
         JOIN segments s ON s.id = segments_fts.rowid WHERE segments_fts MATCH ?1 ORDER BY rank LIMIT 2000",
    )?;
    let rows = st.query_map([fts_query(q)], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    for row in rows {
        let (id, snip) = row?;
        out.entry(id).or_insert(snip);
    }
    Ok(out)
}

/// User text -> safe FTS5 query: every word quoted, prefix match, all words required.
pub fn fts_query(q: &str) -> String {
    q.split_whitespace()
        .map(|w| format!("\"{}\"*", w.replace('"', "")))
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn get_meeting(conn: &Connection, id: &str) -> Result<Option<MeetingDetail>> {
    let detail = conn
        .query_row(
            "SELECT id, title, started_at, ended_at, status, short_summary, source, language,
                    summary_md, scratchpad_md, transcript_status, speakers_status, summary_status,
                    tasks_status, error, stt_provider, template_id, brain_source, chapters
             FROM meetings WHERE id = ?1",
            [id],
            |r| {
                Ok(MeetingDetail {
                    row: MeetingRow {
                        id: r.get(0)?,
                        title: r.get(1)?,
                        started_at: r.get(2)?,
                        ended_at: r.get(3)?,
                        status: r.get(4)?,
                        short_summary: r.get(5)?,
                    },
                    source: r.get(6)?,
                    language: r.get(7)?,
                    summary_md: r.get(8)?,
                    scratchpad_md: r.get(9)?,
                    transcript_status: r.get(10)?,
                    speakers_status: r.get(11)?,
                    summary_status: r.get(12)?,
                    tasks_status: r.get(13)?,
                    error: r.get(14)?,
                    stt_provider: r.get(15)?,
                    template_id: r.get(16)?,
                    brain_source: r.get(17)?,
                    speakers: vec![],
                    tasks: vec![],
                    tags: vec![],
                    chapters: r
                        .get::<_, Option<String>>(18)?
                        .and_then(|j| serde_json::from_str(&j).ok())
                        .unwrap_or_default(),
                })
            },
        )
        .optional()?;
    let Some(mut d) = detail else { return Ok(None) };
    d.speakers = speakers(conn, id)?;
    d.tasks = tasks(conn, id)?;
    d.tags = meeting_tags(conn, id)?;
    Ok(Some(d))
}

/// Channel 0 is your own mic only in an online meeting; in a room or a phone recording
/// everyone is on channel 0.
fn speaker_name(person: Option<String>, online: bool, channel: i64, label: i64) -> (String, bool) {
    match person {
        Some(n) => (n, true),
        None if online && channel == 0 => ("Sen".into(), false),
        None => (format!("Konuşmacı {}", label + 1), false),
    }
}

pub fn speakers(conn: &Connection, meeting_id: &str) -> Result<Vec<Speaker>> {
    let mut st = conn.prepare(
        "SELECT s.id, s.channel, s.label, p.name, s.clip_start_ms, s.clip_end_ms, m.source = 'online', s.suggested_name
         FROM speakers s LEFT JOIN people p ON p.id = s.person_id JOIN meetings m ON m.id = s.meeting_id
         WHERE s.meeting_id = ?1 ORDER BY s.channel, s.label",
    )?;
    let rows = st.query_map([meeting_id], |r| {
        let (channel, label): (i64, i64) = (r.get(1)?, r.get(2)?);
        let (name, named) = speaker_name(r.get(3)?, r.get(6)?, channel, label);
        Ok(Speaker {
            id: r.get(0)?,
            channel,
            label,
            name,
            named,
            clip_start_ms: r.get(4)?,
            clip_end_ms: r.get(5)?,
            suggested: if named { None } else { r.get(7)? },
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

pub fn tasks(conn: &Connection, meeting_id: &str) -> Result<Vec<Task>> {
    let mut st = conn.prepare(
        "SELECT t.id, t.text, t.done, coalesce(p.name, t.assignee_name), t.due FROM tasks t LEFT JOIN people p ON p.id = t.assignee_id
         WHERE t.meeting_id = ?1 ORDER BY t.position, t.created_at",
    )?;
    let rows = st.query_map([meeting_id], |r| {
        Ok(Task {
            id: r.get(0)?,
            text: r.get(1)?,
            done: r.get(2)?,
            assignee: r.get(3)?,
            due: r.get(4)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

pub fn transcript(conn: &Connection, meeting_id: &str) -> Result<Vec<SegmentRow>> {
    let mut st = conn.prepare(
        "SELECT g.id, g.speaker_id, s.channel, s.label, p.name, g.start_ms, g.end_ms, g.text, m.source = 'online'
         FROM segments g
         JOIN meetings m ON m.id = g.meeting_id
         LEFT JOIN speakers s ON s.id = g.speaker_id
         LEFT JOIN people p ON p.id = s.person_id
         WHERE g.meeting_id = ?1 ORDER BY g.start_ms, g.id",
    )?;
    let rows = st.query_map([meeting_id], |r| {
        let channel: Option<i64> = r.get(2)?;
        let label: Option<i64> = r.get(3)?;
        let (speaker_name, _) = speaker_name(r.get(4)?, r.get(8)?, channel.unwrap_or(1), label.unwrap_or(0));
        Ok(SegmentRow {
            id: r.get(0)?,
            speaker_id: r.get(1)?,
            speaker_name,
            channel,
            start_ms: r.get(5)?,
            end_ms: r.get(6)?,
            text: r.get(7)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// Replaces the transcript and speakers of a meeting in one transaction (safe to retry).
/// Each speaker's clip is its longest segment, capped at 10 s.
pub fn replace_transcript(
    conn: &mut Connection,
    meeting_id: &str,
    provider: &str,
    language: Option<&str>,
    segs: &[RawSegment],
) -> Result<()> {
    let tx = conn.transaction()?;
    let now = now_ms();
    tx.execute("DELETE FROM segments WHERE meeting_id = ?1", [meeting_id])?;
    tx.execute("DELETE FROM speakers WHERE meeting_id = ?1", [meeting_id])?;
    let mut ids: std::collections::HashMap<(i64, i64), (String, i64, i64)> = Default::default();
    for s in segs {
        ids.entry((s.channel, s.speaker)).or_insert_with(|| (new_id(), 0, 0));
    }
    // The clip is the speaker's longest stretch (1 s or more) with nobody else talking over it,
    // or their longest turn if they never had one.
    for ((ch, sp), e) in ids.iter_mut() {
        let (own, others): (Vec<_>, Vec<_>) = segs
            .iter()
            .filter(|s| s.channel == *ch)
            .partition(|s| s.speaker == *sp);
        let span = |s: &&RawSegment| (s.start_ms, s.end_ms);
        let own: Vec<_> = own.iter().map(span).collect();
        let solo = solo_spans(&own, &others.iter().map(span).collect::<Vec<_>>());
        let longest = |v: &[(i64, i64)]| v.iter().copied().max_by_key(|(a, b)| b - a);
        let (a, b) = longest(&solo)
            .filter(|(a, b)| b - a >= 1000)
            .or(longest(&own))
            .unwrap_or_default();
        (e.1, e.2) = (a, b.min(a + 10_000));
    }
    for ((channel, label), (id, a, b)) in &ids {
        tx.execute(
            "INSERT INTO speakers (id, meeting_id, channel, label, clip_start_ms, clip_end_ms, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
            params![id, meeting_id, channel, label, a, b, now],
        )?;
    }
    {
        let mut ins = tx.prepare(
            "INSERT INTO segments (meeting_id, speaker_id, start_ms, end_ms, text) VALUES (?1, ?2, ?3, ?4, ?5)",
        )?;
        for s in segs {
            ins.execute(params![
                meeting_id,
                ids[&(s.channel, s.speaker)].0,
                s.start_ms,
                s.end_ms,
                s.text
            ])?;
        }
    }
    tx.execute(
        "UPDATE meetings SET stt_provider = ?2, language = COALESCE(?3, language), updated_at = ?4 WHERE id = ?1",
        params![meeting_id, provider, language, now],
    )?;
    tx.commit()?;
    Ok(())
}

/// The parts of `own` where none of `others` is talking: overlapped speech mixes voices,
/// so clips and voiceprints are taken from these.
pub fn solo_spans(own: &[(i64, i64)], others: &[(i64, i64)]) -> Vec<(i64, i64)> {
    let mut out = Vec::new();
    for &(mut a, b) in own {
        let mut cuts: Vec<_> = others.iter().filter(|o| o.0 < b && o.1 > a).copied().collect();
        cuts.sort();
        for (oa, ob) in cuts {
            if oa > a {
                out.push((a, oa));
            }
            a = a.max(ob);
        }
        if a < b {
            out.push((a, b));
        }
    }
    out
}

/// Speaker Memory, simple form: a speaker on your own mic channel is you, if you have named yourself before.
/// Online meetings only: in a room (or on a phone) everyone talks into the one mic.
pub fn auto_match_speakers(conn: &Connection, meeting_id: &str) -> Result<()> {
    let source: String = conn.query_row("SELECT source FROM meetings WHERE id = ?1", [meeting_id], |r| r.get(0))?;
    if source != "online" {
        return Ok(());
    }
    let me: Option<String> = conn
        .query_row(
            "SELECT s.person_id FROM speakers s WHERE s.channel = 0 AND s.person_id IS NOT NULL
             ORDER BY s.updated_at DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(me) = me {
        conn.execute(
            "UPDATE speakers SET person_id = ?2, match = 'auto', updated_at = ?3
             WHERE meeting_id = ?1 AND channel = 0 AND person_id IS NULL",
            params![meeting_id, me, now_ms()],
        )?;
    }
    Ok(())
}

/// A transcript line was someone else: moves it to `speaker_id`, or with None to a new speaker
/// of the same channel (one the diarization missed). A speaker left with no lines goes.
/// Returns the speaker the line now belongs to.
/// `meeting` is checked: segment ids are per-database row ids, so a line id from another library
/// (a desktop meeting not yet uploaded) must not touch whichever meeting has that id here.
pub fn set_segment_speaker(conn: &mut Connection, meeting: &str, segment_id: i64, speaker_id: Option<&str>) -> Result<String> {
    let tx = conn.transaction()?;
    let (meeting, channel, start, end): (String, i64, i64, i64) = tx
        .query_row(
            "SELECT g.meeting_id, coalesce(s.channel, 0), g.start_ms, g.end_ms FROM segments g LEFT JOIN speakers s ON s.id = g.speaker_id
             WHERE g.id = ?1 AND g.meeting_id = ?2",
            params![segment_id, meeting],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?
        .context("satır yok")?;
    let target = match speaker_id {
        Some(s) => {
            // Only a speaker of the same meeting.
            tx.query_row("SELECT id FROM speakers WHERE id = ?1 AND meeting_id = ?2", params![s, meeting], |r| r.get::<_, String>(0))
                .optional()?
                .context("bu toplantıda böyle bir konuşmacı yok")?
        }
        None => {
            let id = new_id();
            let label: i64 = tx.query_row(
                "SELECT coalesce(max(label), -1) + 1 FROM speakers WHERE meeting_id = ?1 AND channel = ?2",
                params![meeting, channel],
                |r| r.get(0),
            )?;
            // The line itself is the sample played when naming the new voice.
            tx.execute(
                "INSERT INTO speakers (id, meeting_id, channel, label, clip_start_ms, clip_end_ms, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
                params![id, meeting, channel, label, start, end, now_ms()],
            )?;
            id
        }
    };
    tx.execute("UPDATE segments SET speaker_id = ?2 WHERE id = ?1", params![segment_id, target])?;
    tx.execute(
        "DELETE FROM speakers WHERE meeting_id = ?1
           AND id NOT IN (SELECT speaker_id FROM segments WHERE meeting_id = ?1 AND speaker_id IS NOT NULL)",
        [&meeting],
    )?;
    tx.commit()?;
    Ok(target)
}

pub fn name_speaker(conn: &Connection, speaker_id: &str, name: &str) -> Result<()> {
    let name = name.trim();
    anyhow::ensure!(!name.is_empty(), "isim boş olamaz");
    let person = person_id(conn, name)?;
    conn.execute(
        "UPDATE speakers SET person_id = ?2, match = 'manual', updated_at = ?3 WHERE id = ?1",
        params![speaker_id, person, now_ms()],
    )?;
    // Tasks the notes gave to this name before anyone was called that now belong to the person.
    conn.execute(
        "UPDATE tasks SET assignee_id = ?2 WHERE assignee_id IS NULL AND assignee_name = ?3 COLLATE TR
         AND meeting_id = (SELECT meeting_id FROM speakers WHERE id = ?1)",
        params![speaker_id, person, name],
    )?;
    Ok(())
}

fn person_id(conn: &Connection, name: &str) -> Result<String> {
    if let Some(id) = conn
        .query_row(
            "SELECT id FROM people WHERE name = ?1 COLLATE TR ORDER BY name = ?1 DESC",
            [name],
            |r| r.get(0),
        )
        .optional()?
    {
        return Ok(id);
    }
    let id = new_id();
    let now = now_ms();
    conn.execute(
        "INSERT INTO people (id, name, created_at, updated_at) VALUES (?1, ?2, ?3, ?3)",
        params![id, name, now],
    )?;
    Ok(id)
}

/// (audio path, channel, clip start, clip end) for playing one speaker's sample.
pub fn clip_info(conn: &Connection, speaker_id: &str) -> Result<(String, i64, i64, i64)> {
    Ok(conn.query_row(
        "SELECT m.audio_path, s.channel, COALESCE(s.clip_start_ms, 0), COALESCE(s.clip_end_ms, 0)
         FROM speakers s JOIN meetings m ON m.id = s.meeting_id WHERE s.id = ?1",
        [speaker_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?)
}

pub fn people(conn: &Connection) -> Result<Vec<String>> {
    let mut st = conn.prepare("SELECT name FROM people ORDER BY updated_at DESC")?;
    let rows = st.query_map([], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

#[derive(Serialize, Debug, PartialEq)]
pub struct PersonRow {
    pub name: String,
    pub meetings: i64,
    pub last_met: Option<i64>,
    pub open_tasks: i64,
}

/// Everyone named in the library: in how many meetings, when last, and their open tasks.
pub fn people_overview(conn: &Connection) -> Result<Vec<PersonRow>> {
    let mut st = conn.prepare(
        "SELECT p.name,
                (SELECT COUNT(DISTINCT s.meeting_id) FROM speakers s WHERE s.person_id = p.id),
                (SELECT MAX(m.started_at) FROM speakers s JOIN meetings m ON m.id = s.meeting_id WHERE s.person_id = p.id),
                (SELECT COUNT(*) FROM tasks t WHERE t.done = 0 AND (t.assignee_id = p.id
                   OR (t.assignee_id IS NULL AND t.assignee_name = p.name COLLATE TR)))
         FROM people p ORDER BY 3 IS NULL, 3 DESC, p.name",
    )?;
    let rows = st.query_map([], |r| Ok(PersonRow { name: r.get(0)?, meetings: r.get(1)?, last_met: r.get(2)?, open_tasks: r.get(3)? }))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// Renames a person. To a name someone else already has, it merges them: speakers and tasks
/// move to that person and the duplicate goes (with its voiceprint). Tasks that only carry the
/// old name as heard in a meeting join them too. Returns the kept person's (id, stored name).
pub fn rename_person(conn: &mut Connection, from: &str, to: &str) -> Result<(String, String)> {
    let to = to.trim();
    anyhow::ensure!(!to.is_empty(), "isim boş olamaz");
    let tx = conn.transaction()?;
    let (src, old): (String, String) = tx
        .query_row("SELECT id, name FROM people WHERE name = ?1 COLLATE TR ORDER BY name = ?1 DESC", [from.trim()], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?
        .context("kişi bulunamadı")?;
    let dst: Option<String> = tx
        .query_row("SELECT id FROM people WHERE name = ?1 COLLATE TR AND id <> ?2 ORDER BY name = ?1 DESC", [to, src.as_str()], |r| r.get(0))
        .optional()?;
    let kept = match dst {
        None => {
            tx.execute("UPDATE people SET name = ?2, updated_at = ?3 WHERE id = ?1", params![src, to, now_ms()])?;
            src
        }
        Some(dst) => {
            tx.execute("UPDATE speakers SET person_id = ?2 WHERE person_id = ?1", [&src, &dst])?;
            tx.execute("UPDATE tasks SET assignee_id = ?2 WHERE assignee_id = ?1", [&src, &dst])?;
            tx.execute("DELETE FROM people WHERE id = ?1", [&src])?;
            dst
        }
    };
    tx.execute(
        "UPDATE tasks SET assignee_id = ?1 WHERE assignee_id IS NULL AND assignee_name = ?2 COLLATE TR",
        [&kept, &old],
    )?;
    let name = tx.query_row("SELECT name FROM people WHERE id = ?1", [&kept], |r| r.get(0))?;
    tx.commit()?;
    Ok((kept, name))
}

/// The meetings a person spoke in, newest first.
pub fn person_meetings(conn: &Connection, name: &str) -> Result<Vec<MeetingRow>> {
    let mut st = conn.prepare(
        "SELECT m.id, m.title, m.started_at, m.ended_at, m.status, m.short_summary FROM meetings m
         WHERE m.id IN (SELECT s.meeting_id FROM speakers s JOIN people p ON p.id = s.person_id WHERE p.name = ?1 COLLATE TR)
         ORDER BY m.started_at DESC LIMIT 500",
    )?;
    let rows = st.query_map([name.trim()], |r| {
        Ok(MeetingRow { id: r.get(0)?, title: r.get(1)?, started_at: r.get(2)?, ended_at: r.get(3)?, status: r.get(4)?, short_summary: r.get(5)? })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

#[derive(Deserialize, Debug, Clone, PartialEq)]
pub struct NewTask {
    pub text: String,
    pub assignee: Option<String>,
    #[serde(default)]
    pub due: Option<String>,
}

/// A YYYY-MM-DD date, or None.
pub fn valid_due(due: Option<&str>) -> Option<String> {
    let d = due?.trim();
    let b = d.as_bytes();
    let ok = b.len() == 10 && b[4] == b'-' && b[7] == b'-' && d.chars().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit());
    if !ok {
        return None;
    }
    // A real calendar day: "2026-02-30" would break calendars that import the tasks.
    let (y, m, day): (u32, u32, u32) = (d[..4].parse().ok()?, d[5..7].parse().ok()?, d[8..].parse().ok()?);
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let last = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => 0,
    };
    (1..=last).contains(&day).then(|| d.to_string())
}

#[test]
fn turkish_names_match_whatever_the_case() {
    let c = memory();
    for (a, b) in [("İrem", "irem"), ("Işıl", "ışıl"), ("ÇAĞLA", "çağla"), ("ALİ", "Ali"), ("İsmail", "Ismail"), ("Irmak", "irmak")] {
        assert_eq!(person_id(&c, a).unwrap(), person_id(&c, b).unwrap(), "{a} / {b}");
    }
    assert_ne!(person_id(&c, "Ayşe").unwrap(), person_id(&c, "Ayse").unwrap()); // only case folds, not letters
}

#[test]
fn old_duplicate_names_pick_the_exact_spelling() {
    let mut c = memory();
    for (id, name) in [("p1", "irem"), ("p2", "İrem")] {
        c.execute("INSERT INTO people (id, name, created_at, updated_at) VALUES (?1, ?2, 0, 0)", [id, name]).unwrap();
    }
    assert_eq!(person_id(&c, "İrem").unwrap(), "p2");
    assert_eq!(person_id(&c, "irem").unwrap(), "p1");
    rename_person(&mut c, "İrem", "İrem Kaya").unwrap();
    let name: String = c.query_row("SELECT name FROM people WHERE id = 'p2'", [], |r| r.get(0)).unwrap();
    assert_eq!(name, "İrem Kaya");
}

#[test]
fn due_dates_are_real_days() {
    for ok in ["2026-12-31", "2028-02-29", "2000-02-29", " 2026-01-01 "] {
        assert!(valid_due(Some(ok)).is_some(), "{ok}");
    }
    for bad in ["2026-02-29", "1900-02-29", "2026-13-01", "2026-04-31", "2026-00-10", "2026-01-00", "26-1-1", "yarın"] {
        assert!(valid_due(Some(bad)).is_none(), "{bad}");
    }
}

pub fn set_task_due(conn: &Connection, id: &str, due: Option<&str>) -> Result<()> {
    let n = conn.execute(
        "UPDATE tasks SET due = ?2, updated_at = ?3 WHERE id = ?1",
        params![id, valid_due(due), now_ms()],
    )?;
    anyhow::ensure!(n == 1, "görev bulunamadı");
    Ok(())
}

/// The local calendar date (YYYY-MM-DD) and weekday (0 = Sunday) of a time in ms.
pub fn local_date(conn: &Connection, ms: i64) -> Result<(String, i64)> {
    Ok(conn.query_row(
        "SELECT date(?1 / 1000, 'unixepoch', 'localtime'), CAST(strftime('%w', ?1 / 1000, 'unixepoch', 'localtime') AS INTEGER)",
        [ms],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?)
}

/// Keeps the notes step's names for this meeting's unnamed speakers, by their shown label.
pub fn suggest_speaker_names(conn: &Connection, meeting_id: &str, names: &[(String, String)]) -> Result<()> {
    conn.execute("UPDATE speakers SET suggested_name = NULL WHERE meeting_id = ?1", [meeting_id])?;
    for s in speakers(conn, meeting_id)?.into_iter().filter(|s| !s.named) {
        if let Some((_, name)) = names.iter().find(|(label, name)| *label == s.name && !name.trim().is_empty()) {
            conn.execute("UPDATE speakers SET suggested_name = ?2 WHERE id = ?1", params![s.id, name.trim()])?;
        }
    }
    Ok(())
}

pub fn save_notes(
    conn: &mut Connection,
    meeting_id: &str,
    title: &str,
    short_summary: &str,
    summary_md: &str,
    new_tasks: &[NewTask],
) -> Result<()> {
    let tx = conn.transaction()?;
    let now = now_ms();
    tx.execute(
        // A title typed during the recording stays on the first notes; rewriting the notes replaces it.
        "UPDATE meetings SET title = CASE WHEN summary_md IS NULL AND title <> ?6 THEN title ELSE ?2 END,
           short_summary = ?3, summary_md = ?4, updated_at = ?5 WHERE id = ?1",
        params![meeting_id, title, short_summary, summary_md, now, default_title(0)],
    )?;
    tx.execute("DELETE FROM tasks WHERE meeting_id = ?1", [meeting_id])?;
    for (i, t) in new_tasks.iter().enumerate() {
        let assignee = match t
            .assignee
            .as_deref()
            .map(str::trim)
            .filter(|a| !a.is_empty())
        {
            Some(a) => tx
                .query_row(
                    "SELECT id FROM people WHERE name = ?1 COLLATE TR ORDER BY name = ?1 DESC",
                    [a],
                    |r| r.get(0),
                )
                .optional()?,
            None => None::<String>,
        };
        tx.execute(
            "INSERT INTO tasks (id, meeting_id, text, assignee_id, position, created_at, updated_at, due, assignee_name)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, ?7, ?8)",
            params![new_id(), meeting_id, t.text, assignee, i as i64, now, valid_due(t.due.as_deref()), t.assignee.as_deref().map(str::trim).filter(|a| !a.is_empty())],
        )?;
    }
    tx.commit()?;
    Ok(())
}

pub fn set_task_done(conn: &Connection, id: &str, done: bool) -> Result<()> {
    let n = conn.execute(
        "UPDATE tasks SET done = ?2, updated_at = ?3 WHERE id = ?1",
        params![id, done, now_ms()],
    )?;
    anyhow::ensure!(n == 1, "görev bulunamadı");
    Ok(())
}

pub fn add_task(conn: &Connection, meeting_id: &str, text: &str) -> Result<String> {
    let text = text.trim();
    anyhow::ensure!(!text.is_empty(), "görev boş");
    let id = new_id();
    let now = now_ms();
    conn.execute(
        "INSERT INTO tasks (id, meeting_id, text, position, created_at, updated_at)
         VALUES (?1, ?2, ?3, (SELECT COALESCE(MAX(position), -1) + 1 FROM tasks WHERE meeting_id = ?2), ?4, ?4)",
        params![id, meeting_id, text, now],
    )?;
    Ok(id)
}

/// Empty text deletes the task.
pub fn edit_task(conn: &Connection, id: &str, text: &str) -> Result<()> {
    if text.trim().is_empty() {
        conn.execute("DELETE FROM tasks WHERE id = ?1", [id])?;
    } else {
        conn.execute(
            "UPDATE tasks SET text = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, text.trim(), now_ms()],
        )?;
    }
    Ok(())
}

/// Who a task is for. A known person is linked (their page counts it); any other name is kept
/// as written, like a name the notes heard. Empty or None: nobody.
pub fn set_task_assignee(conn: &Connection, id: &str, name: Option<&str>) -> Result<()> {
    let name = name.map(str::trim).filter(|n| !n.is_empty());
    let person: Option<String> = match name {
        Some(n) => conn.query_row("SELECT id FROM people WHERE name = ?1 COLLATE TR ORDER BY name = ?1 DESC", [n], |r| r.get(0)).optional()?,
        None => None,
    };
    let changed = conn.execute(
        "UPDATE tasks SET assignee_id = ?2, assignee_name = ?3, updated_at = ?4 WHERE id = ?1",
        params![id, person, name, now_ms()],
    )?;
    anyhow::ensure!(changed == 1, "görev yok");
    Ok(())
}

pub fn update_text_field(conn: &Connection, id: &str, field: &str, value: &str) -> Result<()> {
    let col = match field {
        "title" => "title",
        "summary_md" => "summary_md",
        "scratchpad_md" => "scratchpad_md",
        _ => anyhow::bail!("field not editable: {field}"),
    };
    conn.execute(
        &format!("UPDATE meetings SET {col} = ?2, updated_at = ?3 WHERE id = ?1"),
        params![id, value, now_ms()],
    )?;
    Ok(())
}

pub fn delete_meeting(conn: &Connection, id: &str) -> Result<Option<String>> {
    let path = audio_path(conn, id).ok().flatten();
    conn.execute("DELETE FROM meetings WHERE id = ?1", [id])?;
    Ok(path)
}

// ---------- Moving a meeting to another library (desktop -> account) ----------

/// One meeting's rows (meeting, speakers with their names, transcript, tasks, tags), without
/// its audio, so another library can take it over as it is.
pub fn export_meeting(conn: &Connection, id: &str) -> Result<serde_json::Value> {
    use rusqlite::types::ValueRef;
    let rows = |sql: &str| -> Result<Vec<serde_json::Value>> {
        let mut st = conn.prepare(sql)?;
        let cols: Vec<String> = st.column_names().map(|c| c.to_string()).collect();
        let rows = st.query_map([id], |r| {
            let mut m = serde_json::Map::new();
            for (i, c) in cols.iter().enumerate() {
                let v = match r.get_ref(i)? {
                    ValueRef::Integer(n) => n.into(),
                    ValueRef::Real(f) => f.into(),
                    ValueRef::Text(t) => String::from_utf8_lossy(t).into(),
                    ValueRef::Null | ValueRef::Blob(_) => serde_json::Value::Null,
                };
                m.insert(c.clone(), v);
            }
            Ok(serde_json::Value::Object(m))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    };
    Ok(serde_json::json!({
        "meeting": rows("SELECT * FROM meetings WHERE id = ?1")?.pop().context("toplantı yok")?,
        "speakers": rows("SELECT s.*, p.name AS person FROM speakers s LEFT JOIN people p ON p.id = s.person_id WHERE s.meeting_id = ?1")?,
        "segments": rows("SELECT speaker_id, start_ms, end_ms, text FROM segments WHERE meeting_id = ?1 ORDER BY id")?,
        // Only a linked person: the import creates people from this name.
        "tasks": rows("SELECT t.*, p.name AS assignee FROM tasks t LEFT JOIN people p ON p.id = t.assignee_id WHERE t.meeting_id = ?1")?,
        "tags": rows("SELECT t.name, t.color FROM tags t JOIN meeting_tags mt ON mt.tag_id = t.id WHERE mt.meeting_id = ?1")?,
    }))
}

/// Adds an `export_meeting` result to this library, its audio at `audio_dir/<id>.wav`.
/// Returns that path, or None if the meeting is already here (a retried move).
/// The export comes from a client: ids are checked and only the table's own columns are written.
#[allow(dead_code)] // used by the server, which shares this file
pub fn import_meeting(conn: &mut Connection, ex: &serde_json::Value, audio_dir: &Path) -> Result<Option<String>> {
    use serde_json::Value;
    let safe = |v: &Value| v.as_str().filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')).map(str::to_string);
    let id = safe(&ex["meeting"]["id"]).context("geçersiz toplantı kimliği")?;
    let audio = audio_dir.join(format!("{id}.wav")).to_string_lossy().into_owned();
    let tx = conn.transaction()?;
    if tx.query_row("SELECT 1 FROM meetings WHERE id = ?1", [&id], |_| Ok(())).optional()?.is_some() {
        return Ok(None);
    }
    let insert = |table: &str, row: &Value, set: &[(&str, Value)]| -> Result<()> {
        let cols: Vec<String> = tx
            .prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let mut row = row.as_object().context("geçersiz satır")?.clone();
        for (k, v) in set {
            row.insert(k.to_string(), v.clone());
        }
        row.retain(|k, _| cols.contains(k));
        let vals: Vec<rusqlite::types::Value> = row
            .values()
            .map(|v| match v {
                Value::Number(n) if n.is_i64() => n.as_i64().unwrap().into(),
                Value::Number(n) => n.as_f64().unwrap_or_default().into(),
                Value::String(s) => s.clone().into(),
                Value::Bool(b) => i64::from(*b).into(),
                _ => rusqlite::types::Value::Null,
            })
            .collect();
        let names = row.keys().map(|k| format!("\"{k}\"")).collect::<Vec<_>>().join(", ");
        let marks = vec!["?"; vals.len()].join(", ");
        tx.execute(&format!("INSERT INTO {table} ({names}) VALUES ({marks})"), rusqlite::params_from_iter(vals))?;
        Ok(())
    };
    let person = |name: &Value| -> Result<Value> {
        Ok(match name.as_str().map(str::trim).filter(|n| !n.is_empty()) {
            Some(n) => person_id(&tx, n)?.into(),
            None => Value::Null,
        })
    };
    let list = |k: &str| ex[k].as_array().cloned().unwrap_or_default();
    insert("meetings", &ex["meeting"], &[("id", id.clone().into()), ("audio_path", audio.clone().into()), ("template_id", Value::Null), ("brain_source", Value::Null)])?;
    for s in list("speakers") {
        let sid = safe(&s["id"]).context("geçersiz konuşmacı")?;
        insert("speakers", &s, &[("id", sid.into()), ("meeting_id", id.clone().into()), ("person_id", person(&s["person"])?), ("embedding", Value::Null)])?;
    }
    for s in list("segments") {
        insert("segments", &s, &[("meeting_id", id.clone().into())])?;
    }
    for t in list("tasks") {
        let tid = safe(&t["id"]).context("geçersiz görev")?;
        insert("tasks", &t, &[("id", tid.into()), ("meeting_id", id.clone().into()), ("assignee_id", person(&t["assignee"])?)])?;
    }
    for t in list("tags") {
        tag_meeting(&tx, &id, t["name"].as_str().unwrap_or_default(), t["color"].as_str().unwrap_or("gray"))?;
    }
    tx.commit()?;
    Ok(Some(audio))
}

/// Meetings the app must pick up after a restart: still "recording" (crashed) or waiting/processing.
pub fn unfinished(conn: &Connection) -> Result<Vec<(String, String)>> {
    let mut st = conn.prepare(
        "SELECT id, status FROM meetings WHERE status IN ('recording','queued','processing') ORDER BY started_at",
    )?;
    let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

pub fn vocabulary(conn: &Connection) -> Result<Vec<String>> {
    let mut st = conn.prepare("SELECT term FROM vocabulary ORDER BY term")?;
    let rows = st.query_map([], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

pub fn meeting_for_prompt(conn: &Connection, id: &str) -> Result<(String, String, i64)> {
    Ok(conn.query_row(
        "SELECT title, scratchpad_md, started_at FROM meetings WHERE id = ?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?)
}

/// Replaces text everywhere in one meeting (title, summary, transcript, tasks).
/// Typical use: fix a name the transcription misheard. Case-sensitive. Returns changed rows.
pub fn replace_in_meeting(
    conn: &mut Connection,
    id: &str,
    find: &str,
    replace: &str,
) -> Result<usize> {
    anyhow::ensure!(!find.is_empty(), "aranan metin boş");
    let tx = conn.transaction()?;
    let now = now_ms();
    let mut n = tx.execute(
        "UPDATE meetings SET title = replace(title, ?2, ?3), summary_md = replace(summary_md, ?2, ?3),
           short_summary = replace(short_summary, ?2, ?3), updated_at = ?4
         WHERE id = ?1 AND (instr(title, ?2) OR instr(COALESCE(summary_md, ''), ?2) OR instr(COALESCE(short_summary, ''), ?2))",
        params![id, find, replace, now],
    )?;
    n += tx.execute(
        "UPDATE segments SET text = replace(text, ?2, ?3) WHERE meeting_id = ?1 AND instr(text, ?2)",
        params![id, find, replace],
    )?;
    n += tx.execute(
        "UPDATE tasks SET text = replace(text, ?2, ?3), updated_at = ?4 WHERE meeting_id = ?1 AND instr(text, ?2)",
        params![id, find, replace, now],
    )?;
    tx.commit()?;
    Ok(n)
}

#[derive(Serialize, Debug)]
pub struct TaskWithMeeting {
    #[serde(flatten)]
    pub task: Task,
    pub meeting_id: Option<String>,
    pub meeting_title: Option<String>,
    pub meeting_started_at: Option<i64>,
}

pub fn all_tasks(conn: &Connection, include_done: bool) -> Result<Vec<TaskWithMeeting>> {
    let mut st = conn.prepare(
        "SELECT t.id, t.text, t.done, coalesce(p.name, t.assignee_name), m.id, m.title, m.started_at, t.due
         FROM tasks t LEFT JOIN people p ON p.id = t.assignee_id LEFT JOIN meetings m ON m.id = t.meeting_id
         WHERE ?1 OR t.done = 0
         ORDER BY t.done, t.due IS NULL, t.due, m.started_at DESC, t.position LIMIT 1000",
    )?;
    let rows = st.query_map([include_done], |r| {
        Ok(TaskWithMeeting {
            task: Task {
                id: r.get(0)?,
                text: r.get(1)?,
                done: r.get(2)?,
                assignee: r.get(3)?,
                due: r.get(7)?,
            },
            meeting_id: r.get(4)?,
            meeting_title: r.get(5)?,
            meeting_started_at: r.get(6)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

pub fn add_vocabulary(conn: &Connection, term: &str) -> Result<()> {
    let term = term.trim();
    anyhow::ensure!(
        (1..=100).contains(&term.chars().count()),
        "kelime 1-100 karakter olmalı"
    );
    conn.execute(
        "INSERT OR IGNORE INTO vocabulary (id, term, created_at) VALUES (?1, ?2, ?3)",
        params![new_id(), term, now_ms()],
    )?;
    Ok(())
}

pub fn remove_vocabulary(conn: &Connection, term: &str) -> Result<()> {
    conn.execute("DELETE FROM vocabulary WHERE term = ?1", [term])?;
    Ok(())
}

// ---------- Templates ----------

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Section {
    pub title: String,
    pub instructions: String,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct TemplateRow {
    pub id: String,
    pub title: String,
    pub context: String,
    pub sections: Vec<Section>,
    pub built_in: bool,
}

pub fn templates(conn: &Connection) -> Result<Vec<TemplateRow>> {
    let mut st = conn.prepare(
        "SELECT id, title, context, sections, built_in FROM templates ORDER BY built_in DESC, title",
    )?;
    let rows = st.query_map([], |r| {
        let sections: String = r.get(3)?;
        Ok(TemplateRow {
            id: r.get(0)?,
            title: r.get(1)?,
            context: r.get(2)?,
            sections: serde_json::from_str(&sections).unwrap_or_default(),
            built_in: r.get(4)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

pub fn template(conn: &Connection, id: &str) -> Result<Option<TemplateRow>> {
    Ok(templates(conn)?.into_iter().find(|t| t.id == id))
}

/// Creates (empty id) or updates a user template. Built-ins are read-only: duplicate them instead.
/// Sections missing a title or instructions are dropped; at least one must remain.
pub fn save_template(conn: &Connection, t: &TemplateRow) -> Result<String> {
    let sections: Vec<&Section> = t
        .sections
        .iter()
        .filter(|s| !s.title.trim().is_empty() && !s.instructions.trim().is_empty())
        .collect();
    anyhow::ensure!(!t.title.trim().is_empty(), "şablon adı boş");
    anyhow::ensure!(!sections.is_empty(), "en az bir bölüm (başlık + talimat) gerekli");
    let json = serde_json::to_string(&sections)?;
    let now = now_ms();
    if t.id.is_empty() {
        let id = new_id();
        conn.execute(
            "INSERT INTO templates (id, title, context, sections, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
            params![id, t.title.trim(), t.context.trim(), json, now],
        )?;
        Ok(id)
    } else {
        let n = conn.execute(
            "UPDATE templates SET title = ?2, context = ?3, sections = ?4, updated_at = ?5 WHERE id = ?1 AND built_in = 0",
            params![t.id, t.title.trim(), t.context.trim(), json, now],
        )?;
        anyhow::ensure!(n == 1, "hazır şablonlar düzenlenemez, kopyasını oluştur");
        Ok(t.id.clone())
    }
}

pub fn delete_template(conn: &Connection, id: &str) -> Result<()> {
    conn.execute("DELETE FROM templates WHERE id = ?1 AND built_in = 0", [id])?;
    Ok(())
}

pub fn set_meeting_template(conn: &Connection, meeting_id: &str, template_id: Option<&str>) -> Result<()> {
    conn.execute(
        "UPDATE meetings SET template_id = ?2, updated_at = ?3 WHERE id = ?1",
        params![meeting_id, template_id, now_ms()],
    )?;
    Ok(())
}

pub fn meeting_template(conn: &Connection, meeting_id: &str) -> Result<Option<TemplateRow>> {
    let id: Option<String> =
        conn.query_row("SELECT template_id FROM meetings WHERE id = ?1", [meeting_id], |r| r.get(0))?;
    match id {
        Some(id) => template(conn, &id),
        None => Ok(None),
    }
}

// ---------- Tags ----------

#[derive(Serialize, Debug, Clone)]
pub struct Tag {
    pub id: String,
    pub name: String,
    pub color: String,
    pub count: i64,
}

pub fn tags(conn: &Connection) -> Result<Vec<Tag>> {
    let mut st = conn.prepare(
        "SELECT t.id, t.name, t.color, count(mt.meeting_id) FROM tags t
         LEFT JOIN meeting_tags mt ON mt.tag_id = t.id GROUP BY t.id ORDER BY t.name COLLATE NOCASE",
    )?;
    let rows = st.query_map([], |r| Ok(Tag { id: r.get(0)?, name: r.get(1)?, color: r.get(2)?, count: r.get(3)? }))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

pub fn meeting_tags(conn: &Connection, meeting_id: &str) -> Result<Vec<Tag>> {
    let mut st = conn.prepare(
        "SELECT t.id, t.name, t.color FROM tags t JOIN meeting_tags mt ON mt.tag_id = t.id
         WHERE mt.meeting_id = ?1 ORDER BY t.name COLLATE NOCASE",
    )?;
    let rows = st.query_map([meeting_id], |r| Ok(Tag { id: r.get(0)?, name: r.get(1)?, color: r.get(2)?, count: 0 }))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// Adds a tag to a meeting by name, creating the tag if it does not exist.
pub fn tag_meeting(conn: &Connection, meeting_id: &str, name: &str, color: &str) -> Result<()> {
    let name = name.trim();
    anyhow::ensure!(!name.is_empty(), "etiket adı boş");
    let now = now_ms();
    conn.execute(
        "INSERT OR IGNORE INTO tags (id, name, color, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?4)",
        params![new_id(), name, color, now],
    )?;
    let tag_id: String = conn.query_row("SELECT id FROM tags WHERE name = ?1 COLLATE NOCASE", [name], |r| r.get(0))?;
    conn.execute(
        "INSERT OR IGNORE INTO meeting_tags (meeting_id, tag_id) VALUES (?1, ?2)",
        params![meeting_id, tag_id],
    )?;
    Ok(())
}

pub fn untag_meeting(conn: &Connection, meeting_id: &str, tag_id: &str) -> Result<()> {
    conn.execute(
        "DELETE FROM meeting_tags WHERE meeting_id = ?1 AND tag_id = ?2",
        params![meeting_id, tag_id],
    )?;
    Ok(())
}

pub fn delete_tag(conn: &Connection, tag_id: &str) -> Result<()> {
    conn.execute("DELETE FROM tags WHERE id = ?1", [tag_id])?;
    Ok(())
}

// ---------- Obsidian / Beyin ----------

pub fn set_brain_source(conn: &Connection, id: &str, source: &str) -> Result<()> {
    conn.execute(
        "UPDATE meetings SET brain_source = ?2, updated_at = ?3 WHERE id = ?1",
        params![id, source, now_ms()],
    )?;
    Ok(())
}

/// Everything the vault note needs, gathered from one meeting.
pub fn brain_note(conn: &Connection, id: &str) -> Result<crate::brain::MeetingNote> {
    let d = get_meeting(conn, id)?.context("toplantı yok")?;
    let segs = transcript(conn, id)?;
    let mut participants: Vec<String> = d.speakers.iter().map(|s| s.name.clone()).collect();
    participants.dedup();
    Ok(crate::brain::MeetingNote {
        id: d.row.id.clone(),
        title: d.row.title.clone(),
        date: local_date(conn, d.row.started_at)?.0,
        duration_min: d.row.ended_at.map(|e| ((e - d.row.started_at) as f64 / 60_000.0).round() as i64).unwrap_or(0),
        participants,
        tags: d.tags.iter().map(|t| t.name.clone()).collect(),
        summary_md: d.summary_md.unwrap_or_default(),
        tasks: d.tasks.iter().map(|t| (t.text.clone(), t.assignee.clone(), t.done)).collect(),
        scratchpad: d.scratchpad_md,
        transcript: segs.into_iter().map(|s| (s.speaker_name, s.start_ms, s.text)).collect(),
    })
}

// ---------- Ask AI ----------

#[derive(Serialize, Debug, Clone)]
pub struct ChatMessage {
    pub role: String,
    pub text: String,
    pub created_at: i64,
}

pub fn create_chat(conn: &Connection, meeting_id: Option<&str>, title: &str) -> Result<String> {
    let id = new_id();
    let now = now_ms();
    conn.execute(
        "INSERT INTO chats (id, meeting_id, title, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?4)",
        params![id, meeting_id, title.chars().take(80).collect::<String>(), now],
    )?;
    Ok(id)
}

pub fn add_chat_message(conn: &Connection, chat_id: &str, role: &str, text: &str) -> Result<()> {
    let now = now_ms();
    conn.execute(
        "INSERT INTO chat_messages (id, chat_id, role, content, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![new_id(), chat_id, role, serde_json::to_string(text)?, now],
    )?;
    conn.execute(
        "UPDATE chats SET updated_at = ?2 WHERE id = ?1",
        params![chat_id, now],
    )?;
    Ok(())
}

pub fn chat_messages(conn: &Connection, chat_id: &str) -> Result<Vec<ChatMessage>> {
    let mut st = conn.prepare(
        "SELECT role, content, created_at FROM chat_messages WHERE chat_id = ?1 ORDER BY created_at, rowid",
    )?;
    let rows = st.query_map([chat_id], |r| {
        let raw: String = r.get(1)?;
        Ok(ChatMessage {
            role: r.get(0)?,
            text: serde_json::from_str(&raw).unwrap_or(raw),
            created_at: r.get(2)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

#[derive(Serialize, Debug)]
pub struct ChatRow {
    pub id: String,
    pub meeting_id: Option<String>,
    pub title: String,
    pub updated_at: i64,
}

pub fn list_chats(conn: &Connection, meeting_id: Option<&str>) -> Result<Vec<ChatRow>> {
    let mut st = conn.prepare(
        "SELECT id, meeting_id, title, updated_at FROM chats
         WHERE (?1 IS NULL AND meeting_id IS NULL) OR meeting_id = ?1
         ORDER BY updated_at DESC LIMIT 100",
    )?;
    let rows = st.query_map([meeting_id], |r| {
        Ok(ChatRow {
            id: r.get(0)?,
            meeting_id: r.get(1)?,
            title: r.get(2)?,
            updated_at: r.get(3)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

pub fn chat_meeting(conn: &Connection, chat_id: &str) -> Result<Option<String>> {
    Ok(conn.query_row(
        "SELECT meeting_id FROM chats WHERE id = ?1",
        [chat_id],
        |r| r.get(0),
    )?)
}

/// Everything about one meeting the model needs to answer questions about it.
pub fn meeting_context(conn: &Connection, id: &str) -> Result<String> {
    let (title, started, summary): (String, i64, Option<String>) = conn.query_row(
        "SELECT title, started_at, summary_md FROM meetings WHERE id = ?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let mut out = format!(
        "<meeting id=\"{id}\" title=\"{title}\" date=\"{}\">\n",
        local_date(conn, started)?.0
    );
    if let Some(s) = summary {
        out.push_str(&format!("<summary>\n{s}\n</summary>\n"));
    }
    out.push_str("<transcript>\n");
    for s in transcript(conn, id)? {
        let t = s.start_ms / 1000;
        out.push_str(&format!(
            "[{:02}:{:02}] {}: {}\n",
            t / 60,
            t % 60,
            s.speaker_name,
            s.text
        ));
    }
    out.push_str("</transcript>\n</meeting>\n");
    Ok(out)
}

/// Context for questions across meetings: summaries of recent meetings plus transcript
/// lines matching any word of the question.
/// shortcut: keyword retrieval only; add embeddings if answers miss paraphrased content.
pub fn library_context(conn: &Connection, question: &str, max_meetings: i64) -> Result<String> {
    // Today and the open tasks, so "this week" and "what is still open" have an answer.
    const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    let (today, wd) = local_date(conn, now_ms())?;
    let mut out = format!("<today>{today}, {}</today>\n<open_tasks>\n", DAYS[wd.rem_euclid(7) as usize]);
    for t in all_tasks(conn, false)?.iter().take(200) {
        out.push_str(&format!(
            "- {}{}{} (meeting: \"{}\", id {})\n",
            t.task.text,
            t.task.assignee.as_deref().map(|a| format!(" — {a}")).unwrap_or_default(),
            t.task.due.as_deref().map(|d| format!(" — due {d}")).unwrap_or_default(),
            t.meeting_title.as_deref().unwrap_or(""),
            t.meeting_id.as_deref().unwrap_or("-")
        ));
    }
    out.push_str("</open_tasks>\n<meetings>\n");
    let mut st = conn.prepare(
        "SELECT id, title, started_at, COALESCE(summary_md, short_summary, '') FROM meetings
         WHERE status = 'ready' ORDER BY started_at DESC LIMIT ?1",
    )?;
    let rows = st.query_map([max_meetings], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, String>(3)?,
        ))
    })?;
    for row in rows {
        let (id, title, started, summary) = row?;
        out.push_str(&format!(
            "<meeting id=\"{id}\" title=\"{title}\" date=\"{}\">\n{summary}\n</meeting>\n",
            local_date(conn, started)?.0
        ));
    }
    out.push_str("</meetings>\n");
    let words: Vec<String> = question
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 4)
        .map(|w| format!("\"{w}\"*"))
        .collect();
    if !words.is_empty() {
        let mut st = conn.prepare(
            "SELECT m.id, m.title, m.started_at, s.start_ms, s.text FROM segments_fts f
             JOIN segments s ON s.id = f.rowid JOIN meetings m ON m.id = s.meeting_id
             WHERE segments_fts MATCH ?1 ORDER BY rank LIMIT 60",
        )?;
        let hits = st.query_map([words.join(" OR ")], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?;
        out.push_str("<transcript_matches>\n");
        for h in hits {
            let (id, title, started, at, text) = h?;
            let t = at / 1000;
            out.push_str(&format!(
                "{} \"{}\" (id {id}) [{:02}:{:02}] {}\n",
                local_date(conn, started)?.0,
                title,
                t / 60,
                t % 60,
                text
            ));
        }
        out.push_str("</transcript_matches>\n");
    }
    Ok(out)
}

#[cfg(test)]
pub fn memory() -> Connection {
    let c = Connection::open_in_memory().unwrap();
    init(&c).unwrap();
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meeting_moves_to_another_library_as_is() {
        let mut a = open(&tempfile::tempdir().unwrap().keep().join("a.db")).unwrap();
        create_meeting(&a, "m1", "online", "C:/rec/m1.wav").unwrap();
        replace_transcript(&mut a, "m1", "deepgram", Some("tr"), &[seg(0, 0, 0, 3000, "Merhaba"), seg(1, 0, 3000, 6000, "Selam")]).unwrap();
        let sp = speakers(&a, "m1").unwrap();
        name_speaker(&a, &sp[0].id, "Numan").unwrap();
        save_notes(&mut a, "m1", "Bütçe", "kısa", "# Özet", &[NewTask { text: "Rakamlar".into(), assignee: Some("Numan".into()), due: None }]).unwrap();
        let task = tasks(&a, "m1").unwrap()[0].id.clone();
        set_task_done(&a, &task, true).unwrap();
        tag_meeting(&a, "m1", "Satış", "blue").unwrap();
        let ex = export_meeting(&a, "m1").unwrap();

        let mut b = open(&tempfile::tempdir().unwrap().keep().join("b.db")).unwrap();
        let dir = Path::new("/srv/audio");
        let audio = import_meeting(&mut b, &ex, dir).unwrap().unwrap();
        assert_eq!(audio, dir.join("m1.wav").to_string_lossy());
        assert_eq!(import_meeting(&mut b, &ex, dir).unwrap(), None, "a retry adds nothing");

        let m = get_meeting(&b, "m1").unwrap().unwrap();
        assert_eq!((m.row.title.as_str(), m.summary_md.as_deref(), m.tags[0].name.as_str()), ("Bütçe", Some("# Özet"), "Satış"));
        assert_eq!(m.tasks[0].done, true);
        assert_eq!(m.tasks[0].assignee.as_deref(), Some("Numan"));
        let t = transcript(&b, "m1").unwrap();
        assert_eq!((t[0].speaker_name.as_str(), t[1].text.as_str()), ("Numan", "Selam"));
        assert_eq!(list_meetings(&b, Some("merhaba"), None, 10).unwrap().len(), 1, "transcript is searchable");

        // Hostile input: ids that would leave the audio folder, columns that don't exist.
        let mut bad = ex.clone();
        bad["meeting"]["id"] = "../../etc".into();
        assert!(import_meeting(&mut b, &bad, dir).is_err());
        let mut bad = ex.clone();
        bad["meeting"]["id"] = "m2".into();
        (bad["speakers"], bad["segments"], bad["tasks"]) = (serde_json::json!([]), serde_json::json!([]), serde_json::json!([]));
        bad["meeting"]["x\" ) ; DROP TABLE meetings; --"] = 1.into();
        assert!(import_meeting(&mut b, &bad, dir).unwrap().is_some());
        assert!(get_meeting(&b, "m1").unwrap().is_some());
    }

    #[test]
    fn clips_avoid_overtalk() {
        assert_eq!(solo_spans(&[(0, 10)], &[(2, 4), (3, 5), (9, 12)]), vec![(0, 2), (5, 9)]);
        assert_eq!(solo_spans(&[(0, 10)], &[(0, 10)]), vec![]);
        assert_eq!(solo_spans(&[(0, 10)], &[(20, 30)]), vec![(0, 10)]);

        let mut c = open(&tempfile::tempdir().unwrap().keep().join("k.db")).unwrap();
        create_meeting(&c, "m", "in_person", "").unwrap();
        // Speaker 0's long turn is talked over in the middle; their clean stretch is 6-9.5 s.
        let segs = [seg(0, 0, 0, 9_500, "uzun"), seg(0, 1, 2_000, 6_000, "araya girdi")];
        replace_transcript(&mut c, "m", "test", None, &segs).unwrap();
        let sp = speakers(&c, "m").unwrap();
        let s0 = sp.iter().find(|s| s.label == 0).unwrap();
        assert_eq!((s0.clip_start_ms, s0.clip_end_ms), (Some(6_000), Some(9_500)));
        // Speaker 1 is never alone: falls back to their own turn.
        let s1 = sp.iter().find(|s| s.label == 1).unwrap();
        assert_eq!((s1.clip_start_ms, s1.clip_end_ms), (Some(2_000), Some(6_000)));
    }

    fn seg(channel: i64, speaker: i64, start: i64, end: i64, text: &str) -> RawSegment {
        RawSegment {
            channel,
            speaker,
            start_ms: start,
            end_ms: end,
            text: text.into(),
        }
    }

    #[test]
    fn full_meeting_flow() {
        let mut c = memory();
        create_meeting(&c, "m1", "online", "x.wav").unwrap();
        assert_eq!(
            unfinished(&c).unwrap(),
            vec![("m1".to_string(), "recording".to_string())]
        );
        finish_recording(&c, "m1").unwrap();
        set_duration(&c, "m1", 9000).unwrap();
        let ch = vec![Chapter { title: "Bütçe".into(), start_ms: 3000 }];
        save_chapters(&c, "m1", &ch).unwrap();
        assert_eq!(get_meeting(&c, "m1").unwrap().unwrap().chapters, ch);
        save_chapters(&c, "m1", &[]).unwrap();
        assert!(get_meeting(&c, "m1").unwrap().unwrap().chapters.is_empty());
        let len: i64 = c.query_row("SELECT ended_at - started_at FROM meetings WHERE id = 'm1'", [], |r| r.get(0)).unwrap();
        assert_eq!(len, 9000);
        let segs = vec![
            seg(0, 0, 0, 3000, "Merhaba, bütçeyi konuşalım."),
            seg(1, 0, 3000, 9000, "Tamam, rakamları cuma gönderirim."),
            seg(1, 1, 9000, 10000, "Ben de varım."),
        ];
        replace_transcript(&mut c, "m1", "mock", Some("tr"), &segs).unwrap();
        replace_transcript(&mut c, "m1", "mock", Some("tr"), &segs).unwrap(); // retry is idempotent
        let t = transcript(&c, "m1").unwrap();
        assert_eq!(t.len(), 3);
        assert_eq!(t[0].speaker_name, "Sen");
        assert_eq!(t[1].speaker_name, "Konuşmacı 1");

        // a phone or room recording has everyone on channel 0: nobody is "Sen" by default
        create_meeting(&c, "p1", "in_person", "p.wav").unwrap();
        replace_transcript(&mut c, "p1", "mock", None, &[seg(0, 0, 0, 1000, "a"), seg(0, 1, 1000, 2000, "b")]).unwrap();
        let names: Vec<_> = speakers(&c, "p1").unwrap().into_iter().map(|s| s.name).collect();
        assert_eq!(names, ["Konuşmacı 1", "Konuşmacı 2"]);
        // A name heard in the meeting is offered for the matching unnamed speaker only.
        suggest_speaker_names(&c, "p1", &[("Konuşmacı 2".into(), "Ayşe".into()), ("Konuşmacı 9".into(), "Veli".into())]).unwrap();
        let sp = speakers(&c, "p1").unwrap();
        assert_eq!(sp.iter().map(|s| s.suggested.as_deref()).collect::<Vec<_>>(), [None, Some("Ayşe")]);
        save_notes(&mut c, "p1", "t", "k", "x", &[NewTask { text: "Raporu gönder".into(), assignee: Some("Ayşe".into()), due: None }]).unwrap();
        assert_eq!(tasks(&c, "p1").unwrap()[0].assignee.as_deref(), Some("Ayşe"), "the heard name shows before anyone has it");
        name_speaker(&c, &sp[1].id, "Ayşe").unwrap();
        assert_eq!(speakers(&c, "p1").unwrap()[1].suggested, None, "a named speaker needs no suggestion");
        let linked: Option<String> = c.query_row("SELECT assignee_id FROM tasks WHERE meeting_id = 'p1'", [], |r| r.get(0)).unwrap();
        assert!(linked.is_some(), "naming the speaker links the task");
        delete_meeting(&c, "p1").unwrap();

        // search without diacritics, prefix
        let found = list_meetings(&c, Some("butce"), None, 10).unwrap();
        assert_eq!(found.len(), 1);
        assert!(
            list_meetings(&c, Some("yokboylebirkelime"), None, 10)
                .unwrap()
                .is_empty()
        );

        // naming flows through to transcript and to future meetings
        let sp = speakers(&c, "m1").unwrap();
        name_speaker(&c, &sp[0].id, "Numan").unwrap();
        name_speaker(&c, &sp[1].id, "Ayşe").unwrap();
        assert_eq!(transcript(&c, "m1").unwrap()[0].speaker_name, "Numan");
        assert_eq!(sp[1].clip_start_ms, Some(3000));
        assert_eq!(sp[1].clip_end_ms, Some(9000));

        save_notes(
            &mut c,
            "m1",
            "Bütçe toplantısı",
            "Rakamlar cuma.",
            "## Özet",
            &[NewTask {
                text: "Rakamları gönder".into(),
                assignee: Some("ayşe".into()),
                due: Some("2026-12-19".into()),
            }],
        )
        .unwrap();
        let d = get_meeting(&c, "m1").unwrap().unwrap();
        assert_eq!(d.row.title, "Bütçe toplantısı");
        // A title the user typed before the first notes is kept; rewritten notes replace it.
        create_meeting(&c, "t1", "online", "t.wav").unwrap();
        update_text_field(&c, "t1", "title", "Ayşe ile bütçe").unwrap();
        save_notes(&mut c, "t1", "Bütçe", "k", "## Özet", &[]).unwrap();
        assert_eq!(get_meeting(&c, "t1").unwrap().unwrap().row.title, "Ayşe ile bütçe");
        save_notes(&mut c, "t1", "Bütçe planı", "k", "## Özet", &[]).unwrap();
        assert_eq!(get_meeting(&c, "t1").unwrap().unwrap().row.title, "Bütçe planı");
        assert_eq!(d.tasks[0].assignee.as_deref(), Some("Ayşe"));
        let ov = people_overview(&c).unwrap();
        let ayse = ov.iter().find(|p| p.name == "Ayşe").unwrap();
        assert_eq!((ayse.meetings, ayse.open_tasks), (1, 1));
        assert!(ayse.last_met.is_some());
        assert_eq!(person_meetings(&c, "ayşe").unwrap().iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), vec!["m1"]);
        assert_eq!(d.tasks[0].due.as_deref(), Some("2026-12-19"));
        set_task_due(&c, &d.tasks[0].id, Some("cuma")).unwrap();
        assert_eq!(tasks(&c, "m1").unwrap()[0].due, None, "only dates are kept");
        set_task_due(&c, &d.tasks[0].id, Some("2026-12-20")).unwrap();
        assert_eq!(all_tasks(&c, false).unwrap()[0].task.due.as_deref(), Some("2026-12-20"));
        assert_eq!(local_date(&c, 0).unwrap().0.len(), 10);

        create_meeting(&c, "m2", "online", "y.wav").unwrap();
        replace_transcript(&mut c, "m2", "mock", None, &[seg(0, 0, 0, 1000, "selam")]).unwrap();
        auto_match_speakers(&c, "m2").unwrap();
        assert_eq!(transcript(&c, "m2").unwrap()[0].speaker_name, "Numan");

        reset_from(&c, "m1", "summary").unwrap();
        assert_eq!(stage_status(&c, "m1", "summary").unwrap(), "pending");
        // A pass that was running when the rerun was asked for does not mark it done.
        finish_stage(&c, "m1", "summary").unwrap();
        finish_processing(&c, "m1").unwrap();
        assert_eq!(stage_status(&c, "m1", "summary").unwrap(), "pending");
        assert_eq!(get_meeting(&c, "m1").unwrap().unwrap().row.status, "queued");
        assert_eq!(delete_meeting(&c, "m1").unwrap().as_deref(), Some("x.wav"));
        assert_eq!(
            c.query_row("SELECT count(*) FROM segments_fts", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            1
        );
    }

    #[test]
    fn a_task_is_given_to_someone_and_taken_back() {
        let mut c = memory();
        create_meeting(&c, "m1", "in_person", "x.wav").unwrap();
        save_notes(&mut c, "m1", "T", "k", "## Özet", &[NewTask { text: "Rapor".into(), assignee: None, due: None }]).unwrap();
        person_id(&c, "Ayşe").unwrap();
        let t = tasks(&c, "m1").unwrap()[0].id.clone();
        // A known person (any case) is linked and shown under their own spelling.
        set_task_assignee(&c, &t, Some(" ayşe ")).unwrap();
        let linked: Option<String> = c.query_row("SELECT assignee_id FROM tasks WHERE id = ?1", [&t], |r| r.get(0)).unwrap();
        assert!(linked.is_some());
        assert_eq!(tasks(&c, "m1").unwrap()[0].assignee.as_deref(), Some("Ayşe"));
        // Someone not in the library is kept by name, and no person is made for them.
        set_task_assignee(&c, &t, Some("Burak")).unwrap();
        assert_eq!(tasks(&c, "m1").unwrap()[0].assignee.as_deref(), Some("Burak"));
        assert_eq!(c.query_row("SELECT count(*) FROM people", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
        set_task_assignee(&c, &t, Some("  ")).unwrap();
        assert_eq!(tasks(&c, "m1").unwrap()[0].assignee, None);
        assert!(set_task_assignee(&c, "yok", Some("Ali")).is_err());
    }

    #[test]
    fn a_line_moves_to_another_or_a_new_speaker() {
        let mut c = memory();
        create_meeting(&c, "m1", "in_person", "x.wav").unwrap();
        replace_transcript(&mut c, "m1", "mock", None, &[seg(0, 0, 0, 1000, "Merhaba"), seg(0, 0, 1000, 2000, "Selam"), seg(0, 1, 2000, 3000, "Nasılsın")]).unwrap();
        let t = transcript(&c, "m1").unwrap();
        let (first, second) = (t[1].speaker_id.clone().unwrap(), t[2].speaker_id.clone().unwrap());
        // "Selam" was someone new: a third speaker, with that line as its sample.
        assert!(set_segment_speaker(&mut c, "m2", t[1].id, None).is_err(), "a line of another meeting");
        let new = set_segment_speaker(&mut c, "m1", t[1].id, None).unwrap();
        let sp = speakers(&c, "m1").unwrap();
        assert_eq!(sp.len(), 3);
        let n = sp.iter().find(|s| s.id == new).unwrap();
        assert_eq!((n.label, n.clip_start_ms, n.clip_end_ms), (2, Some(1000), Some(2000)));
        // "Nasılsın" was the first speaker: the second has no lines left and goes.
        assert_eq!(set_segment_speaker(&mut c, "m1", t[2].id, Some(&first)).unwrap(), first);
        assert!(!speakers(&c, "m1").unwrap().iter().any(|s| s.id == second));
        // Another meeting's speaker is refused.
        create_meeting(&c, "m2", "in_person", "y.wav").unwrap();
        replace_transcript(&mut c, "m2", "mock", None, &[seg(0, 0, 0, 1000, "Başka")]).unwrap();
        let other = transcript(&c, "m2").unwrap()[0].speaker_id.clone().unwrap();
        assert!(set_segment_speaker(&mut c, "m1", t[0].id, Some(&other)).is_err());
    }

    #[test]
    fn chat_and_context() {
        let mut c = memory();
        create_meeting(&c, "m1", "online", "x.wav").unwrap();
        replace_transcript(
            &mut c,
            "m1",
            "mock",
            None,
            &[seg(
                1,
                0,
                61_000,
                62_000,
                "Fiyat teklifini perşembe gönderiyoruz",
            )],
        )
        .unwrap();
        save_notes(&mut c, "m1", "Teklif", "k", "## Özet\nTeklif", &[NewTask { text: "Teklifi gönder".into(), assignee: None, due: Some("2026-12-18".into()) }]).unwrap();
        set_status(&c, "m1", "ready", None).unwrap();
        let ctx = library_context(&c, "Teklif ne zaman gidiyor?", 10).unwrap();
        assert!(ctx.contains("title=\"Teklif\""));
        assert!(ctx.starts_with("<today>"));
        // Meeting ids are in the context so answers can link to the source.
        assert!(ctx.contains("- Teklifi gönder — due 2026-12-18 (meeting: \"Teklif\", id m1)"));
        assert!(ctx.contains("\"Teklif\" (id m1) [01:01] Fiyat teklifini"));
        let mc = meeting_context(&c, "m1").unwrap();
        assert!(mc.starts_with("<meeting id=\"m1\""));
        assert!(mc.contains("Konuşmacı 1: Fiyat"));

        let chat = create_chat(&c, Some("m1"), "Soru").unwrap();
        add_chat_message(&c, &chat, "user", "merhaba \"dünya\"").unwrap();
        add_chat_message(&c, &chat, "assistant", "selam").unwrap();
        let msgs = chat_messages(&c, &chat).unwrap();
        assert_eq!(msgs[0].text, "merhaba \"dünya\"");
        assert_eq!(list_chats(&c, Some("m1")).unwrap().len(), 1);
        assert_eq!(list_chats(&c, None).unwrap().len(), 0);
    }

    #[test]
    fn replace_tasks_vocabulary() {
        let mut c = memory();
        create_meeting(&c, "m1", "online", "x.wav").unwrap();
        replace_transcript(
            &mut c,
            "m1",
            "mock",
            None,
            &[seg(1, 0, 0, 1, "Numun teklifi gönderdi")],
        )
        .unwrap();
        save_notes(
            &mut c,
            "m1",
            "Numun ile görüşme",
            "k",
            "Numun dedi ki",
            &[NewTask {
                text: "Numun'a yaz".into(),
                assignee: None,
                due: None,
            }],
        )
        .unwrap();
        assert_eq!(
            replace_in_meeting(&mut c, "m1", "Numun", "Numan").unwrap(),
            3
        );
        assert_eq!(
            get_meeting(&c, "m1").unwrap().unwrap().row.title,
            "Numan ile görüşme"
        );
        assert_eq!(
            transcript(&c, "m1").unwrap()[0].text,
            "Numan teklifi gönderdi"
        );
        assert_eq!(list_meetings(&c, Some("numan"), None, 5).unwrap().len(), 1); // FTS follows the update
        let open = all_tasks(&c, false).unwrap();
        assert_eq!(open[0].task.text, "Numan'a yaz");
        set_task_done(&c, &open[0].task.id, true).unwrap();
        assert!(all_tasks(&c, false).unwrap().is_empty());
        assert_eq!(all_tasks(&c, true).unwrap().len(), 1);

        add_vocabulary(&c, " Katip ").unwrap();
        add_vocabulary(&c, "katip").unwrap(); // duplicate, ignored
        assert_eq!(vocabulary(&c).unwrap(), vec!["Katip".to_string()]);
        remove_vocabulary(&c, "Katip").unwrap();
        assert!(vocabulary(&c).unwrap().is_empty());
        assert!(add_vocabulary(&c, "  ").is_err());
    }

    #[test]
    fn templates_and_tags() {
        let c = memory();
        let builtins = templates(&c).unwrap();
        assert_eq!(builtins.len(), 4);
        assert!(builtins.iter().all(|t| t.built_in && !t.sections.is_empty()));
        // built-ins are read-only
        assert!(save_template(&c, &builtins[0]).is_err());
        let mut t = builtins[0].clone();
        t.id = String::new();
        t.title = "Benim şablonum".into();
        t.sections.push(Section { title: "Boş".into(), instructions: " ".into() });
        let id = save_template(&c, &t).unwrap();
        let mine = template(&c, &id).unwrap().unwrap();
        assert_eq!(mine.sections.len(), builtins[0].sections.len()); // empty section dropped
        create_meeting(&c, "m1", "online", "x.wav").unwrap();
        set_meeting_template(&c, "m1", Some(&id)).unwrap();
        assert_eq!(meeting_template(&c, "m1").unwrap().unwrap().title, "Benim şablonum");
        delete_template(&c, &id).unwrap();
        assert!(meeting_template(&c, "m1").unwrap().is_none()); // FK set null

        tag_meeting(&c, "m1", "Müşteri A", "teal").unwrap();
        tag_meeting(&c, "m1", "müşteri a", "red").unwrap(); // same tag, case-insensitive
        let all = tags(&c).unwrap();
        assert_eq!((all.len(), all[0].count), (1, 1));
        assert_eq!(list_meetings(&c, None, Some(&all[0].id), 10).unwrap().len(), 1);
        untag_meeting(&c, "m1", &all[0].id).unwrap();
        assert!(meeting_tags(&c, "m1").unwrap().is_empty());
        delete_tag(&c, &all[0].id).unwrap();
        assert!(tags(&c).unwrap().is_empty());
    }

    #[test]
    fn task_editing() {
        let c = memory();
        create_meeting(&c, "m1", "online", "x.wav").unwrap();
        let a = add_task(&c, "m1", " Teklifi gönder ").unwrap();
        add_task(&c, "m1", "Sözleşmeyi oku").unwrap();
        assert!(add_task(&c, "m1", "  ").is_err());
        edit_task(&c, &a, "Teklifi cuma gönder").unwrap();
        let t = tasks(&c, "m1").unwrap();
        assert_eq!(t.iter().map(|t| t.text.as_str()).collect::<Vec<_>>(), ["Teklifi cuma gönder", "Sözleşmeyi oku"]);
        edit_task(&c, &a, "").unwrap();
        assert_eq!(tasks(&c, "m1").unwrap().len(), 1);
    }

    #[test]
    fn brain_note_from_meeting() {
        let mut c = memory();
        create_meeting(&c, "m1", "online", "x.wav").unwrap();
        replace_transcript(&mut c, "m1", "mock", None, &[seg(0, 0, 0, 1000, "selam"), seg(1, 0, 1000, 2000, "merhaba")]).unwrap();
        save_notes(&mut c, "m1", "Plan", "k", "## Özet\nx", &[NewTask { text: "Yaz".into(), assignee: None, due: None }]).unwrap();
        tag_meeting(&c, "m1", "Proje X", "teal").unwrap();
        let n = brain_note(&c, "m1").unwrap();
        assert_eq!(n.participants, vec!["Sen", "Konuşmacı 1"]);
        assert_eq!(n.tags, vec!["Proje X"]);
        assert_eq!(n.transcript.len(), 2);
        set_brain_source(&c, "m1", "notes/toplantilar/a.md").unwrap();
        assert_eq!(get_meeting(&c, "m1").unwrap().unwrap().brain_source.as_deref(), Some("notes/toplantilar/a.md"));
    }

    #[test]
    fn snippets_show_where_a_search_hit() {
        let mut c = Connection::open_in_memory().unwrap();
        init(&c).unwrap();
        create_meeting(&c, "m1", "online", "x.wav").unwrap();
        replace_transcript(&mut c, "m1", "mock", None, &[seg(0, 0, 0, 1000, "Bütçe rakamlarını cuma günü gönderiyoruz, tamam mı?")]).unwrap();
        let s = search_snippets(&c, "rakam").unwrap();
        assert!(s["m1"].contains("rakamlarını"), "{s:?}");
        assert!(search_snippets(&c, "yok-böyle-bir-şey").unwrap().is_empty());
        assert!(search_snippets(&c, "  ").unwrap().is_empty());
    }

    #[test]
    fn fts_query_is_safe() {
        assert_eq!(fts_query(r#"bütçe "ne" OR"#), r#""bütçe"* "ne"* "OR"*"#);
    }

    #[test]
    fn rename_and_merge_people() {
        let mut c = Connection::open_in_memory().unwrap();
        init(&c).unwrap();
        create_meeting(&c, "m1", "online", "x.wav").unwrap();
        replace_transcript(&mut c, "m1", "mock", None, &[seg(0, 0, 0, 1000, "a"), seg(1, 0, 1000, 2000, "b")]).unwrap();
        let sp = speakers(&c, "m1").unwrap();
        name_speaker(&c, &sp[0].id, "Ayşe").unwrap();
        name_speaker(&c, &sp[1].id, "Ali").unwrap();
        save_notes(&mut c, "m1", "T", "k", "## Özet", &[NewTask { text: "Ali'nin işi".into(), assignee: Some("Ali".into()), due: None }]).unwrap();

        assert_eq!(rename_person(&mut c, "Ayşe", "Ayşe Y.").unwrap().1, "Ayşe Y.");
        assert!(person_meetings(&c, "Ayşe").unwrap().is_empty());
        assert_eq!(person_meetings(&c, "Ayşe Y.").unwrap().len(), 1);
        // To a name that exists: Ali's speaker and task move to Ayşe Y., Ali is gone.
        assert_eq!(rename_person(&mut c, "Ali", "ayşe y.").unwrap().1, "Ayşe Y.", "the kept name, as stored");
        let ov = people_overview(&c).unwrap();
        assert_eq!(ov.len(), 1);
        assert_eq!((ov[0].name.as_str(), ov[0].meetings, ov[0].open_tasks), ("Ayşe Y.", 1, 1));
        assert!(rename_person(&mut c, "Yok", "X").is_err());
        assert!(rename_person(&mut c, "Ayşe Y.", " ").is_err());
    }
}
