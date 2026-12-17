//! Microphone recording with cpal (CoreAudio on macOS). Same API as the WASAPI recorder.
//! Writes the same 16 kHz stereo WAV: channel 0 = mic, channel 1 = system audio.
// shortcut: no system audio on macOS yet (needs ScreenCaptureKit); channel 1 stays silent,
// so online meetings only hear the other side through the mic. Add SCK capture when a Mac can test it.

use crate::wav::WavWriter;
use anyhow::{anyhow, Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub const SAMPLE_RATE: usize = 16_000;

#[derive(Serialize, Clone, Debug)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub default: bool,
}

fn device_name(d: &cpal::Device) -> String {
    d.description().map(|x| x.name().to_string()).unwrap_or_else(|_| "?".into())
}

pub fn list_microphones() -> Result<Vec<Device>> {
    let host = cpal::default_host();
    let default = host.default_input_device().map(|d| device_name(&d));
    Ok(host
        .input_devices()?
        .map(|d| {
            let name = device_name(&d);
            Device { default: Some(&name) == default.as_ref(), id: name.clone(), name }
        })
        .collect())
}

pub fn rms(samples: &[i16]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f64 = samples.iter().map(|&s| (s as f64 / 32768.0).powi(2)).sum();
    (sum / samples.len() as f64).sqrt() as f32
}

/// Mono, any rate -> 16 kHz i16, by linear interpolation; keeps its position across chunks.
struct Resampler {
    step: f64,
    pos: f64,
    last: f32,
}

impl Resampler {
    fn new(rate: u32) -> Self {
        Self { step: rate as f64 / SAMPLE_RATE as f64, pos: 0.0, last: 0.0 }
    }

    fn push(&mut self, input: &[f32], out: &mut Vec<i16>) {
        // `pos` is relative to `last` (index -1) followed by `input`.
        while self.pos < input.len() as f64 {
            let i = self.pos.floor() as isize;
            let frac = (self.pos - i as f64) as f32;
            let a = if i == 0 { self.last } else { input[(i - 1) as usize] };
            let b = input[i as usize];
            out.push(((a + (b - a) * frac).clamp(-1.0, 1.0) * 32767.0) as i16);
            self.pos += self.step;
        }
        self.pos -= input.len() as f64;
        if let Some(&l) = input.last() {
            self.last = l;
        }
    }
}

/// `dead` is set when the device goes away (unplugged), which ends the recording.
fn open_mic(id: Option<&str>, tx: mpsc::Sender<Vec<f32>>, dead: Arc<AtomicBool>) -> Result<(cpal::Stream, u32)> {
    let host = cpal::default_host();
    let dev = match id {
        Some(id) => host.input_devices()?.find(|d| device_name(d) == id),
        None => None,
    }
    .or_else(|| host.default_input_device())
    .context("mikrofon bulunamadı")?;
    let config = dev.default_input_config()?;
    let channels = config.channels() as usize;
    let rate = config.sample_rate();
    let sc: cpal::StreamConfig = config.config();
    let err = move |e: cpal::Error| {
        eprintln!("mikrofon: {e}");
        if matches!(e.kind(), cpal::ErrorKind::DeviceNotAvailable) {
            dead.store(true, Ordering::Relaxed);
        }
    };
    // Down-mix to mono f32 in the callback; resampling happens on the recorder thread.
    let stream = match config.sample_format() {
        cpal::SampleFormat::F32 => dev.build_input_stream(
            sc,
            move |d: &[f32], _| {
                let _ = tx.send(d.chunks(channels).map(|f| f.iter().sum::<f32>() / channels as f32).collect());
            },
            err,
            None,
        )?,
        cpal::SampleFormat::I16 => dev.build_input_stream(
            sc,
            move |d: &[i16], _| {
                let _ = tx.send(d.chunks(channels).map(|f| f.iter().map(|&s| s as f32 / 32768.0).sum::<f32>() / channels as f32).collect());
            },
            err,
            None,
        )?,
        f => return Err(anyhow!("desteklenmeyen ses biçimi: {f:?}")),
    };
    stream.play()?;
    Ok((stream, rate))
}

pub struct Levels {
    pub mic: f32,
    pub system: f32,
}

pub struct Recording {
    stop: Arc<AtomicBool>,
    switch_mic: Arc<Mutex<Option<String>>>,
    handle: Option<JoinHandle<Result<()>>>,
    pub started: Instant,
}

impl Recording {
    pub fn start(
        path: PathBuf,
        mic_id: Option<String>,
        _with_system_audio: bool,
        on_levels: impl Fn(Levels) + Send + 'static,
    ) -> Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let switch_mic = Arc::new(Mutex::new(None::<String>));
        let (ready_tx, ready_rx) = mpsc::channel::<Result<()>>();
        let (stop2, switch2) = (stop.clone(), switch_mic.clone());
        let handle = std::thread::Builder::new().name("recorder".into()).spawn(move || {
            // The cpal stream is not Send: it lives and dies on this thread.
            let (tx, rx) = mpsc::channel::<Vec<f32>>();
            let dead = Arc::new(AtomicBool::new(false));
            let (mut stream, rate) = match open_mic(mic_id.as_deref(), tx.clone(), dead.clone()) {
                Ok(s) => s,
                Err(e) => {
                    let msg = format!("{e:#}");
                    let _ = ready_tx.send(Err(e));
                    return Err(anyhow!(msg));
                }
            };
            let mut resampler = Resampler::new(rate);
            let mut wav = match WavWriter::create(&path, SAMPLE_RATE as u32, 2) {
                Ok(w) => w,
                Err(e) => {
                    let _ = ready_tx.send(Err(e.into()));
                    return Ok(());
                }
            };
            let _ = ready_tx.send(Ok(()));
            let (mut last_flush, mut last_level, mut peak) = (Instant::now(), Instant::now(), 0f32);
            let mut mono = Vec::new();
            // Any early exit (mic unplugged, disk full) still finalizes the WAV below.
            let r = (|| -> Result<()> {
            while !stop2.load(Ordering::Relaxed) {
                if dead.load(Ordering::Relaxed) {
                    return Err(anyhow!("mikrofon bağlantısı koptu"));
                }
                if let Some(id) = switch2.lock().unwrap().take() {
                    let _ = stream.pause(); // replaced below; the closure holds it by reference
                    let (s, r) = open_mic(Some(&id), tx.clone(), dead.clone()).or_else(|_| open_mic(None, tx.clone(), dead.clone()))?;
                    stream = s;
                    resampler = Resampler::new(r);
                }
                mono.clear();
                if let Ok(chunk) = rx.recv_timeout(Duration::from_millis(200)) {
                    resampler.push(&chunk, &mut mono);
                }
                while let Ok(chunk) = rx.try_recv() {
                    resampler.push(&chunk, &mut mono);
                }
                peak = peak.max(rms(&mono));
                let frames: Vec<i16> = mono.iter().flat_map(|&s| [s, 0]).collect();
                wav.write_samples(&frames)?;
                if last_flush.elapsed() > Duration::from_secs(5) {
                    wav.flush()?;
                    last_flush = Instant::now();
                }
                if last_level.elapsed() > Duration::from_millis(100) {
                    on_levels(Levels { mic: peak, system: 0.0 });
                    peak = 0.0;
                    last_level = Instant::now();
                }
            }
            Ok(())
            })();
            drop(stream);
            let finished = wav.finish();
            r?;
            Ok(finished?)
        })?;
        ready_rx.recv().context("kayıt başlatılamadı")??;
        Ok(Self { stop, switch_mic, handle: Some(handle), started: Instant::now() })
    }

    pub fn switch_mic(&self, id: String) {
        *self.switch_mic.lock().unwrap() = Some(id);
    }

    /// The capture thread ended on its own (an error); `stop` returns why.
    pub fn died(&self) -> bool {
        self.handle.as_ref().is_some_and(|h| h.is_finished())
    }

    pub fn stop(mut self) -> Result<()> {
        self.stop.store(true, Ordering::Relaxed);
        match self.handle.take().map(|h| h.join()) {
            Some(Ok(r)) => r,
            Some(Err(_)) => Err(anyhow!("kayıt iş parçacığı çöktü")),
            None => Ok(()),
        }
    }
}

/// A recording dropped without `stop` (an error right after starting) must not keep the mic open.
impl Drop for Recording {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resamples_48k_to_16k_across_chunks() {
        let mut r = Resampler::new(48_000);
        let mut out = Vec::new();
        let tone: Vec<f32> = (0..48_000).map(|i| (i as f32 * 0.01).sin() * 0.5).collect();
        for chunk in tone.chunks(441) {
            r.push(chunk, &mut out);
        }
        assert!((out.len() as i64 - 16_000).abs() <= 1, "1 s in, 1 s out: {}", out.len());
        // Every 3rd input sample, up to rounding.
        for (k, &s) in out.iter().enumerate().skip(1).take(500) {
            let want = tone[k * 3 - 1].clamp(-1.0, 1.0) * 32767.0;
            assert!((s as f32 - want).abs() < 200.0, "sample {k}: {s} vs {want}");
        }
    }

    #[test]
    #[ignore = "needs a real microphone"]
    fn records_from_the_default_mic() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("m.wav");
        let r = Recording::start(path.clone(), None, false, |_| {}).unwrap();
        std::thread::sleep(Duration::from_secs(2));
        r.stop().unwrap();
        let len = std::fs::metadata(&path).unwrap().len();
        assert!(len > 44 + 2 * 2 * 16_000, "2 s of stereo 16 kHz: {len}");
    }
}
