//! Sound from a device, a file, a stream or another program, as 16 kHz mono.

mod convert;
mod device;
mod ffmpeg;
mod file;
mod queue;

pub use convert::{Channel, Converter};
pub use device::{devices, Device};
pub use queue::{Heard, Queue};

use anyhow::{bail, Context, Result};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Where the sound comes from.
#[derive(Debug, Clone)]
pub enum Source {
    /// A sound input, by its name or part of it. None for the computer's default.
    Device(Option<String>),
    File {
        path: PathBuf,
        /// As fast as it would be spoken, or else as fast as the engine can go.
        real_time: bool,
    },
    /// A stream, by its address: HTTP audio, HLS, RTMP, RTSP or SRT. Read through ffmpeg, and
    /// opened again when it drops.
    Stream(String),
    /// Plain samples on standard input, with no header.
    Pcm(PcmFormat),
}

/// How the samples on standard input are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PcmFormat {
    pub rate: u32,
    pub channels: u16,
    pub sample: PcmSample,
}

/// Both are little-endian, with the channels in turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PcmSample {
    S16,
    F32,
}

/// Start taking in sound, on a thread of its own, until it ends or `stop` is set.
/// Returns where it arrives, and a name for the source.
pub fn start(
    source: Source,
    channel: Channel,
    stop: Arc<AtomicBool>,
) -> Result<(Arc<Queue>, String)> {
    match source {
        Source::Device(name) => device::start(name, channel, stop),
        Source::File { path, real_time } => {
            let mut next = open_file(&path, channel, &stop)?;
            let queue = Arc::new(Queue::new(real_time));
            let to = queue.clone();
            std::thread::spawn(move || {
                let mut clock = Clock::new(real_time);
                let result = loop {
                    if stop.load(Ordering::Relaxed) {
                        break Ok(());
                    }
                    match next(&stop) {
                        Ok(Some(samples)) => pass_on(&to, &mut clock, samples, &stop),
                        Ok(None) => break Ok(()),
                        Err(e) => break Err(e),
                    }
                };
                to.end(result.err());
            });
            Ok((queue, path.display().to_string()))
        }
        Source::Stream(address) => ffmpeg::stream(address, channel, stop),
        Source::Pcm(format) => {
            if format.rate < 4000 || format.channels == 0 {
                bail!("the rate must be at least 4000 and there must be a channel");
            }
            let queue = Arc::new(Queue::new(false));
            let to = queue.clone();
            std::thread::spawn(move || {
                let result = read_pcm(std::io::stdin().lock(), format, channel, &mut |x| {
                    to.push(x);
                    !stop.load(Ordering::Relaxed)
                });
                to.end(result.err());
            });
            Ok((queue, "standard input".to_string()))
        }
    }
}

/// Gives the next piece of a file at 16 kHz, or None at its end.
type Next = Box<dyn FnMut(&AtomicBool) -> Result<Option<Vec<f32>>> + Send>;

/// Open a file. The common kinds are read here; ffmpeg is asked about any other.
fn open_file(path: &Path, channel: Channel, stop: &AtomicBool) -> Result<Next> {
    let mut reader = match file::Reader::open(path) {
        Ok(reader) => reader,
        Err(e) if !path.is_file() => return Err(e),
        Err(_) => {
            let mut file = ffmpeg::File::open(path, channel, stop)
                .with_context(|| format!("could not read the sound in {}", path.display()))?;
            return Ok(Box::new(move |stop| file.next(stop)));
        }
    };
    let mut convert: Option<(u32, u16, Converter)> = None;
    Ok(Box::new(move |_| {
        let Some((rate, channels, samples)) = reader.next()? else {
            return Ok(None);
        };
        if convert
            .as_ref()
            .is_none_or(|c| (c.0, c.1) != (rate, channels))
        {
            convert = Some((rate, channels, Converter::new(rate, channels, channel)));
        }
        let c = &mut convert.as_mut().expect("just made").2;
        Ok(Some(c.push(samples)))
    }))
}

/// Holds a file back to the pace of speech.
struct Clock {
    begun: Option<Instant>,
    samples: usize,
}

impl Clock {
    fn new(real_time: bool) -> Self {
        Clock {
            begun: real_time.then(Instant::now),
            samples: 0,
        }
    }
    fn wait(&mut self, samples: usize) {
        self.samples += samples;
        if let Some(begun) = self.begun {
            let due =
                Duration::from_secs_f64(self.samples as f64 / crate::engine::SAMPLE_RATE as f64);
            std::thread::sleep(due.saturating_sub(begun.elapsed()));
        }
    }
}

/// Pass sound on a tenth of a second at a time: each piece once it would all have been said.
fn pass_on(to: &Queue, clock: &mut Clock, samples: Vec<f32>, stop: &AtomicBool) {
    for piece in samples.chunks(crate::engine::SAMPLE_RATE / 10) {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        clock.wait(piece.len());
        to.push(piece.to_vec());
    }
}

/// Read plain samples to their end, or until `give` says to stop.
fn read_pcm(
    mut from: impl Read,
    format: PcmFormat,
    channel: Channel,
    give: &mut dyn FnMut(Vec<f32>) -> bool,
) -> Result<()> {
    let width = match format.sample {
        PcmSample::S16 => 2,
        PcmSample::F32 => 4,
    };
    let frame = width * format.channels as usize;
    let mut convert = Converter::new(format.rate, format.channels, channel);
    let mut buf = vec![0; frame * (format.rate as usize / 20)];
    let mut held = 0;
    loop {
        let n = from.read(&mut buf[held..])?;
        if n == 0 {
            break;
        }
        held += n;
        let whole = held - held % frame;
        let samples: Vec<f32> = match format.sample {
            PcmSample::S16 => buf[..whole]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| i16::from_le_bytes(*b) as f32 / 32768.0)
                .collect(),
            PcmSample::F32 => buf[..whole]
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| f32::from_le_bytes(*b))
                .collect(),
        };
        buf.copy_within(whole..held, 0);
        held -= whole;
        if !give(convert.push(&samples)) {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Gives a few bytes at a time, not lined up with the samples.
    struct Dribble<'a>(&'a [u8]);
    impl Read for Dribble<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let n = self.0.len().min(buf.len()).min(7);
            buf[..n].copy_from_slice(&self.0[..n]);
            self.0 = &self.0[n..];
            Ok(n)
        }
    }

    fn read(bytes: &[u8], sample: PcmSample) -> Vec<f32> {
        let queue = Queue::new(false);
        let format = PcmFormat {
            rate: 16000,
            channels: 2,
            sample,
        };
        read_pcm(Dribble(bytes), format, Channel::Mix, &mut |x| {
            queue.push(x);
            true
        })
        .unwrap();
        queue.end(None);
        let mut out = Vec::new();
        while let Heard::Samples(s) = queue.next() {
            out.extend(s);
        }
        out
    }

    #[test]
    fn plain_samples_of_both_kinds() {
        let frames = [(0.5, 0.25), (-0.5, 0.0), (0.125, 0.125), (1.0, -1.0)];
        let mixed = [0.375, -0.25, 0.125, 0.0];
        let f32s: Vec<u8> = frames
            .iter()
            .flat_map(|(a, b): &(f32, f32)| [a.to_le_bytes(), b.to_le_bytes()].concat())
            .collect();
        assert_eq!(read(&f32s, PcmSample::F32), mixed);
        let s16 = |x: f32| ((x * 32768.0) as i32).min(32767) as i16;
        let s16s: Vec<u8> = frames
            .iter()
            .flat_map(|&(a, b)| [s16(a).to_le_bytes(), s16(b).to_le_bytes()].concat())
            .collect();
        for (got, want) in read(&s16s, PcmSample::S16).iter().zip(mixed) {
            assert!((got - want).abs() < 1e-4);
        }
    }
}
