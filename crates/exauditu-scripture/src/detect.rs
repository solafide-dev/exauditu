//! Finding Bible references in text.

use crate::books::*;
use crate::versification::Versification;
use serde::Serialize;
use std::sync::OnceLock;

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
    /// How long, in seconds, a continuation may follow the reference it
    /// continues. Used when the input has times.
    pub continuation_window_secs: f64,
    /// How far, in characters, a continuation may follow the reference it
    /// continues. Used when the input has no times.
    pub continuation_window_chars: usize,
    /// Report "the next verse" and "the previous verse" as continuations.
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
        Detector { opts }
    }

    /// Find references in plain text.
    pub fn detect(&self, text: &str) -> Vec<Reference> {
        let toks = tokenize(text);
        let times = vec![None; toks.len()];
        self.run(text, &toks, &times)
    }

    /// Find references across timed segments (for example a ChurchKit
    /// transcript). Spans are offsets into the segments joined with a newline.
    /// Returns the joined text and the matches.
    pub fn detect_segments(&self, segments: &[TimedSegment]) -> (String, Vec<Reference>) {
        let mut text = String::new();
        let mut spans = Vec::new();
        for (i, s) in segments.iter().enumerate() {
            if i > 0 {
                text.push('\n');
            }
            let a = text.len();
            text.push_str(&s.text);
            spans.push((a, text.len(), s.start));
        }
        let mut toks = tokenize(&text);
        let mut times = Vec::with_capacity(toks.len());
        let mut si = 0;
        for t in &mut toks {
            while si + 1 < spans.len() && t.start >= spans[si].1 {
                si += 1;
            }
            t.seg_end = spans.get(si).map(|s| s.1).unwrap_or(text.len());
            times.push(spans.get(si).map(|s| s.2));
        }
        let refs = self.run(&text, &toks, &times);
        (text, refs)
    }
}

#[derive(Debug, Clone)]
struct Context {
    book: usize,
    chapter: Option<u16>,
    verse: Option<u16>,
    #[allow(dead_code)]
    tok: usize,
    pos: usize,
    time: Option<f64>,
    from_mention: bool,
}

#[derive(Debug, Clone, PartialEq)]
enum TK {
    Word,
    Num,
    Punct(char),
}

#[derive(Debug, Clone)]
struct Tok {
    kind: TK,
    text: String,
    start: usize,
    end: usize,
    /// End of the segment this token is in (for boundaries).
    seg_end: usize,
    /// Starts with an uppercase letter.
    caps: bool,
}

fn tokenize(text: &str) -> Vec<Tok> {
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
                seg_end: text.len(),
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
                seg_end: text.len(),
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
                seg_end: text.len(),
                caps: false,
            });
        }
    }
    out
}

impl Tok {
    fn is_word(&self, w: &str) -> bool {
        self.kind == TK::Word && self.text == w
    }
    fn is_punct(&self, c: char) -> bool {
        self.kind == TK::Punct(c)
    }
    fn is_dash(&self) -> bool {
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
struct Num {
    value: u32,
    /// Index one past the last token.
    next: usize,
    /// Written in digits.
    digits: bool,
    /// An ordinal ("third", "3rd").
    ordinal: bool,
}

/// Read a cardinal or ordinal number at i, in digits or words.
fn read_number(toks: &[Tok], i: usize) -> Option<Num> {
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
struct BookMatch {
    /// The book, when the name picks one.
    book: Option<usize>,
    /// Candidate books for a shared name ("Corinthians").
    group: Option<&'static [usize]>,
    /// Token one past the name.
    end: usize,
    kind: NameKind,
    abbrev_only: bool,
    common_word: bool,
}

fn ordinal_prefix(toks: &[Tok], i: usize) -> Option<(u8, usize)> {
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
fn match_book(toks: &[Tok], i: usize) -> Option<BookMatch> {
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
    // Longest match first.
    for len in (1..=tbl.max_words).rev() {
        if i + len > toks.len() {
            continue;
        }
        let slice = &toks[i..i + len];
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

/// Does a numbered book name start at i ("1 Corinthians")?
fn starts_book_again(toks: &[Tok], i: usize) -> bool {
    match ordinal_prefix(toks, i) {
        Some((_, used)) => toks
            .get(i + used)
            .map(|n| n.kind == TK::Word && NUMBERED_BASES.contains(&n.text.as_str()))
            .unwrap_or(false),
        None => false,
    }
}

fn is_chapter_word(t: &Tok) -> bool {
    t.kind == TK::Word && matches!(t.text.as_str(), "chapter" | "chapters" | "ch" | "chap")
}

fn is_verse_word(t: &Tok) -> bool {
    t.kind == TK::Word && matches!(t.text.as_str(), "verse" | "verses" | "v" | "vs" | "vv")
}

/// Words that may sit between a book and its numbers: "Romans, the eighth chapter".
fn skip_fillers(toks: &[Tok], mut i: usize) -> usize {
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
fn read_connector(toks: &[Tok], i: usize) -> Option<(Conn, usize)> {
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
fn read_end_of_chapter(toks: &[Tok], i: usize) -> Option<usize> {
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

#[derive(Debug, Clone)]
struct Parsed {
    start: Point,
    end: Point,
    extra: Vec<Point>,
    confidence: f32,
    note: String,
}

fn display_book(book: usize) -> &'static str {
    let n = book_name(book);
    if n == "Psalms" {
        "Psalm"
    } else {
        n
    }
}

fn format_reference(book: usize, p: &Parsed) -> String {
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
    let s = p.start;
    let e = p.end;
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
    for x in &p.extra {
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
struct VerseRun {
    last: u16,
    last_chapter: u16,
    extra: Vec<Point>,
    next: usize,
    ranged: bool,
    clamped: bool,
}

fn read_verse_tail(
    toks: &[Tok],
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
                    && toks.get(nk + 1).map(|t| t.start == c.end).unwrap_or(false)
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

impl Detector {
    /// Parse an explicit reference whose book name starts at token bi.
    fn parse_explicit(
        &self,
        text: &str,
        toks: &[Tok],
        times: &[Option<f64>],
        bi: usize,
        b: &BookMatch,
    ) -> Option<(Reference, usize, Option<Context>)> {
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
        let first = read_number(toks, i)?;

        // A shared name ("Corinthians 5") does not say which book.
        let book = b.book?;

        // Abbreviations and common words need a digit or a chapter/verse word to be trusted.
        if (b.abbrev_only || b.common_word) && !first.digits && !saw_chapter_word && !saw_verse_word
        {
            return None;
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

        let vers = self.opts.versification;
        let single = vers.is_single_chapter(book);
        let chapters = vers.chapter_count(book) as u16;
        if chapters == 0 {
            return None;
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
                    && self.opts.split_joined_numbers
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
                        && toks
                            .get(j + 1)
                            .map(|n| n.kind == TK::Num && n.start == t.end)
                            .unwrap_or(false)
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
        } else if toks.get(next).map(|t| t.is_dash()).unwrap_or(false) && verse.is_none() && !single
        {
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
        let parsed = Parsed {
            start: start_point,
            end: end_point,
            extra,
            confidence: conf,
            note: String::new(),
        };
        let reference = format_reference(book, &parsed);
        let start = toks[bi].start;
        let end = toks[next - 1].end;
        if verse.is_none() && chapter_range_end.is_none() {
            conf -= 0.05;
        }
        if clamped {
            conf -= 0.15;
            notes.push("clamped");
        }
        let _ = parsed.confidence;
        let _ = &parsed.note;
        let r = Reference {
            reference,
            book: book_name(book).to_string(),
            book_number: book + 1,
            start_point,
            end_point,
            extra: parsed.extra.clone(),
            start,
            end,
            text: text[start..end].to_string(),
            confidence: conf.clamp(0.0, 1.0),
            kind: Kind::Explicit,
            time: times[bi],
            clamped,
            note: notes.join(", "),
        };
        let ctx = Context {
            book,
            chapter: Some(if verse.is_some() {
                end_chapter
            } else {
                chapter_range_end.unwrap_or(chapter)
            }),
            verse: end_verse,
            tok: next,
            pos: end,
            time: times[bi],
            from_mention: false,
        };
        Some((r, next, Some(ctx)))
    }
}

/// "of 21", "of chapter 2", "in chapter 4" after a verse number: the chapter is named after the verse.
fn read_of_chapter(
    toks: &[Tok],
    i: usize,
    book: usize,
    vers: Versification,
) -> Option<(u16, usize)> {
    let t = toks.get(i)?;
    if !(t.is_word("of") || t.is_word("in")) {
        return None;
    }
    let mut k = i + 1;
    let mut had_word = false;
    if toks.get(k).map(is_chapter_word).unwrap_or(false) {
        k += 1;
        had_word = true;
    }
    let n = read_number(toks, k)?;
    if !had_word && !n.digits {
        return None;
    }
    let ch = n.value as u16;
    if ch < 1 || ch > vers.chapter_count(book) as u16 {
        return None;
    }
    Some((ch, n.next))
}

/// A book named after a continuation: "verse 20 in Jude", "verse 11 in chapter 11 of Hebrews",
/// "chapter 12 of Hebrews", "verse 3 back in Genesis chapter 4".
/// Returns (book, chapter if named, next token).
fn book_after(toks: &[Tok], i: usize, vers: Versification) -> Option<(usize, Option<u16>, usize)> {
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

/// "verse 23 with me in chapter 4", "verse 12, chapter 5": chapter word right after a verse.
fn chapter_after_verse(toks: &[Tok], i: usize) -> Option<(u16, usize)> {
    let mut k = i;
    let mut skipped = 0;
    while let Some(w) = toks.get(k) {
        let filler = w.kind == TK::Word
            && matches!(
                w.text.as_str(),
                "in" | "of" | "with" | "me" | "us" | "there" | "back"
            );
        if (w.is_punct(',') || filler) && skipped < 4 {
            k += 1;
            skipped += 1;
        } else {
            break;
        }
    }
    if !toks.get(k).map(is_chapter_word).unwrap_or(false) {
        return None;
    }
    let n = read_number(toks, k + 1)?;
    Some((n.value as u16, n.next))
}

impl Detector {
    fn in_window(&self, c: &Context, tok_start: usize, time: Option<f64>) -> bool {
        match (c.time, time) {
            (Some(a), Some(b)) => b - a <= self.opts.continuation_window_secs,
            _ => tok_start.saturating_sub(c.pos) <= self.opts.continuation_window_chars,
        }
    }

    /// Continuations: "verse 17", "verses 8 through 13", "chapter 4", "the next verse".
    fn parse_continuation(
        &self,
        text: &str,
        toks: &[Tok],
        times: &[Option<f64>],
        i: usize,
        ctx: Option<&Context>,
    ) -> Option<(Reference, usize, Option<Context>)> {
        let t = &toks[i];
        if t.kind != TK::Word {
            return None;
        }
        let fallback = Context {
            book: 0,
            chapter: None,
            verse: None,
            tok: i,
            pos: 0,
            time: None,
            from_mention: true,
        };
        let vers = self.opts.versification;
        let have_ctx = ctx.is_some();
        let c = ctx.unwrap_or(&fallback);

        // "the next verse", "the following verse", "the previous verse"
        if self.opts.relative_verses && have_ctx {
            let mut k = i;
            if t.is_word("the") {
                k += 1;
            }
            if let Some(w) = toks.get(k) {
                if w.kind == TK::Word
                    && matches!(
                        w.text.as_str(),
                        "next" | "following" | "previous" | "preceding"
                    )
                {
                    let dir: i32 = if matches!(w.text.as_str(), "next" | "following") {
                        1
                    } else {
                        -1
                    };
                    if let Some(v) = toks.get(k + 1) {
                        if v.is_word("verse") {
                            let (Some(ch), Some(vs)) = (c.chapter, c.verse) else {
                                return None;
                            };
                            if !self.in_window(c, t.start, times[i]) {
                                return None;
                            }
                            let nv = vs as i32 + dir;
                            if nv < 1 || nv > vers.verse_count(c.book, ch) as i32 {
                                return None;
                            }
                            let nv = nv as u16;
                            let next = k + 2;
                            let start = t.start;
                            let end = toks[next - 1].end;
                            let p = Point {
                                chapter: ch,
                                verse: Some(nv),
                            };
                            let parsed = Parsed {
                                start: p,
                                end: p,
                                extra: vec![],
                                confidence: 0.7,
                                note: String::new(),
                            };
                            let r = Reference {
                                reference: format_reference(c.book, &parsed),
                                book: book_name(c.book).to_string(),
                                book_number: c.book + 1,
                                start_point: p,
                                end_point: p,
                                extra: vec![],
                                start,
                                end,
                                text: text[start..end].to_string(),
                                confidence: 0.7,
                                kind: Kind::Continuation,
                                time: times[i],
                                clamped: false,
                                note: "relative verse".into(),
                            };
                            let nc = Context {
                                book: c.book,
                                chapter: Some(ch),
                                verse: Some(nv),
                                tok: next,
                                pos: end,
                                time: times[i],
                                from_mention: false,
                            };
                            return Some((r, next, Some(nc)));
                        }
                    }
                }
            }
        }

        // "chapter N" continuation
        if is_chapter_word(t) {
            if !have_ctx {
                return None;
            }
            let n = read_number(toks, i + 1)?;
            if !self.in_window(c, t.start, times[i]) {
                return None;
            }
            let ch = n.value as u16;
            if ch < 1 || ch > vers.chapter_count(c.book) as u16 {
                return None;
            }
            let mut next = n.next;
            let mut verse: Option<u16> = None;
            let mut end_point = Point {
                chapter: ch,
                verse: None,
            };
            let mut extra = vec![];
            let mut clamped = false;
            // optional verse: "chapter 2, verse 5", "chapter 2 verse 5", "chapter 2:5"
            let mut j = next;
            let mut found = false;
            if let Some(x) = toks.get(j) {
                if x.is_punct(',') && toks.get(j + 1).map(is_verse_word).unwrap_or(false) {
                    j += 2;
                    found = true;
                } else if is_verse_word(x) || x.is_punct(':') {
                    j += 1;
                    found = true;
                }
            }
            if found {
                if let Some(m) = read_number(toks, j) {
                    let vv = m.value as u16;
                    if vv >= 1 && vv <= vers.verse_count(c.book, ch) {
                        verse = Some(vv);
                        let run = read_verse_tail(toks, m.next, c.book, ch, vv, vers);
                        end_point = Point {
                            chapter: run.last_chapter,
                            verse: Some(run.last),
                        };
                        extra = run.extra;
                        clamped = run.clamped;
                        next = run.next;
                    } else {
                        return None;
                    }
                }
            }
            let start_point = Point { chapter: ch, verse };
            let parsed = Parsed {
                start: start_point,
                end: end_point,
                extra: extra.clone(),
                confidence: 0.75,
                note: String::new(),
            };
            let start = t.start;
            let end = toks[next - 1].end;
            let mut conf: f32 = if c.from_mention { 0.7 } else { 0.8 };
            let note = if clamped {
                conf = (conf - 0.15).max(0.0);
                "chapter continuation, clamped".into()
            } else {
                "chapter continuation".into()
            };
            let r = Reference {
                reference: format_reference(c.book, &parsed),
                book: book_name(c.book).to_string(),
                book_number: c.book + 1,
                start_point,
                end_point,
                extra,
                start,
                end,
                text: text[start..end].to_string(),
                confidence: conf,
                kind: Kind::Continuation,
                time: times[i],
                clamped,
                note,
            };
            let nc = Context {
                book: c.book,
                chapter: Some(end_point.chapter),
                verse: end_point.verse,
                tok: next,
                pos: end,
                time: times[i],
                from_mention: false,
            };
            return Some((r, next, Some(nc)));
        }

        // "verse N" / "verses N ..."
        if is_verse_word(t) {
            let n = read_number(toks, i + 1)?;
            // No chapter in view, but the book and chapter may be named after the verse.
            if c.chapter.is_none() || !self.in_window(c, t.start, times[i]) {
                let v = n.value as u16;
                if let Some((b2, Some(ch2), nx)) = book_after(toks, n.next, vers) {
                    if v >= 1 && v <= vers.verse_count(b2, ch2) {
                        let run = read_verse_tail(toks, nx, b2, ch2, v, vers);
                        let next = run.next.max(nx);
                        let start_point = Point {
                            chapter: ch2,
                            verse: Some(v),
                        };
                        let end_point = Point {
                            chapter: run.last_chapter,
                            verse: Some(run.last),
                        };
                        let parsed = Parsed {
                            start: start_point,
                            end: end_point,
                            extra: run.extra.clone(),
                            confidence: 0.9,
                            note: String::new(),
                        };
                        let start = t.start;
                        let end = toks[next - 1].end;
                        let conf = if run.clamped { 0.75 } else { 0.9 };
                        let note = if run.clamped {
                            "book named after the verse, clamped".into()
                        } else {
                            "book named after the verse".into()
                        };
                        let r = Reference {
                            reference: format_reference(b2, &parsed),
                            book: book_name(b2).to_string(),
                            book_number: b2 + 1,
                            start_point,
                            end_point,
                            extra: run.extra,
                            start,
                            end,
                            text: text[start..end].to_string(),
                            confidence: conf,
                            kind: Kind::Explicit,
                            time: times[i],
                            clamped: run.clamped,
                            note,
                        };
                        let nc = Context {
                            book: b2,
                            chapter: Some(run.last_chapter),
                            verse: Some(run.last),
                            tok: next,
                            pos: end,
                            time: times[i],
                            from_mention: false,
                        };
                        return Some((r, next, Some(nc)));
                    }
                }
            }
            let ch = c.chapter?;
            if !have_ctx || !self.in_window(c, t.start, times[i]) {
                return None;
            }
            let v = n.value as u16;
            if v < 1 || v > vers.verse_count(c.book, ch) {
                return None;
            }
            // "verse 3 of chapter 2"? ignore.
            let book_follows = book_after(toks, n.next, vers).is_some();
            let mut ch = ch;
            let mut after = n.next;
            if !book_follows {
                if let Some((ch2, nx)) = read_of_chapter(toks, n.next, c.book, vers) {
                    ch = ch2;
                    after = nx;
                }
            }
            // "verse 23 with me in chapter 4", "Verse 12, chapter 5": the chapter
            // is named right after the verse.
            if !book_follows && (after == n.next || Some(ch) == c.chapter) {
                if let Some((ch2, nx)) = chapter_after_verse(toks, after) {
                    if ch2 >= 1 && ch2 <= vers.chapter_count(c.book) as u16 {
                        ch = ch2;
                        after = nx;
                    }
                }
            }
            if v > vers.verse_count(c.book, ch) {
                return None;
            }
            let mut run = read_verse_tail(toks, after, c.book, ch, v, vers);
            let mut book = c.book;
            let mut rebooked = false;
            if let Some((b2, ch2, nx)) = book_after(toks, run.next, vers) {
                let ch_new = ch2.unwrap_or(if b2 == c.book {
                    ch
                } else if vers.is_single_chapter(b2) {
                    1
                } else {
                    0
                });
                if ch_new >= 1 && v <= vers.verse_count(b2, ch_new) {
                    book = b2;
                    ch = ch_new;
                    run = read_verse_tail(toks, nx, book, ch, v, vers);
                    // keep the span through the named book
                    if run.next < nx {
                        run.next = nx;
                    }
                    rebooked = true;
                }
            }
            let _ = rebooked;
            let next = run.next;
            let start_point = Point {
                chapter: ch,
                verse: Some(v),
            };
            let end_point = Point {
                chapter: run.last_chapter,
                verse: Some(run.last),
            };
            let parsed = Parsed {
                start: start_point,
                end: end_point,
                extra: run.extra.clone(),
                confidence: 0.8,
                note: String::new(),
            };
            let start = t.start;
            let end = toks[next - 1].end;
            // Lower confidence if the verse word is plural but only one number? no.
            let mut conf: f32 = if c.from_mention { 0.7 } else { 0.85 };
            if !n.digits {
                conf -= 0.0;
            }
            let note = if run.clamped {
                conf = (conf - 0.15).max(0.0);
                "verse continuation, clamped".into()
            } else {
                "verse continuation".into()
            };
            let r = Reference {
                reference: format_reference(book, &parsed),
                book: book_name(book).to_string(),
                book_number: book + 1,
                start_point,
                end_point,
                extra: run.extra,
                start,
                end,
                text: text[start..end].to_string(),
                confidence: conf,
                kind: Kind::Continuation,
                time: times[i],
                clamped: run.clamped,
                note,
            };
            let nc = Context {
                book,
                chapter: Some(run.last_chapter),
                verse: Some(run.last),
                tok: next,
                pos: end,
                time: times[i],
                from_mention: false,
            };
            return Some((r, next, Some(nc)));
        }
        None
    }
}

impl Detector {
    fn run(&self, text: &str, toks: &[Tok], times: &[Option<f64>]) -> Vec<Reference> {
        let mut out = Vec::new();
        let mut ctx: Option<Context> = None;
        let mut i = 0;
        while i < toks.len() {
            if let Some(b) = match_book(toks, i) {
                if let Some((r, next, c)) = self.parse_explicit(text, toks, times, i, &b) {
                    if let Some(c) = c {
                        ctx = Some(c);
                    }
                    out.push(r);
                    i = next;
                    continue;
                }
                // A book named without numbers still sets the context, unless it
                // is an ordinary word ("mark", "acts").
                // ...or it is capitalized and is not a person's name ("Acts", "Judges").
                // Only when a chapter or verse follows right away ("look at Acts.
                // Chapter 23"), so a passing mention does not lose later verses.
                let mut f = b.end;
                if toks
                    .get(f)
                    .map(|t| t.kind != TK::Word && t.kind != TK::Num)
                    .unwrap_or(false)
                {
                    f += 1;
                }
                let followed = toks
                    .get(f)
                    .map(|t| is_chapter_word(t) || is_verse_word(t))
                    .unwrap_or(false);
                let caps_common = b.common_word
                    && toks[i].caps
                    && b.book.map(book_name) != Some("Job")
                    && followed;
                if (!b.common_word || caps_common) && !b.abbrev_only {
                    if let Some(book) = b.book {
                        // Naming the book already in view ("Jonah rose...") keeps its chapter.
                        let same = ctx.as_ref().map(|c| c.book == book).unwrap_or(false);
                        let keep_chapter = if same {
                            ctx.as_ref().and_then(|c| c.chapter)
                        } else {
                            None
                        };
                        let keep_verse = if same {
                            ctx.as_ref().and_then(|c| c.verse)
                        } else {
                            None
                        };
                        ctx = Some(Context {
                            book,
                            chapter: if self.opts.versification.is_single_chapter(book) {
                                Some(1)
                            } else {
                                keep_chapter
                            },
                            verse: keep_verse,
                            tok: i,
                            pos: toks[i].start,
                            time: times[i],
                            from_mention: true,
                        });
                    } else if let Some(g) = b.group {
                        if let Some(c) = ctx.as_mut() {
                            if g.contains(&c.book) {
                                c.pos = toks[i].start;
                                c.time = times[i];
                            }
                        }
                    }
                }
                i = b.end;
                continue;
            }
            if let Some((r, next, c)) = self.parse_continuation(text, toks, times, i, ctx.as_ref())
            {
                if let Some(c) = c {
                    ctx = Some(c);
                }
                out.push(r);
                i = next;
                continue;
            }
            i += 1;
        }
        out
    }
}
