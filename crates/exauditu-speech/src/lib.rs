//! ExAuditu's ears: live speech to text on this computer. What is noticed in the text, and
//! what is done about it, is `exauditu-core`'s.
//!
//! - [`engine`]: the one interface every speech engine sits behind. Audio goes in, words
//!   with times come out, and each word is marked as settled or not.
//! - [`audio`]: sound from a device, a file or another program, as 16 kHz mono.
//! - [`models`]: the speech models, downloaded once and checked.
//! - [`choose`]: which engine suits this computer, by trying it.
//! - [`live`]: all of it together, reporting [`live::Event`]s.
//! - [`settings`]: the settings file, and where everything is kept.
//!
//! No audio and no text leaves the computer. The only network use is [`models`]
//! downloading a model file.

#[cfg(all(windows, target_env = "msvc", not(target_feature = "crt-static")))]
compile_error!(
    "Build ExAuditu from inside its own folder, so that .cargo/config.toml there is used: \
     the speech library for Windows needs the static C runtime"
);

pub mod audio;
pub mod choose;
pub mod engine;
pub mod live;
pub mod models;
pub mod settings;
mod sherpa;
#[cfg(feature = "whisper")]
mod whisper;

pub use engine::{Engine, EngineKind, Phrase, Update, Word};

use anyhow::Result;

/// Load an engine. Its model must already be on the computer ([`models::fetch`]).
pub fn load(kind: EngineKind, threads: usize) -> Result<Box<dyn Engine>> {
    match kind {
        EngineKind::Nemotron | EngineKind::Zipformer => {
            Ok(Box::new(sherpa::Streaming::load(kind, threads)?))
        }
        #[cfg(feature = "whisper")]
        EngineKind::Whisper => Ok(Box::new(whisper::Whisper::load(threads)?)),
        #[cfg(not(feature = "whisper"))]
        EngineKind::Whisper => anyhow::bail!(
            "this copy of ExAuditu was built without Whisper. Choose nemotron, zipformer or auto"
        ),
    }
}
