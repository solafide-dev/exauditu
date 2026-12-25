//! Any rate and number of channels to 16 kHz mono.

use crate::engine::SAMPLE_RATE;

/// Which channels of the source to listen to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Channel {
    /// All of them, mixed.
    #[default]
    Mix,
    /// One, counted from 1. For a sound desk that sends every input as its own channel.
    Only(u16),
}

/// Lobes of the filter on each side of a sample.
const LOBES: f64 = 16.0;
/// The filter is worked out at this many places between two samples.
const STEPS: usize = 256;

/// Converts sound as it arrives, with no clicks between pieces.
pub struct Converter {
    channels: usize,
    channel: Channel,
    /// Source samples for each one out.
    step: f64,
    /// Source samples on each side that a sample out is made from.
    half: usize,
    /// The filter, `STEPS` places to a source sample, from the middle outwards.
    filter: Vec<f32>,
    /// Mono source samples still needed, and where the next sample out falls in them.
    held: Vec<f32>,
    at: f64,
}

impl Converter {
    pub fn new(rate: u32, channels: u16, channel: Channel) -> Self {
        let step = rate as f64 / SAMPLE_RATE as f64;
        // When there are fewer samples out than in, what is too high to keep must go.
        let cutoff = (1.0 / step).min(1.0) * if step == 1.0 { 1.0 } else { 0.94 };
        let half = (LOBES / cutoff).ceil() as usize;
        let filter = (0..=(half + 1) * STEPS)
            .map(|i| {
                let x = i as f64 / STEPS as f64;
                if x >= half as f64 {
                    return 0.0;
                }
                let angle = std::f64::consts::PI * x * cutoff;
                let sinc = if x == 0.0 { 1.0 } else { angle.sin() / angle };
                let edge = std::f64::consts::PI * x / half as f64;
                let window = 0.42 + 0.5 * edge.cos() + 0.08 * (2.0 * edge).cos();
                (cutoff * sinc * window) as f32
            })
            .collect();
        Converter {
            channels: channels.max(1) as usize,
            channel,
            step,
            half,
            filter,
            held: vec![0.0; half],
            at: half as f64,
        }
    }

    /// Take samples with the channels in turn; give 16 kHz mono.
    pub fn push(&mut self, samples: &[f32]) -> Vec<f32> {
        let frames = samples.chunks_exact(self.channels);
        let mono = |f: &[f32]| match self.channel {
            Channel::Only(n) => f[(n.max(1) as usize - 1).min(f.len() - 1)],
            Channel::Mix => f.iter().sum::<f32>() / f.len() as f32,
        };
        if self.step == 1.0 {
            return frames.map(mono).collect();
        }
        self.held.extend(frames.map(mono));
        let mut out = Vec::new();
        while self.at as usize + self.half + 1 < self.held.len() {
            let middle = self.at as usize;
            let between = self.at - middle as f64;
            let first = middle + 1 - self.half;
            let mut sum = 0.0;
            for (i, s) in self.held[first..=middle + self.half].iter().enumerate() {
                let away = (first + i) as f64 - middle as f64 - between;
                let place = away.abs() * STEPS as f64;
                let (step, past) = (place as usize, place.fract() as f32);
                let (a, b) = (self.filter[step], self.filter[step + 1]);
                sum += s * (a + (b - a) * past);
            }
            out.push(sum);
            self.at += self.step;
        }
        let spent = (self.at as usize + 1)
            .saturating_sub(self.half)
            .min(self.held.len());
        self.held.drain(..spent);
        self.at -= spent as f64;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: u32, hz: f64, seconds: f64) -> Vec<f32> {
        (0..(rate as f64 * seconds) as usize)
            .map(|i| (std::f64::consts::TAU * hz * i as f64 / rate as f64).sin() as f32)
            .collect()
    }

    fn loudness(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
    }

    #[test]
    fn rates_become_16_khz() {
        for rate in [8000, 11025, 22050, 32000, 44100, 48000, 96000] {
            let out = Converter::new(rate, 1, Channel::Mix).push(&tone(rate, 440.0, 1.0));
            assert!(
                (out.len() as i64 - 16000).abs() < 80,
                "{rate}: {}",
                out.len()
            );
            // It is still the same tone, in step with the original.
            let want = tone(16000, 440.0, 1.0);
            for (i, (a, b)) in out.iter().zip(&want).enumerate().skip(200) {
                assert!((a - b).abs() < 0.02, "{rate} at {i}: {a} {b}");
            }
        }
    }

    #[test]
    fn what_16_khz_cannot_hold_is_removed() {
        let out = Converter::new(48000, 1, Channel::Mix).push(&tone(48000, 11000.0, 1.0));
        assert!(loudness(&out[200..]) < 0.005, "{}", loudness(&out[200..]));
    }

    #[test]
    fn pieces_give_the_same_as_the_whole() {
        let sound = tone(44100, 300.0, 0.5);
        let whole = Converter::new(44100, 1, Channel::Mix).push(&sound);
        let mut c = Converter::new(44100, 1, Channel::Mix);
        let pieces: Vec<f32> = sound.chunks(37).flat_map(|p| c.push(p)).collect();
        assert_eq!(whole.len(), pieces.len());
        assert!(whole.iter().zip(&pieces).all(|(a, b)| (a - b).abs() < 1e-4));
    }

    #[test]
    fn channels() {
        let frames = [0.2, 0.4, 0.6, 1.0];
        let get = |c| Converter::new(16000, 2, c).push(&frames);
        assert_eq!(get(Channel::Mix), [0.3, 0.8]);
        assert_eq!(get(Channel::Only(2)), [0.4, 1.0]);
        // A channel it does not have means the last one.
        assert_eq!(get(Channel::Only(9)), [0.4, 1.0]);
    }
}
