//! What the hub reports. Each event is also a line of the session's log.

use exauditu_plugin::Fields;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    /// Local time, RFC 3339.
    pub at: String,
    #[serde(flatten)]
    pub what: What,
}

impl Event {
    pub(crate) fn now(what: What) -> Self {
        Event { at: now(), what }
    }
    /// The event as one line of JSON.
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("an event is always JSON")
    }
}

pub(crate) fn now() -> String {
    stamp(chrono::Local::now())
}

pub(crate) fn stamp(at: chrono::DateTime<chrono::Local>) -> String {
    at.to_rfc3339_opts(chrono::SecondsFormat::Millis, false)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum What {
    Detection(Found),
    Waiting(Waiting),
    WaitingEnded(WaitingEnded),
    Action(ActionResult),
    Problem(Problem),
}

/// A plugin noticed something, or has more to say of what it noticed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Found {
    /// The same in every report of one detection.
    pub id: u64,
    /// Counts its reports, from 1.
    pub revision: u32,
    /// What this report changes.
    pub update: Update,
    /// This is the last report. Until then it may change.
    pub settled: bool,
    pub plugin: String,
    pub kind: String,
    pub summary: String,
    pub confidence: f64,
    pub heard: String,
    pub start: f64,
    pub end: f64,
    pub fields: Fields,
    pub alternatives: Vec<Reading>,
    /// What each action of the plugin does about it.
    pub actions: Vec<Decision>,
    /// Nothing fires and nothing waits.
    pub no_action: bool,
}

/// What a report changes. For an action, whether it fires for the first time or again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Update {
    /// The first of its detection.
    New,
    /// The same thing was found. How sure the plugin is has changed, or the words it heard.
    Confidence,
    /// Something else was found: "John 3" was John 3:16.
    Correction,
    /// It was nothing after all.
    Withdrawn,
}

impl Update {
    pub fn name(self) -> &'static str {
        match self {
            Update::New => "new",
            Update::Confidence => "confidence",
            Update::Correction => "correction",
            Update::Withdrawn => "withdrawn",
        }
    }
}

/// Another reading of a detection.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reading {
    pub summary: String,
    pub fields: Fields,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Decision {
    pub action: String,
    pub does: Does,
    /// Why nothing, or why no correction.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Does {
    Fire,
    /// It fires again, with what was found since.
    Correct,
    Wait,
    /// It fired for an earlier report, and does not fire again for this one.
    Fired,
    Nothing,
}

/// A detection waiting for a click. Given again, with the same id, when the detection changes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Waiting {
    pub id: u64,
    pub detection: u64,
    /// Of the detection.
    pub revision: u32,
    pub settled: bool,
    pub plugin: String,
    pub summary: String,
    pub confidence: f64,
    pub heard: String,
    /// The summaries of the other readings, in order.
    pub alternatives: Vec<String>,
    /// The actions a click fires.
    pub actions: Vec<String>,
    pub lapses_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WaitingEnded {
    pub id: u64,
    pub detection: u64,
    pub how: Ended,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alternative: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Ended {
    Fired,
    Dismissed,
    Lapsed,
    /// It was nothing after all, or no longer something the action is for.
    Withdrawn,
}

/// How an action went.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActionResult {
    /// Left out for a test.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detection: Option<u64>,
    /// The report it was fired with.
    pub revision: u32,
    /// `new`, or `correction` when it had fired for an earlier report.
    pub update: Update,
    pub plugin: String,
    pub action: String,
    pub kind: crate::ActionKind,
    pub summary: String,
    pub ok: bool,
    /// One line: "200 OK", "exit 0", or what went wrong.
    pub result: String,
    /// What came back, cut short if long.
    pub reply: String,
    pub ms: u64,
    pub test: bool,
}

/// A mistake in the settings, or a plugin that failed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Problem {
    /// Empty when it is not about one plugin.
    pub plugin: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    pub text: String,
}

/// What an action is given: a webhook's body, and a command's standard input.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct Sent {
    pub at: String,
    pub test: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<u64>,
    pub revision: u32,
    pub update: Update,
    pub settled: bool,
    pub plugin: String,
    pub kind: String,
    pub summary: String,
    pub confidence: f64,
    pub heard: String,
    pub start: f64,
    pub end: f64,
    pub fields: Fields,
    pub alternatives: Vec<Reading>,
}
