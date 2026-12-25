//! Speech-to-text. Deepgram pre-recorded API with multichannel + diarization,
//! or a demo transcript when no key is set (so the rest of the app can be used).

use crate::db::RawSegment;
use anyhow::{Context, Result, bail};
use serde::Deserialize;
use std::path::Path;

pub struct Transcript {
    pub provider: &'static str,
    pub language: Option<String>,
    pub segments: Vec<RawSegment>,
}

/// `online`: channel 0 is your own mic (one voice by design); otherwise, as in a room or a
/// phone recording, everyone may be on it.
pub async fn transcribe(
    key: Option<&str>,
    wav: &Path,
    language: &str,
    vocabulary: &[String],
    online: bool,
) -> Result<Transcript> {
    let Some(key) = key else { return Ok(demo()) };
    let mut q = vec![
        ("model", "nova-3".to_string()),
        ("multichannel", "true".into()),
        ("diarize", "true".into()),
        ("utterances", "true".into()),
        ("smart_format", "true".into()),
        ("punctuate", "true".into()),
    ];
    if language == "auto" {
        q.push(("detect_language", "true".into()));
    } else {
        q.push(("language", language.into()));
    }
    for term in vocabulary.iter().take(100) {
        q.push(("keyterm", term.clone()));
    }
    let main: DgResponse = serde_json::from_str(&listen(key, wav, &q).await?).context("Deepgram yanıtı okunamadı")?;
    let mut t = transcript(&main);

    // nova-3 can hear one voice where there are two (two people around one phone, in Turkish
    // at least), while nova-2 still tells them apart: for such channels take the speakers from
    // a nova-2 pass and keep nova-3's words.
    let lone = lone_channels(&main, online);
    if !lone.is_empty() {
        let mut q = vec![("model", "nova-2".to_string()), ("multichannel", "true".into()), ("diarize", "true".into())];
        match t.language.as_deref().or(Some(language).filter(|l| *l != "auto")) {
            Some(l) => q.push(("language", l.into())),
            None => q.push(("detect_language", "true".into())),
        }
        // A failed second pass leaves the transcript as nova-3 gave it.
        match listen(key, wav, &q).await.and_then(|b| Ok(serde_json::from_str::<DgResponse>(&b)?)) {
            Ok(aux) => {
                for ch in lone {
                    if let Some(segs) = rediarize(&main, &aux, ch) {
                        t.segments.retain(|s| s.channel != ch as i64);
                        t.segments.extend(segs);
                    }
                }
                t.segments.sort_by_key(|s| (s.start_ms, s.channel));
            }
            Err(e) => eprintln!("nova-2 konuşmacı geçişi başarısız: {e:#}"),
        }
    }
    Ok(t)
}

fn http_client() -> reqwest::Client {
    #[cfg(target_os = "android")]
    {
        crate::android::http_client()
    }
    #[cfg(not(target_os = "android"))]
    {
        reqwest::Client::new()
    }
}

async fn listen(key: &str, wav: &Path, query: &[(&str, String)]) -> Result<String> {
    let url = reqwest::Url::parse_with_params("https://api.deepgram.com/v1/listen", query)?;
    let file = tokio::fs::File::open(wav).await.context("open recording")?;
    let resp = http_client()
        .post(url)
        .header("Authorization", format!("Token {key}"))
        .header("Content-Type", "audio/wav")
        .body(reqwest::Body::from(file))
        .timeout(std::time::Duration::from_secs(60 * 30))
        .send()
        .await
        .context("Deepgram'a bağlanılamadı")?;
    let status = resp.status();
    let body = resp.text().await?;
    if !status.is_success() {
        bail!(
            "Deepgram {status}: {}",
            body.chars().take(400).collect::<String>()
        );
    }
    Ok(body)
}

#[derive(Deserialize)]
struct DgResponse {
    results: DgResults,
}
#[derive(Deserialize)]
struct DgResults {
    #[serde(default)]
    utterances: Vec<DgUtterance>,
    #[serde(default)]
    channels: Vec<DgChannel>,
}
#[derive(Deserialize)]
struct DgUtterance {
    start: f64,
    end: f64,
    #[serde(default)]
    channel: i64,
    #[serde(default)]
    speaker: Option<i64>,
    transcript: String,
    #[serde(default)]
    words: Vec<DgWord>,
}
#[derive(Deserialize)]
struct DgChannel {
    #[serde(default)]
    detected_language: Option<String>,
    #[serde(default)]
    alternatives: Vec<DgAlternative>,
}
#[derive(Deserialize)]
struct DgAlternative {
    #[serde(default)]
    words: Vec<DgWord>,
}
#[derive(Deserialize)]
struct DgWord {
    start: f64,
    end: f64,
    #[serde(default)]
    speaker: Option<i64>,
    #[serde(default)]
    word: String,
    #[serde(default)]
    punctuated_word: Option<String>,
}

fn words(r: &DgResponse, ch: usize) -> &[DgWord] {
    r.results.channels.get(ch).and_then(|c| c.alternatives.first()).map_or(&[], |a| &a.words)
}

#[cfg(test)]
fn parse_deepgram(body: &str) -> Result<Transcript> {
    let r: DgResponse = serde_json::from_str(body).context("Deepgram yanıtı okunamadı")?;
    Ok(transcript(&r))
}

fn transcript(r: &DgResponse) -> Transcript {
    let mut segments: Vec<RawSegment> = r
        .results
        .utterances
        .iter()
        .filter(|u| !u.transcript.trim().is_empty())
        .map(|u| RawSegment {
            channel: u.channel.clamp(0, 1),
            speaker: u.speaker.unwrap_or(0),
            start_ms: (u.start * 1000.0).round() as i64,
            end_ms: (u.end * 1000.0).round() as i64,
            text: u.transcript.trim().to_string(),
        })
        .collect();
    segments.sort_by_key(|s| (s.start_ms, s.channel));
    let language = r
        .results
        .channels
        .iter()
        .find_map(|c| c.detected_language.clone());
    Transcript {
        provider: "deepgram",
        language,
        segments,
    }
}

/// Channels with enough speech that diarization put all on one speaker. In an online meeting
/// channel 0 is your own mic, where one voice is expected. (The desktop records two channels
/// in a room too, with everyone on channel 0.)
fn lone_channels(r: &DgResponse, online: bool) -> Vec<usize> {
    (0..r.results.channels.len().min(2))
        .filter(|&ch| !(online && ch == 0))
        .filter(|&ch| {
            let w = words(r, ch);
            w.len() >= 15 && w.iter().all(|x| x.speaker == w[0].speaker)
        })
        .collect()
}

/// `main`'s utterances on channel `ch`, each word labelled with the speaker `aux` heard at
/// that moment and split where the speaker changes. None if `aux` heard one voice too.
fn rediarize(main: &DgResponse, aux: &DgResponse, ch: usize) -> Option<Vec<RawSegment>> {
    let aw = words(aux, ch);
    let mut counts = std::collections::HashMap::new();
    for w in aw {
        *counts.entry(w.speaker.unwrap_or(0)).or_insert(0) += 1;
    }
    // A voice with one or two words is more likely a glitch than a person.
    if counts.values().filter(|&&n| n >= 3).count() < 2 {
        return None;
    }
    let speaker_at = |t: f64| -> i64 {
        let i = aw.partition_point(|w| w.end < t);
        let dist = |w: &DgWord| if t < w.start { w.start - t } else { (t - w.end).max(0.0) };
        [i.checked_sub(1), Some(i)]
            .into_iter()
            .flatten()
            .filter_map(|j| aw.get(j))
            .min_by(|a, b| dist(a).total_cmp(&dist(b)))
            .and_then(|w| w.speaker)
            .unwrap_or(0)
    };
    let mut out: Vec<RawSegment> = Vec::new();
    for u in main.results.utterances.iter().filter(|u| u.channel == ch as i64) {
        let mut last: Option<i64> = None;
        for w in &u.words {
            let sp = speaker_at((w.start + w.end) / 2.0);
            let text = w.punctuated_word.as_deref().unwrap_or(&w.word);
            match out.last_mut() {
                Some(s) if last == Some(sp) => {
                    s.end_ms = (w.end * 1000.0).round() as i64;
                    s.text.push(' ');
                    s.text.push_str(text);
                }
                _ => out.push(RawSegment {
                    channel: ch as i64,
                    speaker: sp,
                    start_ms: (w.start * 1000.0).round() as i64,
                    end_ms: (w.end * 1000.0).round() as i64,
                    text: text.to_string(),
                }),
            }
            last = Some(sp);
        }
    }
    Some(out)
}

fn demo() -> Transcript {
    let lines = [
        (
            0,
            0,
            "Merhaba, bu bir demo transkript. Deepgram anahtarı eklenince gerçek kayıt yazıya dökülecek.",
        ),
        (
            1,
            0,
            "Anladım. O zaman bütçe planını bu hafta bitirelim mi?",
        ),
        (0, 0, "Evet, rakamları cuma gününe kadar gönderirim."),
        (1, 1, "Ben de tasarım taslağını pazartesi paylaşırım."),
    ];
    let mut t = 0;
    let segments = lines
        .iter()
        .map(|(ch, sp, text)| {
            let s = RawSegment {
                channel: *ch,
                speaker: *sp,
                start_ms: t,
                end_ms: t + 4000,
                text: text.to_string(),
            };
            t += 4500;
            s
        })
        .collect();
    Transcript {
        provider: "demo",
        language: Some("tr".into()),
        segments,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_multichannel_diarized_utterances() {
        let body = r#"{
          "metadata": {"request_id": "x"},
          "results": {
            "channels": [{"alternatives": [], "detected_language": "tr"}, {"alternatives": []}],
            "utterances": [
              {"start": 3.2, "end": 5.0, "confidence": 0.9, "channel": 1, "speaker": 1, "transcript": "Tamam.", "words": [], "id": "b"},
              {"start": 0.0, "end": 3.1, "confidence": 0.9, "channel": 0, "speaker": 0, "transcript": " Merhaba ", "words": [], "id": "a"},
              {"start": 6.0, "end": 6.5, "confidence": 0.9, "channel": 1, "speaker": 0, "transcript": "  ", "words": [], "id": "c"}
            ]
          }
        }"#;
        let t = parse_deepgram(body).unwrap();
        assert_eq!(t.language.as_deref(), Some("tr"));
        assert_eq!(
            t.segments,
            vec![
                RawSegment {
                    channel: 0,
                    speaker: 0,
                    start_ms: 0,
                    end_ms: 3100,
                    text: "Merhaba".into()
                },
                RawSegment {
                    channel: 1,
                    speaker: 1,
                    start_ms: 3200,
                    end_ms: 5000,
                    text: "Tamam.".into()
                },
            ]
        );
    }

    #[test]
    fn second_pass_splits_a_lone_speaker() {
        let w = |s: f64, sp: i64, t: &str| format!(r#"{{"start":{s},"end":{},"speaker":{sp},"word":"{t}","punctuated_word":"{t}"}}"#, s + 0.4);
        // nova-3: one utterance, all speaker 0. nova-2: the middle two words are a second voice.
        let words3 = (0..16).map(|i| w(i as f64 * 0.5, 0, &format!("w{i}"))).collect::<Vec<_>>().join(",");
        let main = format!(r#"{{"results":{{"channels":[{{"alternatives":[{{"words":[{words3}]}}]}}],
            "utterances":[{{"start":0,"end":7.9,"channel":0,"speaker":0,"transcript":"x","words":[{words3}]}}]}}}}"#);
        let words2 = (0..16).map(|i| w(i as f64 * 0.5 + 0.05, if (6..10).contains(&i) { 1 } else { 0 }, "y")).collect::<Vec<_>>().join(",");
        let aux = format!(r#"{{"results":{{"channels":[{{"alternatives":[{{"words":[{words2}]}}]}}]}}}}"#);
        let (main, aux): (DgResponse, DgResponse) = (serde_json::from_str(&main).unwrap(), serde_json::from_str(&aux).unwrap());
        assert_eq!(lone_channels(&main, false), vec![0]);
        let segs = rediarize(&main, &aux, 0).unwrap();
        assert_eq!(segs.iter().map(|s| s.speaker).collect::<Vec<_>>(), vec![0, 1, 0]);
        assert_eq!(segs[1].text, "w6 w7 w8 w9");
        assert_eq!((segs[1].start_ms, segs[1].end_ms), (3000, 4900));
        // nova-2 hearing one voice too changes nothing.
        assert!(rediarize(&main, &main, 0).is_none());
        // Online: your own mic (0) is one voice by design; only the other side is checked.
        // In a room everyone is on channel 0 of the desktop's two-channel file.
        let two: DgResponse = serde_json::from_str(&format!(
            r#"{{"results":{{"channels":[{{"alternatives":[{{"words":[{words3}]}}]}},{{"alternatives":[{{"words":[{words3}]}}]}}]}}}}"#
        ))
        .unwrap();
        assert_eq!(lone_channels(&two, true), vec![1]);
        assert_eq!(lone_channels(&two, false), vec![0, 1]);
    }
}
