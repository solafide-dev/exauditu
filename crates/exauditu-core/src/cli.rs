//! What the command line shows of plugins and actions, for a person or as JSON.

use crate::{Hub, Piece, PluginInfo, PluginSettings, Reading, Value};
use serde_json::{json, Value as Json};
use std::fmt::Write;
use std::path::Path;

/// `exauditu plugins`: the plugins, their fields, and the actions set up.
pub fn plugins(hub: &Hub, json: bool) -> String {
    let settings = hub.settings();
    let problems = hub.problems();
    let of = |p: &PluginInfo| -> PluginSettings {
        settings.plugins.get(&p.name).cloned().unwrap_or_default()
    };
    if json {
        let all: Vec<Json> = hub
            .plugins()
            .iter()
            .map(|p| {
                let set = of(p);
                let wrong: Vec<_> = problems.iter().filter(|x| x.plugin == p.name).collect();
                json!({"plugin": p, "enabled": set.enabled, "settings": set.settings,
                    "actions": set.actions, "problems": wrong})
            })
            .collect();
        return pretty(&all);
    }
    let mut out = String::new();
    for p in hub.plugins() {
        let set = of(&p);
        let state = if set.enabled { "on" } else { "off" };
        let _ = writeln!(
            out,
            "{} ({}), {state}\n  {}\n",
            p.title, p.name, p.description
        );
        let _ = writeln!(out, "  Details for actions:");
        let width = p.fields.iter().map(|f| f.name.len()).max().unwrap_or(0) + 4;
        for f in &p.fields {
            let name = format!("{{{{{}}}}}", f.name);
            let _ = writeln!(out, "    {name:width$}  {}", f.description);
        }
        let _ = writeln!(out, "\n  Actions:");
        if set.actions.is_empty() {
            let _ = writeln!(out, "    none: what it notices is only logged");
        }
        for a in &set.actions {
            let kind = match a.kind {
                crate::ActionKind::Webhook => "webhook",
                crate::ActionKind::Api => "API call",
                crate::ActionKind::Command => "command",
            };
            let when = match a.fire {
                crate::Fire::Auto => "fires by itself".into(),
                crate::Fire::Above => format!("fires when {} sure or more", a.confidence),
                crate::Fire::Ask => "waits for a click".into(),
            };
            let _ = writeln!(out, "    {} ({kind}), {when}", a.name);
        }
        for x in problems.iter().filter(|x| x.plugin == p.name) {
            let about = x
                .action
                .as_deref()
                .map(|a| format!("{a}: "))
                .unwrap_or_default();
            let _ = writeln!(out, "  Mistake in the settings: {about}{}", x.text);
        }
        out.push('\n');
    }
    out.trim_end().to_string() + "\n"
}

/// `exauditu plugin test`: what a plugin notices in a transcript, given to it a word at a
/// time as speech comes. No action is fired. With `json`, one report on each line.
pub fn plugin_test(
    hub: &Hub,
    plugin: &str,
    transcript: &Path,
    json: bool,
) -> Result<String, String> {
    let mut tested = crate::built_in()
        .into_iter()
        .find(|p| p.info().name == plugin)
        .ok_or_else(|| {
            let names: Vec<String> = hub.plugins().into_iter().map(|p| p.name).collect();
            format!(
                "there is no plugin called \"{plugin}\". There are: {}",
                names.join(", ")
            )
        })?;
    if let Some(set) = hub.settings().plugins.get(plugin) {
        tested.configure(&set.settings)?;
    }
    let text = std::fs::read_to_string(transcript)
        .map_err(|e| format!("could not read {}: {e}", transcript.display()))?;
    let words: Vec<Piece> = pieces(&text)?.iter().flat_map(words).collect();
    let mut found = Vec::new();
    for (i, word) in words.iter().enumerate() {
        found.extend(tested.on_text(word));
        found.extend(tested.on_next(words.get(i + 1)));
    }
    found.extend(tested.flush());
    // Counted as the hub counts them.
    let mut reports: std::collections::HashMap<u64, u32> = Default::default();
    let mut settled = 0;
    let label = tested.info().label;
    let mut out = String::new();
    for d in &found {
        let revision = match d.id {
            0 => 1,
            id => {
                let n = reports.entry(id).or_default();
                *n += 1;
                *n
            }
        };
        let nothing = d.settled && d.confidence == 0.0;
        settled += usize::from(d.settled && !nothing);
        if json {
            let mut line = serde_json::to_value(d).map_err(|e| e.to_string())?;
            line["revision"] = revision.into();
            let _ = writeln!(out, "{line}");
            continue;
        }
        let t = d.start.max(0.0) as u64;
        let _ = writeln!(
            out,
            "[{}:{:02}:{:02}] {}  ({})  heard \"{}\"",
            t / 3600,
            t / 60 % 60,
            t % 60,
            d.summary,
            match () {
                _ if nothing => "nothing after all".to_string(),
                _ if d.settled => format!("{:.2}", d.confidence),
                _ => format!("{:.2}, may change", d.confidence),
            },
            d.heard
        );
        for a in &d.alternatives {
            if let Some(v) = a.get(&label) {
                let _ = writeln!(out, "            or {v}");
            }
        }
    }
    if !json {
        let _ = match settled {
            0 => writeln!(out, "Nothing noticed."),
            1 => writeln!(out, "\n1 detection."),
            n => writeln!(out, "\n{n} detections."),
        };
    }
    Ok(out)
}

/// `exauditu action test`: fire an action once with the plugin's example. False: it failed.
pub fn action_test(
    hub: &Hub,
    plugin: &str,
    action: &str,
    json: bool,
) -> Result<(bool, String), String> {
    let r = hub.test_action(plugin, action)?;
    if json {
        return Ok((r.ok, pretty(&r)));
    }
    let mut out = format!(
        "{} \"{}\" with {}: {} ({} ms)\n",
        if r.ok { "Fired" } else { "Failed:" },
        r.action,
        r.summary,
        r.result,
        r.ms
    );
    if !r.reply.is_empty() {
        let _ = writeln!(out, "It replied:\n{}", r.reply);
    }
    Ok((r.ok, out))
}

fn pretty(v: &impl serde::Serialize) -> String {
    serde_json::to_string_pretty(v).unwrap_or_default() + "\n"
}

/// About how fast people preach, for a transcript with no times.
const WORDS_A_SECOND: f64 = 2.5;

/// The pieces of a transcript: plain text, `exauditu listen --json`, or ChurchKit's.
fn pieces(text: &str) -> Result<Vec<Piece>, String> {
    let text = text.trim_start_matches('\u{feff}');
    if let Ok(Json::Object(all)) = serde_json::from_str::<Json>(text) {
        if let Some(Json::Array(segments)) = all.get("segments") {
            return segments
                .iter()
                .map(
                    |s| match serde_json::from_value::<(f64, f64, String)>(s.clone()) {
                        Ok((start, end, text)) => Ok(Piece { text, start, end }),
                        // The same with names, as other programs write it.
                        Err(_) => serde_json::from_value(s.clone())
                            .map_err(|e| format!("a segment of the transcript is not right: {e}")),
                    },
                )
                .collect();
        }
    }
    let mut out = Vec::new();
    let mut clock = 0.0;
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if line.starts_with('{') {
            let v: Json = serde_json::from_str(line)
                .map_err(|e| format!("a line of the transcript is not JSON: {e}"))?;
            if v["type"] == "final" {
                out.push(serde_json::from_value(v).map_err(|e| e.to_string())?);
            }
            continue;
        }
        let (at, said) = stamped(line);
        let start = at.unwrap_or(clock);
        clock = start + said.split_whitespace().count() as f64 / WORDS_A_SECOND;
        out.push(Piece {
            text: said.into(),
            start,
            end: clock,
        });
    }
    Ok(out)
}

/// The words of a piece, each with its share of the time.
fn words(p: &Piece) -> Vec<Piece> {
    let words: Vec<&str> = p.text.split_whitespace().collect();
    let each = (p.end - p.start) / words.len().max(1) as f64;
    let at = |i: usize| p.start + each * i as f64;
    let word = |(i, w): (usize, &&str)| Piece {
        text: w.to_string(),
        start: at(i),
        end: at(i + 1),
    };
    words.iter().enumerate().map(word).collect()
}

/// `[0:12:04] text`, or text alone.
fn stamped(line: &str) -> (Option<f64>, &str) {
    let time = line.strip_prefix('[').and_then(|l| l.split_once(']'));
    let Some((time, rest)) = time else {
        return (None, line);
    };
    let mut seconds = 0.0;
    for part in time.split(':') {
        match part.trim().parse::<f64>() {
            Ok(n) => seconds = seconds * 60.0 + n,
            Err(_) => return (None, line),
        }
    }
    (Some(seconds), rest.trim())
}

/// How an alternative is named, for a caller that shows them.
impl std::fmt::Display for Reading {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.summary)
    }
}

/// A field's value as a table shows it.
pub(crate) fn shown(v: &Value) -> String {
    match v {
        // A long passage is cut short.
        Value::Text(t) if t.chars().count() > 60 => {
            let start: String = t.chars().take(50).collect();
            format!("`{}...`", start.trim_end())
        }
        Value::Text(t) => format!("`{t}`"),
        v => format!("`{v}`"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transcripts_of_each_kind() {
        let plain = pieces("one two three four five\n\n[0:01:10] six\nseven").unwrap();
        assert_eq!((plain[0].start, plain[0].end), (0.0, 2.0));
        assert_eq!((plain[1].start, plain[1].text.as_str()), (70.0, "six"));
        assert_eq!(plain[2].start, 70.4);
        let kit =
            pieces(r#"{"segments": [[1, 2.5, "hello"], {"start": 3, "end": 4, "text": "you"}]}"#)
                .unwrap();
        assert_eq!((kit[0].end, kit[1].text.as_str()), (2.5, "you"));
        let live = pieces("{\"type\":\"partial\",\"text\":\"he\"}\n{\"type\":\"final\",\"phrase\":1,\"start\":1,\"end\":2,\"text\":\"hello\"}").unwrap();
        assert_eq!((live.len(), live[0].text.as_str()), (1, "hello"));
    }
}
