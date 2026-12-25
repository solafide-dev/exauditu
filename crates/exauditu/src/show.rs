//! Writing events out: for a person, or as JSON for a program.

use exauditu_core::{Does, Event as Noticed, Update, What as Thing};
use exauditu_speech::engine::join;
use exauditu_speech::live::{Event, Spoken, What};
use std::io::{Error, Result, Stdout, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

/// Standard output, for the listening and for the actions, which finish on threads of their
/// own. If it cannot be written to, listening is stopped.
pub struct Screen {
    show: Mutex<(Show, Option<Error>)>,
    stop: Arc<AtomicBool>,
}

impl Screen {
    pub fn new(json: bool, stop: Arc<AtomicBool>) -> Self {
        Screen {
            show: Mutex::new((Show::new(json), None)),
            stop,
        }
    }

    pub fn event(&self, event: &Event) {
        self.write(|s| s.event(event));
    }

    pub fn noticed(&self, event: &Noticed) {
        self.write(|s| s.noticed(event));
    }

    /// What went wrong, if anything did.
    pub fn result(&self) -> Result<()> {
        self.lock().1.take().map_or(Ok(()), Err)
    }

    fn lock(&self) -> MutexGuard<'_, (Show, Option<Error>)> {
        self.show.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn write(&self, write: impl FnOnce(&mut Show) -> Result<()>) {
        let (show, failed) = &mut *self.lock();
        if failed.is_none() {
            if let Err(e) = write(show) {
                *failed = Some(e);
                self.stop.store(true, Ordering::Relaxed);
            }
        }
    }
}

struct Show<W: Write = Stdout> {
    out: W,
    json: bool,
    /// The phrase on the line being written, and how many of its words are on it.
    phrase: Option<(u64, usize)>,
    /// Whether the cursor is part way along a line.
    along: bool,
}

impl Show {
    fn new(json: bool) -> Self {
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
        }
    }

    fn event(&mut self, event: &Event) -> Result<()> {
        // For a meter that moves, and for the plugins. Neither is for a reader.
        if matches!(
            event.what,
            What::Level { .. } | What::Settled(_) | What::Next(_) | What::ShortPause | What::Pause
        ) {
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
            What::Notice(n) => {
                self.end_line()?;
                writeln!(self.out, "    ** {}", n.text)?;
            }
            What::Level { .. }
            | What::Settled(_)
            | What::Next(_)
            | What::ShortPause
            | What::Pause => (),
            What::Stopped => {
                self.end_line()?;
                writeln!(self.out, "Stopped.")?;
            }
        }
        self.out.flush()
    }

    /// What a plugin noticed, or what became of an action.
    fn noticed(&mut self, event: &Noticed) -> Result<()> {
        if self.json {
            writeln!(self.out, "{}", event.to_json())?;
            return self.out.flush();
        }
        match &event.what {
            Thing::Detection(d) => {
                self.end_line()?;
                write!(self.out, "    >> #{} {}", d.id, d.summary)?;
                for a in &d.alternatives {
                    write!(self.out, ", or {}", a.summary)?;
                }
                match d.update {
                    Update::Withdrawn => writeln!(self.out, ": nothing after all")?,
                    _ if d.settled => writeln!(self.out, " ({:.2})", d.confidence)?,
                    _ => writeln!(self.out, " ({:.2}, may change)", d.confidence)?,
                }
                // Until it is settled, an action may still fire.
                let not = |a: &&exauditu_core::Decision| {
                    a.does == Does::Nothing && d.settled && d.update != Update::Withdrawn
                };
                for a in d.actions.iter().filter(not) {
                    let why = a.why.as_deref().unwrap_or_default();
                    writeln!(self.out, "       {}: not fired, {why}", a.action)?;
                }
            }
            // Said once, when it is settled.
            Thing::Waiting(w) if !w.settled => (),
            Thing::Waiting(w) => {
                self.end_line()?;
                let actions = w.actions.join(", ");
                writeln!(
                    self.out,
                    "       {actions}: not fired, because it waits for a click and there is no window"
                )?;
            }
            Thing::Action(r) => {
                self.end_line()?;
                let how = match (r.ok, r.update) {
                    (false, _) => "FAILED",
                    (true, Update::Correction) => "corrected",
                    (true, _) => "fired",
                };
                writeln!(
                    self.out,
                    "       {}: {how} for #{} {}, {}",
                    r.action,
                    r.detection.unwrap_or_default(),
                    r.summary,
                    r.result
                )?;
            }
            Thing::Problem(p) => {
                self.end_line()?;
                let about: Vec<&str> = [p.plugin.as_str(), p.action.as_deref().unwrap_or_default()]
                    .into_iter()
                    .filter(|a| !a.is_empty())
                    .collect();
                let about = about.join(", ");
                let colon = if about.is_empty() { "" } else { ": " };
                writeln!(self.out, "    ** Problem: {about}{colon}{}", p.text)?;
            }
            // Here nobody can click, which was said when it began to wait.
            Thing::WaitingEnded(_) => (),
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

    /// A sermon through the hub, as it is shown.
    fn heard(json: bool) -> String {
        let settings = r#"{"plugins": {"bible": {"actions": [
            {"name": "Ask first", "type": "command", "program": "/bin/true", "fire": "ask"},
            {"name": "Never", "type": "command", "program": "/bin/true", "only": {"book": "Jude"}},
            {"name": "Broken", "type": "webhook", "url": "http://127.0.0.1:1/", "fire": "auto"}
        ]}}}"#
            .replace(
                "/bin/true",
                if cfg!(windows) {
                    "C:/true.exe"
                } else {
                    "/bin/true"
                },
            );
        let show = Arc::new(Mutex::new(Show::to(Vec::new(), json)));
        let to = show.clone();
        let hub = exauditu_core::Hub::new(serde_json::from_str(&settings).unwrap(), move |e| {
            to.lock().unwrap().noticed(e).unwrap()
        });
        hub.on_text(&exauditu_core::Piece {
            text: "Turn to Mark 11:11.".into(),
            start: 1.0,
            end: 2.0,
        });
        hub.end_session();
        hub.lapse_all();
        assert!(hub.wait_idle(std::time::Duration::from_secs(10)));
        let out = std::mem::take(&mut show.lock().unwrap().out);
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn what_was_noticed_and_done() {
        let got = heard(false);
        let mut lines = got.lines();
        assert_eq!(lines.next(), Some("    >> #1 Mark 11:11 (1.00)"));
        assert_eq!(
            lines.next(),
            Some("       Never: not fired, only when book is Jude")
        );
        assert!(got.contains("       Ask first: not fired, because it waits for a click"));
        assert!(got.contains("       Broken: FAILED for #1 Mark 11:11, "));
        assert_eq!(got.lines().count(), 4);

        let types: Vec<String> = heard(true)
            .lines()
            .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap()["type"].to_string())
            .collect();
        assert_eq!(types[..2], ["\"detection\"", "\"waiting\""]);
        assert!(
            types.contains(&"\"waiting_ended\"".into()) && types.contains(&"\"action\"".into())
        );
        assert_eq!(types.len(), 4);
    }

    #[test]
    fn a_detection_that_grows_surer_is_shown_as_it_does() {
        let show = Arc::new(Mutex::new(Show::to(Vec::new(), false)));
        let to = show.clone();
        let hub = exauditu_core::Hub::new(Default::default(), move |e| {
            to.lock().unwrap().noticed(e).unwrap()
        });
        for (i, w) in ["John", "three", "sixteen"].iter().enumerate() {
            let word = exauditu_core::Piece {
                text: w.to_string(),
                start: i as f64,
                end: i as f64 + 0.5,
            };
            hub.on_next(Some(&word));
            hub.on_text(&word);
        }
        hub.flush();
        let out = String::from_utf8(show.lock().unwrap().out.clone()).unwrap();
        assert_eq!(
            out,
            "    >> #1 John 3 (0.43, may change)\n    >> #1 John 3:16 (0.89, may change)\n    >> #1 John 3:16 (0.97)\n"
        );
    }

    #[test]
    fn one_line_of_json_for_each_event() {
        let got = written(
            vec![
                What::Level { peak: 0.5 },
                What::Pause,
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
