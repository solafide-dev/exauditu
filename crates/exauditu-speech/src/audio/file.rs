//! A sound file: WAV, FLAC, MP3, OGG Vorbis, or AAC in M4A or MP4.

use anyhow::{anyhow, Context, Result};
use std::fs::File;
use std::path::Path;
use symphonia::core::codecs::audio::AudioDecoder;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatReader, TrackType};
use symphonia::core::io::MediaSourceStream;

pub struct Reader {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track: u32,
    samples: Vec<f32>,
}

impl Reader {
    pub fn open(path: &Path) -> Result<Self> {
        let file =
            File::open(path).with_context(|| format!("could not open {}", path.display()))?;
        let stream = MediaSourceStream::new(Box::new(file), Default::default());
        let mut hint = Hint::new();
        if let Some(end) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(end);
        }
        let format = symphonia::default::get_probe()
            .probe(&hint, stream, Default::default(), Default::default())
            .with_context(|| format!("{} is not a sound file ExAuditu can read", path.display()))?;
        let track = format
            .default_track(TrackType::Audio)
            .ok_or_else(|| anyhow!("there is no sound in {}", path.display()))?;
        let id = track.id;
        let codec = track
            .codec_params
            .as_ref()
            .and_then(|p| p.audio())
            .ok_or_else(|| anyhow!("the sound in {} cannot be read", path.display()))?;
        let decoder = symphonia::default::get_codecs()
            .make_audio_decoder(codec, &Default::default())
            .with_context(|| format!("the sound in {} cannot be read", path.display()))?;
        Ok(Reader {
            format,
            decoder,
            track: id,
            samples: Vec::new(),
        })
    }

    /// The next piece: its rate, how many channels, and the samples with those in turn.
    pub fn next(&mut self) -> Result<Option<(u32, u16, &[f32])>> {
        loop {
            let packet = match self.format.next_packet() {
                Ok(Some(p)) => p,
                Ok(None) => return Ok(None),
                // Some files end without saying so.
                Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                    return Ok(None)
                }
                Err(e) => return Err(e.into()),
            };
            if packet.track_id != self.track {
                continue;
            }
            match self.decoder.decode(&packet) {
                Ok(sound) => {
                    let (rate, channels) = (sound.spec().rate(), sound.spec().channels().count());
                    self.samples.resize(sound.samples_interleaved(), 0.0);
                    sound.copy_to_slice_interleaved(&mut self.samples);
                    return Ok(Some((rate, channels as u16, &self.samples)));
                }
                // A damaged stretch: go on after it.
                Err(Error::DecodeError(_)) => continue,
                Err(e) => return Err(e.into()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wav_file() {
        let path = std::env::temp_dir().join(format!("exauditu-test-{}.wav", std::process::id()));
        let samples: Vec<i16> = (0..8000).map(|i| (i % 100 * 100) as i16).collect();
        let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        let mut wav = Vec::new();
        wav.extend(b"RIFF");
        wav.extend((36 + bytes.len() as u32).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        for (n, size) in [
            (16, 4),
            (1, 2),
            (2, 2),
            (8000, 4),
            (32000, 4),
            (4, 2),
            (16, 2),
        ] {
            wav.extend(&u32::to_le_bytes(n)[..size]);
        }
        wav.extend(b"data");
        wav.extend((bytes.len() as u32).to_le_bytes());
        wav.extend(bytes);
        std::fs::write(&path, wav).unwrap();
        let mut reader = Reader::open(&path).unwrap();
        let mut got = Vec::new();
        while let Some((rate, channels, piece)) = reader.next().unwrap() {
            assert_eq!((rate, channels), (8000, 2));
            got.extend_from_slice(piece);
        }
        std::fs::remove_file(path).unwrap();
        assert_eq!(got.len(), samples.len());
        assert!((got[50] - samples[50] as f32 / 32768.0).abs() < 1e-4);
    }

    #[test]
    fn not_a_sound_file() {
        let here = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        assert!(Reader::open(&here).is_err());
        assert!(Reader::open(Path::new("/no/such/file.wav")).is_err());
    }
}
