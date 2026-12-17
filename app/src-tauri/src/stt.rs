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

pub async fn transcribe(
    key: Option<&str>,
    wav: &Path,
    language: &str,
    vocabulary: &[String],
) -> Result<Transcript> {
    let Some(key) = key else { return Ok(demo()) };
    let mut url = reqwest::Url::parse("https://api.deepgram.com/v1/listen")?;
    {
        let mut q = url.query_pairs_mut();
        q.append_pair("model", "nova-3")
            .append_pair("multichannel", "true")
            .append_pair("diarize", "true")
            .append_pair("utterances", "true")
            .append_pair("smart_format", "true")
            .append_pair("punctuate", "true");
        if language == "auto" {
            q.append_pair("detect_language", "true");
        } else {
            q.append_pair("language", language);
        }
        for term in vocabulary.iter().take(100) {
            q.append_pair("keyterm", term);
        }
    }
    let file = tokio::fs::File::open(wav).await.context("open recording")?;
    let resp = reqwest::Client::new()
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
    parse_deepgram(&body)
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
}
#[derive(Deserialize)]
struct DgChannel {
    #[serde(default)]
    detected_language: Option<String>,
}

pub fn parse_deepgram(body: &str) -> Result<Transcript> {
    let r: DgResponse = serde_json::from_str(body).context("Deepgram yanıtı okunamadı")?;
    let mut segments: Vec<RawSegment> = r
        .results
        .utterances
        .into_iter()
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
    Ok(Transcript {
        provider: "deepgram",
        language,
        segments,
    })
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
}
