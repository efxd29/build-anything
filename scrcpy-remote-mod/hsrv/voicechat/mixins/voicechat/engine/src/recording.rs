//! Voice recording: separate track per speaker, as the original records.
//! Original writes MP3 (LAME); no MP3 encoder is in Horizon's lock, so this
//! port writes WAV (PCM16) per speaker — listed as a format difference in
//! the report. Gated by server `allow_recording` + client toggle.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

pub struct TrackRecorder {
    dir: PathBuf,
    tracks: BTreeMap<String, Vec<i16>>,
    pub recording: bool,
}
impl TrackRecorder {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            tracks: BTreeMap::new(),
            recording: false,
        }
    }
    pub fn start(&mut self) {
        self.tracks.clear();
        self.recording = true;
    }
    pub fn push(&mut self, speaker_name: &str, samples: &[f32]) {
        if !self.recording {
            return;
        }
        let track = self.tracks.entry(sanitize(speaker_name)).or_default();
        track.extend(
            samples
                .iter()
                .map(|s| (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16),
        );
    }
    /// Stop and write one WAV per speaker; returns written paths.
    pub fn stop(&mut self) -> std::io::Result<Vec<PathBuf>> {
        self.recording = false;
        std::fs::create_dir_all(&self.dir)?;
        let mut out = Vec::new();
        for (name, samples) in std::mem::take(&mut self.tracks) {
            let path = self.dir.join(format!("{name}.wav"));
            write_wav(&path, &samples, crate::proto::SAMPLE_RATE)?;
            out.push(path);
        }
        Ok(out)
    }
}

fn sanitize(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

pub fn write_wav(path: &Path, samples: &[i16], sample_rate: u32) -> std::io::Result<()> {
    let mut f = std::fs::File::create(path)?;
    let data_len = (samples.len() * 2) as u32;
    f.write_all(b"RIFF")?;
    f.write_all(&(36 + data_len).to_le_bytes())?;
    f.write_all(b"WAVEfmt ")?;
    f.write_all(&16u32.to_le_bytes())?;
    f.write_all(&1u16.to_le_bytes())?; // PCM
    f.write_all(&1u16.to_le_bytes())?; // mono
    f.write_all(&sample_rate.to_le_bytes())?;
    f.write_all(&(sample_rate * 2).to_le_bytes())?;
    f.write_all(&2u16.to_le_bytes())?;
    f.write_all(&16u16.to_le_bytes())?;
    f.write_all(b"data")?;
    f.write_all(&data_len.to_le_bytes())?;
    for s in samples {
        f.write_all(&s.to_le_bytes())?;
    }
    Ok(())
}

/// Simple noise gate (the original's denoiser is RNNoise, default off;
/// this is a small original gate, not RNNoise — quality difference noted).
#[derive(Debug)]
pub struct NoiseGate {
    pub threshold_db: f32,
    open: bool,
    hold: u32,
}
impl Default for NoiseGate {
    fn default() -> Self {
        Self {
            threshold_db: -45.0,
            open: false,
            hold: 0,
        }
    }
}
impl NoiseGate {
    pub fn process(&mut self, samples: &mut [f32]) {
        if crate::audio::level_db(samples) >= self.threshold_db {
            self.open = true;
            self.hold = 10;
        } else if self.hold > 0 {
            self.hold -= 1;
        } else {
            self.open = false;
        }
        if !self.open {
            for s in samples.iter_mut() {
                *s *= 0.05;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_tracks_written() {
        let dir = std::env::temp_dir().join(format!("vc-rec-test-{}", std::process::id()));
        let mut rec = TrackRecorder::new(dir.clone());
        rec.start();
        rec.push("BendolFRA", &[0.5; 960]);
        rec.push("Audia", &[0.25; 960]);
        let paths = rec.stop().unwrap();
        assert_eq!(paths.len(), 2);
        for p in &paths {
            let bytes = std::fs::read(p).unwrap();
            assert_eq!(&bytes[..4], b"RIFF");
            assert_eq!(bytes.len(), 44 + 1920);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn gate_suppresses_quiet() {
        let mut gate = NoiseGate::default();
        let mut quiet = vec![0.0001f32; 960];
        gate.process(&mut quiet);
        assert!(quiet[0] < 0.0001);
        let mut loud = vec![0.5f32; 960];
        gate.process(&mut loud);
        assert_eq!(loud[0], 0.5);
    }
}
