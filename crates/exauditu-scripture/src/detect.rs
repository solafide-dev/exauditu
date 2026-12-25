//! Finding Bible references in text.

use crate::books::*;
use crate::session::{Session, PSALMS};
use crate::text::BibleText;
use crate::versification::Versification;
use serde::Serialize;
use std::cell::Cell;
use std::ops::Index;
use std::sync::{Arc, OnceLock};

/// Whether a match names its book, or continues from the passage last named.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// The book is named in the match: "John 3:16", "Romans 8".
    Explicit,
    /// The book (and often the chapter) is carried from an earlier reference:
    /// "verse 17", "the next verse", "chapter 4".
    Continuation,
}

/// One end of a reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Point {
    pub chapter: u16,
    /// None when only the chapter is named ("Romans 8").
    pub verse: Option<u16>,
}

/// A reference found in the text.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Reference {
    /// Canonical form, e.g. "John 3:16", "1 Corinthians 13:4-7", "Romans 8",
    /// "Jude 3", "Psalm 23", "Genesis 1:1-2:3", "John 3:16, 18".
    pub reference: String,
    /// Book name, e.g. "John", "1 Corinthians".
    pub book: String,
    /// Canonical book number, 1 = Genesis ... 66 = Revelation.
    pub book_number: usize,
    pub start_point: Point,
    pub end_point: Point,
    /// Extra verses named in a list that are not a simple range ("16, 18").
    pub extra: Vec<Point>,
    /// Byte offset of the first character of the match in the input.
    pub start: usize,
    /// Byte offset one past the last character of the match.
    pub end: usize,
    /// The matched text.
    pub text: String,
    /// 0 to 1. Lower for abbreviations, variants, bare numbers and guesses.
    pub confidence: f32,
    pub kind: Kind,
    /// Start time in seconds, when the input was timed segments.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time: Option<f64>,
    /// True when a range end ran past the chapter or book's length and was
    /// clamped to the last valid verse or chapter.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub clamped: bool,
    /// Short note on how the match was read, for evaluation.
    pub note: String,
    /// Other passages a continuation may mean, the likeliest first. When the
    /// reference is in the sermon's main passage, the first of these is the passage
    /// last used beside it, and the other way round. Empty when there is no doubt.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub alternatives: Vec<Alternative>,
}

/// Another passage a continuation may mean.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Alternative {
    /// Canonical form, as in [`Reference::reference`].
    pub reference: String,
    pub book: String,
    pub book_number: usize,
    pub start_point: Point,
    pub end_point: Point,
    pub extra: Vec<Point>,
}

/// A stretch of text with its start time in seconds (a transcript segment).
#[derive(Debug, Clone)]
pub struct TimedSegment {
    pub start: f64,
    pub text: String,
}

/// Settings for the detector.
#[derive(Debug, Clone)]
pub struct Options {
    /// How long, in seconds, a side passage (any but the sermon's main one) stays in
    /// play after it was last used. Used when the input has times.
    pub continuation_window_secs: f64,
    /// The same in characters. Used when the input has no times.
    pub continuation_window_chars: usize,
    /// Report "the next verse", "the previous chapter" and the like as continuations.
    pub relative_verses: bool,
    /// Treat "John 316" (a chapter and verse run together by the transcriber)
    /// as "John 3:16" when the whole number is not a chapter.
    pub split_joined_numbers: bool,
    /// Versification tradition used to check chapter and verse counts.
    /// Defaults to `Versification::English`.
    pub versification: Versification,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            continuation_window_secs: 600.0,
            continuation_window_chars: 12000,
            relative_verses: true,
            split_joined_numbers: true,
            versification: Versification::default(),
        }
    }
}

/// The detector. Build once and reuse; the book table is shared.
pub struct Detector {
    opts: Options,
    bible: Option<Arc<BibleText>>,
}

fn table() -> &'static BookTable {
    static T: OnceLock<BookTable> = OnceLock::new();
    T.get_or_init(BookTable::new)
}

impl Default for Detector {
    fn default() -> Self {
        Detector::new(Options::default())
    }
}

impl Detector {
    pub fn new(opts: Options) -> Self {
        Detector { opts, bible: None }
    }

    /// Also listen for the passages already named being read aloud, by comparing the
    /// words with a Bible text. It helps tell which passage the sermon is in.
    pub fn with_bible(mut self, bible: Arc<BibleText>) -> Self {
        self.bible = Some(bible);
        self
    }

    /// Start following a sermon as it is spoken.
    pub fn session(&self) -> Session {
        Session::new(self.opts.clone(), self.bible.clone())
    }

    /// Find references in plain text.
    pub fn detect(&self, text: &str) -> Vec<Reference> {
        let mut s = self.session();
        let mut refs = s.push_text(text);
        refs.extend(s.flush());
        refs
    }

    /// Find references across timed segments (for example a ChurchKit
    /// transcript). Spans are offsets into the segments joined with a newline.
    /// Returns the joined text and the matches: the same ones a [`Session`] gives
    /// when the segments are pushed one at a time.
    pub fn detect_segments(&self, segments: &[TimedSegment]) -> (String, Vec<Reference>) {
        let mut s = self.session();
        let mut refs = Vec::new();
        for segment in segments {
            refs.extend(s.push(segment));
        }
        refs.extend(s.flush());
        (s.text().to_string(), refs)
    }
}

/// Every word that a rule here or in `session.rs` looks for, besides the names of books. A
/// test holds this to the rules themselves.
#[rustfmt::skip]
const KNOWN_WORDS: &[&str] = &[
    "abbreviation", "acts", "and", "at", "back", "begin", "beginning", "book", "ch", "chap",
    "chapter", "chapters", "children", "chr", "chron", "chronicles", "clamped", "cor",
    "corinthians", "days", "different", "eight", "eighteen", "eighteenth", "eighth",
    "eightieth", "eighty", "eleven", "eleventh", "end", "epistle", "fifteen", "fifteenth",
    "fifth", "fiftieth", "fifty", "first", "five", "following", "fortieth", "forty", "four",
    "fourteen", "fourteenth", "fourth", "from", "gospel", "guys", "here", "hours", "hundred",
    "i", "ii", "iii", "in", "jn", "job", "john", "judges", "kgs", "kids", "kings", "letter",
    "mark", "me", "men", "minutes", "months", "more", "nd", "next", "nine", "nineteen",
    "nineteenth", "ninetieth", "ninety", "ninth", "numbers", "o", "of", "oh", "one", "or",
    "other", "over", "people", "pet", "peter", "preceding", "previous", "prior", "prophecy",
    "psalmist", "questions", "rd", "reasons", "sam", "samuel", "second", "seven", "seventeen",
    "seventeenth", "seventh", "seventieth", "seventy", "six", "sixteen", "sixteenth", "sixth",
    "sixtieth", "sixty", "song", "st", "start", "starting", "ten", "tenth", "th", "the",
    "there", "thess", "thessalonians", "things", "third", "thirteen", "thirteenth", "thirtieth",
    "thirty", "three", "through", "thru", "till", "tim", "times", "timothy", "to", "twelfth",
    "twelve", "twentieth", "twenty", "two", "until", "us", "v", "verse", "verses", "vs", "vv",
    "ways", "weeks", "with", "women", "years", "zero",
];

/// Whether a word that has begun like this, and may still grow, is one that no rule looks
/// for, however it ends: "say" may become "says", but never part of a reference. "Six" may
/// become "sixteen", and "the" may become "there".
pub(crate) fn never_known(begun: &str) -> bool {
    let begun = begun.to_lowercase();
    !begun.is_empty()
        && begun.chars().all(char::is_alphabetic)
        && !KNOWN_WORDS.iter().any(|w| w.starts_with(&begun))
        && !table().any_word(|w| w.starts_with(&begun))
}

/// The tokens heard so far. It remembers whether a rule looked past the last one,
/// which means its answer could change with the next words.
pub(crate) struct Toks<'a> {
    toks: &'a [Tok],
    past_end: Cell<bool>,
}

impl<'a> Toks<'a> {
    pub(crate) fn new(toks: &'a [Tok]) -> Self {
        Toks {
            toks,
            past_end: Cell::new(false),
        }
    }
    pub(crate) fn all(&self) -> &'a [Tok] {
        self.toks
    }
    pub(crate) fn get(&self, i: usize) -> Option<&'a Tok> {
        if i >= self.toks.len() {
            self.past_end.set(true);
        }
        self.toks.get(i)
    }
    /// Look for a token that must touch the one before, as "16" does in "3.16". The
    /// next piece of speech never does, so this is not looking past the end.
    fn glued(&self, i: usize) -> Option<&'a Tok> {
        self.toks
            .get(i)
            .filter(|t| i > 0 && t.start == self.toks[i - 1].end)
    }
    pub(crate) fn reset(&self) {
        self.past_end.set(false);
    }
    pub(crate) fn ran_out(&self) -> bool {
        self.past_end.get()
    }
}

impl Index<usize> for Toks<'_> {
    type Output = Tok;
    fn index(&self, i: usize) -> &Tok {
        &self.toks[i]
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum TK {
    Word,
    Num,
    Punct(char),
}

#[derive(Debug, Clone)]
pub(crate) struct Tok {
    pub(crate) kind: TK,
    pub(crate) text: String,
    pub(crate) start: usize,
    pub(crate) end: usize,
    /// Starts with an uppercase letter.
    pub(crate) caps: bool,
}

pub(crate) fn tokenize(text: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if c.is_alphabetic() {
            let mut end = i + c.len_utf8();
            while let Some(&(j, d)) = chars.peek() {
                if d.is_alphabetic() || d == '\'' || d == '\u{2019}' {
                    end = j + d.len_utf8();
                    chars.next();
                } else {
                    break;
                }
            }
            let raw = &text[i..end];
            let mut lower = raw.to_lowercase().replace('\u{2019}', "'");
            // Possessives: "Matthew's" -> "matthew".
            if let Some(s) = lower.strip_suffix("'s") {
                lower = s.to_string();
            } else if let Some(s) = lower.strip_suffix('\'') {
                lower = s.to_string();
            }
            let caps = raw
                .chars()
                .next()
                .map(|c| c.is_uppercase())
                .unwrap_or(false);
            out.push(Tok {
                kind: TK::Word,
                text: lower,
                start: i,
                end,
                caps,
            });
        } else if c.is_ascii_digit() {
            let mut end = i + 1;
            while let Some(&(j, d)) = chars.peek() {
                if d.is_ascii_digit() {
                    end = j + 1;
                    chars.next();
                } else {
                    break;
                }
            }
            out.push(Tok {
                kind: TK::Num,
                text: text[i..end].to_string(),
                start: i,
                end,
                caps: false,
            });
        } else if c.is_whitespace() {
            continue;
        } else {
            out.push(Tok {
                kind: TK::Punct(c),
                text: c.to_string(),
                start: i,
                end: i + c.len_utf8(),
                caps: false,
            });
        }
    }
    out
}

impl Tok {
    pub(crate) fn is_word(&self, w: &str) -> bool {
        self.kind == TK::Word && self.text == w
    }
    pub(crate) fn is_punct(&self, c: char) -> bool {
        self.kind == TK::Punct(c)
    }
    pub(crate) fn is_dash(&self) -> bool {
        matches!(
            self.kind,
            TK::Punct('-') | TK::Punct('\u{2013}') | TK::Punct('\u{2014}')
        )
    }
}

fn unit_word(w: &str) -> Option<u32> {
    Some(match w {
        "zero" => 0,
        "one" => 1,
        "two" => 2,
        "three" => 3,
        "four" => 4,
        "five" => 5,
        "six" => 6,
        "seven" => 7,
        "eight" => 8,
        "nine" => 9,
        _ => return None,
    })
}

fn teen_word(w: &str) -> Option<u32> {
    Some(match w {
        "ten" => 10,
        "eleven" => 11,
        "twelve" => 12,
        "thirteen" => 13,
        "fourteen" => 14,
        "fifteen" => 15,
        "sixteen" => 16,
        "seventeen" => 17,
        "eighteen" => 18,
        "nineteen" => 19,
        _ => return None,
    })
}

fn tens_word(w: &str) -> Option<u32> {
    Some(match w {
        "twenty" => 20,
        "thirty" => 30,
        "forty" => 40,
        "fifty" => 50,
        "sixty" => 60,
        "seventy" => 70,
        "eighty" => 80,
        "ninety" => 90,
        _ => return None,
    })
}

fn ord_unit(w: &str) -> Option<u32> {
    Some(match w {
        "first" => 1,
        "second" => 2,
        "third" => 3,
        "fourth" => 4,
        "fifth" => 5,
        "sixth" => 6,
        "seventh" => 7,
        "eighth" => 8,
        "ninth" => 9,
        _ => return None,
    })
}

fn ord_teen(w: &str) -> Option<u32> {
    Some(match w {
        "tenth" => 10,
        "eleventh" => 11,
        "twelfth" => 12,
        "thirteenth" => 13,
        "fourteenth" => 14,
        "fifteenth" => 15,
        "sixteenth" => 16,
        "seventeenth" => 17,
        "eighteenth" => 18,
        "nineteenth" => 19,
        _ => return None,
    })
}

fn ord_tens(w: &str) -> Option<u32> {
    Some(match w {
        "twentieth" => 20,
        "thirtieth" => 30,
        "fortieth" => 40,
        "fiftieth" => 50,
        "sixtieth" => 60,
        "seventieth" => 70,
        "eightieth" => 80,
        "ninetieth" => 90,
        _ => return None,
    })
}

/// A number read from the tokens.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Num {
    pub(crate) value: u32,
    /// Index one past the last token.
    pub(crate) next: usize,
    /// Written in digits.
    pub(crate) digits: bool,
    /// An ordinal ("third", "3rd").
    pub(crate) ordinal: bool,
}

/// The last figure of a number said as "one oh two", which starts at i. Only looks past
/// the first word when the next is "oh", so an ordinary "one" is settled as before.
fn oh_number(toks: &Toks, i: usize) -> Option<u32> {
    let oh = toks.all().get(i + 1)?;
    if !(oh.is_word("oh") || oh.is_word("o")) {
        return None;
    }
    let last = toks.get(i + 2).filter(|t| t.kind == TK::Word)?;
    unit_word(&last.text).filter(|v| *v > 0)
}

/// Read a cardinal or ordinal number at i, in digits or words.
pub(crate) fn read_number(toks: &Toks, i: usize) -> Option<Num> {
    let t = toks.get(i)?;
    if t.kind == TK::Num {
        let v: u32 = t.text.parse().ok()?;
        // "16th", "1st", "2nd", "3rd"
        if let Some(n) = toks.get(i + 1) {
            if n.kind == TK::Word
                && n.start == t.end
                && matches!(n.text.as_str(), "st" | "nd" | "rd" | "th")
            {
                return Some(Num {
                    value: v,
                    next: i + 2,
                    digits: true,
                    ordinal: true,
                });
            }
        }
        return Some(Num {
            value: v,
            next: i + 1,
            digits: true,
            ordinal: false,
        });
    }
    if t.kind != TK::Word {
        return None;
    }
    let w = t.text.as_str();
    let mut idx = i;
    let mut total = 0u32;
    let mut any = false;
    let mut ordinal = false;
    let mut hundreds = 0;
    if let Some(u) = unit_word(w) {
        if toks
            .get(i + 1)
            .map(|n| n.is_word("hundred"))
            .unwrap_or(false)
        {
            hundreds = u;
            idx = i + 2;
            any = true;
        } else if (1..=9).contains(&u) {
            if let Some(v) = oh_number(toks, i) {
                return Some(Num {
                    value: u * 100 + v,
                    next: i + 3,
                    digits: false,
                    ordinal: false,
                });
            }
        }
    } else if w == "hundred" {
        hundreds = 1;
        idx = i + 1;
        any = true;
    }
    if hundreds > 0 {
        total += hundreds * 100;
        if toks.get(idx).map(|n| n.is_word("and")).unwrap_or(false)
            && toks
                .get(idx + 1)
                .map(|n| n.kind == TK::Word)
                .unwrap_or(false)
        {
            idx += 1;
        }
    }
    if let Some(n) = toks.get(idx) {
        if n.kind == TK::Word {
            let w = n.text.as_str();
            if let Some(tw) = tens_word(w) {
                total += tw;
                any = true;
                idx += 1;
                let mut k = idx;
                if toks.get(k).map(|x| x.is_dash()).unwrap_or(false) {
                    k += 1;
                }
                if let Some(u) = toks.get(k).filter(|x| x.kind == TK::Word) {
                    if let Some(uv) = unit_word(&u.text).filter(|v| *v > 0) {
                        total += uv;
                        idx = k + 1;
                    } else if let Some(ov) = ord_unit(&u.text) {
                        total += ov;
                        ordinal = true;
                        idx = k + 1;
                    }
                }
            } else if let Some(tw) = ord_tens(w) {
                total += tw;
                any = true;
                ordinal = true;
                idx += 1;
                let mut k = idx;
                if toks.get(k).map(|x| x.is_dash()).unwrap_or(false) {
                    k += 1;
                }
                if let Some(u) = toks.get(k).filter(|x| x.kind == TK::Word) {
                    if let Some(ov) = ord_unit(&u.text) {
                        total += ov;
                        idx = k + 1;
                    }
                }
            } else if let Some(v) = teen_word(w) {
                total += v;
                any = true;
                idx += 1;
            } else if let Some(v) = ord_teen(w) {
                total += v;
                any = true;
                ordinal = true;
                idx += 1;
            } else if let Some(v) = unit_word(w) {
                total += v;
                any = true;
                idx += 1;
            } else if let Some(v) = ord_unit(w) {
                total += v;
                any = true;
                ordinal = true;
                idx += 1;
            }
        }
    }
    if !any {
        return None;
    }
    Some(Num {
        value: total,
        next: idx,
        digits: false,
        ordinal,
    })
}

#[derive(Debug, Clone)]
pub(crate) struct BookMatch {
    /// The book, when the name picks one.
    pub(crate) book: Option<usize>,
    /// Candidate books for a shared name ("Corinthians").
    pub(crate) group: Option<&'static [usize]>,
    /// Token one past the name.
    pub(crate) end: usize,
    pub(crate) kind: NameKind,
    pub(crate) abbrev_only: bool,
    pub(crate) common_word: bool,
}

fn ordinal_prefix(toks: &Toks, i: usize) -> Option<(u8, usize)> {
    // Returns (prefix, tokens consumed) if token i is an ordinal prefix.
    let t = toks.get(i)?;
    if t.kind == TK::Num {
        let v: u32 = t.text.parse().ok()?;
        if (1..=3).contains(&v) {
            // "1st"
            if let Some(n) = toks.get(i + 1) {
                if n.kind == TK::Word
                    && n.start == t.end
                    && matches!(n.text.as_str(), "st" | "nd" | "rd")
                {
                    return Some((v as u8, 2));
                }
            }
            return Some((v as u8, 1));
        }
        return None;
    }
    if t.kind == TK::Word {
        return match t.text.as_str() {
            "first" | "1st" => Some((1, 1)),
            "second" | "2nd" => Some((2, 1)),
            "third" | "3rd" => Some((3, 1)),
            "i" => Some((1, 1)),
            "ii" => Some((2, 1)),
            "iii" => Some((3, 1)),
            _ => None,
        };
    }
    None
}

const NUMBERED_BASES: &[&str] = &[
    "samuel",
    "kings",
    "chronicles",
    "corinthians",
    "thessalonians",
    "timothy",
    "peter",
    "john",
    // Abbreviations of numbered books: "1 Cor 13:4", "2 Tim 3:16".
    "sam",
    "kgs",
    "chr",
    "chron",
    "cor",
    "thess",
    "tim",
    "pet",
    "jn",
];

/// Try to match a book name starting at token i.
pub(crate) fn match_book(toks: &Toks, i: usize) -> Option<BookMatch> {
    let t = toks.get(i)?;
    if t.kind != TK::Word && t.kind != TK::Num {
        return None;
    }
    let tbl = table();
    // With an ordinal prefix.
    if let Some((p, used)) = ordinal_prefix(toks, i) {
        let j = i + used;
        if let Some(n) = toks.get(j) {
            if n.kind == TK::Word && NUMBERED_BASES.contains(&n.text.as_str()) {
                let name = format!("{} {}", p, n.text);
                let words: Vec<String> = name.split(' ').map(|s| s.to_string()).collect();
                if let Some(cands) = tbl.lookup(&words) {
                    let c = cands[0];
                    // "I" as a prefix only counts if written as a digit or word ordinal; the pronoun "I" is too common.
                    if toks[i].is_word("i") {
                        return None;
                    }
                    return Some(BookMatch {
                        book: Some(c.book),
                        group: None,
                        end: j + 1,
                        kind: c.kind,
                        abbrev_only: c.kind == NameKind::Abbrev,
                        common_word: false,
                    });
                }
            }
        }
    }
    if t.kind != TK::Word {
        return None;
    }
    if let Some(found) = counted_book(toks, i) {
        return Some(found);
    }
    // Longest match first.
    for len in (1..=tbl.max_words).rev() {
        if i + len > toks.all().len() {
            // The start of a longer name ("Song of ...") waits for the rest.
            let so_far: Vec<&str> = toks.all()[i..].iter().map(|x| x.text.as_str()).collect();
            if len == tbl.max_words && tbl.starts_name(&so_far) {
                toks.get(i + len);
            }
            continue;
        }
        let slice = &toks.all()[i..i + len];
        if !slice.iter().all(|x| x.kind == TK::Word) {
            continue;
        }
        let words: Vec<String> = slice.iter().map(|x| x.text.clone()).collect();
        if let Some(cands) = tbl.lookup(&words) {
            let c = cands[0];
            let name = words.join(" ");
            // A bare numbered-book name ("Corinthians") has a group.
            let group = c.group;
            let common = matches!(
                name.as_str(),
                "mark" | "job" | "acts" | "numbers" | "judges" | "song"
            );
            return Some(BookMatch {
                book: if group.is_some() { None } else { Some(c.book) },
                group,
                end: i + len,
                kind: c.kind,
                abbrev_only: c.kind == NameKind::Abbrev,
                common_word: common,
            });
        }
    }
    None
}

/// "one Samuel twenty eight": a speech engine that writes numbers as words writes the
/// first book of Samuel this way. Because "the one John baptized" is ordinary speech, a
/// chapter or verse must follow the name.
fn counted_book(toks: &Toks, i: usize) -> Option<BookMatch> {
    let number = match toks[i].text.as_str() {
        "one" => "1",
        "two" => "2",
        "three" => "3",
        _ => return None,
    };
    let name = toks
        .get(i + 1)
        .filter(|n| n.kind == TK::Word && NUMBERED_BASES.contains(&n.text.as_str()))?;
    let words = [number.to_string(), name.text.clone()];
    let c = table().lookup(&words)?[0];
    if c.kind == NameKind::Abbrev {
        return None;
    }
    let mut k = i + 2;
    if toks.get(k).is_some_and(|t| t.is_punct(',')) {
        k += 1;
    }
    let numbered = toks
        .get(k)
        .is_some_and(|t| is_chapter_word(t) || is_verse_word(t))
        || read_number(toks, k).is_some_and(|n| !n.ordinal);
    numbered.then_some(BookMatch {
        book: Some(c.book),
        group: None,
        end: i + 2,
        kind: c.kind,
        abbrev_only: false,
        common_word: false,
    })
}

/// Does a numbered book name start at i ("1 Corinthians")?
fn starts_book_again(toks: &Toks, i: usize) -> bool {
    if toks.get(i).is_some_and(|t| t.kind == TK::Word) && counted_book(toks, i).is_some() {
        return true;
    }
    match ordinal_prefix(toks, i) {
        Some((_, used)) => toks
            .get(i + used)
            .map(|n| n.kind == TK::Word && NUMBERED_BASES.contains(&n.text.as_str()))
            .unwrap_or(false),
        None => false,
    }
}

pub(crate) fn is_chapter_word(t: &Tok) -> bool {
    t.kind == TK::Word && matches!(t.text.as_str(), "chapter" | "chapters" | "ch" | "chap")
}

pub(crate) fn is_verse_word(t: &Tok) -> bool {
    t.kind == TK::Word && matches!(t.text.as_str(), "verse" | "verses" | "v" | "vs" | "vv")
}

/// Words that may sit between a book and its numbers: "Romans, the eighth chapter".
fn skip_fillers(toks: &Toks, mut i: usize) -> usize {
    loop {
        let Some(t) = toks.get(i) else { return i };
        if t.is_punct(',') {
            i += 1;
            continue;
        }
        if t.kind == TK::Word && matches!(t.text.as_str(), "the" | "in" | "of") {
            // Only skip "the"/"in" if a chapter/verse word or number follows.
            if let Some(n) = toks.get(i + 1) {
                if is_chapter_word(n) || is_verse_word(n) || read_number(toks, i + 1).is_some() {
                    i += 1;
                    continue;
                }
            }
        }
        return i;
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Conn {
    Range,
    List,
}

/// A connector between numbers: "-", "through", "to", "and", ",".
fn read_connector(toks: &Toks, i: usize) -> Option<(Conn, usize)> {
    let t = toks.get(i)?;
    if t.is_dash() {
        return Some((Conn::Range, i + 1));
    }
    if t.is_punct(',') {
        // ", and"
        if toks.get(i + 1).map(|n| n.is_word("and")).unwrap_or(false) {
            return Some((Conn::List, i + 2));
        }
        return Some((Conn::List, i + 1));
    }
    if t.kind == TK::Word {
        match t.text.as_str() {
            "through" | "thru" | "to" | "until" | "till" => {
                let mut k = i + 1;
                if toks
                    .get(k)
                    .map(|n| n.is_word("verse") || n.is_word("verses"))
                    .unwrap_or(false)
                {
                    k += 1;
                }
                return Some((Conn::Range, k));
            }
            "and" => {
                let mut k = i + 1;
                if toks
                    .get(k)
                    .map(|n| n.is_word("verse") || n.is_word("verses"))
                    .unwrap_or(false)
                {
                    k += 1;
                }
                return Some((Conn::List, k));
            }
            _ => {}
        }
    }
    None
}

/// "the end of the chapter" / "end of the chapter" at i. Returns next index.
fn read_end_of_chapter(toks: &Toks, i: usize) -> Option<usize> {
    let mut k = i;
    if toks.get(k).map(|t| t.is_word("the")).unwrap_or(false) {
        k += 1;
    }
    if !toks.get(k).map(|t| t.is_word("end")).unwrap_or(false) {
        return None;
    }
    k += 1;
    if !toks.get(k).map(|t| t.is_word("of")).unwrap_or(false) {
        return None;
    }
    k += 1;
    if toks.get(k).map(|t| t.is_word("the")).unwrap_or(false) {
        k += 1;
    }
    if toks.get(k).map(is_chapter_word).unwrap_or(false) {
        return Some(k + 1);
    }
    None
}

pub(crate) fn display_book(book: usize) -> &'static str {
    let n = book_name(book);
    if n == "Psalms" {
        "Psalm"
    } else {
        n
    }
}

pub(crate) fn format_reference(book: usize, s: Point, e: Point, extra: &[Point]) -> String {
    let b = display_book(book);
    let single = is_single_chapter(book);
    let fmt_point = |pt: Point, with_chapter: bool| -> String {
        match pt.verse {
            None => format!("{}", pt.chapter),
            Some(v) => {
                if single && !with_chapter {
                    format!("{}", v)
                } else {
                    format!("{}:{}", pt.chapter, v)
                }
            }
        }
    };
    let mut out = String::from(b);
    out.push(' ');
    if s.verse.is_none() && e.verse.is_none() {
        out.push_str(&format!("{}", s.chapter));
        if e.chapter != s.chapter {
            out.push_str(&format!("-{}", e.chapter));
        }
    } else if s.verse.is_none() {
        // chapter start to a verse: show chapter-chapter:verse
        out.push_str(&format!("{}", s.chapter));
        out.push('-');
        out.push_str(&fmt_point(e, true));
    } else {
        let cross = e.chapter != s.chapter;
        out.push_str(&fmt_point(s, cross));
        if e != s {
            out.push('-');
            if cross {
                out.push_str(&fmt_point(e, true));
            } else {
                out.push_str(&format!("{}", e.verse.unwrap_or(0)));
            }
        }
    }
    for x in extra {
        out.push_str(", ");
        if x.chapter != s.chapter && !single {
            out.push_str(&format!("{}:{}", x.chapter, x.verse.unwrap_or(0)));
        } else {
            out.push_str(&format!("{}", x.verse.unwrap_or(x.chapter)));
        }
    }
    out
}

/// Read a verse list/range starting at a verse number already read: after
/// "verse 8" read "through 13", "and 9", ", 10".
pub(crate) struct VerseRun {
    pub(crate) last: u16,
    pub(crate) last_chapter: u16,
    pub(crate) extra: Vec<Point>,
    pub(crate) next: usize,
    pub(crate) ranged: bool,
    pub(crate) clamped: bool,
}

pub(crate) fn read_verse_tail(
    toks: &Toks,
    mut i: usize,
    book: usize,
    chapter: u16,
    first: u16,
    vers: Versification,
) -> VerseRun {
    let mut run = VerseRun {
        last: first,
        last_chapter: chapter,
        extra: Vec::new(),
        next: i,
        ranged: false,
        clamped: false,
    };
    let max_chapters = vers.chapter_count(book) as u16;
    while let Some((conn, k)) = read_connector(toks, i) {
        // "through the end of the chapter"
        if conn == Conn::Range {
            if let Some(n) = read_end_of_chapter(toks, k) {
                let vc = vers.verse_count(book, run.last_chapter);
                if vc > 0 {
                    run.last = vc;
                    run.ranged = true;
                    run.next = n;
                }
                break;
            }
        }
        let Some(n) = read_number(toks, k) else { break };
        let v = n.value;
        if v == 0 || v > 200 {
            break;
        }
        let mut nk = n.next;
        let mut next_chapter = run.last_chapter;
        let mut next_verse = v as u16;
        if conn == Conn::Range {
            if let Some(c) = toks.get(nk) {
                if (c.is_punct(':') || c.is_punct('.'))
                    && c.start == toks[nk - 1].end
                    && toks.glued(nk + 1).is_some()
                {
                    if let Some(m) = read_number(toks, nk + 1) {
                        if m.digits
                            && v >= run.last_chapter as u32
                            && m.value >= 1
                            && m.value <= 200
                        {
                            next_chapter = v as u16;
                            next_verse = m.value as u16;
                            nk = m.next;
                        }
                    }
                }
            }
        }
        if next_chapter == run.last_chapter {
            let vc = vers.verse_count(book, next_chapter);
            if next_verse > vc {
                if conn == Conn::Range && vc >= run.last {
                    run.last = vc;
                    run.ranged = true;
                    run.clamped = true;
                    run.next = nk;
                }
                break;
            }
            if conn == Conn::List && next_verse > run.last + 1 {
                // A gap: keep it as a list item, not a range.
                run.extra.push(Point {
                    chapter: next_chapter,
                    verse: Some(next_verse),
                });
                run.next = nk;
                i = nk;
                continue;
            } else if (conn == Conn::List && next_verse <= run.last)
                || (conn == Conn::Range && next_verse < run.last)
            {
                break;
            }
        } else if next_chapter < run.last_chapter {
            break;
        } else if next_chapter > max_chapters {
            if conn == Conn::Range && max_chapters >= run.last_chapter {
                let last_vc = vers.verse_count(book, max_chapters);
                run.last_chapter = max_chapters;
                run.last = last_vc;
                run.ranged = true;
                run.clamped = true;
                run.next = nk;
            }
            break;
        } else {
            let vc = vers.verse_count(book, next_chapter);
            if next_verse > vc {
                if conn == Conn::Range && vc > 0 {
                    run.last_chapter = next_chapter;
                    run.last = vc;
                    run.ranged = true;
                    run.clamped = true;
                    run.next = nk;
                }
                break;
            }
        }
        run.last = next_verse;
        run.last_chapter = next_chapter;
        if conn == Conn::Range {
            run.ranged = true;
        }
        run.next = nk;
        i = nk;
    }
    run
}

/// What is counted in "I told Mark two things". A number before one of these is not a chapter.
const COUNTED: &[&str] = &[
    "things",
    "people",
    "times",
    "men",
    "women",
    "years",
    "days",
    "weeks",
    "months",
    "hours",
    "minutes",
    "ways",
    "reasons",
    "questions",
    "children",
    "kids",
    "guys",
    "more",
    "other",
    "different",
    "of",
    "or",
];

/// Is "Mark four" or "Acts two thirty nine", with the number in words, a reference? These
/// names are also ordinary words ("a distant mark", "the job one man did"), so it takes a
/// capital inside a sentence, a word like "in" before it, or a chapter and a verse together.
fn spoken_as_book(opts: &Options, toks: &Toks, bi: usize, book: usize, first: Num) -> bool {
    // Only names of one word are ever common words, so the number comes right after.
    if first.ordinal || first.next <= bi + 1 || toks[bi + 1].kind != TK::Word {
        return false;
    }
    let after = toks.get(first.next);
    if after.is_some_and(|t| COUNTED.contains(&t.text.as_str())) {
        return false;
    }
    let before = bi.checked_sub(1).map(|k| &toks[k]);
    let inside =
        before.is_some_and(|t| t.kind != TK::Punct('.') && !matches!(t.kind, TK::Punct('?' | '!')));
    if toks[bi].caps && inside {
        return true;
    }
    let name = toks[bi].text.as_str();
    // "add numbers one to ten"
    if !toks[bi].caps && !matches!(name, "mark" | "acts") {
        return false;
    }
    if !toks[bi].caps
        && before.is_some_and(|t| t.is_word("in") || t.is_word("of") || t.is_word("through"))
    {
        return true;
    }
    let vers = opts.versification;
    first.value as usize <= vers.chapter_count(book)
        && read_number(toks, first.next).is_some_and(|m| {
            !m.ordinal
                && m.value >= 10
                && m.value <= vers.verse_count(book, first.value as u16) as u32
                && !toks
                    .get(m.next)
                    .is_some_and(|t| COUNTED.contains(&t.text.as_str()))
        })
}

/// Parse an explicit reference whose book name starts at token bi.
pub(crate) fn parse_explicit(
    opts: &Options,
    text: &str,
    toks: &Toks,
    time: Option<f64>,
    bi: usize,
    b: &BookMatch,
) -> Option<(Reference, usize)> {
    let mut conf = 1.0f32;
    let mut notes: Vec<&str> = Vec::new();
    if b.kind == NameKind::Abbrev {
        conf -= 0.15;
        notes.push("abbreviation");
    } else if b.kind == NameKind::Variant {
        conf -= 0.05;
        notes.push("variant spelling");
    }

    // An abbreviation may be followed by a period ("Matt. 5:9").
    let mut b_end = b.end;
    if b.abbrev_only
        && toks.get(b_end).map(|t| t.is_punct('.')).unwrap_or(false)
        && toks[b_end].start == toks[b_end - 1].end
    {
        b_end += 1;
    }
    let mut i = skip_fillers(toks, b_end);
    let mut saw_chapter_word = false;
    let mut saw_verse_word = false;
    if toks.get(i).map(is_chapter_word).unwrap_or(false) {
        saw_chapter_word = true;
        i += 1;
    } else if toks.get(i).map(is_verse_word).unwrap_or(false) {
        saw_verse_word = true;
        i += 1;
    }
    let mut first = read_number(toks, i)?;

    // A shared name ("Corinthians 5") does not say which book.
    let book = b.book?;

    // Abbreviations and common words need a digit or a chapter/verse word to be trusted.
    if (b.abbrev_only || b.common_word) && !first.digits && !saw_chapter_word && !saw_verse_word {
        if b.abbrev_only || !spoken_as_book(opts, toks, bi, book, first) {
            return None;
        }
        conf -= 0.1;
        notes.push("book name that is also a word");
    }
    // An abbreviation may be followed by a period ("Matt. 5:9").
    let mut after = b.end;
    if toks.get(after).map(|t| t.is_punct('.')).unwrap_or(false)
        && toks[after].start == toks[b.end - 1].end
    {
        after += 1;
    }
    if b.abbrev_only
        && toks
            .get(after)
            .map(|t| t.start > toks[after - 1].end + 1)
            .unwrap_or(false)
    {
        return None;
    }

    let vers = opts.versification;
    let single = vers.is_single_chapter(book);
    let chapters = vers.chapter_count(book) as u16;
    if chapters == 0 {
        return None;
    }
    // "Psalm one thirty nine" is Psalm 139: Psalm 1 has no verse 39.
    if book == PSALMS && first.value == 1 && !first.digits && !first.ordinal && !saw_verse_word {
        if let Some(m) = read_number(toks, first.next)
            .filter(|m| !m.digits && !m.ordinal && (10..=50).contains(&m.value))
        {
            first.value = 100 + m.value;
            first.next = m.next;
        }
    }

    let mut chapter: u16;
    let mut verse: Option<u16> = None;
    let mut next: usize;

    if saw_verse_word {
        // "Jude verse 3". For multi-chapter books "John verse 3" is not a reference.
        if single {
            chapter = 1;
            verse = Some(first.value as u16);
            next = first.next;
        } else {
            return None;
        }
    } else {
        let v = first.value;
        if single && !saw_chapter_word {
            // "Jude 3" = Jude 1:3; "Jude 1:3" too.
            let sep = toks.get(first.next).filter(|t| {
                (t.is_punct(':') || t.is_punct('.')) && t.start == toks[first.next - 1].end
            });
            if v == 1 && sep.is_some() {
                if let Some(m) = read_number(toks, first.next + 1) {
                    chapter = 1;
                    verse = Some(m.value as u16);
                    next = m.next;
                } else {
                    chapter = 1;
                    verse = Some(1);
                    next = first.next;
                }
            } else {
                chapter = 1;
                verse = Some(v as u16);
                next = first.next;
            }
        } else {
            chapter = v as u16;
            next = first.next;
            // joined numbers: "John 316"
            if chapter > chapters
                && opts.split_joined_numbers
                && first.digits
                && toks[first.next - 1].text.len() >= 3
            {
                let s = toks[first.next - 1].text.clone();
                let mut split = None;
                for cut in 1..s.len() {
                    let c: u16 = s[..cut].parse().unwrap_or(0);
                    let vv: u16 = s[cut..].parse().unwrap_or(0);
                    if c >= 1
                        && c <= chapters
                        && vv >= 1
                        && vv <= vers.verse_count(book, c)
                        && !s[cut..].starts_with('0')
                    {
                        split = Some((c, vv));
                        break;
                    }
                }
                if let Some((c, vv)) = split {
                    chapter = c;
                    verse = Some(vv);
                    conf -= 0.2;
                    notes.push("joined chapter and verse");
                }
            }
        }
    }

    if chapter < 1 || chapter > chapters {
        return None;
    }
    if let Some(vv) = verse {
        if vv < 1 || vv > vers.verse_count(book, chapter) {
            return None;
        }
    }

    // Separator or verse word after the chapter.
    let mut end_chapter = chapter;
    let mut end_verse: Option<u16>;
    let mut extra: Vec<Point> = Vec::new();
    let mut chapter_range_end: Option<u16> = None;
    let mut clamped = false;

    if verse.is_none() {
        let mut j = next;
        let mut sep_kind = 0; // 1 colon/dot, 2 verse word, 3 comma, 4 space
        if let Some(t) = toks.get(j) {
            if t.is_punct(':') {
                sep_kind = 1;
                j += 1;
            } else if t.is_punct('.') {
                // "3.16": only if glued on both sides and followed by digits
                if t.start == toks[j - 1].end
                    && toks.glued(j + 1).is_some_and(|n| n.kind == TK::Num)
                {
                    sep_kind = 1;
                    j += 1;
                }
            } else if is_verse_word(t) {
                sep_kind = 2;
                j += 1;
            } else if t.is_punct(',') {
                if toks.get(j + 1).map(is_verse_word).unwrap_or(false) {
                    sep_kind = 2;
                    j += 2;
                } else if read_number(toks, j + 1).map(|n| n.digits).unwrap_or(false)
                    && !starts_book_again(toks, j + 1)
                {
                    sep_kind = 3;
                    j += 1;
                }
            } else if t.is_word("and") && toks.get(j + 1).map(is_verse_word).unwrap_or(false) {
                sep_kind = 2;
                j += 2;
            } else if t.is_word("and") && !single && verse.is_none() {
                // "Micah 6 and 8": a verse only when the number cannot be a chapter.
                if let Some(m) = read_number(toks, j + 1) {
                    if m.value as usize > vers.chapter_count(book)
                        && (m.value as u16) <= vers.verse_count(book, chapter)
                    {
                        sep_kind = 5;
                        j += 1;
                    }
                }
            } else if (t.kind == TK::Num
                || (t.kind == TK::Word
                    && read_number(toks, j).map(|n| !n.ordinal).unwrap_or(false)))
                && !starts_book_again(toks, j)
            {
                // space-separated "Matthew 5 44"
                sep_kind = 4;
            }
            // "starting in verse 3", "beginning at verse 3"
            if sep_kind == 0 {
                let mut k = j;
                let mut skipped = 0;
                while let Some(w) = toks.get(k) {
                    if w.kind == TK::Word
                        && matches!(
                            w.text.as_str(),
                            "starting"
                                | "beginning"
                                | "begin"
                                | "start"
                                | "in"
                                | "at"
                                | "from"
                                | "the"
                        )
                        && skipped < 3
                    {
                        k += 1;
                        skipped += 1;
                    } else {
                        break;
                    }
                }
                if skipped > 0 && toks.get(k).map(is_verse_word).unwrap_or(false) {
                    sep_kind = 2;
                    j = k + 1;
                }
            }
        }
        if sep_kind != 0 {
            if let Some(m) = read_number(toks, j) {
                let vv = m.value as u16;
                let ok_digits = sep_kind != 4 || m.digits || !m.ordinal;
                // A space-separated second number that is followed by more digits is not a verse.
                if ok_digits && vv >= 1 && vv <= vers.verse_count(book, chapter) {
                    verse = Some(vv);
                    next = m.next;
                    if sep_kind == 3 || sep_kind == 4 {
                        conf -= 0.03;
                    }
                } else if sep_kind == 1 || sep_kind == 2 {
                    // "John 3:99" doesn't exist: reject the whole reference.
                    return None;
                }
            }
        }
    }
    end_verse = verse;

    // Verse tail (ranges and lists), or chapter ranges.
    if let Some(fv) = verse {
        let run = read_verse_tail(toks, next, book, chapter, fv, vers);
        end_verse = Some(run.last);
        end_chapter = run.last_chapter;
        extra = run.extra;
        next = run.next;
        clamped |= run.clamped;
        let _ = run.ranged;
    } else if toks.get(next).map(|t| t.is_dash()).unwrap_or(false) && verse.is_none() && !single {
        // A hyphen can stand for the colon: "Matthew 5-9-12".
        let dash_next = next + 1;
        let m = read_number(toks, dash_next).filter(|m| m.digits);
        let three = m
            .map(|m| {
                toks.get(m.next).map(|t| t.is_dash()).unwrap_or(false)
                    && read_number(toks, m.next + 1)
                        .map(|x| x.digits)
                        .unwrap_or(false)
            })
            .unwrap_or(false);
        let beyond_chapters = m
            .map(|m| m.value as usize > vers.chapter_count(book))
            .unwrap_or(false);
        if let (Some(m), true) = (m, three || beyond_chapters) {
            let v2 = m.value as u16;
            if v2 >= 1 && v2 <= vers.verse_count(book, chapter) {
                verse = Some(v2);
                let run = read_verse_tail(toks, m.next, book, chapter, v2, vers);
                end_verse = Some(run.last);
                end_chapter = run.last_chapter;
                extra = run.extra;
                next = run.next;
                clamped |= run.clamped;
                conf -= 0.1;
                notes.push("hyphen as chapter-verse separator");
            } else if !three && m.value > chapter as u32 && m.value <= 200 {
                // Chapter range past the book's end (e.g. "Genesis 48-55", where 55 is also > verse count of ch 48).
                clamped = true;
                if chapters > chapter {
                    chapter_range_end = Some(chapters);
                }
                next = m.next;
            }
        } else if let Some((conn, k)) = read_connector(toks, next) {
            if conn == Conn::Range {
                let mut kk = k;
                if toks.get(kk).map(is_chapter_word).unwrap_or(false) {
                    kk += 1;
                }
                if let Some(m) = read_number(toks, kk) {
                    if m.value > chapter as u32 && m.value <= 200 {
                        let c2 = m.value as u16;
                        if c2 <= chapters {
                            chapter_range_end = Some(c2);
                            next = m.next;
                        } else {
                            clamped = true;
                            if chapters > chapter {
                                chapter_range_end = Some(chapters);
                            }
                            next = m.next;
                        }
                    }
                }
            }
        }
    } else if let Some((conn, k)) = read_connector(toks, next) {
        // chapter range: "Genesis 1-3", "Genesis chapters 1 through 3"
        if conn == Conn::Range {
            let mut kk = k;
            if toks.get(kk).map(is_chapter_word).unwrap_or(false) {
                kk += 1;
            }
            if let Some(m) = read_number(toks, kk) {
                if m.value > chapter as u32 && m.value <= 200 {
                    let c2 = m.value as u16;
                    if c2 <= chapters {
                        chapter_range_end = Some(c2);
                        next = m.next;
                    } else {
                        clamped = true;
                        if chapters > chapter {
                            chapter_range_end = Some(chapters);
                        }
                        next = m.next;
                    }
                }
            }
        }
    }

    let start_point = Point { chapter, verse };
    let end_point = if let Some(c2) = chapter_range_end {
        Point {
            chapter: c2,
            verse: None,
        }
    } else {
        Point {
            chapter: end_chapter,
            verse: end_verse,
        }
    };
    let reference = format_reference(book, start_point, end_point, &extra);
    let start = toks[bi].start;
    let end = toks[next - 1].end;
    if verse.is_none() && chapter_range_end.is_none() {
        conf -= 0.05;
    }
    if clamped {
        conf -= 0.15;
        notes.push("clamped");
    }
    let r = Reference {
        reference,
        book: book_name(book).to_string(),
        book_number: book + 1,
        start_point,
        end_point,
        extra,
        start,
        end,
        text: text[start..end].to_string(),
        confidence: conf.clamp(0.0, 1.0),
        kind: Kind::Explicit,
        time,
        clamped,
        note: notes.join(", "),
        alternatives: Vec::new(),
    };
    Some((r, next))
}

/// A book named after a continuation: "verse 20 in Jude", "verse 11 in chapter 11 of Hebrews",
/// "chapter 12 of Hebrews", "verse 3 back in Genesis chapter 4".
/// Returns (book, chapter if named, next token).
pub(crate) fn book_after(
    toks: &Toks,
    i: usize,
    vers: Versification,
) -> Option<(usize, Option<u16>, usize)> {
    let mut k = i;
    let mut skipped = 0;
    let mut saw_prep = false;
    while let Some(w) = toks.get(k) {
        if w.kind == TK::Word
            && matches!(
                w.text.as_str(),
                "in" | "of"
                    | "back"
                    | "there"
                    | "here"
                    | "over"
                    | "from"
                    | "the"
                    | "book"
                    | "gospel"
                    | "with"
                    | "me"
                    | "us"
            )
            && skipped < 4
        {
            if w.text == "in" || w.text == "of" || w.text == "from" {
                saw_prep = true;
            }
            k += 1;
            skipped += 1;
        } else if w.is_punct(',') && skipped < 4 {
            k += 1;
            skipped += 1;
        } else {
            break;
        }
    }
    if !saw_prep || skipped == 0 {
        return None;
    }
    // Optional "chapter N" before the book: "verse 11 in chapter 11 of Hebrews"
    let mut chapter = None;
    if toks.get(k).map(is_chapter_word).unwrap_or(false) {
        let n = read_number(toks, k + 1)?;
        chapter = Some(n.value as u16);
        k = n.next;
        let mut s2 = 0;
        while let Some(w) = toks.get(k) {
            if w.kind == TK::Word
                && matches!(w.text.as_str(), "of" | "in" | "the" | "book" | "gospel")
                && s2 < 3
            {
                k += 1;
                s2 += 1;
            } else {
                break;
            }
        }
    }
    let b = match_book(toks, k)?;
    let book = b.book?;
    if b.abbrev_only {
        return None;
    }
    let mut next = b.end;
    // "in Matthew chapter 1" / "in Luke 10"
    if chapter.is_none() {
        let mut q = next;
        if toks.get(q).map(is_chapter_word).unwrap_or(false) {
            q += 1;
        }
        if let Some(n) = read_number(toks, q) {
            if n.digits || !n.ordinal {
                let c = n.value as u16;
                if c >= 1 && c <= vers.chapter_count(book) as u16 {
                    chapter = Some(c);
                    next = n.next;
                }
            }
        }
    }
    if let Some(c) = chapter {
        if c > vers.chapter_count(book) as u16 {
            return None;
        }
    }
    if chapter.is_none() && vers.is_single_chapter(book) {
        chapter = Some(1);
    }
    Some((book, chapter, next))
}

/// The chapter named right after a verse: "verse 23 with me in chapter 4", "verse 12,
/// chapter 5", "verse 7 of 18", "verse 2 here in 15".
pub(crate) fn chapter_after_verse(toks: &Toks, i: usize) -> Option<(u16, usize)> {
    let mut k = i;
    let mut placed = false;
    while let Some(w) = toks.get(k) {
        let filler = w.kind == TK::Word
            && matches!(
                w.text.as_str(),
                "in" | "of" | "with" | "me" | "us" | "there" | "here" | "back" | "the"
            );
        if !(w.is_punct(',') || filler) || k - i >= 4 {
            break;
        }
        placed = w.is_word("in") || w.is_word("of");
        k += 1;
    }
    let bare = !toks.get(k).map(is_chapter_word).unwrap_or(false);
    let n = read_number(toks, if bare { k } else { k + 1 })?;
    // Without the word "chapter" only digits right after "in" or "of" will do.
    if (bare && !(placed && n.digits && !n.ordinal)) || !(1..=150).contains(&n.value) {
        return None;
    }
    Some((n.value as u16, n.next))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_word_the_rules_look_for_is_known() {
        for source in [include_str!("detect.rs"), include_str!("session.rs")] {
            let rules = source.split("#[cfg(test)]").next().unwrap();
            for line in rules.lines() {
                let line = line.split("//").next().unwrap().trim();
                if line.starts_with("#[") {
                    continue;
                }
                for word in line.split('"').skip(1).step_by(2) {
                    if !word.is_empty() && word.chars().all(|c| c.is_ascii_lowercase()) {
                        assert!(
                            KNOWN_WORDS.contains(&word),
                            "\"{word}\" is not in KNOWN_WORDS"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn what_a_word_may_become() {
        for word in ["says", "say", "David", "it", "looks"] {
            assert!(never_known(word), "{word}");
        }
        // sixteen, through, there, verses, and, hebrews, eighteen, psalms, in; and marks.
        for word in [
            "six", "thr", "the", "Verse", "a", "He", "eight", "Psal", "I", "", "-", "28",
        ] {
            assert!(!never_known(word), "{word}");
        }
    }
}
