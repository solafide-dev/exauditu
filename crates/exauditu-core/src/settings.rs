//! The settings of the plugins, their actions and the log.

use crate::Problem;
use exauditu_plugin::{Fields, Settings};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HubSettings {
    /// By the plugin's name.
    pub plugins: IndexMap<String, PluginSettings>,
    pub log: LogSettings,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PluginSettings {
    pub enabled: bool,
    pub actions: Vec<Action>,
    /// The plugin's own.
    pub settings: Settings,
}

impl Default for PluginSettings {
    fn default() -> Self {
        PluginSettings {
            enabled: true,
            actions: Vec::new(),
            settings: Settings::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LogSettings {
    /// Days a session's log is kept. 0 keeps them always.
    pub keep_days: u32,
    pub save_transcript: bool,
    /// Where transcripts go. Empty: beside the logs.
    pub transcript_folder: String,
}

impl Default for LogSettings {
    fn default() -> Self {
        LogSettings {
            keep_days: 90,
            save_transcript: false,
            transcript_folder: String::new(),
        }
    }
}

/// `[app]`: how the window behaves. The hub takes no notice of it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AppSettings {
    /// Start listening as soon as ExAuditu opens.
    pub listen_on_open: bool,
}

impl AppSettings {
    pub fn load(file: &std::path::Path) -> Result<Self, String> {
        let doc = crate::settings_file::parse(&crate::settings_file::read(file)?)?;
        match doc.get("app") {
            None => Ok(Self::default()),
            Some(app) => serde_json::from_value(crate::settings_file::to_json(app))
                .map_err(|e| format!("in the settings file, [app]: {e}")),
        }
    }

    pub fn save(&self, file: &std::path::Path) -> Result<(), String> {
        crate::settings_file::edit(file, |doc| crate::settings_file::set_app(doc, self))
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActionKind {
    #[default]
    Webhook,
    Api,
    Command,
}

/// When an action fires.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Fire {
    /// At the first report.
    Auto,
    /// As soon as the plugin is this sure, or surer.
    #[default]
    Above,
    /// When someone clicks.
    Ask,
}

/// Something ExAuditu does when a plugin notices something.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Action {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: ActionKind,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub url: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub secret: String,
    #[serde(skip_serializing_if = "is_secret_header")]
    pub secret_header: String,
    #[serde(skip_serializing_if = "is_post")]
    pub method: String,
    #[serde(skip_serializing_if = "IndexMap::is_empty")]
    pub headers: IndexMap<String, String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub body: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub program: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub folder: String,
    pub fire: Fire,
    pub confidence: f64,
    /// Fire again when what it fired for turns out to be something else.
    #[serde(skip_serializing_if = "is_true")]
    pub corrections: bool,
    #[serde(skip_serializing_if = "Fields::is_empty")]
    pub only: Fields,
    #[serde(skip_serializing_if = "is_quiet")]
    pub quiet: f64,
    #[serde(skip_serializing_if = "is_time_limit")]
    pub time_limit: f64,
}

const SECRET_HEADER: &str = "X-ExAuditu-Secret";
const QUIET: f64 = 5.0;
const TIME_LIMIT: f64 = 10.0;

fn is_secret_header(v: &str) -> bool {
    v == SECRET_HEADER
}
fn is_post(v: &str) -> bool {
    v == "POST"
}
fn is_true(v: &bool) -> bool {
    *v
}
fn is_quiet(v: &f64) -> bool {
    *v == QUIET
}
fn is_time_limit(v: &f64) -> bool {
    *v == TIME_LIMIT
}

impl Default for Action {
    fn default() -> Self {
        Action {
            name: String::new(),
            kind: ActionKind::Webhook,
            url: String::new(),
            secret: String::new(),
            secret_header: SECRET_HEADER.into(),
            method: "POST".into(),
            headers: IndexMap::new(),
            body: String::new(),
            program: String::new(),
            args: Vec::new(),
            folder: String::new(),
            fire: Fire::Above,
            confidence: 0.85,
            corrections: true,
            only: Fields::new(),
            quiet: QUIET,
            time_limit: TIME_LIMIT,
        }
    }
}

/// Read what the file holds of ours. A mistake in one place leaves the rest working.
pub(crate) fn read(file: &Json) -> (HubSettings, Vec<Problem>) {
    let mut out = HubSettings::default();
    let mut problems = Vec::new();
    let mut problem = |plugin: &str, action: Option<&str>, text: String| {
        problems.push(Problem {
            plugin: plugin.into(),
            action: action.map(Into::into),
            text,
        })
    };
    if let Some(log) = file.get("log") {
        match serde_json::from_value(log.clone()) {
            Ok(l) => out.log = l,
            Err(e) => problem("", None, format!("in the settings file, [log]: {e}")),
        }
    }
    let plugins = match file.get("plugins") {
        None => return (out, problems),
        Some(Json::Object(p)) => p,
        Some(_) => {
            problem(
                "",
                None,
                "in the settings file, \"plugins\" must be sections such as [plugins.bible]".into(),
            );
            return (out, problems);
        }
    };
    for (name, table) in plugins {
        let Json::Object(table) = table else {
            problem(
                name,
                None,
                format!("in the settings file, \"{name}\" must be a section, [plugins.{name}]"),
            );
            continue;
        };
        let mut p = PluginSettings::default();
        for (key, value) in table {
            match (key.as_str(), value) {
                ("enabled", Json::Bool(b)) => p.enabled = *b,
                ("enabled", _) => problem(name, None, "\"enabled\" must be true or false".into()),
                ("actions", Json::Array(list)) => {
                    for a in list {
                        let called = a.get("name").and_then(Json::as_str).unwrap_or("");
                        match serde_json::from_value::<Action>(a.clone()) {
                            Ok(a) if p.actions.iter().any(|b| b.name == a.name) => problem(
                                name,
                                Some(called),
                                format!(
                                    "two actions are called \"{called}\"; the second is left out"
                                ),
                            ),
                            Ok(a) => p.actions.push(a),
                            Err(e) => problem(name, Some(called), e.to_string()),
                        }
                    }
                }
                ("actions", _) => problem(
                    name,
                    None,
                    format!("actions are written as [[plugins.{name}.actions]]"),
                ),
                _ => {
                    p.settings.0.insert(key.clone(), value.clone());
                }
            }
        }
        out.plugins.insert(name.clone(), p);
    }
    (out, problems)
}
