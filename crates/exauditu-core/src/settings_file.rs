//! Changing the settings file while everything else in it, comments too, stays as it is.

use crate::{Action, LogSettings};
use exauditu_plugin::Settings;
use serde_json::{Map, Value as Json};
use std::path::Path;
use std::sync::Mutex;
use toml_edit::{Array, ArrayOfTables, DocumentMut, InlineTable, Item, Table, TableLike, Value};

/// One change at a time, whoever makes it.
static CHANGING: Mutex<()> = Mutex::new(());

/// The settings file as it is first written, by whichever part writes first.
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

[app]
# For the window: start listening as soon as ExAuditu opens.
listen_on_open = false

[log]
# How many days to keep the log of each session. 0 keeps them always.
keep_days = 90

# Also save what was said, as a text file for each session, and where.
save_transcript = false
# transcript_folder = "C:/church/transcripts"

# What the plugins listen for, and what is done about it, goes below. It is easiest to set
# up in the window. How to write it here: https://github.com/solafide-dev/exauditu,
# in docs/settings-file.md.
"#;

/// Write the settings file with its explanations, unless there is one.
pub fn create(path: &Path) -> Result<(), String> {
    edit(path, |_| Ok(()))
}

/// Change the settings file. It is read afresh, changed and written in one go, so that two
/// parts of ExAuditu cannot undo one another's changes. If there is none yet, it begins as
/// [`TEMPLATE`].
pub fn edit(
    path: &Path,
    change: impl FnOnce(&mut DocumentMut) -> Result<(), String>,
) -> Result<(), String> {
    let _one = CHANGING.lock().unwrap_or_else(|e| e.into_inner());
    let new = !path.exists();
    let before = if new { TEMPLATE.into() } else { read(path)? };
    let after = edit_text(&before, change)?;
    if new || after != before {
        write(path, &after).map_err(|e| format!("could not write {}: {e}", path.display()))?;
    }
    Ok(())
}

/// The text of the file; empty when there is none.
pub(crate) fn read(path: &Path) -> Result<String, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(format!("could not read {}: {e}", path.display())),
    }
}

/// Write beside the file, then put that in its place, so that it is never half written.
fn write(path: &Path, text: &str) -> std::io::Result<()> {
    let path = &path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let part = path.with_extension("toml.part");
    std::fs::write(&part, text)?;
    match std::fs::metadata(path) {
        Ok(m) => std::fs::set_permissions(&part, m.permissions())?,
        // It may come to hold the secret of a webhook.
        #[cfg(unix)]
        Err(_) => {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&part, std::fs::Permissions::from_mode(0o600))?;
        }
        #[cfg(not(unix))]
        Err(_) => {}
    }
    std::fs::rename(&part, path)
}

pub(crate) fn parse(text: &str) -> Result<DocumentMut, String> {
    text.parse::<DocumentMut>()
        .map_err(|e| format!("the settings file has a mistake: {e}"))
}

/// A line put at the end while changing. Comments at the end of a file belong to the
/// section above them; without this a new section would come between.
const END: &str = "[exauditu_end_of_file]\n";

pub(crate) fn edit_text(
    text: &str,
    change: impl FnOnce(&mut DocumentMut) -> Result<(), String>,
) -> Result<String, String> {
    parse(text)?;
    let line = if text.is_empty() || text.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    let mut doc = parse(&format!("{text}{line}{END}"))?;
    change(&mut doc)?;
    let after = doc.to_string().replacen(END, "", 1);
    let after = if text.is_empty() {
        after.trim_start().to_string()
    } else {
        after
    };
    parse(&after)?;
    Ok(after)
}

/// Turn a plugin on or off.
pub(crate) fn set_enabled(doc: &mut DocumentMut, plugin: &str, on: bool) -> Result<(), String> {
    set(
        section(doc, &["plugins", plugin])?,
        "enabled",
        &Json::Bool(on),
    );
    Ok(())
}

/// Write a plugin's own settings. One that is not in `settings` is removed.
pub(crate) fn set_plugin(
    doc: &mut DocumentMut,
    plugin: &str,
    settings: &Settings,
) -> Result<(), String> {
    let table = section(doc, &["plugins", plugin])?;
    update(table, &settings.0, &["enabled", "actions"]);
    Ok(())
}

pub(crate) fn set_log(doc: &mut DocumentMut, log: &LogSettings) -> Result<(), String> {
    update(section(doc, &["log"])?, &object(log), &[]);
    Ok(())
}

pub(crate) fn set_app(doc: &mut DocumentMut, app: &crate::AppSettings) -> Result<(), String> {
    update(section(doc, &["app"])?, &object(app), &[]);
    Ok(())
}

/// Set keys of a section such as `[audio]`. One that is null is taken out.
pub fn set_keys(doc: &mut DocumentMut, name: &str, keys: &Map<String, Json>) -> Result<(), String> {
    let table = section(doc, &[name])?;
    for (key, value) in keys {
        if value.is_null() {
            table.remove(key);
        } else {
            set(table, key, value);
        }
    }
    Ok(())
}

/// Write an action over the one called `replaces`, or as a new one.
pub(crate) fn set_action(
    doc: &mut DocumentMut,
    plugin: &str,
    replaces: Option<&str>,
    action: &Action,
) -> Result<(), String> {
    let list = actions(doc, plugin)?;
    let new = object(action);
    match replaces {
        Some(old) => {
            let table = list
                .iter_mut()
                .find(|t| named(t, old))
                .ok_or_else(|| format!("there is no action called \"{old}\""))?;
            update(table, &new, &[]);
        }
        None => list.push(new_table(&new)),
    }
    Ok(())
}

pub(crate) fn remove_action(doc: &mut DocumentMut, plugin: &str, name: &str) -> Result<(), String> {
    let list = actions(doc, plugin)?;
    let i = list
        .iter()
        .position(|t| named(t, name))
        .ok_or_else(|| format!("there is no action called \"{name}\""))?;
    list.remove(i);
    Ok(())
}

fn named(table: &Table, name: &str) -> bool {
    table.get("name").and_then(Item::as_str) == Some(name)
}

fn object(v: &impl serde::Serialize) -> Map<String, Json> {
    match serde_json::to_value(v) {
        Ok(Json::Object(o)) => o,
        _ => Map::new(),
    }
}

/// The section `[a.b]`, made if there is none.
fn section<'a>(doc: &'a mut DocumentMut, path: &[&str]) -> Result<&'a mut dyn TableLike, String> {
    let mut table: &mut dyn TableLike = doc.as_table_mut();
    for (i, key) in path.iter().enumerate() {
        let last = i + 1 == path.len();
        if !table.contains_key(key) {
            let mut t = Table::new();
            t.set_implicit(!last);
            t.decor_mut().set_prefix("\n");
            table.insert(key, Item::Table(t));
        }
        table = table
            .get_mut(key)
            .and_then(Item::as_table_like_mut)
            .ok_or_else(|| format!("in the settings file, \"{key}\" must be a section"))?;
    }
    Ok(table)
}

fn actions<'a>(doc: &'a mut DocumentMut, plugin: &str) -> Result<&'a mut ArrayOfTables, String> {
    let table = section(doc, &["plugins", plugin])?;
    if !table.contains_key("actions") {
        table.insert("actions", Item::ArrayOfTables(ArrayOfTables::new()));
    }
    let item = table.get_mut("actions").expect("just made");
    if item.is_value() {
        *item = tables(std::mem::take(item));
    }
    item.as_array_of_tables_mut().ok_or_else(|| {
        format!("in the settings file, write actions as [[plugins.{plugin}.actions]]")
    })
}

/// `actions = [{...}]` as `[[actions]]`.
fn tables(item: Item) -> Item {
    match item.into_array_of_tables() {
        Ok(mut t) => {
            t.iter_mut().for_each(|t| t.decor_mut().set_prefix("\n"));
            Item::ArrayOfTables(t)
        }
        Err(item) => item,
    }
}

fn new_table(values: &Map<String, Json>) -> Table {
    let mut t = Table::new();
    t.decor_mut().set_prefix("\n");
    update(&mut t, values, &[]);
    t
}

/// Make a table hold these values, touching only what differs. `keep` is not looked at.
fn update(table: &mut dyn TableLike, values: &Map<String, Json>, keep: &[&str]) {
    let gone: Vec<String> = table
        .iter()
        .map(|(k, _)| k.to_string())
        .filter(|k| !values.contains_key(k) && !keep.contains(&k.as_str()))
        .collect();
    for k in gone {
        table.remove(&k);
    }
    for (k, v) in values {
        set(table, k, v);
    }
}

fn set(table: &mut dyn TableLike, key: &str, value: &Json) {
    let list = match value {
        Json::Array(a) if !a.is_empty() && a.iter().all(Json::is_object) => Some(a),
        _ => None,
    };
    let Some(old) = table.get_mut(key) else {
        let item = match list {
            Some(a) => {
                let mut t = ArrayOfTables::new();
                for v in a {
                    t.push(new_table(v.as_object().expect("all are objects")));
                }
                Item::ArrayOfTables(t)
            }
            None => Item::Value(to_toml(value)),
        };
        table.insert(key, item);
        return;
    };
    if same(&to_json(old), value) {
        return;
    }
    if let Some(a) = list {
        // Each keeps its comments, found by its name.
        if old.is_value() {
            *old = tables(std::mem::take(old));
        }
        let before: Vec<Table> = match old.as_array_of_tables() {
            Some(t) => t.iter().cloned().collect(),
            None => Vec::new(),
        };
        let mut after = ArrayOfTables::new();
        for v in a {
            let v = v.as_object().expect("all are objects");
            let name = v.get("name").and_then(Json::as_str);
            let mut t = match before.iter().find(|t| name.is_some_and(|n| named(t, n))) {
                Some(t) => t.clone(),
                None => new_table(&Map::new()),
            };
            update(&mut t, v, &[]);
            // Written where it now stands, not where it stood.
            t.set_position(None);
            after.push(t);
        }
        *old = Item::ArrayOfTables(after);
        return;
    }
    if let (Some(t), Json::Object(o)) = (old.as_table_like_mut(), value) {
        update(t, o, &[]);
        return;
    }
    let mut new = to_toml(value);
    if let Some(v) = old.as_value() {
        *new.decor_mut() = v.decor().clone();
    }
    *old = Item::Value(new);
}

/// 1 and 1.0 are the same.
fn same(a: &Json, b: &Json) -> bool {
    match (a, b) {
        (Json::Number(a), Json::Number(b)) => a.as_f64() == b.as_f64(),
        (Json::Array(a), Json::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b))
        }
        (Json::Object(a), Json::Object(b)) => {
            a.len() == b.len() && a.iter().all(|(k, v)| b.get(k).is_some_and(|w| same(v, w)))
        }
        _ => a == b,
    }
}

fn to_toml(v: &Json) -> Value {
    match v {
        Json::Null => "".into(),
        Json::Bool(b) => (*b).into(),
        Json::Number(n) => match n.as_i64() {
            Some(i) => i.into(),
            None => match n.as_f64().unwrap_or(0.0) {
                f if f.fract() == 0.0 && f.abs() < 9e15 => (f as i64).into(),
                f => f.into(),
            },
        },
        Json::String(s) => s.as_str().into(),
        Json::Array(a) => Value::Array(a.iter().map(to_toml).collect::<Array>()),
        Json::Object(o) => {
            let mut t = InlineTable::new();
            for (k, v) in o {
                t.insert(k, to_toml(v));
            }
            Value::InlineTable(t)
        }
    }
}

pub(crate) fn to_json(item: &Item) -> Json {
    match item {
        Item::None => Json::Null,
        Item::Value(v) => value_to_json(v),
        Item::Table(t) => table_to_json(t),
        Item::ArrayOfTables(a) => Json::Array(a.iter().map(|t| table_to_json(t)).collect()),
    }
}

fn table_to_json(t: &dyn TableLike) -> Json {
    Json::Object(t.iter().map(|(k, v)| (k.to_string(), to_json(v))).collect())
}

fn value_to_json(v: &Value) -> Json {
    match v {
        Value::String(s) => s.value().as_str().into(),
        Value::Integer(i) => (*i.value()).into(),
        Value::Float(f) => (*f.value()).into(),
        Value::Boolean(b) => (*b.value()).into(),
        Value::Datetime(d) => d.value().to_string().into(),
        Value::Array(a) => Json::Array(a.iter().map(value_to_json).collect()),
        Value::InlineTable(t) => table_to_json(t),
    }
}
