//! Writing events out: for a person, or as JSON for a program.

use exauditu_speech::engine::join;
use exauditu_speech::live::{Event, Spoken, State, What};
use std::collections::HashMap;
use std::io::{Result, Stdout, Write};

pub struct Show<W: Write = Stdout> {
    out: W,
    json: bool,
    /// The phrase on the line being written, and how many of its words are on it.
    phrase: Option<(u64, usize)>,
    /// Whether the cursor is part way along a line.
    along: bool,
    /// References shown, by number, while they may still change.
    shown: HashMap<u64, String>,
}

impl Show {
    pub fn new(json: bool) -> Self {
        Show::to(std::io::stdout(), json)
    }
}

impl<W: Write> Show<W> {
    fn to(out: W, json: bool) -> Self {
        Show {
            out,
            json,
            phrase: None,
            along: false,
            shown: HashMap::new(),
        }
    }

    pub fn event(&mut self, event: &Event) -> Result<()> {
        // For a meter that moves, which neither of these is.
        if matches!(event.what, What::Level { .. }) {
            return Ok(());
        }
        if self.json {
            serde_json::to_writer(&mut self.out, event)?;
            self.out.write_all(b"\n")?;
            return self.out.flush();
        }
        match &event.what {
            What::Started { reason, source, .. } => {
                writeln!(self.out, "Engine: {reason}")?;
                writeln!(self.out, "Listening to {source}. To stop, press Ctrl+C.")?;
                writeln!(self.out)?;
            }
            What::Partial(s) => self.words(s, s.settled)?,
            What::Final(s) => {
                self.words(s, s.words.len())?;
                self.end_line()?;
                self.phrase = None;
            }
            What::Reference(r) => {
                let before = if r.state == State::Early {
                    self.shown.insert(r.id, r.reference.clone())
                } else {
                    self.shown.remove(&r.id)
                };
                let line = match (r.state, before) {
                    (State::Withdrawn, _) => format!("not {}", r.reference),
                    (_, Some(b)) if b == r.reference => return Ok(()),
                    _ => r.reference.clone(),
                };
                self.end_line()?;
                writeln!(self.out, "    >> {line}")?;
            }
            What::Notice(n) => {
                self.end_line()?;
                writeln!(self.out, "    ** {}", n.text)?;
            }
            What::Level { .. } => (),
            What::Stopped => {
                self.end_line()?;
                writeln!(self.out, "Stopped.")?;
            }
        }
        self.out.flush()
    }

    /// Write the words of a phrase that are settled and not yet written.
    fn words(&mut self, s: &Spoken, settled: usize) -> Result<()> {
        let written = match self.phrase {
            Some((id, n)) if id == s.phrase => n,
            _ => {
                self.end_line()?;
                0
            }
        };
        if settled <= written {
            return Ok(());
        }
        let text = join(&s.words[written..settled]);
        if !self.along {
            let at = s.words[written].start as u64;
            write!(
                self.out,
                "[{}:{:02}:{:02}] {text}",
                at / 3600,
                at / 60 % 60,
                at % 60
            )?;
        } else if text.starts_with(char::is_alphanumeric) || text.starts_with(['"', '\'', '(']) {
            write!(self.out, " {text}")?;
        } else {
            write!(self.out, "{text}")?;
        }
        self.along = true;
        self.phrase = Some((s.phrase, settled));
        Ok(())
    }

    fn end_line(&mut self) -> Result<()> {
        if std::mem::take(&mut self.along) {
            writeln!(self.out)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use exauditu_speech::live::{Notice, NoticeCode};
    use exauditu_speech::Word;

    fn spoken(phrase: u64, text: &str, settled: usize) -> Spoken {
        let words: Vec<Word> = text
            .split(' ')
            .enumerate()
            .map(|(i, w)| Word {
                text: w.into(),
                start: 3725.0 + i as f64,
                end: 3725.5 + i as f64,
            })
            .collect();
        Spoken {
            phrase,
            start: words[0].start,
            end: words.last().unwrap().end,
            text: text.into(),
            settled,
            words,
        }
    }

    fn written(events: Vec<What>, json: bool) -> String {
        let mut show = Show::to(Vec::new(), json);
        for what in events {
            show.event(&Event {
                elapsed: 1.0,
                heard: 1.0,
                what,
            })
            .unwrap();
        }
        String::from_utf8(show.out).unwrap()
    }

    #[test]
    fn words_are_written_once_as_they_settle() {
        let got = written(
            vec![
                What::Partial(spoken(0, "turn to", 1)),
                What::Partial(spoken(0, "turn to John", 2)),
                What::Final(spoken(0, "turn to John .", 4)),
                What::Final(spoken(1, "Amen.", 1)),
                What::Notice(Notice::new(NoticeCode::DeviceLost, "gone".into())),
                What::Stopped,
            ],
            false,
        );
        assert_eq!(
            got,
            "[1:02:05] turn to John.\n[1:02:05] Amen.\n    ** gone\nStopped.\n"
        );
    }

    #[test]
    fn one_line_of_json_for_each_event() {
        let got = written(
            vec![
                What::Level { peak: 0.5 },
                What::Partial(spoken(0, "a \"b\"", 1)),
                What::Stopped,
            ],
            true,
        );
        let lines: Vec<serde_json::Value> = got
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(
            (&lines[0]["type"], &lines[1]["type"]),
            (&"partial".into(), &"stopped".into())
        );
    }
}
