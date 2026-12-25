//! The speech models: downloaded the first time, checked, and kept on the computer.
//!
//! Each file has a fixed address and a fixed checksum, so what is loaded is what was
//! tested. A download that stops carries on from where it was. Beside each model the
//! licence it came under is kept, with the notice it asks for.

use crate::engine::EngineKind;
use crate::settings;
use anyhow::{bail, Context, Result};
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// One file of a model.
#[derive(Debug, Clone, Copy)]
pub struct ModelFile {
    pub name: &'static str,
    pub url: &'static str,
    pub size: u64,
    pub sha256: &'static str,
}

/// A model, where it comes from and its licence.
#[derive(Debug)]
pub struct Model {
    pub engine: EngineKind,
    pub title: &'static str,
    pub source: &'static str,
    pub licence: &'static str,
    /// Shown when it is downloaded, and kept beside it as NOTICE.txt.
    pub notice: &'static str,
    /// Kept beside it as LICENSE.txt.
    pub licence_text: &'static str,
    /// The name of its folder.
    pub folder: &'static str,
    pub files: &'static [ModelFile],
}

impl Model {
    pub fn size(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
}

macro_rules! nemotron {
    ($file:literal) => {
        concat!(
            "https://huggingface.co/csukuangfj2/sherpa-onnx-nemotron-speech-streaming-en-0.6b-560ms-int8-2026-04-25/resolve/52056fdc070914a48dcd68b31b44d6a6f5b85902/",
            $file
        )
    };
}

macro_rules! zipformer {
    ($file:literal) => {
        concat!(
            "https://huggingface.co/csukuangfj/sherpa-onnx-streaming-zipformer-en-2023-06-21/resolve/9a65b6ea94c311ca770c2bf895b30f456a22d703/",
            $file
        )
    };
}

/// The checksums of the first two are those of the files in the sherpa-onnx project's own
/// `asr-models` release; the same files are published singly at these addresses.
const MODELS: [Model; 3] = [
    Model {
        engine: EngineKind::Nemotron,
        title: "NVIDIA Nemotron Speech Streaming English 0.6B, made ready for sherpa-onnx",
        source: "https://huggingface.co/nvidia/nemotron-speech-streaming-en-0.6b",
        licence: "NVIDIA Open Model License",
        notice: "Licensed by NVIDIA Corporation under the NVIDIA Open Model License",
        licence_text: include_str!("../../../licenses/nvidia-open-model-license.txt"),
        folder: "nemotron-en-0.6b-560ms-int8-2026-04-25",
        files: &[
            ModelFile {
                name: "encoder.int8.onnx",
                url: nemotron!("encoder.int8.onnx"),
                size: 652_916_849,
                sha256: "7d932213491ad355c6e5576705dc3494731a52af87d7a1b954559340147909d8",
            },
            ModelFile {
                name: "decoder.int8.onnx",
                url: nemotron!("decoder.int8.onnx"),
                size: 7_257_753,
                sha256: "0be9702c2f427a2b6bb241d298e0d3836a558de1f5b9fd3018f1cce6e2b3fa98",
            },
            ModelFile {
                name: "joiner.int8.onnx",
                url: nemotron!("joiner.int8.onnx"),
                size: 1_735_862,
                sha256: "a35eac38a22ebceb04d230ed7afe0d68f446ba6914a036b97f14fece95967e23",
            },
            ModelFile {
                name: "tokens.txt",
                url: nemotron!("tokens.txt"),
                size: 8_952,
                sha256: "dc0b4584ab2e4ddbf888425c076c61b736e7356a015250db7d307e6f1a8188ff",
            },
        ],
    },
    Model {
        engine: EngineKind::Zipformer,
        title: "Streaming Zipformer for English, trained on LibriSpeech and GigaSpeech (2023)",
        source: "https://huggingface.co/marcoyang/icefall-libri-giga-pruned-transducer-stateless7-streaming-2023-04-04",
        licence: "Apache License 2.0",
        notice: "Streaming Zipformer English model from the icefall project (k2-fsa), \
                 licensed under the Apache License, Version 2.0",
        licence_text: include_str!("../../../licenses/apache-2.0.txt"),
        folder: "zipformer-en-2023-06-21",
        files: &[
            ModelFile {
                name: "encoder-epoch-99-avg-1.int8.onnx",
                url: zipformer!("encoder-epoch-99-avg-1.int8.onnx"),
                size: 187_823_992,
                sha256: "32c98281c7bd8b63e3e142d007251b37f120572e8fdea9a4f5a79ce22b10ec4f",
            },
            ModelFile {
                name: "decoder-epoch-99-avg-1.onnx",
                url: zipformer!("decoder-epoch-99-avg-1.onnx"),
                size: 2_092_566,
                sha256: "9da02b77cb08826756ec6a88635f35a40374e4164e7c6359121a9145958a6ceb",
            },
            ModelFile {
                name: "joiner-epoch-99-avg-1.int8.onnx",
                url: zipformer!("joiner-epoch-99-avg-1.int8.onnx"),
                size: 259_335,
                sha256: "831477d390e59a61f1b6a6f763b9903e6c6366ff6034f1ddba613be82637122f",
            },
            ModelFile {
                name: "tokens.txt",
                url: zipformer!("tokens.txt"),
                size: 5_048,
                sha256: "49e3c2646595fd907228b3c6787069658f67b17377c60aeb8619c4551b2316fb",
            },
        ],
    },
    Model {
        engine: EngineKind::Whisper,
        title: "OpenAI Whisper large-v3-turbo (q5_0), with the Silero speech detector",
        source: "https://huggingface.co/ggerganov/whisper.cpp",
        licence: "MIT License",
        notice: "Whisper large-v3-turbo: Copyright (c) 2022 OpenAI, MIT License. \
                 Silero VAD: Copyright (c) 2020-present Silero Team, MIT License",
        licence_text: concat!(
            "Whisper\n\n",
            include_str!("../../../licenses/whisper-mit.txt"),
            "\n\nSilero VAD\n\n",
            include_str!("../../../licenses/silero-vad-mit.txt")
        ),
        folder: "whisper-large-v3-turbo-q5_0",
        files: &[
            ModelFile {
                name: "ggml-large-v3-turbo-q5_0.bin",
                url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-large-v3-turbo-q5_0.bin",
                size: 574_041_195,
                sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
            },
            ModelFile {
                name: "silero_vad.onnx",
                url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/silero_vad.onnx",
                size: 643_854,
                sha256: "9e2449e1087496d8d4caba907f23e0bd3f78d91fa552479bb9c23ac09cbb1fd6",
            },
        ],
    },
];

/// The model an engine uses.
pub fn model(engine: EngineKind) -> &'static Model {
    const ALL: &[Model; 3] = &MODELS;
    ALL.iter()
        .find(|m| m.engine == engine)
        .expect("every engine has a model")
}

/// Where an engine's model is kept.
pub fn folder(engine: EngineKind) -> Result<PathBuf> {
    Ok(settings::data_dir()?
        .join("models")
        .join(model(engine).folder))
}

/// Whether the model is on this computer. A file gets its name only once its checksum has
/// been found right, so the size is enough here.
pub fn present(engine: EngineKind) -> bool {
    folder(engine).is_ok_and(|dir| {
        model(engine)
            .files
            .iter()
            .all(|f| fs::metadata(dir.join(f.name)).is_ok_and(|m| m.len() == f.size))
    })
}

/// The model's folder, or an error that says how to get the model.
pub fn ready(engine: EngineKind) -> Result<PathBuf> {
    if !present(engine) {
        bail!(
            "the {engine} model is not on this computer. Fetch it with: exauditu models fetch {}",
            engine.id()
        );
    }
    folder(engine)
}

/// Download whatever is missing of an engine's model. `progress` is called often with the
/// bytes there so far and the bytes in all.
pub fn fetch(engine: EngineKind, progress: &mut dyn FnMut(u64, u64)) -> Result<PathBuf> {
    let model = model(engine);
    let dir = folder(engine)?;
    fetch_into(&dir, model.files, progress)?;
    write_if_new(&dir.join("LICENSE.txt"), model.licence_text)?;
    write_if_new(
        &dir.join("NOTICE.txt"),
        &format!("{}\n\nFrom: {}\n", model.notice, model.source),
    )?;
    Ok(dir)
}

fn write_if_new(path: &Path, text: &str) -> Result<()> {
    if fs::read_to_string(path).is_ok_and(|old| old == text) {
        return Ok(());
    }
    fs::write(path, text).with_context(|| format!("could not write {}", path.display()))
}

fn fetch_into(dir: &Path, files: &[ModelFile], progress: &mut dyn FnMut(u64, u64)) -> Result<()> {
    fs::create_dir_all(dir).with_context(|| format!("could not make {}", dir.display()))?;
    let total = files.iter().map(|f| f.size).sum();
    let mut before = 0;
    for f in files {
        fetch_file(dir, f, &mut |n| progress(before + n, total))
            .with_context(|| format!("could not download {}", f.name))?;
        before += f.size;
        progress(before, total);
    }
    Ok(())
}

/// Times to try again when nothing more arrives.
const TRIES: u32 = 5;

fn fetch_file(dir: &Path, f: &ModelFile, progress: &mut dyn FnMut(u64)) -> Result<()> {
    let path = dir.join(f.name);
    if fs::metadata(&path).is_ok_and(|m| m.len() == f.size) {
        return Ok(());
    }
    let part = dir.join(format!("{}.part", f.name));
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_per_read(Some(Duration::from_secs(30)))
        .user_agent("exauditu")
        .build()
        .into();
    let mut failures = 0;
    let mut started_over = false;
    loop {
        let had = size(&part);
        let result = if had < f.size {
            download(&agent, f, &part, had, progress)
        } else {
            Ok(())
        };
        let have = size(&part);
        if have >= f.size {
            if checksum(&part)? == f.sha256 {
                fs::rename(&part, &path)?;
                return Ok(());
            }
            fs::remove_file(&part)?;
            if started_over {
                bail!("what was downloaded is not the file expected (its checksum is wrong)");
            }
            started_over = true;
            continue;
        }
        // Any progress earns a fresh set of tries.
        failures = if have > had { 1 } else { failures + 1 };
        if failures >= TRIES {
            return Err(result
                .err()
                .unwrap_or_else(|| anyhow::anyhow!("the download stops early"))
                .context("run it again to carry on from where it stopped"));
        }
        std::thread::sleep(Duration::from_secs(1 << failures));
    }
}

fn size(path: &Path) -> u64 {
    fs::metadata(path).map_or(0, |m| m.len())
}

fn download(
    agent: &ureq::Agent,
    f: &ModelFile,
    part: &Path,
    had: u64,
    progress: &mut dyn FnMut(u64),
) -> Result<()> {
    let mut request = agent.get(f.url);
    if had > 0 {
        request = request.header("Range", format!("bytes={had}-"));
    }
    let mut response = request.call()?;
    // A server may ignore the range and send it all.
    let goes_on = had > 0 && response.status() == 206;
    let mut have = if goes_on { had } else { 0 };
    let mut out = OpenOptions::new()
        .create(true)
        .write(true)
        .append(goes_on)
        .truncate(!goes_on)
        .open(part)?;
    let mut body = response.body_mut().as_reader();
    let mut buf = vec![0; 1 << 16];
    loop {
        let n = body.read(&mut buf)?;
        if n == 0 {
            break;
        }
        have += n as u64;
        if have > f.size {
            bail!("the server sent more than the file holds");
        }
        out.write_all(&buf[..n])
            .context("could not save it (is the disk full?)")?;
        progress(have);
    }
    out.sync_all()?;
    Ok(())
}

fn checksum(path: &Path) -> Result<String> {
    let mut file = File::open(path)?;
    let mut hash = Sha256::new();
    let mut buf = vec![0; 1 << 20];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    const BODY: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";

    /// A server on this computer that sends `cut` bytes at most each time it is asked, and
    /// remembers the range it was asked for.
    fn server(cut: usize, honours_range: bool) -> (&'static str, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/f", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = asked.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut range = String::new();
                for line in BufReader::new(stream.try_clone().unwrap()).lines() {
                    let line = line.unwrap().to_lowercase();
                    if let Some(r) = line.strip_prefix("range: bytes=") {
                        range = r.to_string();
                    }
                    if line.is_empty() {
                        break;
                    }
                }
                log.lock().unwrap().push(range.clone());
                let from: usize = range.trim_end_matches('-').parse().unwrap_or(0);
                let (status, body) = if from > 0 && honours_range {
                    ("206 Partial Content", &BODY[from..])
                } else {
                    ("200 OK", BODY)
                };
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body[..cut.min(body.len())]);
            }
        });
        (Box::leak(url.into_boxed_str()), asked)
    }

    fn file(url: &'static str, sha256: &'static str) -> ModelFile {
        ModelFile {
            name: "f",
            url,
            size: BODY.len() as u64,
            sha256,
        }
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("exauditu-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    const RIGHT: &str = "74e7e5bb9d22d6db26bf76946d40fff3ea9f0346b884fd0694920fccfad15e33";

    #[test]
    fn a_download_that_stops_carries_on() {
        let (url, asked) = server(20, true);
        let dir = folder("resume");
        let mut last = 0;
        fetch_into(&dir, &[file(url, RIGHT)], &mut |n, _| last = n).unwrap();
        assert_eq!(fs::read(dir.join("f")).unwrap(), BODY);
        assert_eq!(*asked.lock().unwrap(), ["", "20-"]);
        assert_eq!(last, BODY.len() as u64);
        // It is there now, so nothing is asked again.
        fetch_into(&dir, &[file(url, RIGHT)], &mut |_, _| ()).unwrap();
        assert_eq!(asked.lock().unwrap().len(), 2);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_part_left_from_before_is_used() {
        let (url, asked) = server(100, true);
        let dir = folder("part");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("f.part"), &BODY[..10]).unwrap();
        fetch_into(&dir, &[file(url, RIGHT)], &mut |_, _| ()).unwrap();
        assert_eq!(fs::read(dir.join("f")).unwrap(), BODY);
        assert_eq!(*asked.lock().unwrap(), ["10-"]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_server_without_ranges_starts_again() {
        let (url, _) = server(100, false);
        let dir = folder("whole");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("f.part"), &BODY[..10]).unwrap();
        fetch_into(&dir, &[file(url, RIGHT)], &mut |_, _| ()).unwrap();
        assert_eq!(fs::read(dir.join("f")).unwrap(), BODY);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_wrong_file_is_refused() {
        let (url, asked) = server(100, true);
        let dir = folder("wrong");
        let wrong = "00e7e5bb9d22d6db26bf76946d40fff3ea9f0346b884fd0694920fccfad15e33";
        let error = fetch_into(&dir, &[file(url, wrong)], &mut |_, _| ()).unwrap_err();
        assert!(format!("{error:#}").contains("checksum"), "{error:#}");
        assert!(!dir.join("f").exists() && !dir.join("f.part").exists());
        assert_eq!(asked.lock().unwrap().len(), 2);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn every_model_is_pinned() {
        for kind in EngineKind::ALL {
            let m = model(kind);
            assert!(!m.notice.is_empty() && m.licence_text.len() > 500);
            for f in m.files {
                assert!(
                    f.url.starts_with("https://") && f.url.ends_with(f.name),
                    "{}",
                    f.url
                );
                assert!(f.sha256.len() == 64 && f.size > 0);
            }
        }
    }
}
