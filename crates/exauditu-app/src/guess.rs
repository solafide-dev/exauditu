//! The early guess: the passage that is being named at this moment, for the window to show
//! quietly until the Bible plugin is sure. It may be wrong for a moment ("John 3", then
//! "John 3:16"), so it is only for looking at: no plugin or action knows of it, and it is not
//! logged.

use exauditu_core::PluginSettings;
use exauditu_scripture::{
    BibleText, Detector, Kind, Options, Reference, Session, TimedSegment, Versification,
};
use exauditu_speech::live::{Piece, Spoken};
use exauditu_speech::Word;

/// A word the engine may still add to is believed once it is this old. By then it rarely
/// grows, and if it does the guess changes with it.
const LIKELY_WHOLE: f64 = 0.3;
/// "Twenty" is as likely as not the start of "twenty four". A guess that ends with such a
/// word waits this long for the rest.
const MORE_TO_COME: f64 = 0.9;

#[derive(Debug, Clone, PartialEq)]
pub struct Hearing {
    /// "John 3:16".
    pub summary: String,
    /// The words it is in, to mark in the transcript.
    pub heard: String,
    pub start: f64,
    pub end: f64,
}

pub struct Guess {
    /// None when the Bible plugin is off.
    session: Option<Session>,
    continuations: bool,
    min_confidence: f64,
    /// The word being spoken, not settled yet.
    open: Option<Word>,
    /// When the last settled word ended.
    last: f64,
    shown: Option<Hearing>,
}

impl Guess {
    /// With the settings of the Bible plugin, so that it guesses only what that would report.
    pub fn new(plugin: &PluginSettings) -> Self {
        let set = &plugin.settings.0;
        let versification: Versification = set
            .get("versification")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or(Versification::English);
        let detector = Detector::new(Options {
            versification,
            ..Options::default()
        });
        Guess {
            session: plugin
                .enabled
                .then(|| detector.with_bible(BibleText::bsb()).session()),
            continuations: set
                .get("continuations")
                .and_then(|v| v.as_bool())
                .unwrap_or(true),
            min_confidence: set
                .get("min_confidence")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0),
            open: None,
            last: 0.0,
            shown: None,
        }
    }

    pub fn spoken(&mut self, p: &Spoken) {
        self.open = p.words.get(p.settled).cloned();
    }

    pub fn settled(&mut self, p: &Piece) {
        if let Some(s) = &mut self.session {
            s.push(&TimedSegment {
                start: p.start,
                text: p.text.clone(),
            });
            self.last = p.end;
        }
    }

    pub fn short_pause(&mut self) {
        if let Some(s) = &mut self.session {
            s.flush_verse();
        }
    }

    pub fn pause(&mut self) {
        if let Some(s) = &mut self.session {
            s.flush();
        }
    }

    /// What is being heard, if that has changed. Ask several times a second, with the
    /// seconds of sound heard so far.
    pub fn look(&mut self, heard: f64) -> Option<Option<Hearing>> {
        let open = self
            .open
            .as_ref()
            .filter(|w| heard - w.end >= LIKELY_WHOLE)
            .map(|w| TimedSegment {
                start: w.start,
                text: w.text.clone(),
            });
        let end = match (&open, &self.open) {
            (Some(_), Some(w)) => w.end,
            _ => self.last,
        };
        let found = self.session.as_mut()?.preview(open.as_ref());
        let wanted = |r: &Reference| {
            (self.continuations || r.kind == Kind::Explicit)
                && f64::from(r.confidence) >= self.min_confidence
        };
        let now = found.into_iter().rfind(wanted).map(|r| Hearing {
            summary: r.reference,
            heard: r.text.replace('\n', " "),
            start: r.time.unwrap_or(end),
            end,
        });
        if now
            .as_ref()
            .is_some_and(|h| heard - end < MORE_TO_COME && may_go_on(h))
        {
            // Leave what was shown as it is.
            return None;
        }
        if now.as_ref().map(|h| &h.summary) == self.shown.as_ref().map(|h| &h.summary) {
            return None;
        }
        self.shown = now.clone();
        Some(now)
    }
}

fn may_go_on(h: &Hearing) -> bool {
    let word = h.heard.rsplit(' ').next().unwrap_or_default();
    let word = word
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase();
    match word.as_str() {
        "twenty" | "thirty" | "forty" | "fifty" | "sixty" | "seventy" | "eighty" | "ninety"
        | "hundred" => true,
        // "Psalm one", "nineteen".
        "one" => h.summary.starts_with("Psalm "),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(text: &str, start: f64) -> Word {
        Word {
            text: text.into(),
            start,
            end: start + 0.3,
        }
    }

    /// Say a word 0.4 s after the last, settling the one before.
    fn say(g: &mut Guess, words: &mut Vec<Word>, text: &str) -> f64 {
        let start = words.len() as f64 * 0.4;
        if let Some(w) = words.last() {
            g.settled(&Piece {
                text: w.text.clone(),
                start: w.start,
                end: w.end,
            });
        }
        words.push(word(text, start));
        g.spoken(&Spoken {
            phrase: 0,
            start: 0.0,
            end: start + 0.3,
            text: String::new(),
            settled: words.len() - 1,
            words: words.clone(),
        });
        start + 0.3
    }

    fn summary(h: Option<Option<Hearing>>) -> Option<Option<String>> {
        h.map(|h| h.map(|h| h.summary))
    }

    #[test]
    fn a_guess_follows_the_words_and_goes_when_the_plugin_is_sure() {
        let mut g = Guess::new(&PluginSettings::default());
        let mut w = Vec::new();
        say(&mut g, &mut w, "John");
        let end = say(&mut g, &mut w, "three");
        // It may still become "threes".
        assert_eq!(g.look(end + 0.1), None);
        assert_eq!(summary(g.look(end + 0.3)), Some(Some("John 3".into())));
        assert_eq!(g.look(end + 0.4), None);
        let end = say(&mut g, &mut w, "twenty");
        assert_eq!(g.look(end + 0.5), None);
        let end = say(&mut g, &mut w, "one");
        assert_eq!(summary(g.look(end + 0.3)), Some(Some("John 3:21".into())));
        say(&mut g, &mut w, "says");
        let end = say(&mut g, &mut w, "that");
        assert_eq!(summary(g.look(end + 0.3)), Some(None));
    }

    #[test]
    fn a_guess_keeps_to_the_plugins_settings() {
        let mut off = Guess::new(&PluginSettings {
            enabled: false,
            ..PluginSettings::default()
        });
        let named = serde_json::json!({ "settings": { "continuations": false } });
        let mut named = Guess::new(&serde_json::from_value(named).unwrap());
        for (g, wanted) in [(&mut off, None), (&mut named, Some(Some("John 3".into())))] {
            let mut w = Vec::new();
            say(g, &mut w, "John");
            let end = say(g, &mut w, "three");
            assert_eq!(summary(g.look(end + 0.3)), wanted);
            g.settled(&Piece {
                text: "three".into(),
                start: 0.4,
                end: 0.7,
            });
            g.spoken(&Spoken {
                phrase: 1,
                start: 0.0,
                end: 0.0,
                text: String::new(),
                settled: 0,
                words: Vec::new(),
            });
            g.pause();
            assert_eq!(summary(g.look(5.0)), wanted.map(|_| None));
            g.settled(&Piece {
                text: "verse sixteen".into(),
                start: 9.0,
                end: 9.8,
            });
            assert_eq!(g.look(12.0), None);
        }
    }
}
