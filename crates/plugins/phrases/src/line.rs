//! A line to listen for: `please welcome {name:words}`.

use crate::words::{number, Words};
use exauditu_plugin::{FieldKind, Value};

/// The most words a detail takes when nothing marks its end, and when a word of the line does.
const MOST_LAST: usize = 8;
const MOST_BEFORE: usize = 12;

#[derive(Debug, Clone, PartialEq)]
enum Item {
    Word(String),
    Number(f64),
    /// `{number}` or `{hymn:number}`
    ANumber(String),
    /// `{name:words}`
    SomeWords(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line(Vec<Item>);

/// What was found at a place.
#[derive(Debug, PartialEq)]
pub enum Match {
    No,
    /// The next words will tell.
    Wait,
    /// The word after the match, and the details.
    Yes(usize, Vec<(String, Value)>),
}

/// Whether a detail may have this name.
pub fn check_name(name: &str) -> Result<(), String> {
    let good = name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if !good {
        return Err(format!(
            "\"{name}\" cannot name a detail: use small letters, digits and _, beginning with a letter"
        ));
    }
    if ["trigger", "heard", "confidence", "summary", "plugin"].contains(&name) {
        return Err(format!(
            "a detail cannot be called \"{name}\", which every detection has already"
        ));
    }
    Ok(())
}

impl Line {
    pub fn parse(text: &str) -> Result<Line, String> {
        let mut items = Vec::new();
        let mut rest = text;
        while !rest.is_empty() {
            let (plain, after) = rest
                .split_once('{')
                .map_or((rest, None), |(p, a)| (p, Some(a)));
            if plain.contains('}') {
                return Err(format!("\"{text}\" has a }} with no {{ before it"));
            }
            let mut words = Words::default();
            words.push(plain, 0.0, 0.0);
            let mut i = 0;
            while i < words.list.len() {
                i = match number(&words, i) {
                    Some(n) => {
                        items.push(Item::Number(n.value));
                        n.next
                    }
                    None => {
                        items.push(Item::Word(words.list[i].plain.clone()));
                        i + 1
                    }
                };
            }
            let Some(after) = after else { break };
            let Some((detail, after)) = after.split_once('}') else {
                return Err(format!("\"{text}\" has a {{ with no }} after it"));
            };
            let (name, what) = match detail.split_once(':') {
                Some((n, w)) => (n.trim(), w.trim()),
                None if detail.trim() == "number" => ("number", "number"),
                None => {
                    let name = detail.trim();
                    return Err(format!(
                        "say what {{{name}}} is: {{{name}:words}} or {{{name}:number}}"
                    ));
                }
            };
            check_name(name)?;
            let item = match what {
                "number" => Item::ANumber(name.into()),
                "words" => Item::SomeWords(name.into()),
                _ => {
                    return Err(format!(
                        "{{{name}:{what}}} must be {{{name}:words}} or {{{name}:number}}"
                    ))
                }
            };
            if matches!(item, Item::SomeWords(_))
                && matches!(items.last(), Some(Item::SomeWords(_)))
            {
                return Err(format!(
                    "in \"{text}\", put a word between the two details, to tell where one ends"
                ));
            }
            items.push(item);
            rest = after;
        }
        let line = Line(items);
        let details = line.details();
        for (i, (name, _)) in details.iter().enumerate() {
            if details[..i].iter().any(|d| d.0 == *name) {
                return Err(format!("\"{text}\" has two details called \"{name}\""));
            }
        }
        if details.len() == line.0.len() {
            return Err(format!("\"{text}\" needs at least one word to listen for"));
        }
        Ok(line)
    }

    /// The details the line gives.
    pub fn details(&self) -> Vec<(&str, FieldKind)> {
        self.0
            .iter()
            .filter_map(|i| match i {
                Item::ANumber(n) => Some((n.as_str(), FieldKind::Number)),
                Item::SomeWords(n) => Some((n.as_str(), FieldKind::Text)),
                _ => None,
            })
            .collect()
    }

    /// Whether the line is what was said from word `at`. `end`: the speaker has paused, so a
    /// detail at the end is complete.
    pub fn at(&self, words: &Words, at: usize, end: bool) -> Match {
        go(&self.0, words, at, end)
    }
}

fn go(items: &[Item], words: &Words, i: usize, end: bool) -> Match {
    let Some((item, rest)) = items.split_first() else {
        return Match::Yes(i, Vec::new());
    };
    let Some(word) = words.list.get(i) else {
        return Match::Wait;
    };
    let with = |name: &str, value: Value, next: usize| match go(rest, words, next, end) {
        Match::Yes(to, mut details) => {
            details.insert(0, (name.to_string(), value));
            Match::Yes(to, details)
        }
        other => other,
    };
    match item {
        Item::Word(w) if *w == word.plain => go(rest, words, i + 1, end),
        Item::Word(_) => Match::No,
        Item::Number(_) | Item::ANumber(_) => match number(words, i) {
            Some(n) if n.open && !end => Match::Wait,
            Some(n) => match item {
                Item::ANumber(name) => with(name, n.value.into(), n.next),
                Item::Number(v) if *v == n.value => go(rest, words, n.next, end),
                _ => Match::No,
            },
            None => Match::No,
        },
        Item::SomeWords(name) if rest.is_empty() => {
            let mut to = i + 1;
            while to < words.list.len() && to - i < MOST_LAST && !words.stop(to) {
                to += 1;
            }
            if to == words.list.len() && to - i < MOST_LAST && !words.stop(to) && !end {
                return Match::Wait;
            }
            Match::Yes(to, vec![(name.clone(), words.raw(i, to).into())])
        }
        Item::SomeWords(name) => {
            for to in i + 1..=i + MOST_BEFORE {
                if to > i + 1 && words.sentence(to - 1) {
                    return Match::No;
                }
                if to > words.list.len() {
                    return Match::Wait;
                }
                match with(name, words.raw(i, to).into(), to) {
                    Match::No => {}
                    found => return found,
                }
            }
            Match::No
        }
    }
}
