//! The parts of the settings file that are the window's to write: `[audio]`, `[speech]` and
//! `[app]`. All else in the file, comments too, stays as it is.
//!
//! AT WIRING: write with `exauditu_core::settings_file::edit`, so that this and the core
//! cannot undo one another.

use anyhow::{Context, Result};
use exauditu_speech::settings as places;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::Mutex;
use toml_edit::{DocumentMut, Item, Table, Value};

/// One section, as read.
pub struct Section(Table);

impl Section {
    pub fn load(name: &str) -> Result<Self> {
        Self::of(&read(&places::path()?)?, name)
    }

    fn of(doc: &DocumentMut, name: &str) -> Result<Self> {
        match doc.get(name) {
            None => Ok(Section(Table::new())),
            Some(item) => item
                .clone()
                .into_table()
                .map(Section)
                .map_err(|_| anyhow::anyhow!("[{name}] in the settings file is not a section")),
        }
    }

    /// Text; nothing if it is empty.
    pub fn text(&self, key: &str) -> Option<String> {
        self.0
            .get(key)?
            .as_str()
            .filter(|s| !s.is_empty())
            .map(Into::into)
    }
    pub fn number(&self, key: &str) -> Option<i64> {
        self.0.get(key)?.as_integer()
    }
    pub fn is_on(&self, key: &str) -> bool {
        self.0.get(key).and_then(Item::as_bool).unwrap_or(false)
    }
}

/// Set keys of a section. None takes the key out.
pub fn save(section: &str, keys: &[(&str, Option<Value>)]) -> Result<()> {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let path = places::path()?;
    let mut doc = read(&path)?;
    change(&mut doc, section, keys)?;
    let failed = || format!("could not write {}", path.display());
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).with_context(failed)?;
    }
    // Whole or not at all, if the computer goes off meanwhile.
    let part = path.with_extension("toml.part");
    fs::write(&part, doc.to_string()).with_context(failed)?;
    fs::rename(&part, &path).with_context(failed)
}

fn read(path: &Path) -> Result<DocumentMut> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e).with_context(|| format!("could not read {}", path.display())),
    };
    text.parse()
        .with_context(|| format!("the settings file {} has a mistake", path.display()))
}

fn change(doc: &mut DocumentMut, section: &str, keys: &[(&str, Option<Value>)]) -> Result<()> {
    let table = doc
        .entry(section)
        .or_insert_with(|| Item::Table(Table::new()))
        .as_table_like_mut()
        .with_context(|| format!("[{section}] in the settings file is not a section"))?;
    for (key, value) in keys {
        match value {
            None => {
                table.remove(key);
            }
            Some(new) => match table.get_mut(key).and_then(Item::as_value_mut) {
                // Keep a comment written after it.
                Some(old) => {
                    let decor = old.decor().clone();
                    *old = new.clone();
                    *old.decor_mut() = decor;
                }
                None => {
                    table.insert(key, Item::Value(new.clone()));
                }
            },
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_keys_given_are_changed() {
        let mut doc: DocumentMut = "# Mine\n[plugins.bible]\nenabled = true\n\n[audio]\nsource = \"input\" # the desk\ninput = \"Line In\"\n"
            .parse()
            .unwrap();
        change(
            &mut doc,
            "audio",
            &[("source", Some("file".into())), ("input", None)],
        )
        .unwrap();
        change(&mut doc, "app", &[("listen_on_open", Some(true.into()))]).unwrap();
        assert_eq!(
            doc.to_string(),
            "# Mine\n[plugins.bible]\nenabled = true\n\n[audio]\nsource = \"file\" # the desk\n\n[app]\nlisten_on_open = true\n"
        );
        let audio = Section::of(&doc, "audio").unwrap();
        assert_eq!(audio.text("source").as_deref(), Some("file"));
        assert_eq!(audio.text("input"), None);
        assert!(Section::of(&doc, "app").unwrap().is_on("listen_on_open"));
    }

    #[test]
    fn a_missing_section_is_empty() {
        let s = Section::of(&DocumentMut::new(), "audio").unwrap();
        assert_eq!(s.number("channel"), None);
        assert!(Section::of(&"audio = 1".parse().unwrap(), "audio").is_err());
    }
}
