//! Client audio helpers: jitter buffer, voice-activity detection, gain.
//! Frame = 20 ms. Defaults mirror the original client config
//! (output_buffer_size 5 packets, threshold -50 dB, deactivation delays).

use std::collections::BTreeMap;

/// Per-speaker jitter buffer: holds decoded frames by sequence number and
/// releases them in order once `target` frames are buffered (or a gap is
/// older than the target, then it skips / conceals with silence).
#[derive(Debug)]
pub struct JitterBuffer {
    frames: BTreeMap<u64, Vec<f32>>,
    next_seq: Option<u64>,
    pub target: usize,
    pub dropped_late: u64,
    pub concealed: u64,
}
impl JitterBuffer {
    pub fn new(target_packets: usize) -> Self {
        Self {
            frames: BTreeMap::new(),
            next_seq: None,
            target: target_packets.max(1),
            dropped_late: 0,
            concealed: 0,
        }
    }
    pub fn push(&mut self, seq: u64, frame: Vec<f32>) {
        if let Some(next) = self.next_seq {
            if seq < next {
                self.dropped_late += 1;
                return;
            }
        }
        self.frames.insert(seq, frame);
        // Bound memory: keep at most ~2 s.
        while self.frames.len() > 100 {
            if let Some((&oldest, _)) = self.frames.iter().next() {
                self.frames.remove(&oldest);
            }
        }
    }
    /// Next frame to play, or None if still buffering / nothing arrived.
    /// Returns Some(silence) for a concealed gap once playout has started
    /// and later frames exist.
    pub fn pop(&mut self, frame_samples: usize) -> Option<Vec<f32>> {
        let next = match self.next_seq {
            Some(n) => n,
            None => {
                if self.frames.len() < self.target {
                    return None;
                }
                let first = *self.frames.keys().next()?;
                self.next_seq = Some(first);
                first
            }
        };
        if let Some(frame) = self.frames.remove(&next) {
            self.next_seq = Some(next + 1);
            return Some(frame);
        }
        // Gap: if later frames are buffered past the target, conceal.
        if self.frames.len() >= self.target {
            self.next_seq = Some(next + 1);
            self.concealed += 1;
            return Some(vec![0.0; frame_samples]);
        }
        None
    }
    pub fn buffered(&self) -> usize {
        self.frames.len()
    }
    pub fn reset(&mut self) {
        self.frames.clear();
        self.next_seq = None;
    }
}

/// RMS level in dBFS of a frame.
pub fn level_db(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return -120.0;
    }
    let mean_sq = samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32;
    if mean_sq <= 0.0 {
        return -120.0;
    }
    10.0 * mean_sq.log10()
}

/// Voice activation with hangover (deactivation delay in packets).
#[derive(Debug)]
pub struct VoiceActivation {
    pub threshold_db: f32,
    pub deactivation_delay: u32,
    hangover: u32,
    pub active: bool,
}
impl VoiceActivation {
    pub fn new(threshold_db: f32, deactivation_delay: u32) -> Self {
        Self {
            threshold_db,
            deactivation_delay,
            hangover: 0,
            active: false,
        }
    }
    /// Feed one mic frame; returns whether to transmit it.
    pub fn process(&mut self, samples: &[f32]) -> bool {
        if level_db(samples) >= self.threshold_db {
            self.active = true;
            self.hangover = self.deactivation_delay;
            true
        } else if self.hangover > 0 {
            self.hangover -= 1;
            if self.hangover == 0 {
                self.active = false;
            }
            true
        } else {
            self.active = false;
            false
        }
    }
}

/// Apply microphone gain (dB) with soft clipping.
pub fn apply_gain(samples: &mut [f32], gain_db: f32) {
    if gain_db == 0.0 {
        return;
    }
    let g = 10f32.powf(gain_db / 20.0);
    for s in samples.iter_mut() {
        *s = (*s * g).tanh();
    }
}

/// Simple automatic gain: track peak, pull level toward -12 dBFS slowly.
/// (Original has AGC in its natives; this is a small original equivalent.)
#[derive(Debug)]
pub struct AutoGain {
    pub gain: f32,
}
impl Default for AutoGain {
    fn default() -> Self {
        Self { gain: 1.0 }
    }
}
impl AutoGain {
    pub fn process(&mut self, samples: &mut [f32]) {
        let peak = samples.iter().fold(0.0f32, |a, s| a.max(s.abs()));
        if peak > 0.001 {
            let target = (0.25 / peak).clamp(0.25, 8.0);
            self.gain += (target - self.gain) * 0.05;
        }
        for s in samples.iter_mut() {
            *s = (*s * self.gain).tanh();
        }
    }
}

/// Per-player volume store (client-local, as in the original).
#[derive(Debug, Default)]
pub struct PlayerVolumes {
    map: BTreeMap<crate::Uuid, f32>,
}
impl PlayerVolumes {
    pub fn get(&self, player: crate::Uuid) -> f32 {
        self.map.get(&player).copied().unwrap_or(1.0)
    }
    pub fn set(&mut self, player: crate::Uuid, volume: f32) {
        self.map.insert(player, volume.clamp(0.0, 2.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jitter_orders_and_conceals() {
        let mut jb = JitterBuffer::new(3);
        jb.push(10, vec![1.0; 4]);
        jb.push(12, vec![3.0; 4]);
        assert!(jb.pop(4).is_none()); // buffering
        jb.push(11, vec![2.0; 4]);
        assert_eq!(jb.pop(4).unwrap()[0], 1.0);
        assert_eq!(jb.pop(4).unwrap()[0], 2.0);
        assert_eq!(jb.pop(4).unwrap()[0], 3.0);
        // gap at 13, later frames arrive
        jb.push(14, vec![5.0; 4]);
        jb.push(15, vec![6.0; 4]);
        jb.push(16, vec![7.0; 4]);
        assert_eq!(jb.pop(4).unwrap(), vec![0.0; 4]); // concealed 13
        assert_eq!(jb.pop(4).unwrap()[0], 5.0);
        jb.push(14, vec![9.0; 4]); // late
        assert_eq!(jb.dropped_late, 1);
    }

    #[test]
    fn vad_threshold_and_hangover() {
        let mut vad = VoiceActivation::new(-50.0, 2);
        let loud = vec![0.5f32; 960];
        let quiet = vec![0.00001f32; 960];
        assert!(!vad.process(&quiet));
        assert!(vad.process(&loud));
        assert!(vad.process(&quiet)); // hangover
        assert!(vad.process(&quiet));
        assert!(!vad.process(&quiet));
    }

    #[test]
    fn gain_and_level() {
        assert!(level_db(&[0.0; 10]) < -100.0);
        assert!((level_db(&[1.0; 10])).abs() < 0.01);
        let mut s = vec![0.1f32; 4];
        apply_gain(&mut s, 20.0);
        assert!(s[0] > 0.5 && s[0] <= 1.0);
    }
}
