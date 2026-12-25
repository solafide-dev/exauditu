//! The reference pages in `docs/reference/`, written from the code so that they cannot
//! drift from it.

use crate::check::{common_fields, with_common};
use crate::cli::shown;
use crate::{built_in, FieldInfo, FieldKind, PluginInfo, SettingInfo, SettingKind};
use std::fmt::Write;

/// Every page: its file name in `docs/reference/`, and its Markdown.
pub fn pages() -> Vec<(&'static str, String)> {
    let plugins: Vec<PluginInfo> = built_in().iter().map(|p| with_common(p.info())).collect();
    vec![
        ("plugins.md", plugin_page(&plugins)),
        ("settings.md", settings_page(&plugins)),
    ]
}

/// Fill the tables of a guide in `docs/`. Each stands between `<!-- table: NAME -->` and
/// `<!-- end of table -->`, and what was there before is replaced.
pub fn fill_tables(guide: &str) -> Result<String, String> {
    const OPEN: &str = "<!-- table: ";
    const CLOSE: &str = "<!-- end of table -->";
    let plugins: Vec<PluginInfo> = built_in().iter().map(|p| with_common(p.info())).collect();
    let mut out = String::new();
    let mut rest = guide;
    while let Some((before, after)) = rest.split_once(OPEN) {
        let (name, after) = after.split_once(" -->").ok_or("a table has no name")?;
        let (_, after) = after
            .split_once(CLOSE)
            .ok_or_else(|| format!("the table {name} has no end"))?;
        let _ = write!(
            out,
            "{before}{OPEN}{name} -->\n\n{}{CLOSE}",
            table(name, &plugins)?
        );
        rest = after;
    }
    Ok(out + rest)
}

fn table(name: &str, plugins: &[PluginInfo]) -> Result<String, String> {
    let mut out = String::new();
    match name {
        "every detail" => fields(&mut out, &common_fields()),
        "every setting" => {
            out = every_setting(plugins).replace("(plugins.md)", "(reference/plugins.md)")
        }
        "actions" => rows(&mut out, ALL_ACTIONS),
        "webhook" => rows(&mut out, WEBHOOK),
        "api" => rows(&mut out, API),
        "command" => rows(&mut out, COMMAND),
        _ => {
            let (plugin, what) = name.split_once(' ').unwrap_or((name, ""));
            let p = plugins.iter().find(|p| p.name == plugin);
            match (p, what) {
                (Some(p), "details") => fields(&mut out, &p.fields),
                (Some(p), "settings") => plugin_settings(&mut out, p),
                _ => return Err(format!("there is no table called \"{name}\"")),
            }
        }
    }
    Ok(out)
}

const NOTE: &str =
    "<!-- Written by `cargo run -p exauditu-core --example write-reference`. Do not edit. -->\n";

fn cell(text: &str) -> String {
    text.replace('|', "\\|").replace('\n', " ")
}

fn fields(out: &mut String, fields: &[FieldInfo]) {
    out.push_str("| Detail | Type | What it is | Example |\n| --- | --- | --- | --- |\n");
    for f in fields {
        let kind = match f.kind {
            FieldKind::Text => "text",
            FieldKind::Number => "number",
            FieldKind::Bool => "true or false",
        };
        let _ = writeln!(
            out,
            "| `{{{{{}}}}}` | {kind} | {} | {} |",
            f.name,
            cell(&f.description),
            cell(&shown(&f.example))
        );
    }
    out.push('\n');
}

fn plugin_page(plugins: &[PluginInfo]) -> String {
    let mut out = format!(
        "# Plugins and their details\n\n{NOTE}\nEach plugin notices one kind of thing in what is said, and gives the details of it. An action uses a detail by its name in double brackets, such as `{{{{reference}}}}`.\n\n"
    );
    for p in plugins {
        let _ = writeln!(out, "## {}\n\n{}\n", p.title, p.description);
        if p.name == "phrases" {
            out.push_str("Besides these, each detail that a trigger names is there under its own name: `hymn number {number}` gives `{{number}}`.\n\n");
        }
        fields(&mut out, &p.fields);
    }
    out.push_str("## Any plugin\n\nThese are there whatever the plugin.\n\n");
    fields(&mut out, &common_fields());
    out.trim_end().to_string() + "\n"
}

fn code(v: &serde_json::Value) -> String {
    use serde_json::Value as J;
    match v {
        J::Array(a) => format!("[{}]", a.iter().map(code).collect::<Vec<_>>().join(", ")),
        J::Object(o) => format!(
            "{{ {} }}",
            o.iter()
                .map(|(k, v)| format!("{k} = {}", code(v)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        v => v.to_string(),
    }
}

fn setting_rows(out: &mut String, settings: &[&SettingInfo]) {
    out.push_str("| Setting | What it does | If left out | Example |\n| --- | --- | --- | --- |\n");
    for s in settings {
        let mut what = s.description.clone();
        if let SettingKind::Choice { of } = &s.kind {
            let all: Vec<String> = of
                .iter()
                .map(|c| format!("`\"{}\"` ({})", c.value, c.title))
                .collect();
            what = format!("{what} One of {}.", all.join(", "));
        }
        let _ = writeln!(
            out,
            "| `{}` | {} | `{}` | `{} = {}` |",
            s.name,
            cell(&what),
            code(&s.default),
            s.name,
            cell(&code(&s.example))
        );
    }
    out.push('\n');
}

/// A key of the settings file: name, what it does, its usual value.
pub type Row = (&'static str, &'static str, &'static str);

/// Read by `exauditu-speech`, in its `settings.rs`, where a test holds this to what is read.
pub const AUDIO: &[Row] = &[
    ("source", "What to listen to. `\"input\"`: a sound input of the computer. `\"file\"`: a recording. `\"stream\"`: an internet address.", "`\"input\"`"),
    ("input", "For `\"input\"`: the name of the sound input, or part of it", "the computer's usual input"),
    ("file", "For `\"file\"`: the recording, with its whole path", "it must be given for `\"file\"`"),
    ("stream", "For `\"stream\"`: the address, beginning with `http`, `rtmp`, `rtsp` or `srt`", "it must be given for `\"stream\"`"),
    ("channel", "Listen to one channel only, counted from 1, when a sound desk sends each microphone on its own", "all are mixed together"),
];
/// The same.
pub const SPEECH: &[Row] = &[
    ("engine", "What turns speech into text. `\"auto\"`: ExAuditu tries the computer and picks. `\"nemotron\"`: quick and accurate, for a fairly strong computer. `\"zipformer\"`: lighter, for an older one. `\"whisper\"`: the most accurate, on a graphics card, but later with each phrase.", "`\"auto\"`"),
    ("threads", "How many processor threads the engine may use", "about half the computer's cores"),
];
const APP: &[Row] = &[(
    "listen_on_open",
    "For the window: start listening as soon as ExAuditu opens",
    "`false`",
)];
const ALL_ACTIONS: &[Row] = &[
    ("name", "Your name for it. No two actions of a plugin may have the same.", ""),
    ("type", "`\"webhook\"`, `\"api\"` or `\"command\"`", "`\"webhook\"`"),
    ("fire", "`\"auto\"`: at the first report. `\"above\"`: as soon as the plugin is as sure as `confidence`. `\"ask\"`: it waits in the window for a click, for a minute.", "`\"above\"`"),
    ("confidence", "How sure the plugin must be for `\"above\"`, from 0 to 1", "`0.85`"),
    ("corrections", "If what it fired for turns out to be something else, `true` fires it again with that, marked as a correction. `false`: it fires once.", "`true`"),
    ("only", "Fire only when details have these values: `{ kind = \"explicit\" }`. With more than one, all must match.", "any"),
    ("quiet", "Seconds before the same detection fires this action again", "`5`"),
    ("time_limit", "Seconds it may take. After that it is stopped, and logged as failed.", "`10`"),
];
const WEBHOOK: &[Row] = &[
    (
        "url",
        "The address that the whole detection is posted to, as JSON",
        "",
    ),
    (
        "secret",
        "A password of your own that is sent along, so that the other end knows it is you",
        "none",
    ),
    (
        "secret_header",
        "The name of the header the secret is sent in",
        "`\"X-ExAuditu-Secret\"`",
    ),
];
const API: &[Row] = &[
    ("url", "The address. Details may be used after its first `/`.", ""),
    ("method", "`\"GET\"`, `\"POST\"`, `\"PUT\"`, `\"PATCH\"`, `\"DELETE\"` or `\"HEAD\"`", "`\"POST\"`"),
    ("headers", "Headers to send: `{ Authorization = \"Bearer abc\" }`. Details may be used in the values.", "none"),
    ("body", "What to send. Details may be used in it. If it begins with `{` or `[` it is sent as JSON, unless you give a `Content-Type` header.", "empty"),
];
const COMMAND: &[Row] = &[
    ("program", "The program to run, with its whole path", ""),
    ("args", "What to give it, each in quotes of its own: `[\"--number\", \"{{number}}\"]`. Details may be used in them.", "none"),
    ("folder", "The folder to run it in", "the program's own"),
];
const LOG: &[Row] = &[
    ("keep_days", "Days the log of a session is kept. `0` keeps them always.", "`90`"),
    ("save_transcript", "Also save what was said, as a text file for each session. Saved transcripts are never removed for you.", "`false`"),
    ("transcript_folder", "The folder for saved transcripts", "beside the logs"),
];

fn rows(out: &mut String, rows: &[Row]) {
    out.push_str("| Setting | What it does | If left out |\n| --- | --- | --- |\n");
    for (name, what, usual) in rows {
        let usual = if usual.is_empty() {
            "it must be given"
        } else {
            usual
        };
        let _ = writeln!(out, "| `{name}` | {} | {usual} |", cell(what));
    }
    out.push('\n');
}

fn settings_page(plugins: &[PluginInfo]) -> String {
    let mut out = format!(
        "# Every setting\n\n{NOTE}\nThese are the sections of the settings file. The window writes the same file, and leaves your comments as they are. [The settings file](../settings-file.md) says where it is and how to write in it.\n\n"
    );
    out.push_str(&every_setting(plugins));
    out.push_str(EXAMPLE);
    out
}

fn plugin_settings(out: &mut String, p: &PluginInfo) {
    let on = SettingInfo {
        name: "enabled".into(),
        title: "On".into(),
        description: "Whether the plugin listens.".into(),
        kind: SettingKind::Switch,
        default: true.into(),
        example: false.into(),
    };
    let is_list = |s: &&SettingInfo| matches!(s.kind, SettingKind::List { .. });
    let mut plain = vec![&on];
    plain.extend(p.settings.iter().filter(|s| !is_list(s)));
    setting_rows(out, &plain);
    for s in p.settings.iter().filter(is_list) {
        let SettingKind::List { of } = &s.kind else {
            continue;
        };
        let _ = writeln!(
            out,
            "### {}: `[[plugins.{}.{}]]`\n\n{} One section for each.\n",
            s.title, p.name, s.name, s.description
        );
        setting_rows(out, &of.iter().collect::<Vec<_>>());
    }
}

fn every_setting(plugins: &[PluginInfo]) -> String {
    let mut out = String::from("## Sound: `[audio]`\n\n");
    rows(&mut out, AUDIO);
    out.push_str("## Speech: `[speech]`\n\n");
    rows(&mut out, SPEECH);
    for p in plugins {
        let _ = writeln!(out, "## The {} plugin: `[plugins.{}]`\n", p.title, p.name);
        plugin_settings(&mut out, p);
    }
    out.push_str("## Actions: `[[plugins.<plugin>.actions]]`\n\nOne section for each action, named after its plugin: `[[plugins.bible.actions]]`. With no action, what a plugin notices is only logged. The details each plugin gives are in [Plugins and their details](plugins.md).\n\n");
    rows(&mut out, ALL_ACTIONS);
    out.push_str("### A webhook\n\n");
    rows(&mut out, WEBHOOK);
    out.push_str("### An API call\n\n");
    rows(&mut out, API);
    out.push_str("### A command\n\nThe program is started directly, never through a shell, so nothing that is spoken can become a command. It is also given the detection as JSON on standard input.\n\n");
    rows(&mut out, COMMAND);
    out.push_str("## Logs: `[log]`\n\n");
    rows(&mut out, LOG);
    out.push_str("## The window: `[app]`\n\n");
    rows(&mut out, APP);
    out
}

/// The example at the end of the settings page, which a test reads as settings.
const EXAMPLE: &str = r#"## An example

```toml
[audio]
source = "input"
input = "Line In (USB Audio)"

[speech]
engine = "auto"

[plugins.bible]
enabled = true
continuations = true

[[plugins.bible.actions]]
name = "Tell the slides computer"
type = "api"
method = "POST"
url = "http://192.168.1.20:8080/verse"
body = '{"ref": "{{reference}}", "text": "{{text}}"}'
fire = "above"
confidence = 0.85
only = { kind = "explicit" }

[[plugins.phrases.triggers]]
name = "hymn"
listen = ["hymn number {number}"]

[[plugins.phrases.actions]]
name = "Log the hymn"
type = "command"
program = "C:/church/hymn.exe"
args = ["--number", "{{number}}"]
fire = "auto"
only = { trigger = "hymn" }

[log]
keep_days = 90
```
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Action, ActionKind, LogSettings};
    use serde_json::Value as J;

    #[test]
    fn the_tables_in_the_guides_are_current() {
        let docs = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs");
        let mut tables = 0;
        for file in std::fs::read_dir(docs).unwrap() {
            let path = file.unwrap().path();
            if path.extension().is_some_and(|e| e == "md") {
                let text = std::fs::read_to_string(&path)
                    .unwrap()
                    .replace("\r\n", "\n");
                tables += text.matches("<!-- table: ").count();
                assert!(
                    fill_tables(&text).unwrap() == text,
                    "a table in {} is stale: run `cargo run -p exauditu-core --example write-reference`",
                    path.display()
                );
            }
        }
        assert!(tables > 0);
    }

    #[test]
    fn the_checked_in_pages_are_current() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/reference");
        for (name, text) in pages() {
            let there = std::fs::read_to_string(folder.join(name)).unwrap_or_default();
            assert!(
                there.replace("\r\n", "\n") == text,
                "docs/reference/{name} is stale: run `cargo run -p exauditu-core --example write-reference`"
            );
        }
    }

    /// The tables above are written by hand; hold them to the settings themselves.
    #[test]
    fn every_setting_is_described_with_its_usual_value() {
        let mut a = Action {
            url: "x".into(),
            secret: "x".into(),
            secret_header: "x".into(),
            method: "x".into(),
            body: "x".into(),
            program: "x".into(),
            folder: "x".into(),
            args: vec!["x".into()],
            quiet: 1.0,
            time_limit: 1.0,
            corrections: false,
            kind: ActionKind::Api,
            ..Action::default()
        };
        a.headers.insert("x".into(), "x".into());
        a.only.set("x", 1.0);
        let J::Object(keys) = serde_json::to_value(&a).unwrap() else {
            panic!()
        };
        let described: Vec<&Row> = [ALL_ACTIONS, WEBHOOK, API, COMMAND]
            .concat()
            .leak()
            .iter()
            .collect();
        for k in keys.keys() {
            assert!(described.iter().any(|r| r.0 == k), "{k}");
        }
        let d = Action::default();
        let usual = |name: &str| described.iter().find(|r| r.0 == name).unwrap().2;
        assert_eq!(usual("confidence"), format!("`{}`", d.confidence));
        assert_eq!(usual("corrections"), format!("`{}`", d.corrections));
        assert_eq!(usual("quiet"), format!("`{}`", d.quiet));
        assert_eq!(usual("time_limit"), format!("`{}`", d.time_limit));
        assert_eq!(usual("secret_header"), format!("`\"{}\"`", d.secret_header));
        let J::Object(log) = serde_json::to_value(LogSettings::default()).unwrap() else {
            panic!()
        };
        assert_eq!(
            log.keys().collect::<Vec<_>>(),
            LOG.iter().map(|r| r.0).collect::<Vec<_>>()
        );
        let app = serde_json::to_value(crate::AppSettings::default()).unwrap();
        assert_eq!(app.as_object().unwrap().len(), APP.len());
        for (name, _, usual) in APP {
            assert_eq!(*usual, format!("`{}`", app[name]));
        }
    }

    #[test]
    #[cfg(windows)]
    fn the_example_works() {
        example_works(EXAMPLE);
    }
    #[test]
    #[cfg(not(windows))]
    fn the_example_works() {
        example_works(&EXAMPLE.replace("C:/", "/"));
    }
    fn example_works(text: &str) {
        let toml = text
            .split("```toml\n")
            .nth(1)
            .unwrap()
            .split("```")
            .next()
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.toml");
        std::fs::write(&file, toml).unwrap();
        let hub = crate::Hub::open(file, None, |_| {}).unwrap();
        assert_eq!(hub.problems(), []);
        assert_eq!(hub.settings().plugins["phrases"].actions.len(), 1);
    }
}
