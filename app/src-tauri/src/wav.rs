//! Streaming 16-bit PCM WAV writer. The header is written with zero sizes at the
//! start and patched on `finish`; `repair` patches it from the file length after a crash.

use std::fs::{File, OpenOptions};
use std::io::{self, Seek, SeekFrom, Write};
use std::path::Path;

const HEADER_LEN: u64 = 44;

pub struct WavWriter {
    file: io::BufWriter<File>,
}

impl WavWriter {
    pub fn create(path: &Path, sample_rate: u32, channels: u16) -> io::Result<Self> {
        let mut file = io::BufWriter::new(File::create(path)?);
        file.write_all(&header(sample_rate, channels, 0))?;
        Ok(Self { file })
    }

    /// Interleaved samples.
    pub fn write_samples(&mut self, samples: &[i16]) -> io::Result<()> {
        for s in samples {
            self.file.write_all(&s.to_le_bytes())?;
        }
        Ok(())
    }

    pub fn flush(&mut self) -> io::Result<()> {
        self.file.flush()?;
        self.file.get_ref().sync_data()
    }

    pub fn finish(mut self) -> io::Result<()> {
        self.file.flush()?;
        let file = self.file.get_mut();
        patch_sizes(file).map(|_| ())
    }
}

/// Fixes the RIFF/data sizes of a WAV left open by a crash. Returns the audio length in bytes.
pub fn repair(path: &Path) -> io::Result<u64> {
    let mut file = OpenOptions::new().read(true).write(true).open(path)?;
    patch_sizes(&mut file)
}

fn patch_sizes(file: &mut File) -> io::Result<u64> {
    let len = file.seek(SeekFrom::End(0))?;
    if len < HEADER_LEN {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "wav shorter than header",
        ));
    }
    let data = (len - HEADER_LEN) as u32;
    file.seek(SeekFrom::Start(4))?;
    file.write_all(&(36 + data).to_le_bytes())?;
    file.seek(SeekFrom::Start(40))?;
    file.write_all(&data.to_le_bytes())?;
    file.sync_all()?;
    Ok(data as u64)
}

fn header(sample_rate: u32, channels: u16, data_len: u32) -> [u8; 44] {
    let block_align = channels * 2;
    let mut h = [0u8; 44];
    h[0..4].copy_from_slice(b"RIFF");
    h[4..8].copy_from_slice(&(36 + data_len).to_le_bytes());
    h[8..12].copy_from_slice(b"WAVE");
    h[12..16].copy_from_slice(b"fmt ");
    h[16..20].copy_from_slice(&16u32.to_le_bytes());
    h[20..22].copy_from_slice(&1u16.to_le_bytes()); // PCM
    h[22..24].copy_from_slice(&channels.to_le_bytes());
    h[24..28].copy_from_slice(&sample_rate.to_le_bytes());
    h[28..32].copy_from_slice(&(sample_rate * block_align as u32).to_le_bytes());
    h[32..34].copy_from_slice(&block_align.to_le_bytes());
    h[34..36].copy_from_slice(&16u16.to_le_bytes());
    h[36..40].copy_from_slice(b"data");
    h[40..44].copy_from_slice(&data_len.to_le_bytes());
    h
}

/// Reads one channel of a 16-bit WAV between two times, as a new mono WAV (for speaker clips).
/// Length of the audio in a WAV this app wrote (44-byte header), from its format and file size.
pub fn duration_ms(path: &Path) -> io::Result<u64> {
    use std::io::Read;
    let mut file = File::open(path)?;
    let mut h = [0u8; 44];
    file.read_exact(&mut h)?;
    let channels = u16::from_le_bytes([h[22], h[23]]) as u64;
    let rate = u32::from_le_bytes([h[24], h[25], h[26], h[27]]) as u64;
    if &h[0..4] != b"RIFF" || channels == 0 || rate == 0 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "not a wav"));
    }
    Ok((file.metadata()?.len() - HEADER_LEN) / (channels * 2) * 1000 / rate)
}

pub fn extract_clip(path: &Path, channel: u16, start_ms: u64, end_ms: u64) -> io::Result<Vec<u8>> {
    use std::io::Read;
    let mut file = File::open(path)?;
    let mut h = [0u8; 44];
    file.read_exact(&mut h)?;
    if &h[0..4] != b"RIFF" {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "not a wav"));
    }
    let channels = u16::from_le_bytes([h[22], h[23]]);
    let rate = u32::from_le_bytes([h[24], h[25], h[26], h[27]]);
    let frame = channels as usize * 2;
    let frames = ((file.metadata()?.len() - HEADER_LEN) as usize) / frame;
    let from = ((start_ms * rate as u64 / 1000) as usize).min(frames);
    let to = ((end_ms * rate as u64 / 1000) as usize)
        .min(frames)
        .max(from);
    let mut buf = vec![0u8; (to - from) * frame];
    file.seek(SeekFrom::Start(HEADER_LEN + (from * frame) as u64))?;
    file.read_exact(&mut buf)?;
    let mut out = header(rate, 1, ((to - from) * 2) as u32).to_vec();
    // A mono file (a phone recording) has no channel 1: read channel 0 instead of panicking.
    let i = channel.min(channels.saturating_sub(1)) as usize * 2;
    for f in buf.chunks_exact(frame) {
        out.extend_from_slice(&f[i..i + 2]);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finish_writes_sizes_and_repair_recovers_crash() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.wav");
        let mut w = WavWriter::create(&p, 16000, 2).unwrap();
        w.write_samples(&[1, -1, 2, -2]).unwrap();
        w.finish().unwrap();
        let b = std::fs::read(&p).unwrap();
        assert_eq!(b.len(), 52);
        assert_eq!(u32::from_le_bytes(b[40..44].try_into().unwrap()), 8);
        assert_eq!(u32::from_le_bytes(b[4..8].try_into().unwrap()), 44);

        // simulate crash: writer dropped without finish
        let p2 = dir.path().join("b.wav");
        let mut w = WavWriter::create(&p2, 16000, 2).unwrap();
        w.write_samples(&[5; 100]).unwrap();
        w.flush().unwrap();
        drop(w);
        assert_eq!(repair(&p2).unwrap(), 200);
        // 100 samples, 2 channels at 16 kHz = 50 frames ≈ 3 ms; a second of stereo 48 kHz = 1000 ms.
        assert_eq!(duration_ms(&p2).unwrap(), 3);
        let p3 = dir.path().join("d.wav");
        let mut w = WavWriter::create(&p3, 48000, 2).unwrap();
        w.write_samples(&vec![0; 96000]).unwrap();
        w.finish().unwrap();
        assert_eq!(duration_ms(&p3).unwrap(), 1000);
    }

    #[test]
    fn clip_takes_one_channel() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("c.wav");
        let mut w = WavWriter::create(&p, 1000, 2).unwrap(); // 1 kHz: 1 frame per ms
        let samples: Vec<i16> = (0..20).flat_map(|i| [i, 100 + i]).collect();
        w.write_samples(&samples).unwrap();
        w.finish().unwrap();
        let clip = extract_clip(&p, 1, 5, 8).unwrap();
        let body: Vec<i16> = clip[44..]
            .chunks(2)
            .map(|c| i16::from_le_bytes([c[0], c[1]]))
            .collect();
        assert_eq!(body, vec![105, 106, 107]);
    }

    #[test]
    fn clip_of_channel_1_in_a_mono_file_reads_channel_0() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("m.wav");
        let mut w = WavWriter::create(&p, 1000, 1).unwrap();
        w.write_samples(&(0..20).collect::<Vec<i16>>()).unwrap();
        w.finish().unwrap();
        let clip = extract_clip(&p, 1, 5, 8).unwrap();
        assert_eq!(clip.len(), 44 + 3 * 2);
        assert_eq!(i16::from_le_bytes([clip[44], clip[45]]), 5);
    }
}
