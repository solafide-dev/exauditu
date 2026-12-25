//! How often an early reading stands: "John three" may turn out to be John 3:16.

use anyhow::{Context, Result};
use exauditu_scripture::{BibleText, Detector, Reference, Session, TimedSegment};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// The lines of `exauditu listen --json` that matter here.
#[derive(Deserialize)]
struct Line {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    heard: f64,
    #[serde(default)]
    phrase: u64,
    #[serde(default)]
    settled: usize,
    #[serde(default)]
    words: Vec<Word>,
}

#[derive(Deserialize)]
struct Word {
    text: String,
    start: f64,
    end: f64,
}

/// As in `exauditu-speech`: the pauses that settle what was said.
const SHORT_PAUSE: f64 = 2.0;
const PAUSE: f64 = 2.5;

/// A reading that has not been settled yet.
struct Early {
    start: usize,
    end: usize,
    reference: String,
    what: String,
}

#[derive(Default)]
struct Count {
    stood: usize,
    grew: usize,
    changed: usize,
    gone: usize,
}

#[derive(Default)]
struct Tally {
    open: Vec<Early>,
    counts: BTreeMap<String, Count>,
    settled: usize,
}

impl Tally {
    fn settle(&mut self, session: &Session, found: &[Reference]) {
        self.settled += found.len();
        let to = session.settled_to();
        let open = std::mem::take(&mut self.open);
        for e in open {
            let end = found.iter().find(|r| r.start < e.end && e.start < r.end);
            let count = match end {
                None if e.start >= to => {
                    self.open.push(e);
                    continue;
                }
                None => &mut self.count(&e).gone,
                Some(r) if r.reference == e.reference => &mut self.count(&e).stood,
                Some(r) if r.reference.starts_with(&e.reference) => &mut self.count(&e).grew,
                Some(_) => &mut self.count(&e).changed,
            };
            *count += 1;
        }
    }

    fn count(&mut self, e: &Early) -> &mut Count {
        self.counts.entry(e.what.clone()).or_default()
    }

    /// Note each reading once for each kind it goes through.
    fn look(&mut self, found: Vec<Reference>) {
        for r in found {
            let known =
                |e: &Early| e.start == r.start && e.reference == r.reference && e.what == r.note;
            if !self.open.iter().any(known) {
                self.open.push(Early {
                    start: r.start,
                    end: r.end,
                    reference: r.reference,
                    what: r.note,
                });
            }
        }
    }

    /// Take the words in the steps in which they came, as the program does.
    fn file(&mut self, text: &str) -> Result<()> {
        let mut session = Detector::default().with_bible(BibleText::bsb()).session();
        let (mut phrase, mut given) = (0, 0);
        let mut last: Option<f64> = None;
        let mut short_told = false;
        let mut open: Option<String> = None;
        for line in text.lines() {
            let line: Line = serde_json::from_str(line)?;
            if line.kind != "partial" && line.kind != "final" {
                continue;
            }
            // Only lines with words are in the file. The pauses came between them; the
            // sound of one step is taken off, for the pause was not known until later.
            if let (Some(end), None) = (last, &open) {
                let quiet = line.heard - 0.1 - end;
                if quiet >= SHORT_PAUSE && !std::mem::replace(&mut short_told, true) {
                    let found = session.flush_verse();
                    self.settle(&session, &found);
                }
                if quiet >= PAUSE {
                    let found = session.flush();
                    self.settle(&session, &found);
                    last = None;
                }
            }
            if line.phrase != phrase {
                (phrase, given) = (line.phrase, 0);
            }
            let settled = if line.kind == "final" {
                line.words.len()
            } else {
                line.settled
            };
            let mut changed = false;
            let new = line.words.get(given..settled).unwrap_or_default();
            if let (Some(first), Some(end)) = (new.first(), new.last()) {
                let mut text = String::new();
                for w in new {
                    if !text.is_empty() && w.text.contains(char::is_alphanumeric) {
                        text.push(' ');
                    }
                    text.push_str(&w.text);
                }
                let start = first.start;
                last = Some(end.end);
                short_told = false;
                given = settled;
                let found = session.push(&TimedSegment { start, text });
                self.settle(&session, &found);
                changed = true;
            }
            let begun = line.words.get(settled);
            let word = begun.map(|w| w.text.clone());
            if word != open {
                if let Some(w) = &word {
                    let found = session.next_begins(w);
                    self.settle(&session, &found);
                }
                open = word;
                changed = true;
            }
            // Once for each step, with the next word if it has begun.
            if changed {
                let growing = begun.map(|w| TimedSegment {
                    start: w.start,
                    text: w.text.clone(),
                });
                self.look(session.preview(growing.as_ref()));
            }
        }
        let found = session.flush();
        self.settle(&session, &found);
        Ok(())
    }
}

pub fn run(files: &[PathBuf]) -> Result<()> {
    let mut tally = Tally::default();
    for f in files {
        let text =
            std::fs::read_to_string(f).with_context(|| format!("reading {}", f.display()))?;
        tally
            .file(&text)
            .with_context(|| format!("in {}", f.display()))?;
    }
    println!(
        "{} passages settled. Of the readings before that:\n",
        tally.settled
    );
    println!("| Heard so far | Readings | Stood | Grew | Changed | Came to nothing | Chance |");
    println!("| --- | --- | --- | --- | --- | --- | --- |");
    for (what, c) in &tally.counts {
        let all = c.stood + c.grew + c.changed + c.gone;
        println!(
            "| {what} | {all} | {} | {} | {} | {} | {:.2} |",
            c.stood,
            c.grew,
            c.changed,
            c.gone,
            (c.stood + 1) as f64 / (all + 2) as f64
        );
    }
    Ok(())
}
