//! Records the microphone (left channel) and the system output via WASAPI loopback
//! (right channel) into one 16 kHz stereo WAV. The mic stream drives the clock: loopback
//! delivers nothing while the PC is silent, so missing loopback samples become zeros.

use crate::wav::WavWriter;
use anyhow::{Context, Result, anyhow};
use serde::Serialize;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub const SAMPLE_RATE: usize = 16_000;
/// Loopback samples kept waiting for mic samples; more than this is clock drift and gets dropped.
const MAX_LOOPBACK_BACKLOG: usize = SAMPLE_RATE / 2;

#[derive(Serialize, Clone, Debug)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub default: bool,
}

pub fn list_microphones() -> Result<Vec<Device>> {
    let _ = wasapi::initialize_mta();
    let en = wasapi::DeviceEnumerator::new()?;
    let default_id = en
        .get_default_device(wasapi::Direction::Capture)
        .and_then(|d| d.get_id())
        .ok();
    let mut out = vec![];
    for dev in &en.get_device_collection(wasapi::Direction::Capture)? {
        let dev = dev?;
        let id = dev.get_id()?;
        out.push(Device {
            default: Some(&id) == default_id.as_ref(),
            name: dev.get_friendlyname()?,
            id,
        });
    }
    Ok(out)
}

/// Pairs mic samples with loopback samples into interleaved stereo frames.
#[derive(Default)]
pub struct Mixer {
    loopback: VecDeque<i16>,
}

impl Mixer {
    pub fn mix(&mut self, mic: &[i16], loopback: &[i16]) -> Vec<i16> {
        self.loopback.extend(loopback);
        let excess = self
            .loopback
            .len()
            .saturating_sub(MAX_LOOPBACK_BACKLOG + mic.len());
        self.loopback.drain(..excess);
        let mut out = Vec::with_capacity(mic.len() * 2);
        for &m in mic {
            out.push(m);
            out.push(self.loopback.pop_front().unwrap_or(0));
        }
        out
    }
}

pub fn rms(samples: &[i16]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f64 = samples.iter().map(|&s| (s as f64 / 32768.0).powi(2)).sum();
    (sum / samples.len() as f64).sqrt() as f32
}

fn bytes_to_i16(q: &mut VecDeque<u8>) -> Vec<i16> {
    let n = q.len() / 2;
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        let (a, b) = (q.pop_front().unwrap(), q.pop_front().unwrap());
        out.push(i16::from_le_bytes([a, b]));
    }
    out
}

struct Stream {
    client: wasapi::AudioClient,
    capture: wasapi::AudioCaptureClient,
    event: Option<wasapi::Handle>,
}

fn format() -> wasapi::WaveFormat {
    wasapi::WaveFormat::new(16, 16, wasapi::SampleType::Int, SAMPLE_RATE, 1, None)
}

fn open_mic(mic_id: Option<&str>) -> Result<Stream> {
    let en = wasapi::DeviceEnumerator::new()?;
    let dev = match mic_id {
        Some(id) => en.get_device(id)?,
        None => en
            .get_default_device(wasapi::Direction::Capture)
            .context("mikrofon bulunamadı")?,
    };
    let mut client = dev.get_iaudioclient()?;
    let (def, _) = client.get_device_period()?;
    client.initialize_client(
        &format(),
        wasapi::Direction::Capture,
        wasapi::StreamMode::EventsShared {
            autoconvert: true,
            buffer_duration_hns: def * 4,
        },
        None,
    )?;
    let event = client.set_get_eventhandle()?;
    let capture = client.get_audiocaptureclient()?;
    client.start_stream()?;
    Ok(Stream {
        client,
        capture,
        event: Some(event),
    })
}

fn open_loopback() -> Result<Stream> {
    let en = wasapi::DeviceEnumerator::new()?;
    let dev = en.get_default_device(wasapi::Direction::Render)?;
    let mut client = dev.get_iaudioclient()?;
    // Capture direction on a render device = loopback.
    client.initialize_client(
        &format(),
        wasapi::Direction::Capture,
        wasapi::StreamMode::PollingShared {
            autoconvert: true,
            buffer_duration_hns: 2_000_000,
        },
        None,
    )?;
    let capture = client.get_audiocaptureclient()?;
    client.start_stream()?;
    Ok(Stream {
        client,
        capture,
        event: None,
    })
}

fn drain(s: &Stream, q: &mut VecDeque<u8>) -> Result<()> {
    while s.capture.get_next_packet_size()?.unwrap_or(0) > 0 {
        s.capture.read_from_device_to_deque(q)?;
    }
    Ok(())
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
    /// Starts capture on its own thread. Returns once the mic is open, or with the open error.
    pub fn start(
        path: PathBuf,
        mic_id: Option<String>,
        with_system_audio: bool,
        on_levels: impl Fn(Levels) + Send + 'static,
    ) -> Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let switch_mic = Arc::new(Mutex::new(None::<String>));
        let (ready_tx, ready_rx) = mpsc::channel::<Result<()>>();
        let (stop2, switch2) = (stop.clone(), switch_mic.clone());
        let handle = std::thread::Builder::new()
            .name("recorder".into())
            .spawn(move || {
                let _ = wasapi::initialize_mta();
                let mut mic = match open_mic(mic_id.as_deref()) {
                    Ok(m) => m,
                    Err(e) => {
                        let msg = format!("{e:#}");
                        let _ = ready_tx.send(Err(e));
                        return Err(anyhow!(msg));
                    }
                };
                // No output device (or loopback refused) is not fatal: the right channel stays silent.
                let loopback = if with_system_audio {
                    open_loopback().ok()
                } else {
                    None
                };
                let mut wav = match WavWriter::create(&path, SAMPLE_RATE as u32, 2) {
                    Ok(w) => w,
                    Err(e) => {
                        let _ = ready_tx.send(Err(e.into()));
                        return Ok(());
                    }
                };
                let _ = ready_tx.send(Ok(()));
                let (mut mq, mut lq) = (VecDeque::new(), VecDeque::new());
                let mut mixer = Mixer::default();
                let (mut last_flush, mut last_level) = (Instant::now(), Instant::now());
                let (mut peak_mic, mut peak_sys) = (0f32, 0f32);
                // Any early exit (mic unplugged, disk full) still finalizes the WAV below.
                let r = (|| -> Result<()> {
                while !stop2.load(Ordering::Relaxed) {
                    if let Some(id) = switch2.lock().unwrap().take() {
                        let _ = mic.client.stop_stream();
                        mic = open_mic(Some(&id)).or_else(|_| open_mic(None))?;
                    }
                    if let Some(ev) = &mic.event {
                        let _ = ev.wait_for_event(200);
                    }
                    drain(&mic, &mut mq)?;
                    if let Some(lb) = &loopback {
                        let _ = drain(lb, &mut lq);
                    }
                    let m = bytes_to_i16(&mut mq);
                    let l = bytes_to_i16(&mut lq);
                    peak_mic = peak_mic.max(rms(&m));
                    peak_sys = peak_sys.max(rms(&l));
                    wav.write_samples(&mixer.mix(&m, &l))?;
                    if last_flush.elapsed() > Duration::from_secs(5) {
                        wav.flush()?;
                        last_flush = Instant::now();
                    }
                    if last_level.elapsed() > Duration::from_millis(100) {
                        on_levels(Levels {
                            mic: peak_mic,
                            system: peak_sys,
                        });
                        (peak_mic, peak_sys) = (0.0, 0.0);
                        last_level = Instant::now();
                    }
                }
                Ok(())
                })();
                let _ = mic.client.stop_stream();
                if let Some(lb) = &loopback {
                    let _ = lb.client.stop_stream();
                }
                let finished = wav.finish();
                r?;
                Ok(finished?)
            })?;
        ready_rx.recv().context("kayıt başlatılamadı")??;
        Ok(Self {
            stop,
            switch_mic,
            handle: Some(handle),
            started: Instant::now(),
        })
    }

    pub fn switch_mic(&self, id: String) {
        *self.switch_mic.lock().unwrap() = Some(id);
    }

    /// The capture thread ended on its own (an error); `stop` returns why.
    pub fn died(&self) -> bool {
        self.handle.as_ref().is_some_and(|h| h.is_finished())
    }

    /// Stops capture and finalizes the WAV.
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
    fn mixer_pads_silence_and_drops_drift() {
        let mut m = Mixer::default();
        assert_eq!(m.mix(&[1, 2], &[]), vec![1, 0, 2, 0]);
        assert_eq!(m.mix(&[3], &[9, 8]), vec![3, 9]);
        assert_eq!(m.mix(&[4], &[]), vec![4, 8]);
        let big = vec![7i16; SAMPLE_RATE * 2];
        m.mix(&[0], &big);
        assert!(m.loopback.len() <= MAX_LOOPBACK_BACKLOG);
    }

    /// Uses real audio devices: `cargo test -- --ignored records_real_devices`.
    #[test]
    #[ignore]
    fn records_real_devices() {
        println!("mics: {:?}", list_microphones().unwrap());
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("r.wav");
        let peaks = Arc::new(Mutex::new((0f32, 0f32)));
        let pk = peaks.clone();
        let r = Recording::start(p.clone(), None, true, move |l| {
            let mut g = pk.lock().unwrap();
            g.0 = g.0.max(l.mic);
            g.1 = g.1.max(l.system);
        })
        .unwrap();
        std::thread::sleep(Duration::from_secs(3));
        r.stop().unwrap();
        let len = std::fs::metadata(&p).unwrap().len();
        let secs = (len - 44) as f64 / (SAMPLE_RATE as f64 * 4.0);
        println!(
            "wav {len} bytes = {secs:.2}s, peaks {:?}",
            peaks.lock().unwrap()
        );
        assert!((2.5..3.6).contains(&secs), "unexpected length {secs}");
    }

    #[test]
    fn rms_of_full_scale_is_one() {
        assert!((rms(&[i16::MIN, i16::MIN]) - 1.0).abs() < 1e-3);
        assert_eq!(rms(&[]), 0.0);
    }
}
