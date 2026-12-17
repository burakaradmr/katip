//! Voice fingerprints. Each speaker of a meeting gets an embedding of their voice; naming a
//! speaker adds it to that person's voiceprint (a running mean); later meetings match
//! unnamed speakers against the voiceprints.

use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use std::io::{Read, Seek, SeekFrom};
#[cfg(feature = "voice")]
use std::sync::Mutex;

/// Cosine similarity a voice must reach to be named automatically. Conservative: a missed
/// match costs one click, a wrong one puts words in someone else's mouth.
pub const THRESHOLD: f32 = 0.62;
const MAX_SECONDS: usize = 30;
const MIN_SECONDS: f32 = 2.0;
const RATE: usize = 16_000;

fn to_blob(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn from_blob(b: &[u8]) -> Vec<f32> {
    b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

fn normalize(mut v: Vec<f32>) -> Vec<f32> {
    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if n > 0.0 {
        v.iter_mut().for_each(|x| *x /= n);
    }
    v
}

fn cosine(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// Up to MAX_SECONDS of one speaker's audio (their channel, their segments) from a 16 kHz WAV.
fn speaker_samples(wav: &str, channel: i64, segments: &[(i64, i64)]) -> Result<Vec<f32>> {
    let mut f = std::fs::File::open(wav).context("kayıt açılamadı")?;
    let mut h = [0u8; 44];
    f.read_exact(&mut h)?;
    let channels = u16::from_le_bytes([h[22], h[23]]) as usize;
    anyhow::ensure!(channels > 0, "WAV başlığında kanal yok");
    let ch = (channel as usize).min(channels - 1);
    let mut out = Vec::new();
    for &(start, end) in segments {
        // Skip the edges of each turn, where voices overlap.
        let (a, b) = ((start + 150) as usize * RATE / 1000, (end - 150).max(0) as usize * RATE / 1000);
        if b <= a + RATE / 2 {
            continue;
        }
        let frames = b - a;
        f.seek(SeekFrom::Start(44 + (a * channels * 2) as u64))?;
        let mut buf = vec![0u8; frames * channels * 2];
        let n = f.read(&mut buf)?;
        out.extend(buf[..n - n % (channels * 2)].chunks_exact(channels * 2).map(|fr| {
            i16::from_le_bytes([fr[ch * 2], fr[ch * 2 + 1]]) as f32 / 32768.0
        }));
        if out.len() >= MAX_SECONDS * RATE {
            out.truncate(MAX_SECONDS * RATE);
            break;
        }
    }
    Ok(out)
}

#[cfg(feature = "voice")]
pub struct Extractor(Mutex<sherpa_rs::speaker_id::EmbeddingExtractor>);

#[cfg(feature = "voice")]
impl Extractor {
    pub fn load(model: &str) -> Result<Self> {
        let ex = sherpa_rs::speaker_id::EmbeddingExtractor::new(sherpa_rs::speaker_id::ExtractorConfig {
            model: model.into(),
            num_threads: Some(2),
            ..Default::default()
        })
        .map_err(|e| anyhow::anyhow!("ses izi modeli yüklenemedi: {e}"))?;
        Ok(Self(Mutex::new(ex)))
    }

    fn embed(&self, samples: Vec<f32>) -> Result<Vec<f32>> {
        // One panic in the model must not poison it for every later meeting of every user.
        let mut ex = self.0.lock().unwrap_or_else(|p| p.into_inner());
        ex.compute_speaker_embedding(samples, RATE as u32).map_err(|e| anyhow::anyhow!("{e}"))
    }
}

/// Each speaker's (id, channel, solo speech longest first): the voice is embedded only where
/// nobody else on that channel talks, so overlapping speech can't blend two voices into one print.
#[cfg(any(feature = "voice", test))]
fn solo_by_speaker(segs: &[(String, i64, i64, i64)]) -> Vec<(String, i64, Vec<(i64, i64)>)> {
    let mut ids: Vec<(&String, i64)> = segs.iter().map(|s| (&s.0, s.1)).collect();
    ids.sort();
    ids.dedup();
    ids.into_iter()
        .map(|(id, ch)| {
            let (own, others): (Vec<_>, Vec<_>) = segs.iter().filter(|s| s.1 == ch).partition(|s| &s.0 == id);
            let span = |s: &&(String, i64, i64, i64)| (s.2, s.3);
            let mut solo = crate::db::solo_spans(&own.iter().map(span).collect::<Vec<_>>(), &others.iter().map(span).collect::<Vec<_>>());
            solo.sort_by_key(|(a, b)| a - b);
            (id.clone(), ch, solo)
        })
        .collect()
}

/// Computes and stores an embedding for every speaker of the meeting with enough speech.
#[cfg(feature = "voice")]
pub fn embed_meeting(ex: &Extractor, db: &Mutex<Connection>, meeting: &str) -> Result<()> {
    let (wav, speakers) = {
        let conn = db.lock().unwrap();
        let wav: String = conn.query_row("SELECT audio_path FROM meetings WHERE id = ?1", [meeting], |r| r.get(0))?;
        let segs: Vec<(String, i64, i64, i64)> = conn
            .prepare("SELECT sp.id, sp.channel, s.start_ms, s.end_ms FROM segments s JOIN speakers sp ON sp.id = s.speaker_id WHERE s.meeting_id = ?1")?
            .query_map([meeting], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<rusqlite::Result<_>>()?;
        (wav, solo_by_speaker(&segs))
    };
    for (id, ch, segs) in speakers {
        let samples = speaker_samples(&wav, ch, &segs)?;
        if (samples.len() as f32) < MIN_SECONDS * RATE as f32 {
            continue;
        }
        let e = normalize(ex.embed(samples)?);
        db.lock().unwrap().execute("UPDATE speakers SET embedding = ?2 WHERE id = ?1", params![id, to_blob(&e)])?;
    }
    Ok(())
}

/// Names unnamed speakers whose voice matches a person's voiceprint, best matches first,
/// each person at most once per meeting.
pub fn match_meeting(conn: &Connection, meeting: &str) -> Result<usize> {
    let prints: Vec<(String, Vec<f32>)> = conn
        .prepare("SELECT person_id, embedding FROM voiceprints")?
        .query_map([], |r| Ok((r.get(0)?, from_blob(&r.get::<_, Vec<u8>>(1)?))))?
        .collect::<rusqlite::Result<_>>()?;
    let mut taken: Vec<String> = conn
        .prepare("SELECT person_id FROM speakers WHERE meeting_id = ?1 AND person_id IS NOT NULL")?
        .query_map([meeting], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let speakers: Vec<(String, Vec<f32>)> = conn
        .prepare("SELECT id, embedding FROM speakers WHERE meeting_id = ?1 AND person_id IS NULL AND embedding IS NOT NULL")?
        .query_map([meeting], |r| Ok((r.get(0)?, from_blob(&r.get::<_, Vec<u8>>(1)?))))?
        .collect::<rusqlite::Result<_>>()?;
    let mut pairs: Vec<(f32, &str, &str)> = speakers
        .iter()
        .flat_map(|(s, e)| prints.iter().map(move |(p, v)| (cosine(e, v), s.as_str(), p.as_str())))
        .filter(|(score, _, _)| *score >= THRESHOLD)
        .collect();
    pairs.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut named: Vec<&str> = Vec::new();
    for (_, speaker, person) in pairs {
        if named.contains(&speaker) || taken.iter().any(|t| t == person) {
            continue;
        }
        conn.execute(
            "UPDATE speakers SET person_id = ?2, match = 'auto', updated_at = ?3 WHERE id = ?1",
            params![speaker, person, crate::db::now_ms()],
        )?;
        named.push(speaker);
        taken.push(person.to_string());
    }
    Ok(named.len())
}

/// After the user names (or renames) a speaker: rebuild the voiceprints of the person it now
/// belongs to and of `before`, the one it was taken from. Built from every speaker the user
/// named by hand, so a wrong name is undone by correcting it and naming twice counts once.
pub fn enroll(conn: &Connection, speaker: &str, before: Option<&str>) -> Result<()> {
    let now: Option<String> = conn.query_row("SELECT person_id FROM speakers WHERE id = ?1", [speaker], |r| r.get(0)).optional()?.flatten();
    for person in [before.map(String::from), now].into_iter().flatten() {
        rebuild(conn, &person)?;
    }
    Ok(())
}

pub fn rebuild(conn: &Connection, person: &str) -> Result<()> {
    let mut st = conn.prepare("SELECT embedding FROM speakers WHERE person_id = ?1 AND match = 'manual' AND embedding IS NOT NULL")?;
    let voices = st.query_map([person], |r| r.get::<_, Vec<u8>>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let Some(first) = voices.first() else {
        conn.execute("DELETE FROM voiceprints WHERE person_id = ?1", [person])?;
        return Ok(());
    };
    let mut sum = vec![0f32; from_blob(first).len()];
    for v in &voices {
        sum.iter_mut().zip(from_blob(v)).for_each(|(s, x)| *s += x);
    }
    conn.execute(
        "INSERT INTO voiceprints (person_id, embedding, samples, updated_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(person_id) DO UPDATE SET embedding = ?2, samples = ?3, updated_at = ?4",
        params![person, to_blob(&normalize(sum)), voices.len() as i64, crate::db::now_ms()],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    fn speaker(conn: &Connection, meeting: &str, label: i64, e: &[f32]) -> String {
        let id = db::new_id();
        conn.execute(
            "INSERT INTO speakers (id, meeting_id, channel, label, created_at, updated_at, embedding) VALUES (?1, ?2, 0, ?3, 0, 0, ?4)",
            params![id, meeting, label, to_blob(&normalize(e.to_vec()))],
        )
        .unwrap();
        id
    }

    #[test]
    fn voiceprint_skips_overtalk() {
        let seg = |id: &str, ch, a, b| (id.to_string(), ch, a, b);
        // A talks 0-11 s, B cuts in at 4-6 s on the same channel; C is on the other channel.
        let out = solo_by_speaker(&[seg("a", 0, 0, 11_000), seg("b", 0, 4_000, 6_000), seg("c", 1, 0, 10_000)]);
        assert_eq!(out[0], ("a".into(), 0, vec![(6_000, 11_000), (0, 4_000)]));
        assert_eq!(out[1], ("b".into(), 0, vec![]));
        assert_eq!(out[2], ("c".into(), 1, vec![(0, 10_000)]));
    }

    #[test]
    fn named_voice_is_recognized_in_the_next_meeting() {
        let conn = db::open(&tempfile::tempdir().unwrap().keep().join("k.db")).unwrap();
        for m in ["m1", "m2"] {
            db::create_meeting(&conn, m, "in_person", "").unwrap();
        }
        let ahmet = speaker(&conn, "m1", 0, &[1.0, 0.1, 0.0]);
        let ayse = speaker(&conn, "m1", 1, &[0.0, 1.0, 0.1]);
        db::name_speaker(&conn, &ahmet, "Ahmet").unwrap();
        enroll(&conn, &ahmet, None).unwrap();
        db::name_speaker(&conn, &ayse, "Ayşe").unwrap();
        enroll(&conn, &ayse, None).unwrap();

        // Next meeting: Ahmet's voice again, a stranger, and nobody else.
        let again = speaker(&conn, "m2", 0, &[0.95, 0.15, 0.05]);
        let stranger = speaker(&conn, "m2", 1, &[0.0, 0.0, 1.0]);
        assert_eq!(match_meeting(&conn, "m2").unwrap(), 1);
        let name = |s: &str| -> Option<String> {
            conn.query_row("SELECT p.name FROM speakers s LEFT JOIN people p ON p.id = s.person_id WHERE s.id = ?1", [s], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(name(&again).as_deref(), Some("Ahmet"));
        assert_eq!(name(&stranger), None);
    }

    #[test]
    fn a_corrected_name_moves_the_voice() {
        let conn = db::open(&tempfile::tempdir().unwrap().keep().join("k.db")).unwrap();
        for m in ["m1", "m2"] {
            db::create_meeting(&conn, m, "in_person", "").unwrap();
        }
        // Veli's voice is first named Ali by mistake, then corrected.
        let v = speaker(&conn, "m1", 0, &[1.0, 0.0, 0.1]);
        db::name_speaker(&conn, &v, "Ali").unwrap();
        enroll(&conn, &v, None).unwrap();
        let ali: String = conn.query_row("SELECT person_id FROM speakers WHERE id = ?1", [&v], |r| r.get(0)).unwrap();
        db::name_speaker(&conn, &v, "Veli").unwrap();
        enroll(&conn, &v, Some(&ali)).unwrap();
        let prints: i64 = conn.query_row("SELECT count(*) FROM voiceprints WHERE person_id = ?1", [&ali], |r| r.get(0)).unwrap();
        assert_eq!(prints, 0, "Ali has no voice left");
        let again = speaker(&conn, "m2", 0, &[0.98, 0.02, 0.1]);
        match_meeting(&conn, "m2").unwrap();
        let name: Option<String> =
            conn.query_row("SELECT p.name FROM speakers s JOIN people p ON p.id = s.person_id WHERE s.id = ?1", [&again], |r| r.get(0)).optional().unwrap();
        assert_eq!(name.as_deref(), Some("Veli"));
    }

    #[test]
    fn one_person_is_matched_once_per_meeting() {
        let conn = db::open(&tempfile::tempdir().unwrap().keep().join("k.db")).unwrap();
        for m in ["m1", "m2"] {
            db::create_meeting(&conn, m, "in_person", "").unwrap();
        }
        let a = speaker(&conn, "m1", 0, &[1.0, 0.0]);
        db::name_speaker(&conn, &a, "Ahmet").unwrap();
        enroll(&conn, &a, None).unwrap();
        let close = speaker(&conn, "m2", 0, &[1.0, 0.05]);
        let closer = speaker(&conn, "m2", 1, &[1.0, 0.01]);
        assert_eq!(match_meeting(&conn, "m2").unwrap(), 1);
        let pid = |s: &str| -> Option<String> { conn.query_row("SELECT person_id FROM speakers WHERE id = ?1", [s], |r| r.get(0)).unwrap() };
        assert!(pid(&closer).is_some(), "the best match wins");
        assert!(pid(&close).is_none());
    }

    #[test]
    fn reads_one_channel_of_a_turn() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.wav");
        // 2 s stereo: left = +1000, right = -1000.
        let mut w = crate::wav::WavWriter::create(&path, 16_000, 2).unwrap();
        let frames: Vec<i16> = (0..32_000).flat_map(|_| [1000i16, -1000]).collect();
        w.write_samples(&frames).unwrap();
        w.finish().unwrap();
        let s = speaker_samples(path.to_str().unwrap(), 1, &[(0, 2000)]).unwrap();
        assert_eq!(s.len(), (2000 - 300) * 16);
        assert!(s.iter().all(|x| (*x + 1000.0 / 32768.0).abs() < 1e-6));
    }
}
