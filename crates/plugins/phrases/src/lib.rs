//! The Phrases plugin: listens for wording of the user's own, "hymn number {number}".

mod line;
mod words;

use exauditu_plugin::*;
use line::{check_name, Line, Match};
use regex::{Regex, RegexBuilder};
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;
use words::Words;

/// Seconds a trigger stays quiet after it was heard, unless set.
const QUIET: f64 = 10.0;
/// How much of what was said is kept for a regular expression, in bytes.
const KEEP: usize = 2000;

/// A trigger as it is in the settings.
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct TriggerSettings {
    name: String,
    listen: Vec<String>,
    regex: String,
    quiet: f64,
}

impl Default for TriggerSettings {
    fn default() -> Self {
        TriggerSettings {
            name: String::new(),
            listen: Vec::new(),
            regex: String::new(),
            quiet: QUIET,
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct PhrasesSettings {
    triggers: Vec<TriggerSettings>,
}

enum Ear {
    /// The lines, and the first word not yet looked at.
    Lines(Vec<Line>, usize),
    /// The expression, and the first byte of [`PhrasesPlugin::text`] not yet looked at.
    Regex(Regex, usize),
}

struct Trigger {
    name: String,
    quiet: f64,
    ear: Ear,
    /// When each saying was last heard, by its details.
    last: HashMap<String, f64>,
}

/// The plugin. With no trigger set up it hears nothing.
#[derive(Default)]
pub struct PhrasesPlugin {
    triggers: Vec<Trigger>,
    /// Every named detail of every trigger.
    details: Vec<(String, FieldKind)>,
    words: Words,
    /// What was said lately, for regular expressions, and where each piece begins in it.
    text: String,
    pieces: Vec<(usize, f64, f64)>,
}

fn trigger(s: &TriggerSettings) -> Result<Trigger, String> {
    let name = s.name.trim();
    if name.is_empty() {
        return Err("a trigger has no name".into());
    }
    let wrong = |e: String| format!("the trigger \"{name}\": {e}");
    if !(0.0..=86400.0).contains(&s.quiet) {
        return Err(wrong(
            "the quiet time must be from 0 to 86400 seconds".into(),
        ));
    }
    let ear = match (s.listen.is_empty(), s.regex.is_empty()) {
        (true, true) => return Err(wrong("it needs at least one line to listen for".into())),
        (false, false) => {
            return Err(wrong(
                "it has both lines and a regular expression; use one or the other".into(),
            ))
        }
        (false, true) => Ear::Lines(
            s.listen
                .iter()
                .map(|l| Line::parse(l))
                .collect::<Result<_, _>>()
                .map_err(wrong)?,
            0,
        ),
        (true, false) => {
            let r = RegexBuilder::new(&s.regex)
                .case_insensitive(true)
                .build()
                .map_err(|e| wrong(format!("the regular expression has a mistake: {e}")))?;
            if r.is_match("") {
                return Err(wrong("the regular expression matches silence".into()));
            }
            for n in r.capture_names().flatten() {
                check_name(n).map_err(wrong)?;
            }
            Ear::Regex(r, 0)
        }
    };
    Ok(Trigger {
        name: name.into(),
        quiet: s.quiet,
        ear,
        last: HashMap::new(),
    })
}

/// A trigger heard, before it is made a detection.
struct Heard {
    details: Vec<(String, Value)>,
    heard: String,
    start: f64,
    end: f64,
}

impl PhrasesPlugin {
    fn listen(&mut self, end: bool) -> Vec<Detection> {
        let mut out = Vec::new();
        for t in &mut self.triggers {
            let found = match &mut t.ear {
                Ear::Lines(lines, at) => hear_lines(lines, at, &self.words, end),
                Ear::Regex(r, at) => hear_regex(r, at, &self.text, &self.pieces, end),
            };
            for h in found {
                let key = format!("{:?}", h.details);
                let again = t
                    .last
                    .get(&key)
                    .is_some_and(|last| h.start >= *last && h.start - last < t.quiet);
                if !again {
                    t.last.insert(key, h.end);
                    out.push(detection(&t.name, h, &self.details));
                }
            }
        }
        out.sort_by(|a, b| a.start.total_cmp(&b.start));
        self.forget();
        out
    }

    /// Let go of what every trigger has done with.
    fn forget(&mut self) {
        let words = self
            .triggers
            .iter()
            .filter_map(|t| match &t.ear {
                Ear::Lines(_, at) => Some(*at),
                Ear::Regex(..) => None,
            })
            .min()
            .unwrap_or(self.words.list.len());
        self.words.forget(words);
        let mut bytes = self.text.len().saturating_sub(KEEP);
        while !self.text.is_char_boundary(bytes) {
            bytes += 1;
        }
        self.text.drain(..bytes);
        for p in &mut self.pieces {
            p.0 = p.0.saturating_sub(bytes);
        }
        let begun = self.pieces.partition_point(|p| p.0 == 0);
        self.pieces.drain(..begun.saturating_sub(1));
        for t in &mut self.triggers {
            match &mut t.ear {
                Ear::Lines(_, at) => *at -= words,
                Ear::Regex(_, at) => *at = at.saturating_sub(bytes),
            }
        }
    }
}

fn hear_lines(lines: &[Line], at: &mut usize, words: &Words, end: bool) -> Vec<Heard> {
    let mut out = Vec::new();
    // The first place where the next words may still complete a line.
    let mut hold = None;
    let mut i = *at;
    while i < words.list.len() {
        let mut wait = false;
        let mut found = None;
        for line in lines {
            match line.at(words, i, end) {
                Match::Yes(to, details) => {
                    found = Some((to, details));
                    break;
                }
                Match::Wait => wait = true,
                Match::No => {}
            }
        }
        if let Some((to, details)) = found {
            out.push(Heard {
                details,
                heard: words.raw(i, to),
                start: words.list[i].start,
                end: words.list[to - 1].end,
            });
            hold = None;
            i = to;
            continue;
        }
        if wait {
            hold.get_or_insert(i);
            // At a pause nothing more is coming, so look past it.
            if !end {
                break;
            }
        }
        i += 1;
    }
    *at = hold.unwrap_or(i);
    out
}

fn hear_regex(
    regex: &Regex,
    at: &mut usize,
    text: &str,
    pieces: &[(usize, f64, f64)],
    end: bool,
) -> Vec<Heard> {
    let mut out = Vec::new();
    while let Some(c) = regex.captures_at(text, *at) {
        let m = c.get(0).expect("the whole match");
        // It may go on in the next piece.
        if m.end() == text.len() && !end {
            break;
        }
        if m.is_empty() {
            break;
        }
        let piece = |at: usize| {
            let i = pieces.partition_point(|p| p.0 <= at);
            &pieces[i.saturating_sub(1)]
        };
        out.push(Heard {
            details: regex
                .capture_names()
                .flatten()
                .filter_map(|n| Some((n.to_string(), c.name(n)?.as_str().trim().into())))
                .collect(),
            heard: m.as_str().trim().into(),
            start: piece(m.start()).1,
            end: piece(m.end() - 1).2,
        });
        *at = m.end();
    }
    out
}

fn detection(trigger: &str, h: Heard, declared: &[(String, FieldKind)]) -> Detection {
    let mut summary = trigger.to_string();
    let mut fields = Fields::new()
        .with("trigger", trigger)
        .with("heard", h.heard.clone());
    for (name, value) in h.details {
        summary = format!("{summary} · {name} {value}");
        // A name used for a number in one trigger and for words in another is words.
        let text = declared
            .iter()
            .any(|d| d.0 == name && d.1 == FieldKind::Text);
        fields.set(
            name,
            if text {
                value.to_string().into()
            } else {
                value
            },
        );
    }
    Detection {
        kind: "phrase".into(),
        summary,
        confidence: 1.0,
        heard: h.heard,
        start: h.start,
        end: h.end,
        fields,
        alternatives: Vec::new(),
    }
}

impl Plugin for PhrasesPlugin {
    fn info(&self) -> PluginInfo {
        let trigger = self.triggers.first().map_or("hymn", |t| t.name.as_str());
        let heard = "turn to hymn number 342";
        let mut fields = vec![
            FieldInfo::new("trigger", "The name of the trigger that was heard", trigger),
            FieldInfo::new("heard", "The words that were spoken", heard),
        ];
        for (name, kind) in &self.details {
            let example: Value = match kind {
                FieldKind::Number => 342.0.into(),
                _ => "John Smith".into(),
            };
            let description =
                "A detail named in a trigger. Left out when another trigger was heard.";
            fields.push(FieldInfo::new(name, description, example).optional());
        }
        let example = Heard {
            details: fields[2..]
                .iter()
                .map(|f| (f.name.clone(), f.example.clone()))
                .collect(),
            heard: heard.into(),
            start: 0.0,
            end: 0.0,
        };
        let setting =
            |name: &str, title: &str, description: &str, kind, default, example| SettingInfo {
                name: name.into(),
                title: title.into(),
                description: description.into(),
                kind,
                default,
                example,
            };
        PluginInfo {
            name: "phrases".into(),
            title: "Phrases".into(),
            description: "Listens for wording of your own, such as \"let's pray\" or \"hymn number {number}\".".into(),
            settings: vec![setting(
                "triggers",
                "Triggers",
                "What to listen for.",
                SettingKind::List {
                    of: vec![
                        setting("name", "Name", "A name of your own for the trigger. No two may be the same.", SettingKind::Text, json!(""), json!("hymn")),
                        setting("listen", "Lines to listen for", "One or more ways of saying it. Capital letters and punctuation make no difference. `{number}` stands for a number, in figures or in words. `{name:words}` stands for up to a few words, and `{verse:number}` for a number with a name of your own.", SettingKind::Lines, json!([]), json!(["hymn number {number}"])),
                        setting("regex", "Regular expression", "Instead of lines, for those who know them. Named groups, `(?P<name>...)`, become details. Capital letters make no difference.", SettingKind::Text, json!(""), json!("hymn (?P<hymn>[0-9]+)")),
                        setting("quiet", "Quiet time", "Seconds before the same words with the same details count again.", SettingKind::Number { min: 0.0, max: 86400.0 }, json!(QUIET), json!(30)),
                    ],
                },
                json!([]),
                json!([{"name": "hymn", "listen": ["hymn number {number}"]}]),
            )],
            label: "trigger".into(),
            example: detection(trigger, example, &self.details),
            fields,
        }
    }

    fn configure(&mut self, settings: &Settings) -> Result<(), String> {
        let set: PhrasesSettings = settings.read()?;
        let mut triggers: Vec<Trigger> = Vec::new();
        let mut details: Vec<(String, FieldKind)> = Vec::new();
        for s in &set.triggers {
            let mut t = trigger(s)?;
            if triggers.iter().any(|o| o.name == t.name) {
                return Err(format!("two triggers are called \"{}\"", t.name));
            }
            let mut add =
                |name: &str, kind: FieldKind| match details.iter_mut().find(|d| d.0 == name) {
                    Some(d) if d.1 != kind => d.1 = FieldKind::Text,
                    Some(_) => {}
                    None => details.push((name.into(), kind)),
                };
            // Listen from here on: what was said before is not looked at again.
            match &mut t.ear {
                Ear::Lines(lines, at) => {
                    *at = self.words.list.len();
                    lines
                        .iter()
                        .flat_map(|l| l.details())
                        .for_each(|(n, k)| add(n, k));
                }
                Ear::Regex(r, at) => {
                    *at = self.text.len();
                    r.capture_names()
                        .flatten()
                        .for_each(|n| add(n, FieldKind::Text));
                }
            }
            triggers.push(t);
        }
        self.triggers = triggers;
        self.details = details;
        Ok(())
    }

    fn on_text(&mut self, piece: &Piece) -> Vec<Detection> {
        self.words.push(&piece.text, piece.start, piece.end);
        if !self.text.is_empty() {
            self.text.push(' ');
        }
        self.pieces.push((self.text.len(), piece.start, piece.end));
        self.text.push_str(piece.text.trim());
        self.listen(false)
    }

    fn flush(&mut self) -> Vec<Detection> {
        self.listen(true)
    }

    fn reset(&mut self) {
        self.words = Words::default();
        self.text.clear();
        self.pieces.clear();
        for t in &mut self.triggers {
            t.last.clear();
            match &mut t.ear {
                Ear::Lines(_, at) => *at = 0,
                Ear::Regex(_, at) => *at = 0,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plugin(triggers: serde_json::Value) -> PhrasesPlugin {
        let mut p = PhrasesPlugin::default();
        set(&mut p, triggers).unwrap();
        p
    }

    fn set(p: &mut PhrasesPlugin, triggers: serde_json::Value) -> Result<(), String> {
        p.configure(&serde_json::from_value(json!({"triggers": triggers})).unwrap())
    }

    /// What is heard, one piece a second, with a pause at the end.
    fn hear(p: &mut PhrasesPlugin, said: &[&str]) -> Vec<String> {
        let mut out = Vec::new();
        for (i, text) in said.iter().enumerate() {
            out.extend(p.on_text(&Piece {
                text: text.to_string(),
                start: i as f64,
                end: i as f64 + 1.0,
            }));
        }
        out.extend(p.flush());
        out.into_iter().map(|d| d.summary).collect()
    }

    fn one(line: &str, said: &[&str]) -> Vec<String> {
        hear(&mut plugin(json!([{"name": "t", "listen": [line]}])), said)
    }

    #[test]
    fn plain_wording() {
        assert_eq!(one("let's pray", &["And now, LETS pray."]), ["t"]);
        assert_eq!(one("lets pray", &["Let\u{2019}s, pray"]), ["t"]);
        assert_eq!(one("let's pray", &["let's", "pray together"]), ["t"]);
        assert!(one("let's pray", &["let's all pray", "prayer"]).is_empty());
        assert_eq!(one("part two", &["this is part 2 of it"]), ["t"]);
    }

    #[test]
    fn a_plain_phrase_is_heard_at_its_last_word() {
        let mut p = plugin(json!([{"name": "t", "listen": ["let's pray"]}]));
        let piece = |t: &str| Piece {
            text: t.into(),
            start: 1.0,
            end: 2.0,
        };
        assert!(p.on_text(&piece("so let's")).is_empty());
        assert_eq!(p.on_text(&piece("pray")).len(), 1);
    }

    #[test]
    fn numbers() {
        for said in [
            &["Turn to hymn number 342."][..],
            &["hymn number three hundred and forty two"],
            &["hymn number three forty two, please"],
            &["hymn number three", "forty two", "in the red book"],
            &["hymn", "number", "three four two"],
        ] {
            assert_eq!(
                one("hymn number {number}", said),
                ["t · number 342"],
                "{said:?}"
            );
        }
        assert!(one("hymn number {number}", &["hymn number unknown"]).is_empty());
        assert_eq!(
            one(
                "page {page:number} verse {verse:number}",
                &["page 12, verse four now"]
            ),
            ["t · page 12 · verse 4"]
        );
    }

    #[test]
    fn a_pause_inside_a_line_does_not_lose_it() {
        let mut p = plugin(json!([{"name": "t", "listen": ["hymn number {number}"]}]));
        assert!(hear(&mut p, &["hymn number"]).is_empty());
        assert_eq!(hear(&mut p, &["seven"]), ["t · number 7"]);
        assert!(hear(&mut p, &["eight"]).is_empty());
    }

    #[test]
    fn words() {
        let line = "please welcome {name:words}";
        assert_eq!(
            one(line, &["Please welcome John Smith. He is"]),
            ["t · name John Smith"]
        );
        assert_eq!(
            one(line, &["please welcome John", "O'Neil, our guest"]),
            ["t · name John O'Neil"]
        );
        assert_eq!(one(line, &["please welcome Ann"]), ["t · name Ann"]);
        let line = "welcome {name:words} to the stage";
        assert_eq!(
            one(line, &["welcome Ann", "Lee to", "the stage now"]),
            ["t · name Ann Lee"]
        );
        assert!(one(line, &["welcome Ann. We go to the stage"]).is_empty());
    }

    #[test]
    fn fields_and_times() {
        let mut p = plugin(
            json!([{"name": "hymn", "listen": ["song {number}", "hymn {number} by {who:words}"]}]),
        );
        let d = p.on_text(&Piece {
            text: "Hymn 12 by Ann Lee, everyone".into(),
            start: 3.0,
            end: 5.0,
        });
        assert_eq!(
            serde_json::to_value(&d[0].fields).unwrap(),
            json!({"trigger": "hymn", "heard": "Hymn 12 by Ann Lee", "number": 12, "who": "Ann Lee"})
        );
        assert_eq!((d[0].start, d[0].end, d[0].confidence), (3.0, 5.0, 1.0));
        let info = p.info();
        let names: Vec<_> = info.fields.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["trigger", "heard", "number", "who"]);
        assert!(names.iter().all(|n| info.example.fields.get(n).is_some()));
    }

    #[test]
    fn quiet_time() {
        let mut p = plugin(json!([{"name": "t", "listen": ["hymn {number}"], "quiet": 3}]));
        let said = ["hymn 5.", "hymn 5.", "hymn 6.", "yes", "hymn 5."];
        assert_eq!(
            hear(&mut p, &said),
            ["t · number 5", "t · number 6", "t · number 5"]
        );
        // A new session starts afresh.
        p.reset();
        assert_eq!(hear(&mut p, &["hymn 5."]).len(), 1);
    }

    #[test]
    fn regular_expressions() {
        let mut p = plugin(json!([{"name": "t", "regex": r"psalm\s+(?P<psalm>\d+)"}]));
        assert_eq!(
            hear(&mut p, &["Read PSALM", "23 now", "psalm 1"]),
            ["t · psalm 23", "t · psalm 1"]
        );
        // It goes on working when what was said long ago has been let go.
        let long = "word ".repeat(300);
        let said: Vec<&str> = (0..20)
            .map(|_| long.as_str())
            .chain(["psalm 9 it is"])
            .collect();
        p.reset();
        assert_eq!(hear(&mut p, &said), ["t · psalm 9"]);
    }

    #[test]
    fn mistakes_are_explained_and_change_nothing() {
        let mut p = plugin(json!([{"name": "t", "listen": ["amen"]}]));
        for (bad, says) in [
            (json!([{"listen": ["a"]}]), "no name"),
            (json!([{"name": "x"}]), "at least one line"),
            (
                json!([{"name": "x", "listen": ["a {b}"]}]),
                "{b:words} or {b:number}",
            ),
            (json!([{"name": "x", "listen": ["a {b"]}]), "no }"),
            (
                json!([{"name": "x", "listen": ["{b:words}"]}]),
                "at least one word",
            ),
            (
                json!([{"name": "x", "listen": ["say {heard:words}"]}]),
                "has already",
            ),
            (json!([{"name": "x", "regex": "("}]), "mistake"),
            (json!([{"name": "x", "regex": "a*"}]), "silence"),
            (
                json!([{"name": "x", "listen": ["a"], "regex": "a"}]),
                "one or the other",
            ),
            (
                json!([{"name": "x", "listen": ["a"]}, {"name": "x", "listen": ["b"]}]),
                "two triggers",
            ),
            (json!([{"name": "x", "lisen": ["a"]}]), "lisen"),
        ] {
            let e = set(&mut p, bad.clone()).unwrap_err();
            assert!(e.contains(says), "{bad}: {e}");
        }
        assert_eq!(hear(&mut p, &["amen to that"]), ["t"]);
    }
}
