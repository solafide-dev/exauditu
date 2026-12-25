//! Whisper large-v3-turbo on the graphics card, with whisper.cpp.
//!
//! Whisper does not stream. Each stretch of speech goes to it when a pause ends it, so the
//! words come late, but it hears more accurately than the others. On Windows and Linux it
//! uses Vulkan: that is part of every graphics driver, works on NVIDIA cards as old as the
//! GTX 900 series as well as on AMD and Intel, and adds nothing to install. CUDA would be
//! hundreds of megabytes, and its new versions have dropped those cards.

use crate::engine::{Engine, EngineKind, Phrase, Update, Word, SAMPLE_RATE};
use crate::models;
use anyhow::{anyhow, Context, Result};
use sherpa_onnx::{VadModelConfig, VoiceActivityDetector};
use whisper_rs::{
    FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperState,
};

/// Silence that ends a stretch, and the longest stretch, in seconds.
const PAUSE: f32 = 0.5;
const LONGEST: f32 = 15.0;
/// The speech detector takes this many samples at a time.
const WINDOW: usize = 512;

pub(crate) struct Whisper {
    state: WhisperState,
    threads: i32,
    voice: VoiceActivityDetector,
    held: Vec<f32>,
    next: u64,
}

impl Whisper {
    pub fn load(threads: usize) -> Result<Self> {
        let dir = models::ready(EngineKind::Whisper)?;
        whisper_rs::install_logging_hooks();
        let mut params = WhisperContextParameters::default();
        params.use_gpu(true).flash_attn(true);
        let model = dir.join("ggml-large-v3-turbo-q5_0.bin");
        let state = WhisperContext::new_with_params(&model, params)
            .and_then(|c| c.create_state())
            .context("Whisper could not start on this computer's graphics card")?;
        let mut config = VadModelConfig::default();
        let v = &mut config.silero_vad;
        v.model = Some(dir.join("silero_vad.onnx").to_string_lossy().into_owned());
        v.threshold = 0.5;
        v.min_silence_duration = PAUSE;
        v.min_speech_duration = 0.25;
        v.max_speech_duration = LONGEST;
        v.window_size = WINDOW as i32;
        config.sample_rate = SAMPLE_RATE as i32;
        config.num_threads = 1;
        let voice = VoiceActivityDetector::create(&config, 120.0).ok_or_else(|| {
            anyhow!(
                "the speech detector could not be loaded from {}",
                dir.display()
            )
        })?;
        Ok(Whisper {
            state,
            threads: threads.max(1) as i32,
            voice,
            held: Vec::new(),
            next: 0,
        })
    }

    fn stretches(&mut self) -> Result<Vec<Update>> {
        let mut out = Vec::new();
        while let Some(speech) = self.voice.front() {
            let start = speech.start() as f64 / SAMPLE_RATE as f64;
            let mut samples = speech.samples().to_vec();
            drop(speech);
            self.voice.pop();
            let length = samples.len() as f64 / SAMPLE_RATE as f64;
            // Whisper refuses less than a second.
            samples.resize(samples.len().max(SAMPLE_RATE * 21 / 20), 0.0);
            let words = self.words(&samples, start, start + length)?;
            if !words.is_empty() {
                out.push(Update::Final(Phrase {
                    id: self.next,
                    settled: words.len(),
                    words,
                }));
                self.next += 1;
            }
        }
        Ok(out)
    }

    fn words(&mut self, samples: &[f32], start: f64, end: f64) -> Result<Vec<Word>> {
        let mut p = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        p.set_language(Some("en"));
        p.set_n_threads(self.threads);
        p.set_no_context(true);
        // It looks at thirty seconds however short the stretch. Told to look at half of that,
        // it is twice as quick and says sentences two and three times over.
        p.set_token_timestamps(true);
        p.set_print_progress(false);
        p.set_print_realtime(false);
        p.set_print_timestamps(false);
        p.set_print_special(false);
        self.state
            .full(p, samples)
            .context("Whisper stopped working")?;
        let mut raw: Vec<(Vec<u8>, i64, i64)> = Vec::new();
        for segment in self.state.as_iter() {
            for i in 0..segment.n_tokens() {
                let Some(token) = segment.get_token(i) else {
                    continue;
                };
                let Ok(bytes) = token.to_bytes() else {
                    continue;
                };
                // Marks such as [_BEG_] are not words.
                if bytes.is_empty() || bytes.starts_with(b"[_") || bytes.starts_with(b"<|") {
                    continue;
                }
                let t = token.token_data();
                match raw.last_mut() {
                    Some(w) if !bytes.starts_with(b" ") => {
                        w.0.extend_from_slice(bytes);
                        w.2 = t.t1;
                    }
                    _ => raw.push((bytes.to_vec(), t.t0, t.t1)),
                }
            }
        }
        // Its times are in hundredths of a second.
        let at = |t: i64| (start + t.max(0) as f64 / 100.0).min(end);
        Ok(raw
            .into_iter()
            .map(|(text, a, b)| Word {
                text: String::from_utf8_lossy(&text).trim().to_string(),
                start: at(a),
                end: at(b.max(a)),
            })
            .filter(|w| !w.text.is_empty())
            .collect())
    }
}

impl Engine for Whisper {
    fn accept(&mut self, samples: &[f32]) -> Result<Vec<Update>> {
        self.held.extend_from_slice(samples);
        let whole = self.held.len() - self.held.len() % WINDOW;
        for window in self.held[..whole].chunks(WINDOW) {
            self.voice.accept_waveform(window);
        }
        self.held.drain(..whole);
        self.stretches()
    }

    fn finish(&mut self) -> Result<Vec<Update>> {
        self.voice.accept_waveform(&self.held);
        self.voice.flush();
        self.stretches()
    }
}
