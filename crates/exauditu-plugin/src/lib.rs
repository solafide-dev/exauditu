//! What a plugin is. A plugin reads what is said, a few words at a time, and reports what
//! it noticed as [`Detection`]s. It fires nothing, opens no connection and touches no
//! file but those its settings name.
//!
//! `docs/writing-a-plugin.md` has a worked example.

use indexmap::IndexMap;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize, Serializer};

/// Something that notices things in what is said.
pub trait Plugin: Send {
    /// Name, description, the fields its detections carry, and its settings.
    fn info(&self) -> PluginInfo;
    /// Apply the user's settings for this plugin. A setting left out has its default. On
    /// an error, which a person will read, nothing may have changed.
    fn configure(&mut self, settings: &Settings) -> Result<(), String>;
    /// Called with each piece of settled text, in order.
    fn on_text(&mut self, piece: &Piece) -> Vec<Detection>;
    /// Called after each `on_text`, and again whenever the next word changes. `begun` is that
    /// word as far as it has been heard: "six" may become "sixteen", and it comes in
    /// `on_text` once it is whole. None: nobody has gone on yet. Return what the word already
    /// settles, and what may be reported early (see [`Detection::settled`]). Only a plugin
    /// that wants to be quick needs this.
    fn on_next(&mut self, _begun: Option<&Piece>) -> Vec<Detection> {
        Vec::new()
    }
    /// A short pause, about half a second before `flush` is called for it. Return what is
    /// complete already, if anything. This too only makes a plugin quicker.
    fn on_short_pause(&mut self) -> Vec<Detection> {
        Vec::new()
    }
    /// A long pause, or listening stopped: settle everything held back or reported early.
    fn flush(&mut self) -> Vec<Detection>;
    /// A new session: forget everything.
    fn reset(&mut self);
}

/// A few words, which in `on_text` will not change any more. Times are seconds of sound.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Piece {
    pub text: String,
    pub start: f64,
    pub end: f64,
}

/// Something a plugin noticed.
///
/// Most plugins report a thing once, when they are sure of it, and leave `id` and `settled`
/// as [`Detection::default`] has them. A plugin may instead report it at once and then again
/// as it hears more: "John 3", then "John 3:16". What it promises then:
///
/// - Every report of one thing has the same `id`, which no other thing has until `reset`.
/// - Each report is whole, and takes the place of the one before. It is made only when
///   something in it has changed.
/// - `confidence` says how likely it is that this very report will stand.
/// - The last report has `settled` true, and there is always one: at the latest in `flush`. If
///   it was nothing after all, the last has a `confidence` of 0.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Detection {
    /// Which thing this is a report of. 0 for one that is reported only once.
    #[serde(default)]
    pub id: u64,
    /// Nothing more will be heard of it. False: it may still change.
    #[serde(default = "yes")]
    pub settled: bool,
    /// The plugin's own word: "reference", "phrase".
    pub kind: String,
    /// One line for the log: "John 3:16". Two detections with the same summary are taken
    /// to be the same thing said twice, and an early report whose summary changes is taken to
    /// be corrected.
    pub summary: String,
    /// 0 to 1: how likely it is that this is right and will stand.
    pub confidence: f32,
    /// The words that caused it.
    pub heard: String,
    pub start: f64,
    pub end: f64,
    /// Named values, declared in [`Plugin::info`].
    pub fields: Fields,
    /// Other readings, the likeliest first.
    pub alternatives: Vec<Fields>,
}

fn yes() -> bool {
    true
}

/// Reported once, and settled. Everything else is empty.
impl Default for Detection {
    fn default() -> Self {
        Detection {
            id: 0,
            settled: true,
            kind: String::new(),
            summary: String::new(),
            confidence: 0.0,
            heard: String::new(),
            start: 0.0,
            end: 0.0,
            fields: Fields::new(),
            alternatives: Vec::new(),
        }
    }
}

/// The value of a field.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum Value {
    Bool(bool),
    Number(f64),
    Text(String),
}

impl Serialize for Value {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Value::Bool(b) => s.serialize_bool(*b),
            Value::Number(n) if n.fract() == 0.0 && n.abs() < 9e15 => s.serialize_i64(*n as i64),
            Value::Number(n) => s.serialize_f64(*n),
            Value::Text(t) => s.serialize_str(t),
        }
    }
}

/// As it is written where plain text is wanted: `3`, not `3.0`.
impl std::fmt::Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Value::Bool(b) => write!(f, "{b}"),
            Value::Number(n) => write!(f, "{n}"),
            Value::Text(t) => f.write_str(t),
        }
    }
}

impl From<&str> for Value {
    fn from(v: &str) -> Self {
        Value::Text(v.into())
    }
}
impl From<String> for Value {
    fn from(v: String) -> Self {
        Value::Text(v)
    }
}
impl From<bool> for Value {
    fn from(v: bool) -> Self {
        Value::Bool(v)
    }
}
impl From<f64> for Value {
    fn from(v: f64) -> Self {
        Value::Number(v)
    }
}
/// Rounded to three places, so that 0.85 is 0.85.
impl From<f32> for Value {
    fn from(v: f32) -> Self {
        Value::Number(confidence(v))
    }
}
impl From<u32> for Value {
    fn from(v: u32) -> Self {
        Value::Number(v.into())
    }
}
impl From<u16> for Value {
    fn from(v: u16) -> Self {
        Value::Number(v.into())
    }
}

/// A confidence as it is shown and compared: three places, and exactly 0.85 for 0.85.
pub fn confidence(v: f32) -> f64 {
    (f64::from(v) * 1000.0).round() / 1000.0
}

/// Named values, in the order they were set.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Fields(IndexMap<String, Value>);

impl Fields {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn get(&self, name: &str) -> Option<&Value> {
        self.0.get(name)
    }
    pub fn set(&mut self, name: impl Into<String>, value: impl Into<Value>) {
        self.0.insert(name.into(), value.into());
    }
    /// The same fields and one more.
    pub fn with(mut self, name: impl Into<String>, value: impl Into<Value>) -> Self {
        self.set(name, value);
        self
    }
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.0.iter().map(|(k, v)| (k.as_str(), v))
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// What a plugin is and what it offers.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PluginInfo {
    /// Its name in the settings file: lower case, no spaces.
    pub name: String,
    /// Its name for a person.
    pub title: String,
    pub description: String,
    /// Every field its detections may carry.
    pub fields: Vec<FieldInfo>,
    pub settings: Vec<SettingInfo>,
    /// The field that names an alternative on a button: "reference".
    pub label: String,
    /// A detection to try an action with. It has a value for every field.
    pub example: Detection,
}

/// A field that a plugin's detections carry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FieldInfo {
    pub name: String,
    pub kind: FieldKind,
    pub description: String,
    pub example: Value,
    /// Some detections do not have it.
    pub optional: bool,
}

impl FieldInfo {
    /// A field every detection has. Its kind is the example's.
    pub fn new(name: &str, description: &str, example: impl Into<Value>) -> Self {
        let example = example.into();
        FieldInfo {
            name: name.into(),
            kind: match example {
                Value::Text(_) => FieldKind::Text,
                Value::Number(_) => FieldKind::Number,
                Value::Bool(_) => FieldKind::Bool,
            },
            description: description.into(),
            example,
            optional: false,
        }
    }
    pub fn optional(mut self) -> Self {
        self.optional = true;
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FieldKind {
    Text,
    Number,
    Bool,
}

/// A setting of a plugin, described well enough for a window to draw it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SettingInfo {
    /// Its name in the settings file.
    pub name: String,
    /// Its name for a person.
    pub title: String,
    pub description: String,
    pub kind: SettingKind,
    pub default: serde_json::Value,
    pub example: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum SettingKind {
    /// True or false.
    Switch,
    Number {
        min: f64,
        max: f64,
    },
    Text,
    /// A path to a file or folder, or "" for none.
    File,
    Choice {
        of: Vec<Choice>,
    },
    /// A list of texts.
    Lines,
    /// A list of groups of settings.
    List {
        of: Vec<SettingInfo>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub value: String,
    pub title: String,
}

/// The user's settings for one plugin, by name.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Settings(pub serde_json::Map<String, serde_json::Value>);

impl Settings {
    /// All of them as a type of the plugin's own. Give it `#[serde(default,
    /// deny_unknown_fields)]`, so that what is left out has its default and a misspelt
    /// name is reported.
    pub fn read<T: DeserializeOwned>(&self) -> Result<T, String> {
        serde_json::from_value(serde_json::Value::Object(self.0.clone())).map_err(|e| e.to_string())
    }
}

/// The example in the guide has to work.
#[cfg(doctest)]
#[doc = include_str!("../../../docs/writing-a-plugin.md")]
struct Guide;
