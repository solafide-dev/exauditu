//! Whether an action can work, before it is needed.

use crate::template::{fill, names, Place};
use crate::{Action, ActionKind, Fire};
use exauditu_plugin::{FieldInfo, PluginInfo, Value};

/// Details every detection has, whatever the plugin.
pub(crate) fn common_fields() -> Vec<FieldInfo> {
    vec![
        FieldInfo::new("plugin", "The name of the plugin", "bible"),
        FieldInfo::new(
            "summary",
            "The detection in a few words, as the log shows it",
            "John 3:16-18",
        ),
        FieldInfo::new(
            "heard",
            "The words that were spoken",
            "John three, sixteen to eighteen",
        ),
        FieldInfo::new("confidence", "How sure the plugin is, from 0 to 1", 0.97),
        FieldInfo::new(
            "settled",
            "`true` when this will not change any more, `false` while more words may still change it",
            true,
        ),
        FieldInfo::new(
            "update",
            "`new` the first time the action fires for something, `correction` when it fires again because that was something else",
            "new",
        ),
        FieldInfo::new(
            "revision",
            "Which report of the detection this is, counted from 1. A later one is newer.",
            1u32,
        ),
    ]
}

/// A plugin's description with the fields every detection has.
pub(crate) fn with_common(mut info: PluginInfo) -> PluginInfo {
    for f in common_fields() {
        if !info.fields.iter().any(|g| g.name == f.name) {
            let example = match f.name.as_str() {
                "plugin" => info.name.clone().into(),
                "summary" => info.example.summary.clone().into(),
                "heard" => info.example.heard.clone().into(),
                "confidence" => Value::from(info.example.confidence),
                _ => f.example.clone(),
            };
            info.fields.push(FieldInfo { example, ..f });
        }
    }
    info
}

/// What kind of text a request's body is, from its Content-Type or its look.
pub(crate) fn body_place(a: &Action) -> (Place, Option<&'static str>) {
    let given = a
        .headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("content-type"))
        .map(|(_, v)| v.to_ascii_lowercase());
    match given {
        Some(t) if t.contains("json") => (Place::Json, None),
        Some(t) if t.contains("urlencoded") => (Place::Address, None),
        Some(t) if t.contains("xml") || t.contains("html") => (Place::Xml, None),
        Some(_) => (Place::Plain, None),
        None if a.body.trim_start().starts_with(['{', '[']) => {
            (Place::Json, Some("application/json"))
        }
        None => (Place::Plain, Some("text/plain; charset=utf-8")),
    }
}

/// The part of an address before its path.
fn host(url: &str) -> Option<&str> {
    let rest = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    Some(&rest[..end])
}

const METHODS: [&str; 6] = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD"];

/// The program's own name: "C:\Windows\CMD.EXE" is "cmd".
fn program_name(program: &str) -> (String, String) {
    let file = program.rsplit(['/', '\\']).next().unwrap_or("");
    let file = file.trim_end_matches([' ', '.']).to_ascii_lowercase();
    match file.rsplit_once('.') {
        Some((stem, ext)) => (stem.into(), ext.into()),
        None => (file, String::new()),
    }
}

/// An argument that a shell would read as commands, with a detail in the arguments, would
/// let what is spoken become a command. That is refused.
fn check_shell(a: &Action) -> Result<(), String> {
    if a.args.iter().all(|x| names(x).is_empty()) {
        return Ok(());
    }
    let (stem, ext) = program_name(&a.program);
    let before = |x: &str| x.to_ascii_lowercase();
    let unsafe_shell = match stem.as_str() {
        _ if ext == "bat" || ext == "cmd" => true,
        "cmd" | "command" => true,
        "sh" | "bash" | "zsh" | "dash" | "ksh" | "fish" | "busybox" => a.args.iter().any(|x| {
            x.starts_with('-') && !x.starts_with("--") && x.contains('c') || x == "--command"
        }),
        // Everything after -File is passed on as it is.
        "powershell" | "pwsh" => {
            let file = a
                .args
                .iter()
                .position(|x| ["-file", "-f"].contains(&before(x).as_str()));
            let first = a.args.iter().position(|x| !names(x).is_empty());
            file.is_none() || first < file.map(|f| f + 2)
        }
        _ => false,
    };
    if unsafe_shell {
        return Err(format!(
            "{} would read what was spoken as commands, so details cannot go in its arguments. Use a program or a script file that is given them as arguments, or read the detection from standard input",
            a.program
        ));
    }
    Ok(())
}

/// Whether the action can run, for a plugin that offers `info`. The mistake is for a person.
pub(crate) fn check(a: &Action, info: &PluginInfo) -> Result<(), String> {
    if a.name.trim().is_empty() {
        return Err("give the action a name".into());
    }
    let known = |name: &str| {
        if info.fields.iter().any(|f| f.name == name) {
            return Ok(());
        }
        let all: Vec<&str> = info.fields.iter().map(|f| f.name.as_str()).collect();
        Err(format!(
            "the {} plugin has no detail called \"{name}\". It has: {}",
            info.title,
            all.join(", ")
        ))
    };
    let example = |name: &str| {
        info.fields
            .iter()
            .find(|f| f.name == name)
            .map(|f| f.example.clone())
    };
    if a.fire == Fire::Above && !(0.0..=1.0).contains(&a.confidence) {
        return Err("the confidence must be from 0 to 1".into());
    }
    if !(0.0..=86400.0).contains(&a.quiet) {
        return Err("the quiet time must be from 0 to 86400 seconds".into());
    }
    if !(0.1..=3600.0).contains(&a.time_limit) {
        return Err("the time limit must be from 0.1 to 3600 seconds".into());
    }
    for (name, _) in a.only.iter() {
        known(name)?;
    }
    if a.kind == ActionKind::Command {
        if a.program.trim().is_empty() {
            return Err("choose the program to run".into());
        }
        if !names(&a.program).is_empty() || !names(&a.folder).is_empty() {
            return Err(
                "the program and its folder must be fixed; details can go in the arguments".into(),
            );
        }
        let path = std::path::Path::new(&a.program);
        if a.program.contains(['/', '\\']) && !path.is_absolute() {
            return Err("give the whole path of the program, from the drive or from /".into());
        }
        a.args.iter().flat_map(|x| names(x)).try_for_each(known)?;
        return check_shell(a);
    }

    let host = host(&a.url).filter(|h| !h.is_empty()).ok_or(
        "the address must begin with http:// or https://, then the computer's name or number",
    )?;
    if host.contains("{{") {
        return Err("the first part of the address, up to its first /, must be fixed; details can go after it".into());
    }
    names(&a.url).into_iter().try_for_each(known)?;
    fill(&a.url, Place::Address, example)
        .parse::<ureq::http::Uri>()
        .map_err(|e| format!("the address is not right: {e}. A space is written %20"))?;
    if a.kind == ActionKind::Webhook {
        if !a.secret.is_empty() {
            header(&a.secret_header, &a.secret)?;
        }
        return Ok(());
    }
    if !METHODS.contains(&a.method.as_str()) {
        return Err(format!("the method must be one of {}", METHODS.join(", ")));
    }
    for (name, value) in &a.headers {
        names(value).into_iter().try_for_each(known)?;
        header(name, &fill(value, Place::Line, example))?;
    }
    if !a.body.is_empty() {
        if a.method == "GET" || a.method == "HEAD" {
            return Err(format!(
                "a {} request has no body; use POST, or leave the body empty",
                a.method
            ));
        }
        names(&a.body).into_iter().try_for_each(known)?;
        if body_place(a).0 == Place::Json {
            serde_json::from_str::<serde_json::Value>(&fill(&a.body, Place::Json, example))
                .map_err(|e| format!("the body is not right JSON: {e}"))?;
        }
    }
    Ok(())
}

fn header(name: &str, value: &str) -> Result<(), String> {
    ureq::http::HeaderName::from_bytes(name.as_bytes())
        .map_err(|_| format!("\"{name}\" cannot be the name of a header"))?;
    ureq::http::HeaderValue::from_bytes(value.as_bytes())
        .map_err(|_| format!("the value of the header {name} must be one line"))?;
    Ok(())
}
