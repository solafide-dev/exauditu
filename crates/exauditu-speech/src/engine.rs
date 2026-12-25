//! The interface between a speech engine and everything else.

use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// Every engine takes this many samples a second, one channel, from -1 to 1.
pub const SAMPLE_RATE: usize = 16_000;

/// A speech engine. Times are in seconds from the first sample it was given.
pub trait Engine: Send {
    /// Take the next piece of audio, of any length, and say what is new.
    fn accept(&mut self, samples: &[f32]) -> Result<Vec<Update>>;

    /// The audio is over: settle everything heard. Nothing may be accepted afterwards.
    fn finish(&mut self) -> Result<Vec<Update>>;
}

/// What an engine says after some audio.
#[derive(Debug, Clone, PartialEq)]
pub enum Update {
    /// The phrase being spoken, all of it so far. The next update replaces it.
    Partial(Phrase),
    /// The phrase is over and will not change. Its words are all settled.
    Final(Phrase),
}

/// A stretch of speech: a sentence, or the words up to a pause.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Phrase {
    /// Counts up from 0. A phrase keeps its number from its first partial to its final.
    pub id: u64,
    pub words: Vec<Word>,
    /// How many of the words, from the first, will never change. The rest may.
    pub settled: usize,
}

impl Phrase {
    pub fn text(&self) -> String {
        join(&self.words)
    }
    pub fn start(&self) -> f64 {
        self.words.first().map_or(0.0, |w| w.start)
    }
    pub fn end(&self) -> f64 {
        self.words.last().map_or(0.0, |w| w.end)
    }
}

/// A word with any punctuation written against it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Word {
    pub text: String,
    /// When it was said, in seconds.
    pub start: f64,
    pub end: f64,
}

/// Words as a line of text. Punctuation that came late, as a word of its own, goes back
/// against the word before it.
pub fn join(words: &[Word]) -> String {
    let mut out = String::new();
    for w in words {
        if !out.is_empty() && w.text.chars().any(char::is_alphanumeric) {
            out.push(' ');
        }
        out.push_str(&w.text);
    }
    out
}

/// The engines there are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EngineKind {
    /// NVIDIA Nemotron Speech Streaming English, on the processor.
    Nemotron,
    /// Zipformer (2023), on the processor. Lighter, and less accurate.
    Zipformer,
    /// OpenAI Whisper large-v3-turbo, on the graphics card. It answers at each pause.
    Whisper,
}

impl EngineKind {
    pub const ALL: [EngineKind; 3] = [Self::Nemotron, Self::Zipformer, Self::Whisper];

    /// As written in the settings, on the command line and in JSON.
    pub fn id(self) -> &'static str {
        match self {
            Self::Nemotron => "nemotron",
            Self::Zipformer => "zipformer",
            Self::Whisper => "whisper",
        }
    }

    /// As shown to a person.
    pub fn name(self) -> &'static str {
        match self {
            Self::Nemotron => "Nemotron",
            Self::Zipformer => "Zipformer",
            Self::Whisper => "Whisper",
        }
    }

    /// Whether this program was built with it.
    pub fn built_in(self) -> bool {
        self != Self::Whisper || cfg!(feature = "whisper")
    }
}

impl fmt::Display for EngineKind {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl FromStr for EngineKind {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        Self::ALL
            .into_iter()
            .find(|k| k.id() == s.trim().to_lowercase())
            .ok_or_else(|| {
                format!(
                    "there is no engine called \"{s}\": use nemotron, zipformer, whisper or auto"
                )
            })
    }
}

/// A piece of a word from a streaming engine. A leading space begins a new word.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Token<'a> {
    pub text: &'a str,
    pub time: f64,
}

/// A word is over when nothing was added to it for this long. On 85 minutes of sermons, 999
/// in 1,000 of the pieces that continue a word came within 0.56 s.
const WORD_OVER: f64 = 0.6;
/// The older engine may give the last "s" of a word a whole second late, at a pause.
const WORD_OVER_LATE: f64 = 1.5;
/// A phrase is over after this long without a word. Shorter than this, the full stop is
/// often still to come.
const PHRASE_OVER: f64 = 2.0;
/// A phrase without an end is cut at this many words.
const LONGEST: usize = 40;
/// How long the last piece of a word is taken to last.
const PIECE: f64 = 0.08;

/// Builds phrases from the pieces of words a streaming engine gives, which are never
/// taken back once given.
#[derive(Debug, Default)]
pub(crate) struct Phrases {
    phrase: Phrase,
    /// The last word may still be added to.
    open: bool,
    changed: bool,
    /// The older engine: it writes everything in capitals, which say nothing, and gives
    /// the ends of words late.
    older: bool,
}

impl Phrases {
    pub fn new(older: bool) -> Self {
        Phrases {
            older,
            ..Default::default()
        }
    }

    /// Add new pieces. `heard` is how far into the audio the engine has listened.
    pub fn add<'a>(&mut self, tokens: impl Iterator<Item = Token<'a>>, heard: f64) -> Vec<Update> {
        let mut out = Vec::new();
        for t in tokens {
            self.token(t, &mut out);
        }
        let quiet = heard - self.phrase.words.last().map_or(heard, |w| w.end);
        let over = if self.older {
            WORD_OVER_LATE
        } else {
            WORD_OVER
        };
        if self.open && quiet >= over {
            self.close_word();
        }
        if quiet >= PHRASE_OVER || (!self.open && self.sentence_over()) {
            self.end(&mut out);
        }
        if std::mem::take(&mut self.changed) && !self.phrase.words.is_empty() {
            out.push(Update::Partial(self.phrase.clone()));
        }
        out
    }

    pub fn finish(&mut self) -> Vec<Update> {
        let mut out = Vec::new();
        self.end(&mut out);
        out
    }

    fn token(&mut self, t: Token, out: &mut Vec<Update>) {
        let begins = t.text.starts_with([' ', '\u{2581}']);
        let mut text = t.text.trim_matches([' ', '\u{2581}']).to_string();
        if text.is_empty() {
            if begins {
                self.close_word();
            }
            return;
        }
        if self.older {
            text = text.to_lowercase();
        }
        let spoken = text.chars().any(char::is_alphanumeric);
        let end = t.time + PIECE;
        if !begins && self.open {
            let w = self.phrase.words.last_mut().expect("an open word");
            w.text.push_str(&text);
            // A full stop is written late, when nothing is being said.
            if spoken {
                w.end = w.end.max(end);
            }
            self.changed = true;
            return;
        }
        self.close_word();
        if !spoken && self.phrase.words.is_empty() {
            return;
        }
        if spoken && self.phrase_over(t.time) {
            self.end(out);
        }
        self.phrase.words.push(Word {
            text,
            start: t.time,
            end,
        });
        self.open = spoken;
        self.phrase.settled = self.phrase.words.len() - usize::from(self.open);
        self.changed = true;
    }

    fn close_word(&mut self) {
        if self.open {
            self.open = false;
            self.phrase.settled = self.phrase.words.len();
            self.changed = true;
        }
    }

    fn sentence_over(&self) -> bool {
        self.phrase
            .words
            .last()
            .is_some_and(|w| w.text.ends_with(['.', '?', '!']))
    }

    fn phrase_over(&self, next: f64) -> bool {
        let Some(last) = self.phrase.words.last() else {
            return false;
        };
        self.sentence_over() || next - last.end >= PHRASE_OVER || self.phrase.words.len() >= LONGEST
    }

    fn end(&mut self, out: &mut Vec<Update>) {
        self.close_word();
        self.changed = false;
        if self.phrase.words.is_empty() {
            return;
        }
        let next = Phrase {
            id: self.phrase.id + 1,
            ..Default::default()
        };
        out.push(Update::Final(std::mem::replace(&mut self.phrase, next)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(p: &mut Phrases, tokens: &[(&str, f64)], heard: f64) -> Vec<(bool, String, usize)> {
        p.add(
            tokens.iter().map(|&(text, time)| Token { text, time }),
            heard,
        )
        .into_iter()
        .map(|u| match u {
            Update::Partial(p) => (false, p.text(), p.settled),
            Update::Final(p) => (true, p.text(), p.settled),
        })
        .collect()
    }

    fn partial(text: &str, settled: usize) -> (bool, String, usize) {
        (false, text.to_string(), settled)
    }

    #[test]
    fn a_word_is_settled_when_the_next_begins() {
        let mut p = Phrases::new(false);
        let got = feed(&mut p, &[(" John", 0.2), (" six", 0.5)], 0.56);
        assert_eq!(got, [partial("John six", 1)]);
        let got = feed(&mut p, &[("teen", 0.7), (" is", 1.0)], 1.12);
        assert_eq!(got, [partial("John sixteen is", 2)]);
    }

    #[test]
    fn a_word_is_settled_by_quiet() {
        let mut p = Phrases::new(false);
        feed(&mut p, &[(" six", 0.5)], 0.56);
        assert_eq!(feed(&mut p, &[], 1.12), []);
        assert_eq!(feed(&mut p, &[], 1.68), [partial("six", 1)]);
        // Nothing new, so nothing said.
        assert_eq!(feed(&mut p, &[], 2.24), []);
    }

    #[test]
    fn the_older_engine_ends_words_late() {
        let mut p = Phrases::new(true);
        feed(&mut p, &[(" PROVERB", 0.5)], 0.6);
        assert_eq!(feed(&mut p, &[], 1.6), []);
        let got = feed(&mut p, &[("S", 1.6), (" TWENTY", 1.8)], 1.9);
        assert_eq!(got, [partial("proverbs twenty", 1)]);
    }

    #[test]
    fn a_phrase_ends_at_a_full_stop_or_a_pause() {
        let mut p = Phrases::new(false);
        let got = feed(&mut p, &[(" Amen", 0.1), (".", 0.4), (" Now", 0.5)], 0.56);
        assert_eq!(got, [(true, "Amen.".to_string(), 1), partial("Now", 0)]);
        assert_eq!(feed(&mut p, &[], 2.8), [(true, "Now".to_string(), 1)]);
        assert!(p.finish().is_empty());
    }

    #[test]
    fn late_punctuation_joins_the_word_before() {
        let mut p = Phrases::new(false);
        feed(&mut p, &[(" Romans", 0.1), (" eight", 0.4)], 0.56);
        feed(&mut p, &[], 1.68);
        let got = feed(&mut p, &[(",", 1.7), (" verse", 1.8)], 2.24);
        assert_eq!(got, [partial("Romans eight, verse", 3)]);
        // After the phrase is over it is dropped rather than starting another.
        let mut p = Phrases::new(false);
        feed(&mut p, &[(" eight", 0.4)], 0.56);
        assert_eq!(feed(&mut p, &[], 3.0).len(), 1);
        assert_eq!(feed(&mut p, &[(".", 3.1)], 3.6), []);
    }

    #[test]
    fn times_and_numbers_of_phrases() {
        let mut p = Phrases::new(true);
        let got = p.add(
            [
                Token {
                    text: " HELLO",
                    time: 0.4,
                },
                Token {
                    text: " ALL",
                    time: 0.8,
                },
            ]
            .into_iter(),
            4.0,
        );
        let [Update::Final(first)] = &got[..] else {
            panic!("{got:?}")
        };
        assert_eq!((first.id, first.text().as_str()), (0, "hello all"));
        assert_eq!((first.start(), first.end()), (0.4, 0.88));
        let got = p.add(
            [Token {
                text: " X",
                time: 4.2,
            }]
            .into_iter(),
            4.3,
        );
        assert!(matches!(&got[..], [Update::Partial(p)] if p.id == 1));
    }

    #[test]
    fn names() {
        assert_eq!("Nemotron".parse(), Ok(EngineKind::Nemotron));
        assert!("other".parse::<EngineKind>().is_err());
        assert_eq!(
            serde_json::to_string(&EngineKind::Whisper).unwrap(),
            "\"whisper\""
        );
    }
}
