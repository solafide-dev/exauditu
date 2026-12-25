//! SAMPLE DATA, for looking at the window. Built only with the `sample` feature, which no
//! installer has. A stand-in for the hub of `exauditu-core`, with the shapes of its
//! INTERFACE.md, and for a person speaking into the sound input.
//!
//! AT WIRING: delete this file and the `sample` feature.

use super::{lock, Hub, Program, Say, State};
use anyhow::Result;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const SCRIPT: [&str; 6] = [
    "And that is why the crowd is shouting it.",
    "Turn with me to Mark 11, verse 1. Now when they drew near to Jerusalem, he sent two of them ahead.",
    "They are singing Psalm 118, verses 25 and 26.",
    "It is a song they had known since they were children.",
    "So what did he come to do? Verse 11.",
    "Let's turn to hymn number 342 and stand together.",
];

/// Speak the script, a few words at a time, until stopped.
pub fn listen(program: &Arc<Program>, stop: &AtomicBool) -> Result<()> {
    let session = super::Session::begin(program, &Default::default());
    program.change(|s| {
        s.state = State::Listening;
        s.source = "Line In (USB Audio)".into();
        s.engine = "Nemotron, chosen automatically".into();
    });
    let (mut time, mut tick) = (0.0, 0_u32);
    let mut wait = |ticks: u32| {
        for _ in 0..ticks {
            tick += 1;
            let level = 0.25 + 0.2 * (f64::from(tick) * 0.9).sin();
            program.say(json!({ "type": "level", "level": level }));
            std::thread::sleep(Duration::from_millis(100));
        }
        !stop.load(Ordering::Relaxed)
    };
    for (id, line) in SCRIPT.iter().enumerate() {
        let words: Vec<&str> = line.split(' ').collect();
        let start = time;
        for n in (3..words.len()).step_by(3) {
            time += 1.0;
            program.show(id as u64, &words[..n].join(" "), start, time, false);
            if !wait(3) {
                return Ok(());
            }
        }
        time += 1.0;
        program.show(id as u64, line, start, time, true);
        program.hub.on_text(line, start, time);
        time += 4.0;
        if !wait(5) {
            return Ok(());
        }
    }
    while wait(1) {}
    drop(session);
    Ok(())
}

pub struct SampleHub(Arc<Inner>);

struct Inner {
    say: Say,
    settings: Mutex<Value>,
    waiting: Mutex<Vec<(u64, Value, Vec<Value>)>>,
    ids: AtomicU64,
}

impl SampleHub {
    pub fn new(say: Say) -> Self {
        SampleHub(Arc::new(Inner {
            say,
            settings: Mutex::new(settings()),
            waiting: Mutex::new(Vec::new()),
            ids: AtomicU64::new(1),
        }))
    }
}

fn now(later: u64) -> String {
    let s = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
        + later;
    // The date does not matter here, only the time of day.
    format!(
        "2026-12-24T{:02}:{:02}:{:02}Z",
        s / 3600 % 24,
        s / 60 % 60,
        s % 60
    )
}

fn find<'a>(list: &'a Value, name: &str) -> Option<&'a Value> {
    list.as_array()?.iter().find(|x| x["name"] == name)
}

impl Inner {
    fn say(&self, kind: &str, mut e: Value) {
        e["at"] = now(0).into();
        e["type"] = kind.into();
        (self.say)(e);
    }

    fn detect(self: &Arc<Self>, mut d: Value, start: f64, end: f64) {
        let id = self.ids.fetch_add(1, Ordering::Relaxed);
        let plugin = d["plugin"].as_str().unwrap_or_default().to_string();
        let set = lock(&self.settings)["plugins"][&plugin].clone();
        if set["enabled"] == false {
            return;
        }
        let sure = d["confidence"].as_f64().unwrap_or(0.0);
        let (mut told, mut fire, mut wait) = (Vec::new(), Vec::new(), Vec::new());
        for a in set["actions"].as_array().into_iter().flatten() {
            let floor = a["confidence"].as_f64().unwrap_or(0.85);
            let mut only = a["only"].as_object().into_iter().flatten();
            let other = only.find(|(k, v)| d["fields"][k.as_str()] != **v);
            let (does, why) = match (other, a["fire"].as_str()) {
                (Some((k, _)), _) => ("nothing", format!("{k} is something else")),
                (_, Some("ask")) => ("wait", String::new()),
                (_, Some("above")) if sure < floor => {
                    ("nothing", format!("less sure than {floor:.2}"))
                }
                _ => ("fire", String::new()),
            };
            told.push(json!({ "action": a["name"], "does": does, "why": why }));
            match does {
                "fire" => fire.push(a.clone()),
                "wait" => wait.push(a.clone()),
                _ => (),
            }
        }
        d["id"] = id.into();
        d["start"] = start.into();
        d["end"] = end.into();
        d["no_action"] = (fire.is_empty() && wait.is_empty()).into();
        d["actions"] = told.into();
        self.say("detection", d.clone());
        if !wait.is_empty() {
            let names: Vec<&Value> = wait.iter().map(|a| &a["name"]).collect();
            let others: Vec<&Value> = d["alternatives"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|a| &a["summary"])
                .collect();
            let e = json!({
                "id": id, "detection": id, "plugin": plugin, "summary": d["summary"],
                "confidence": sure, "heard": d["heard"], "alternatives": others,
                "actions": names, "lapses_at": now(60),
            });
            lock(&self.waiting).push((id, d.clone(), wait));
            self.say("waiting", e);
            let me = self.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(60));
                let _ = me.end(id, "lapsed", None);
            });
        }
        self.run(&d, fire);
    }

    fn run(self: &Arc<Self>, d: &Value, actions: Vec<Value>) {
        for a in actions {
            let (me, d) = (self.clone(), d.clone());
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(150));
                me.say("action", result(&d, &a, false));
            });
        }
    }

    fn end(
        &self,
        id: u64,
        how: &str,
        alternative: Option<usize>,
    ) -> Result<(Value, Vec<Value>), String> {
        let mut all = lock(&self.waiting);
        let at = all
            .iter()
            .position(|w| w.0 == id)
            .ok_or("it is no longer waiting")?;
        let (_, d, actions) = all.remove(at);
        drop(all);
        let mut e = json!({ "id": id, "detection": id, "how": how });
        if let Some(n) = alternative {
            e["alternative"] = n.into();
        }
        self.say("waiting_ended", e);
        Ok((d, actions))
    }
}

fn result(d: &Value, a: &Value, test: bool) -> Value {
    let (ok, result) = match a["type"].as_str() {
        Some("command") => (true, "exit 0"),
        Some("webhook") if !test => (false, "no answer within 5 seconds"),
        _ => (true, "200 OK"),
    };
    let mut e = json!({
        "plugin": d["plugin"], "action": a["name"], "kind": a["type"], "summary": d["summary"],
        "ok": ok, "result": result, "reply": "", "ms": 84, "test": test,
    });
    if !test {
        e["detection"] = d["id"].clone();
    }
    e
}

impl Hub for SampleHub {
    fn start_session(&self) -> Result<(), String> {
        lock(&self.0.waiting).clear();
        Ok(())
    }

    fn on_text(&self, text: &str, start: f64, end: f64) {
        for d in heard() {
            if text.contains(d["heard"].as_str().unwrap_or_default()) {
                self.0.detect(d, start, end);
            }
        }
    }

    fn flush(&self) {}
    fn end_session(&self) {}

    fn fire(&self, waiting: u64, alternative: Option<usize>) -> Result<(), String> {
        let (mut d, actions) = self.0.end(waiting, "fired", alternative)?;
        if let Some(n) = alternative {
            d["summary"] = d["alternatives"][n]["summary"].clone();
        }
        self.0.run(&d, actions);
        Ok(())
    }

    fn dismiss(&self, waiting: u64) -> Result<(), String> {
        self.0.end(waiting, "dismissed", None).map(|_| ())
    }

    fn test_draft(&self, plugin: &str, action: Value) -> Result<Value, String> {
        std::thread::sleep(Duration::from_millis(300));
        let all = plugins();
        let info = find(&all, plugin).ok_or("there is no such plugin")?;
        Ok(result(&info["example"], &action, true))
    }

    fn plugins(&self) -> Value {
        plugins()
    }
    fn settings(&self) -> Value {
        lock(&self.0.settings).clone()
    }
    fn problems(&self) -> Value {
        json!([])
    }

    fn set_enabled(&self, plugin: &str, on: bool) -> Result<(), String> {
        lock(&self.0.settings)["plugins"][plugin]["enabled"] = on.into();
        Ok(())
    }

    fn set_plugin_settings(&self, plugin: &str, settings: Value) -> Result<(), String> {
        for t in settings["triggers"].as_array().into_iter().flatten() {
            if t["name"].as_str().unwrap_or_default().is_empty() {
                return Err("give each phrase a name".into());
            }
        }
        lock(&self.0.settings)["plugins"][plugin]["settings"] = settings;
        Ok(())
    }

    fn save_action(
        &self,
        plugin: &str,
        replaces: Option<&str>,
        action: Value,
    ) -> Result<(), String> {
        let mut settings = lock(&self.0.settings);
        let actions = settings["plugins"][plugin]["actions"]
            .as_array_mut()
            .ok_or("there is no such plugin")?;
        let place = replaces.and_then(|r| actions.iter().position(|a| a["name"] == r));
        let same = actions.iter().position(|a| a["name"] == action["name"]);
        if same.is_some() && same != place {
            return Err("there is already an action with that name".into());
        }
        match place {
            Some(i) => actions[i] = action,
            None => actions.push(action),
        }
        Ok(())
    }

    fn remove_action(&self, plugin: &str, name: &str) -> Result<(), String> {
        if let Some(all) = lock(&self.0.settings)["plugins"][plugin]["actions"].as_array_mut() {
            all.retain(|a| a["name"] != name);
        }
        Ok(())
    }

    fn set_log(&self, log: Value) -> Result<(), String> {
        lock(&self.0.settings)["log"] = log;
        Ok(())
    }
}

/// What is noticed in the script.
fn heard() -> Vec<Value> {
    let bible = |heard: &str, reference: &str, kind: &str, confidence: f64, others: Value| {
        json!({
            "plugin": "bible", "kind": kind, "summary": reference, "confidence": confidence, "heard": heard,
            "fields": { "reference": reference, "kind": kind, "heard": heard, "confidence": confidence },
            "alternatives": others,
        })
    };
    vec![
        bible(
            "Mark 11, verse 1.",
            "Mark 11:1",
            "explicit",
            0.98,
            json!([]),
        ),
        bible(
            "Psalm 118, verses 25 and 26",
            "Psalm 118:25-26",
            "explicit",
            0.96,
            json!([]),
        ),
        bible(
            "Verse 11",
            "Mark 11:11",
            "continuation",
            0.74,
            json!([{ "summary": "Psalm 118:11", "fields": { "reference": "Psalm 118:11" } }]),
        ),
        json!({
            "plugin": "phrases", "kind": "phrase", "summary": "hymn: number 342", "confidence": 1.0,
            "heard": "hymn number 342", "alternatives": [],
            "fields": { "trigger": "hymn", "heard": "hymn number 342", "number": 342 },
        }),
    ]
}

fn plugins() -> Value {
    let field = |name: &str, kind: &str, example: Value, description: &str| json!({ "name": name, "kind": kind, "example": example, "description": description, "optional": false });
    let setting = |name: &str,
                   title: &str,
                   kind: Value,
                   default: Value,
                   example: Value,
                   description: &str| {
        json!({ "name": name, "title": title, "kind": kind, "default": default, "example": example, "description": description })
    };
    json!([
        {
            "name": "bible", "title": "Bible", "label": "reference",
            "description": "Hears Bible passages as they are named, and what a bare \"verse 17\" means.",
            "fields": [
                field("reference", "text", json!("John 3:16"), "The passage, as it is written"),
                field("book", "text", json!("John"), "The book"),
                field("chapter", "number", json!(3), "The chapter"),
                field("verse", "number", json!(16), "The first verse"),
                field("end_verse", "number", json!(16), "The last verse"),
                field("osis", "text", json!("John.3.16"), "The passage, as programs write it"),
                field("kind", "text", json!("explicit"), "explicit, or continuation for a bare \"verse 17\""),
                field("text", "text", json!("For God so loved the world…"), "The words of the passage"),
                field("heard", "text", json!("John 3 verse 16"), "What was said"),
                field("confidence", "number", json!(0.98), "How sure it is, from 0 to 1"),
            ],
            "settings": [
                setting("versification", "Verse numbers", json!({ "type": "choice", "of": [
                    { "value": "english", "title": "As in English Bibles" }, { "value": "hebrew", "title": "As in Hebrew Bibles" },
                ] }), json!("english"), json!("english"), "Psalms and a few other books are numbered differently in some Bibles."),
                setting("continuations", "Follow on from the last passage", json!({ "type": "switch" }), json!(true), json!(true),
                    "\"Verse 17\" by itself is taken to be in the passage named before it."),
                setting("confidence", "Least confidence", json!({ "type": "number", "min": 0, "max": 1 }), json!(0.5), json!(0.5),
                    "Anything less sure than this is not shown at all."),
                setting("bible", "Bible", json!({ "type": "file" }), json!(""), json!("The Berean Standard Bible"),
                    "Where the words of a passage come from. Choose a Bible file of your own, or leave it empty."),
            ],
            "example": { "plugin": "bible", "kind": "explicit", "summary": "John 3:16", "confidence": 0.98, "heard": "John 3 verse 16" },
        },
        {
            "name": "phrases", "title": "Phrases", "label": "trigger",
            "description": "Hears words that you choose, and picks out details such as a hymn's number.",
            "fields": [
                field("trigger", "text", json!("hymn"), "The name of the phrase"),
                field("heard", "text", json!("hymn number 342"), "What was said"),
                field("number", "number", json!(342), "The {number} in hymn"),
            ],
            "settings": [
                setting("triggers", "Phrases", json!({ "type": "list", "of": [
                    setting("name", "Name", json!({ "type": "text" }), json!(""), json!("hymn"), ""),
                    setting("listen", "Listen for", json!({ "type": "lines" }), json!([]), json!(["hymn number {number}"]),
                        "One to a line. A word in braces picks out a detail."),
                    setting("quiet", "Quiet time", json!({ "type": "number", "min": 0, "max": 3600 }), json!(10), json!(10),
                        "Seconds before it can be noticed again."),
                ] }), json!([]), json!([]), "Capitals and punctuation do not matter."),
            ],
            "example": { "plugin": "phrases", "kind": "phrase", "summary": "hymn: number 342", "confidence": 1.0, "heard": "hymn number 342" },
        },
    ])
}

fn settings() -> Value {
    json!({
        "plugins": {
            "bible": { "enabled": true, "settings": {}, "actions": [
                { "name": "Tell the slides computer", "type": "api", "method": "POST", "url": "http://192.168.1.20:8080/verse",
                  "headers": { "Content-Type": "application/json" },
                  "body": "{\"ref\": \"{{reference}}\", \"text\": \"{{text}}\"}", "fire": "above", "confidence": 0.85, "only": { "kind": "explicit" } },
                { "name": "Show a follow-on verse", "type": "api", "method": "POST", "url": "http://192.168.1.20:8080/verse",
                  "body": "{\"ref\": \"{{reference}}\"}", "fire": "ask", "confidence": 0.85, "only": { "kind": "continuation" } },
                { "name": "Notify the stream", "type": "webhook", "url": "http://192.168.1.31/heard", "fire": "above", "confidence": 0.95 },
            ] },
            "phrases": { "enabled": true,
                "settings": { "triggers": [{ "name": "hymn", "listen": ["hymn number {number}"], "quiet": 10 }] },
                "actions": [
                    { "name": "Log the hymn", "type": "command", "program": "C:/church/hymn.exe", "args": ["--number", "{{number}}"],
                      "fire": "auto", "confidence": 0.85, "only": { "trigger": "hymn" } },
                ] },
        },
        "log": { "keep_days": 90, "save_transcript": false, "transcript_folder": "" },
    })
}
