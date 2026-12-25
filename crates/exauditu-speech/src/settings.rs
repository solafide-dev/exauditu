//! The settings file, and where ExAuditu keeps its files.

use crate::audio::{Channel, Source};
use crate::engine::EngineKind;
use anyhow::{Context, Result};
use serde::Deserialize;
use std::fs;
use std::path::PathBuf;

/// What this part of ExAuditu reads from the settings file. The file is shared: the plugins
/// and the window keep sections of their own in it, which are passed over here. Anything
/// left out has its usual value.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub audio: AudioSettings,
    pub speech: SpeechSettings,
}

/// The `[audio]` section.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AudioSettings {
    pub source: SourceKind,
    /// The sound input to listen to. Left out, the computer's default.
    pub input: Option<String>,
    /// The sound file, when `source` is "file".
    pub file: Option<PathBuf>,
    /// The address, when `source` is "stream".
    pub stream: Option<String>,
    /// The only channel to listen to, counted from 1. Left out, all are mixed.
    pub channel: Option<u16>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceKind {
    #[default]
    Input,
    File,
    Stream,
}

impl AudioSettings {
    /// What to listen to. `real_time`: take a file at the pace it was spoken.
    pub fn source(&self, real_time: bool) -> Result<Source> {
        Ok(match self.source {
            SourceKind::Input => Source::Device(self.input.clone()),
            SourceKind::File => Source::File {
                path: self.file.clone().context(
                    "the settings file says source = \"file\", but no file = \"...\" in [audio]",
                )?,
                real_time,
            },
            SourceKind::Stream => Source::Stream(self.stream.clone().context(
                "the settings file says source = \"stream\", but no stream = \"...\" in [audio]",
            )?),
        })
    }

    pub fn channel(&self) -> Channel {
        self.channel.map_or(Channel::Mix, Channel::Only)
    }
}

/// The `[speech]` section.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SpeechSettings {
    /// "auto", or an engine to use whatever the computer.
    pub engine: EngineSetting,
    /// Processor threads for the engine. Left out, about half the computer's cores.
    pub threads: Option<usize>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub enum EngineSetting {
    /// Choose for this computer.
    #[default]
    Auto,
    Named(EngineKind),
}

impl std::str::FromStr for EngineSetting {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        if s.trim().eq_ignore_ascii_case("auto") {
            Ok(Self::Auto)
        } else {
            s.parse().map(Self::Named)
        }
    }
}

impl TryFrom<String> for EngineSetting {
    type Error = String;
    fn try_from(s: String) -> Result<Self, String> {
        s.parse()
    }
}

/// The settings file as it is first written.
pub const TEMPLATE: &str = r#"# ExAuditu settings. A line that starts with # is off; remove the # to use it.

[audio]
# What to listen to: "input" is a sound input of this computer. Or "file", or "stream".
source = "input"

# The sound input: its name, or part of it, as "exauditu devices" lists them.
# Left off, the computer's default input.
# input = "Line In"

# The sound file, for source = "file". In Windows, write / where a folder's name ends.
# file = "C:/Recordings/sunday.mp3"

# The address, for source = "stream". It may start with http, rtmp, rtsp or srt.
# stream = "https://example.com/live.m3u8"

# A sound desk may send each of its inputs as a channel of its own. This listens to one,
# counted from 1. Left off, all are mixed together.
# channel = 1

[speech]
# The speech engine: "auto" picks one for this computer. Or name one:
#   "nemotron"   the most accurate of the quick ones; needs a fairly strong processor
#   "zipformer"  lighter, for an older computer; misses more
#   "whisper"    on a graphics card; very accurate, but it answers only at each pause
engine = "auto"

# How many processor threads the engine may use. Left off, about half the cores.
# threads = 4
"#;

/// Put everything in one folder of your own with this variable, instead of the usual ones.
pub const HOME_VARIABLE: &str = "EXAUDITU_HOME";

fn place(usual: Option<PathBuf>) -> Result<PathBuf> {
    match std::env::var_os(HOME_VARIABLE).filter(|v| !v.is_empty()) {
        Some(home) => Ok(PathBuf::from(home)),
        None => Ok(usual
            .context("could not work out this user's own folder")?
            .join("exauditu")),
    }
}

/// Where models and the engine check are kept. They are large and belong to this
/// computer, so on Windows this is the local folder, not the one that follows the user.
pub fn data_dir() -> Result<PathBuf> {
    place(dirs::data_local_dir())
}

/// The settings file.
pub fn path() -> Result<PathBuf> {
    Ok(place(dirs::config_dir())?.join("settings.toml"))
}

pub fn load() -> Result<Settings> {
    let path = path()?;
    match fs::read_to_string(&path) {
        Ok(text) => parse(&text)
            .with_context(|| format!("the settings file {} has a mistake", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
        Err(e) => Err(e).with_context(|| format!("could not read {}", path.display())),
    }
}

/// Write the settings file with its explanations, unless there is one.
pub fn create() -> Result<PathBuf> {
    let path = path()?;
    if !path.exists() {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(&path, TEMPLATE)
            .with_context(|| format!("could not write {}", path.display()))?;
    }
    Ok(path)
}

fn parse(text: &str) -> Result<Settings> {
    Ok(toml::from_str(text)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_as_first_written_changes_nothing() {
        assert_eq!(parse(TEMPLATE).unwrap(), Settings::default());
        assert_eq!(parse("").unwrap(), Settings::default());
    }

    #[test]
    fn every_line_of_it_works() {
        let mut on = TEMPLATE.replace("\"auto\"\n", "\"Zipformer\"\n");
        for name in ["input", "file", "stream", "channel", "threads"] {
            let line = format!("# {name} = ");
            assert!(on.contains(&line));
            on = on.replace(&line, &line[2..]);
        }
        let s = parse(&on).unwrap();
        assert_eq!(s.speech.engine, EngineSetting::Named(EngineKind::Zipformer));
        assert_eq!(s.speech.threads, Some(4));
        assert_eq!(s.audio.channel(), Channel::Only(1));
        let source = |kind| {
            let audio = AudioSettings {
                source: kind,
                ..s.audio.clone()
            };
            audio.source(true).unwrap()
        };
        assert!(matches!(source(SourceKind::Input), Source::Device(Some(n)) if n == "Line In"));
        assert!(
            matches!(source(SourceKind::File), Source::File { path, real_time: true }
            if path.ends_with("sunday.mp3"))
        );
        assert!(matches!(source(SourceKind::Stream), Source::Stream(a) if a.contains("live")));
    }

    #[test]
    fn a_source_with_nothing_named() {
        for kind in ["file", "stream"] {
            let s = parse(&format!("[audio]\nsource = \"{kind}\"")).unwrap();
            assert!(s
                .audio
                .source(false)
                .unwrap_err()
                .to_string()
                .contains(kind));
        }
    }

    #[test]
    fn sections_of_other_parts_are_passed_over() {
        let s = parse(
            r#"
            [speech]
            engine = "nemotron"
            [app]
            theme = "dark"
            [plugins.bible]
            enabled = true
            [[plugins.phrases.actions]]
            name = "Log the hymn"
            only = { trigger = "hymn" }
            "#,
        )
        .unwrap();
        assert_eq!(s.speech.engine, EngineSetting::Named(EngineKind::Nemotron));
        assert_eq!(s.audio, AudioSettings::default());
    }

    #[test]
    fn a_mistake_is_explained() {
        let error = parse("[speech]\nengine = \"nemotrom\"")
            .unwrap_err()
            .to_string();
        assert!(error.contains("use nemotron, zipformer"), "{error}");
        assert!(parse("[speech]\nengin = \"auto\"").is_err());
        assert!(parse("[audio]\nsource = \"radio\"").is_err());
    }
}
