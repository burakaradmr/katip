//! A recording made elsewhere (a phone voice memo, a Zoom recording) decoded into the app's
//! own WAV, so the rest of the pipeline (Deepgram, speaker clips, the player) treats it like
//! a recording. The server does this with ffmpeg; the desktop has no ffmpeg, so symphonia.

use crate::wav::WavWriter;
use anyhow::{Context, Result};
use std::path::Path;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

/// Speech needs no more; an hour is 115 MB at 16 kHz mono instead of 600 at 48 kHz stereo.
const OUT_RATE: u32 = 16_000;

/// Decodes `src` into a mono WAV of at most 16 kHz at `dst`; returns its length in ms.
/// `ext` (the file's extension) only hints the container; the content decides.
pub fn decode_to_wav(src: Box<dyn MediaSource>, ext: &str, dst: &Path) -> Result<i64> {
    let res = decode(src, ext, dst);
    if res.is_err() {
        let _ = std::fs::remove_file(dst);
    }
    res
}

fn decode(src: Box<dyn MediaSource>, ext: &str, dst: &Path) -> Result<i64> {
    // Symphonia's own words ("unsupported feature: core (codec)") mean nothing to the user.
    let unreadable = |_| anyhow::anyhow!("bu ses dosyası okunamadı: masaüstünde mp3, m4a, wav, flac ya da ogg olmalı (WhatsApp sesli mesajları için hesapla kullan)");
    let mut hint = Hint::new();
    hint.with_extension(ext);
    let mut format = symphonia::default::get_probe()
        .format(&hint, MediaSourceStream::new(src, Default::default()), &FormatOptions::default(), &MetadataOptions::default())
        .map_err(unreadable)?
        .format;
    let track = format.tracks().iter().find(|t| t.codec_params.codec != CODEC_TYPE_NULL).context("dosyada ses yok")?;
    let track_id = track.id;
    let mut decoder = symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default()).map_err(unreadable)?;

    let mut out: Option<(WavWriter, Down, u32)> = None;
    let mut written = 0u64;
    let mut mono = Vec::new();
    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(Error::ResetRequired) => break,
            Err(e) => return Err(unreadable(e)),
        };
        if packet.track_id() != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            // A damaged frame (a cut-off download): skip it, keep the rest.
            Err(Error::DecodeError(_)) => continue,
            Err(e) => return Err(unreadable(e)),
        };
        let spec = *decoded.spec();
        let channels = spec.channels.count().max(1);
        let mut buf = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
        buf.copy_interleaved_ref(decoded);
        if out.is_none() {
            let rate = spec.rate.min(OUT_RATE);
            out = Some((WavWriter::create(dst, rate, 1)?, Down::new(spec.rate, rate), rate));
        }
        let (w, down, _) = out.as_mut().unwrap();
        mono.clear();
        for frame in buf.samples().chunks(channels) {
            down.push(frame.iter().sum::<f32>() / channels as f32, &mut mono);
        }
        w.write_samples(&mono)?;
        written += mono.len() as u64;
    }
    let (w, _, rate) = out.context("dosyada ses yok")?;
    w.finish()?;
    anyhow::ensure!(written > 0, "dosyada ses yok");
    Ok((written * 1000 / rate as u64) as i64)
}

/// Averages each run of input samples into one output sample: decimation with the average
/// as a crude low-pass, enough for speech. At equal rates every sample passes through.
struct Down {
    step: f64,
    next: f64,
    seen: u64,
    sum: f32,
    n: u32,
}

impl Down {
    fn new(in_rate: u32, out_rate: u32) -> Self {
        let step = in_rate as f64 / out_rate as f64;
        Down { step, next: step, seen: 0, sum: 0.0, n: 0 }
    }

    fn push(&mut self, x: f32, out: &mut Vec<i16>) {
        self.sum += x;
        self.n += 1;
        self.seen += 1;
        if self.seen as f64 >= self.next {
            out.push((self.sum / self.n as f32 * 32767.0).clamp(-32768.0, 32767.0) as i16);
            self.sum = 0.0;
            self.n = 0;
            self.next += self.step;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn down_keeps_the_length_and_the_level() {
        let mut out = vec![];
        let mut d = Down::new(48_000, 16_000);
        (0..48_000).for_each(|_| d.push(0.5, &mut out));
        assert_eq!(out.len(), 16_000);
        assert!(out.iter().all(|&s| s == 16383));
        let mut out = vec![];
        let mut d = Down::new(44_100, 16_000);
        (0..44_100).for_each(|_| d.push(-1.0, &mut out));
        assert_eq!(out.len(), 16_000);
        assert_eq!(out[0], -32767);
        let mut out = vec![];
        let mut d = Down::new(8_000, 8_000);
        (0..10).for_each(|i| d.push(i as f32 / 10.0, &mut out));
        assert_eq!(out.len(), 10);
    }

    #[test]
    fn a_stereo_48k_wav_becomes_mono_16k() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("in.wav");
        let mut w = WavWriter::create(&src, 48_000, 2).unwrap();
        // One second: left at half volume, right silent; mono is a quarter.
        w.write_samples(&[16384i16, 0].repeat(48_000)).unwrap();
        w.finish().unwrap();
        let dst = dir.path().join("out.wav");
        let file = std::fs::File::open(&src).unwrap();
        assert_eq!(decode_to_wav(Box::new(file), "wav", &dst).unwrap(), 1000);
        let b = std::fs::read(&dst).unwrap();
        assert_eq!(u16::from_le_bytes([b[22], b[23]]), 1);
        assert_eq!(u32::from_le_bytes(b[24..28].try_into().unwrap()), 16_000);
        assert_eq!(b.len(), 44 + 16_000 * 2);
        let s = i16::from_le_bytes([b[100], b[101]]);
        assert!((s - 8192).abs() < 4, "{s}");
        assert_eq!(crate::wav::duration_ms(&dst).unwrap(), 1000);

        // Not audio: an error, and no file left behind.
        let junk = Box::new(std::io::Cursor::new(b"not audio at all".to_vec()));
        assert!(decode_to_wav(junk, "mp3", &dst).is_err());
        assert!(!dst.exists());
    }
}
