//! What `[audio]` and `[speech]` in the settings file say, and where ExAuditu keeps its files.
//! The file is written by `exauditu_core::settings_file`.

use crate::audio::{Channel, Source};
use crate::engine::EngineKind;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

/// What this part of ExAuditu reads from the settings file. The file is shared: the plugins
/// and the window keep sections of their own in it, which are passed over here. Anything
/// left out, or left empty, has its usual value.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub audio: AudioSettings,
    pub speech: SpeechSettings,
}

/// The `[audio]` section.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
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

    /// The channel chosen is one of the sound input's, and says nothing of a file or a stream.
    pub fn channel(&self) -> Channel {
        match (self.source, self.channel) {
            (SourceKind::Input, Some(c)) => Channel::Only(c),
            _ => Channel::Mix,
        }
    }
}

/// The `[speech]` section.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SpeechSettings {
    /// "auto", or an engine to use whatever the computer.
    pub engine: EngineSetting,
    /// Processor threads for the engine. Left out, about half the computer's cores.
    pub threads: Option<usize>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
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

impl EngineSetting {
    /// As it is written in the settings file.
    pub fn id(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Named(e) => e.id(),
        }
    }
}

impl From<EngineSetting> for String {
    fn from(e: EngineSetting) -> String {
        e.id().into()
    }
}

impl TryFrom<String> for EngineSetting {
    type Error = String;
    fn try_from(s: String) -> Result<Self, String> {
        s.parse()
    }
}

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

fn parse(text: &str) -> Result<Settings> {
    let mut s: Settings = toml::from_str(text)?;
    let a = &mut s.audio;
    a.input.take_if(|v| v.trim().is_empty());
    a.stream.take_if(|v| v.trim().is_empty());
    a.file.take_if(|v| v.as_os_str().is_empty());
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use exauditu_core::reference::{AUDIO, SPEECH};
    use exauditu_core::settings_file::TEMPLATE;

    /// The settings reference is written from tables in `exauditu-core`. Hold them to what
    /// is really read here.
    #[test]
    fn the_reference_says_what_is_read() {
        let usual = |section: &str, name: &str| {
            let all = serde_json::to_value(Settings::default()).unwrap();
            all[section][name].clone()
        };
        for (section, rows) in [("audio", AUDIO), ("speech", SPEECH)] {
            let all = serde_json::to_value(Settings::default()).unwrap();
            let mut keys: Vec<_> = all[section].as_object().unwrap().keys().collect();
            let mut described: Vec<_> = rows.iter().map(|r| r.0).collect();
            keys.sort();
            described.sort();
            assert_eq!(keys, described);
            for (name, _, default) in rows {
                match usual(section, name) {
                    serde_json::Value::Null => {
                        assert!(!default.contains('`') || *name == "file" || *name == "stream")
                    }
                    v => assert_eq!(*default, format!("`{v}`")),
                }
            }
        }
        let about = |rows: &[(&str, &str, &str)], name| -> String {
            rows.iter().find(|r| r.0 == name).unwrap().1.into()
        };
        // Every value offered works, and every one that works is offered.
        let quoted = |text: &str| -> Vec<String> {
            let parts = text.split("`\"").skip(1);
            parts.map(|p| p.split('"').next().unwrap().into()).collect()
        };
        for value in quoted(&about(AUDIO, "source")) {
            parse(&format!("[audio]\nsource = \"{value}\"")).unwrap();
        }
        assert_eq!(quoted(&about(AUDIO, "source")).len(), 3);
        let mut engines = vec!["auto"];
        engines.extend(EngineKind::ALL.map(EngineKind::id));
        assert_eq!(quoted(&about(SPEECH, "engine")), engines);
    }

    #[test]
    fn both_parts_read_the_same_file() {
        assert_eq!(
            path().unwrap(),
            exauditu_core::paths::settings_file().unwrap()
        );
        assert_eq!(
            data_dir().unwrap(),
            exauditu_core::paths::data_dir().unwrap()
        );
    }

    #[test]
    fn the_file_as_first_written_changes_nothing() {
        assert_eq!(parse(TEMPLATE).unwrap(), Settings::default());
        assert_eq!(parse("").unwrap(), Settings::default());
        let empty = "[audio]\ninput = \"\"\nfile = \"\"\nstream = \"\"";
        assert_eq!(parse(empty).unwrap(), Settings::default());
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
        let file = AudioSettings {
            source: SourceKind::File,
            ..s.audio.clone()
        };
        assert_eq!(file.channel(), Channel::Mix);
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
