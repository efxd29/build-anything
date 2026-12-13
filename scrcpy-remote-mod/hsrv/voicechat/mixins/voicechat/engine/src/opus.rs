//! Opus mono 48 kHz / 20 ms wrapper over rusty-opus (pure Rust, in
//! Horizon's Cargo.lock allow-list for native mods).

use crate::proto::{Codec, FRAME_SAMPLES, SAMPLE_RATE};

pub struct VoiceEncoder {
    inner: rusty_opus::OpusEncoder,
}
impl VoiceEncoder {
    pub fn new(codec: Codec) -> Result<Self, String> {
        let app = match codec {
            Codec::Voip => rusty_opus::Application::Voip,
            Codec::Audio => rusty_opus::Application::Audio,
            Codec::RestrictedLowDelay => rusty_opus::Application::RestrictedLowDelay,
        };
        let mut inner =
            rusty_opus::OpusEncoder::new(SAMPLE_RATE as i32, 1, app).map_err(|e| format!("{e:?}"))?;
        // ~32 kbit/s speech: inside the original's observed 20-40 kbit/s.
        inner.bitrate_bps = 32_000;
        inner.use_inband_fec = true;
        Ok(Self { inner })
    }
    /// Encode one 960-sample frame; returns the packet.
    pub fn encode(&mut self, frame: &[f32]) -> Result<Vec<u8>, String> {
        let mut padded;
        let input: &[f32] = if frame.len() == FRAME_SAMPLES {
            frame
        } else {
            padded = vec![0.0f32; FRAME_SAMPLES];
            let n = frame.len().min(FRAME_SAMPLES);
            padded[..n].copy_from_slice(&frame[..n]);
            &padded
        };
        let mut out = vec![0u8; 1275];
        let n = self
            .inner
            .encode(input, FRAME_SAMPLES, &mut out)
            .map_err(|e| format!("{e:?}"))?;
        out.truncate(n);
        Ok(out)
    }
}

pub struct VoiceDecoder {
    inner: rusty_opus::OpusDecoder,
}
impl VoiceDecoder {
    pub fn new() -> Result<Self, String> {
        Ok(Self {
            inner: rusty_opus::OpusDecoder::new(SAMPLE_RATE as i32, 1)
                .map_err(|e| format!("{e:?}"))?,
        })
    }
    /// Decode one packet to 960 samples. Empty packet = PLC.
    pub fn decode(&mut self, packet: &[u8]) -> Result<Vec<f32>, String> {
        let mut out = vec![0.0f32; FRAME_SAMPLES];
        let n = self
            .inner
            .decode(packet, FRAME_SAMPLES, &mut out)
            .map_err(|e| format!("{e:?}"))?;
        out.truncate(n.max(0) as usize);
        out.resize(FRAME_SAMPLES, 0.0);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opus_roundtrip_sine() {
        let mut enc = VoiceEncoder::new(Codec::Voip).unwrap();
        let mut dec = VoiceDecoder::new().unwrap();
        let mut last_energy = 0.0f32;
        for f in 0..10 {
            let frame: Vec<f32> = (0..FRAME_SAMPLES)
                .map(|i| {
                    let t = (f * FRAME_SAMPLES + i) as f32 / SAMPLE_RATE as f32;
                    (t * 440.0 * std::f32::consts::TAU).sin() * 0.5
                })
                .collect();
            let packet = enc.encode(&frame).unwrap();
            assert!(!packet.is_empty() && packet.len() <= 1275);
            let decoded = dec.decode(&packet).unwrap();
            assert_eq!(decoded.len(), FRAME_SAMPLES);
            last_energy = decoded.iter().map(|s| s * s).sum::<f32>() / FRAME_SAMPLES as f32;
        }
        // A 440 Hz sine at 0.5 amplitude survives with real energy.
        assert!(last_energy > 0.01, "decoded energy {last_energy}");
    }
}
