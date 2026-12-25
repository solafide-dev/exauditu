//! The streaming engines: Nemotron and Zipformer, on the processor, with sherpa-onnx.

use crate::engine::{Engine, EngineKind, Phrases, Token, Update, SAMPLE_RATE};
use crate::models;
use anyhow::{anyhow, Result};
use sherpa_onnx::{OnlineRecognizer, OnlineRecognizerConfig, OnlineStream};

pub(crate) struct Streaming {
    recognizer: OnlineRecognizer,
    stream: OnlineStream,
    phrases: Phrases,
    /// Samples given so far.
    fed: usize,
    /// Pieces of words already passed on.
    seen: usize,
}

impl Streaming {
    pub fn load(kind: EngineKind, threads: usize) -> Result<Self> {
        let dir = models::ready(kind)?;
        let file = |name: &str| Some(dir.join(name).to_string_lossy().into_owned());
        let mut config = OnlineRecognizerConfig::default();
        let m = &mut config.model_config;
        let names = match kind {
            EngineKind::Zipformer => [
                "encoder-epoch-99-avg-1.int8.onnx",
                "decoder-epoch-99-avg-1.onnx",
                "joiner-epoch-99-avg-1.int8.onnx",
            ],
            _ => ["encoder.int8.onnx", "decoder.int8.onnx", "joiner.int8.onnx"],
        };
        m.transducer.encoder = file(names[0]);
        m.transducer.decoder = file(names[1]);
        m.transducer.joiner = file(names[2]);
        m.tokens = file("tokens.txt");
        m.num_threads = threads.max(1) as i32;
        config.decoding_method = Some("greedy_search".into());
        // Must stay off: with the NVIDIA model, the words after each pause are lost.
        config.enable_endpoint = false;
        let recognizer = OnlineRecognizer::create(&config).ok_or_else(|| {
            anyhow!(
                "the {kind} model could not be loaded from {}",
                dir.display()
            )
        })?;
        Ok(Streaming {
            stream: recognizer.create_stream(),
            recognizer,
            phrases: Phrases::new(kind == EngineKind::Zipformer),
            fed: 0,
            seen: 0,
        })
    }

    fn decode(&mut self) -> Vec<Update> {
        let mut ran = false;
        while self.recognizer.is_ready(&self.stream) {
            self.recognizer.decode(&self.stream);
            ran = true;
        }
        if !ran {
            return Vec::new();
        }
        let Some(result) = self.recognizer.get_result(&self.stream) else {
            return Vec::new();
        };
        let times = result.timestamps.unwrap_or_default();
        let heard = self.fed as f64 / SAMPLE_RATE as f64;
        let new = result.tokens.iter().enumerate().skip(self.seen);
        let new = new.map(|(i, text)| Token {
            text,
            time: times.get(i).map_or(heard, |&t| t as f64),
        });
        let updates = self.phrases.add(new, heard);
        self.seen = result.tokens.len();
        updates
    }
}

impl Engine for Streaming {
    fn accept(&mut self, samples: &[f32]) -> Result<Vec<Update>> {
        self.fed += samples.len();
        self.stream.accept_waveform(SAMPLE_RATE as i32, samples);
        Ok(self.decode())
    }

    fn finish(&mut self) -> Result<Vec<Update>> {
        // The last words come out only when the engine has heard some way past them.
        self.stream
            .accept_waveform(SAMPLE_RATE as i32, &vec![0.0; 2 * SAMPLE_RATE]);
        self.stream.input_finished();
        let mut out = self.decode();
        out.extend(self.phrases.finish());
        Ok(out)
    }
}
