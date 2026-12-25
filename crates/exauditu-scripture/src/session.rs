//! Following a sermon as it is spoken: which passage a bare "verse 17" or
//! "chapter 4" means.
//!
//! The session remembers every passage (a book and chapter) named so far. The one
//! named and read most is the *anchor*, the sermon's main passage; it lasts the whole
//! sermon. The others are side passages and fade after the continuation window. A
//! bare verse or chapter goes to the passage that fits best: the anchor, unless a side
//! passage was in use moments ago. The runner-up is given as an alternative.
//!
//! A book named again and again without a number counts too. If no chapter of it is
//! known, a bare chapter goes to it, and a bare verse gets no answer unless the book has
//! only one chapter: a verse of some other book would be wrong, and a chapter a guess.
//!
//! Nothing here looks at later speech. When a phrase may not be over ("verse 4" with
//! nothing after it yet), the session waits for the next words before answering.

use crate::books::book_name;
use crate::detect::*;
use crate::early::outlook;
use crate::text::BibleText;
use crate::versification::Versification;
use std::collections::VecDeque;
use std::sync::Arc;

// The weights below were chosen on sermon transcripts kept apart from the ones used to
// measure the detector.

/// How much being named and read most counts for a passage.
const MAIN: f32 = 1.0;
/// How much being in use just now counts, and how many seconds until that has mostly worn off.
const RECENT: f32 = 1.5;
const RECENT_SECS: f32 = 40.0;
/// The verse asked for is the last one or up to three further on.
const NEAR: f32 = 0.2;
/// The same three for a bare chapter, which only needs a book.
const BOOK_MAIN: f32 = 0.6;
const BOOK_RECENT: f32 = 1.2;
const BOOK_RECENT_SECS: f32 = 30.0;
/// The chapter asked for has been named in this book before.
const BOOK_KNOWN: f32 = 0.4;
/// The book was named earlier in the same sentence.
const SAME_SENTENCE: f32 = 1.0;
/// Share of the other chapters of its book that counts towards a chapter being the anchor.
const REST_OF_BOOK: f32 = 0.3;
/// What a continuation adds to its passage; naming it in full adds 1.
const CONTINUED: f32 = 0.4;
/// What each stretch of words read aloud adds, and the most it can add.
const READ: f32 = 0.1;
const READ_MOST: f32 = 3.0;
/// Words heard are a passage being read when those shared with a verse weigh this much and are this share of them.
const FIT_WEIGHT: f32 = 2.5;
const FIT_SHARE: f32 = 0.45;
/// What each time a book is named without a number adds to it, how many times are free,
/// and the most it can add.
const SAID: f32 = 0.5;
const SAID_FREE: f32 = 2.0;
const SAID_MOST: f32 = 5.0;
/// The share of it that goes to the chapter of the book last used, at the least.
const SAID_LATEST: f32 = 0.5;
/// A book named in the same phrase outweighs everything else.
const NAMED: f32 = 10.0;
/// A name and its number are in the same phrase when at most this many words apart.
const PHRASE_WORDS: usize = 6;

/// When something was said: its place in the text, and its time if known.
#[derive(Debug, Clone, Copy)]
struct Mark {
    pos: usize,
    time: Option<f64>,
}

/// A chapter named so far.
#[derive(Debug, Clone)]
struct Passage {
    book: usize,
    chapter: u16,
    /// How much it has been named.
    named: f32,
    /// How much of it has been heard read aloud.
    read: f32,
    /// When it was last named, continued or read.
    last: Mark,
    /// Order of last use, for passages used at the same moment.
    turn: usize,
    /// The verse last named or read.
    verse: Option<u16>,
}

/// How often a book has been named without a number.
#[derive(Debug, Clone)]
struct Said {
    book: usize,
    times: f32,
    last: Mark,
}

/// A book named without a number, waiting for one in the same phrase.
#[derive(Debug, Clone)]
struct Hint {
    books: Vec<usize>,
    end: usize,
}

/// What a continuation asks for, once the book and chapter are supplied.
struct Reading {
    book: usize,
    start: Point,
    end: Point,
    extra: Vec<Point>,
    next: usize,
    clamped: bool,
    score: f32,
    /// The turn its passage was last used in.
    turn: usize,
    /// Its passage, or its book for a bare chapter, is the anchor's.
    anchor: bool,
}

/// A book a bare "chapter N" may be in.
struct Choice {
    book: usize,
    score: f32,
    turn: usize,
    last: Mark,
    anchor: bool,
}

/// Finds references in speech as it arrives. Made by [`Detector::session`].
///
/// Push each piece of the transcript in order; every call returns the references that
/// are now certain. Each answer depends only on what was said before it and on the
/// rest of its own phrase. If a piece ends in the middle of what may be a reference,
/// it is held until the next piece, or until [`Session::flush`].
pub struct Session {
    opts: Options,
    bible: Option<Arc<BibleText>>,
    text: String,
    toks: Vec<Tok>,
    times: Vec<Option<f64>>,
    /// The first token not yet settled.
    at: usize,
    passages: Vec<Passage>,
    turn: usize,
    hint: Option<Hint>,
    /// Books named without a number, the latest last. One passing name counts for
    /// nothing while a passage is in play; a name that keeps coming back does.
    said: Vec<Said>,
    /// The last words heard, for telling what is being read.
    heard: VecDeque<u32>,
    since_check: usize,
}

/// "The psalmist says in verse 3" names the book as well as "Psalms" does.
pub(crate) const PSALMS: usize = 18;
/// Like the Psalms, often spoken of as a whole; it says nothing of the passage in use.
const PROVERBS: usize = 19;

/// Words compared at a time when listening for a passage being read.
const HEARD: usize = 14;

impl Session {
    pub(crate) fn new(opts: Options, bible: Option<Arc<BibleText>>) -> Self {
        // The text is numbered as in English Bibles.
        let bible = bible.filter(|_| opts.versification == Versification::English);
        Session {
            opts,
            bible,
            text: String::new(),
            toks: Vec::new(),
            times: Vec::new(),
            at: 0,
            passages: Vec::new(),
            turn: 0,
            hint: None,
            said: Vec::new(),
            heard: VecDeque::new(),
            since_check: 0,
        }
    }

    /// Add a piece of the transcript with its start time.
    pub fn push(&mut self, segment: &TimedSegment) -> Vec<Reference> {
        self.add(&segment.text, Some(segment.start));
        self.settle(false, self.toks.len())
    }

    /// Add a piece of text without a time. Use times or not throughout a session.
    pub fn push_text(&mut self, text: &str) -> Vec<Reference> {
        self.add(text, None);
        self.settle(false, self.toks.len())
    }

    /// Settle anything held at the end of the text so far: call it at a long pause,
    /// and when the sermon is over. The session can go on afterwards.
    pub fn flush(&mut self) -> Vec<Reference> {
        self.settle(true, self.toks.len())
    }

    /// A short pause: settle what is held if it is complete, which a chapter alone is not
    /// ("John three", and after a breath "sixteen"). Complete is: every passage held names a
    /// verse, and nothing after it may go on with it, as "through" would. Otherwise nothing
    /// changes, and [`Session::flush`] settles it if the pause goes on.
    pub fn flush_verse(&mut self) -> Vec<Reference> {
        let held = self.preview(None);
        let complete = held.iter().all(|r| r.start_point.verse.is_some())
            && held.last().is_some_and(|last| {
                let after = self.toks.iter().filter(|t| t.start >= last.end);
                after
                    .clone()
                    .all(|t| matches!(t.kind, TK::Punct('.' | '?' | '!')))
            });
        if complete {
            self.flush()
        } else {
            Vec::new()
        }
    }

    /// The next word has begun, but a speech engine may still add to it. Returns what that
    /// already makes certain: after "John three sixteen", "say" is enough, whether it
    /// becomes "says" or not. Push the word when it is whole, as always. The answers are the
    /// same as without this, only sooner.
    pub fn next_begins(&mut self, begun: &str) -> Vec<Reference> {
        if !never_known(begun) {
            return Vec::new();
        }
        let (toks, text) = (self.toks.len(), self.text.len());
        self.add(begun, None);
        let out = self.settle(false, toks);
        self.toks.truncate(toks);
        self.times.truncate(toks);
        self.text.truncate(text);
        out
    }

    /// What the words held so far would give if nothing more were said, without settling
    /// anything: "John three" is John 3 until "sixteen" follows. `growing` is the next word as
    /// far as it has been heard, which a speech engine may still add to.
    ///
    /// Each comes with its confidence lowered to how likely it is to stand as it is, which
    /// depends on what has been heard after it; [`Reference::note`] names what that was. For
    /// live use: act on these at once, and replace them with what [`Session::push`] or
    /// [`Session::flush`] returns for the same place in the text.
    pub fn preview(&mut self, growing: Option<&TimedSegment>) -> Vec<Reference> {
        let (toks, text) = (self.toks.len(), self.text.len());
        if let Some(word) = growing {
            self.add(&word.text, Some(word.start));
        }
        let grows = self.toks.len() > toks;
        let mut out = Vec::new();
        let all = std::mem::take(&mut self.toks);
        let view = Toks::new(&all);
        let mut i = self.at;
        while i < all.len() {
            let book = match_book(&view, i);
            let found = match &book {
                Some(b) => parse_explicit(&self.opts, &self.text, &view, self.times[i], i, b),
                None => self.continuation(&view, i).map(|(r, next, _)| (r, next)),
            };
            i = match (found, book) {
                (Some((mut r, next)), _) => {
                    let outlook = outlook(&r, &all, next, grows);
                    r.confidence *= outlook.stands();
                    r.note = outlook.name().into();
                    out.push(r);
                    next
                }
                (None, Some(b)) => b.end,
                (None, None) => i + 1,
            };
        }
        self.toks = all;
        self.toks.truncate(toks);
        self.times.truncate(toks);
        self.text.truncate(text);
        out
    }

    /// The place in the text up to which everything is settled. What [`Session::preview`]
    /// gave before it is either among the references returned, or was none after all.
    pub fn settled_to(&self) -> usize {
        self.toks.get(self.at).map_or(self.text.len(), |t| t.start)
    }

    /// Everything pushed so far, each piece on its own line. [`Reference::start`] and
    /// [`Reference::end`] are offsets into this.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The sermon's main passage as worked out so far: the book and chapter named and
    /// read most, such as "Romans 8".
    pub fn anchor(&self) -> Option<String> {
        let p = &self.passages[self.anchor_index()?];
        Some(format!("{} {}", display_book(p.book), p.chapter))
    }

    fn add(&mut self, piece: &str, time: Option<f64>) {
        if !self.text.is_empty() {
            self.text.push('\n');
        }
        let base = self.text.len();
        self.text.push_str(piece);
        for mut tok in tokenize(piece) {
            tok.start += base;
            tok.end += base;
            self.toks.push(tok);
            self.times.push(time);
        }
    }

    /// Settle the tokens before `end`. Those from there on are only looked at.
    fn settle(&mut self, all: bool, end: usize) -> Vec<Reference> {
        let mut out = Vec::new();
        let toks = std::mem::take(&mut self.toks);
        let view = Toks::new(&toks);
        while self.at < end {
            let i = self.at;
            view.reset();
            let book = match_book(&view, i);
            let explicit = book
                .as_ref()
                .and_then(|b| parse_explicit(&self.opts, &self.text, &view, self.times[i], i, b));
            // A named book is settled only when what follows it is known.
            let found = match explicit {
                Some((r, next)) => Some((r, next, true)),
                None if book.is_none() => self.continuation(&view, i),
                None => None,
            };
            if view.ran_out() && !all {
                break;
            }
            self.at = match (found, book) {
                (Some((r, next, keep)), _) => {
                    if keep {
                        self.name(&r, self.mark(&toks, i));
                    }
                    self.hint = None;
                    out.push(r);
                    next
                }
                (None, Some(b)) => {
                    self.mention(&toks, i, &b);
                    for tok in &toks[i..b.end] {
                        self.hear(tok, self.mark(&toks, i));
                    }
                    b.end
                }
                (None, None) => {
                    if toks[i].is_word("psalmist") {
                        self.hint = Some(Hint {
                            books: vec![PSALMS],
                            end: i + 1,
                        });
                    }
                    self.hear(&toks[i], self.mark(&toks, i));
                    i + 1
                }
            };
        }
        self.toks = toks;
        out
    }

    fn mark(&self, toks: &[Tok], i: usize) -> Mark {
        Mark {
            pos: toks[i].start,
            time: self.times[i],
        }
    }

    /// Seconds from one moment to a later one. Without times, the two windows in the
    /// options say how many characters pass in a second.
    fn since(&self, then: Mark, now: Mark) -> f64 {
        match (then.time, now.time) {
            (Some(a), Some(b)) => b - a,
            _ => {
                now.pos.saturating_sub(then.pos) as f64 * self.opts.continuation_window_secs
                    / self.opts.continuation_window_chars.max(1) as f64
            }
        }
    }

    /// The passage named and read most.
    fn anchor_index(&self) -> Option<usize> {
        let mut best: Option<(usize, f32)> = None;
        for (i, p) in self.passages.iter().enumerate() {
            let rest: f32 = self
                .passages
                .iter()
                .filter(|q| q.book == p.book && q.chapter != p.chapter)
                .map(strength)
                .sum();
            let s = self.weight(p) + REST_OF_BOOK * rest;
            // On a tie the later one: at the start of a sermon there is little to go on.
            if best.is_none_or(|b| s >= b.1) {
                best = Some((i, s));
            }
        }
        best.map(|b| b.0)
    }

    /// Record a reference just made.
    fn name(&mut self, r: &Reference, now: Mark) {
        let (a, b) = (r.start_point.chapter, r.end_point.chapter);
        let last = b.min(a + 7).max(a);
        let n = (last - a + 1) as f32;
        let unit = if r.kind == Kind::Explicit {
            1.0
        } else {
            CONTINUED
        };
        let whole = r.start_point.verse.is_none();
        for chapter in a..=last {
            let verse = if whole {
                None
            } else if chapter == b {
                r.end_point.verse
            } else {
                r.start_point.verse
            };
            // The last passage touched is the one in use: the first chapter of
            // "chapters 5 and 6", the last of "1:1-2:3".
            self.touch(r.book_number - 1, chapter, unit / n, verse, now);
        }
        if whole && last > a {
            self.touch(r.book_number - 1, a, 0.0, None, now);
        }
    }

    fn touch(&mut self, book: usize, chapter: u16, named: f32, verse: Option<u16>, now: Mark) {
        self.turn += 1;
        let turn = self.turn;
        if let Some(i) = self.find(book, chapter) {
            // Said again in the same breath ("Romans 8. Romans 8, verse 1") is not
            // twice the interest.
            let again = self.since(self.passages[i].last, now) < 10.0;
            let p = &mut self.passages[i];
            p.named += if again { named * 0.5 } else { named };
            p.last = now;
            p.turn = turn;
            p.verse = verse.or(p.verse);
        } else {
            self.passages.push(Passage {
                book,
                chapter,
                named,
                read: 0.0,
                last: now,
                turn,
                verse,
            });
        }
    }

    fn find(&self, book: usize, chapter: u16) -> Option<usize> {
        self.passages
            .iter()
            .position(|p| p.book == book && p.chapter == chapter)
    }

    /// A book or a person's name with no number. It never changes the passage by
    /// itself; a chapter or verse later in the same phrase may belong to it.
    fn mention(&mut self, toks: &[Tok], i: usize, b: &BookMatch) {
        if b.abbrev_only || (b.common_word && !toks[i].caps) {
            return;
        }
        let books: Vec<usize> = match (b.book, b.group) {
            (Some(book), _) => vec![book],
            (None, Some(group)) => group.to_vec(),
            (None, None) => return,
        };
        // "in James", "the book of James": back in a passage already in play.
        let placed = i > 0 && matches!(toks[i - 1].text.as_str(), "in" | "of" | "to");
        if placed {
            let now = self.mark(toks, i);
            let latest = (0..self.passages.len())
                .filter(|&k| books.contains(&self.passages[k].book))
                .max_by_key(|&k| self.passages[k].turn);
            if let Some(k) = latest {
                self.passages[k].last = now;
            }
        }
        if let [book] = books[..] {
            // In a sermon on James, "James says" is the book.
            let main = self
                .anchor_index()
                .is_some_and(|a| self.passages[a].book == book);
            let counts =
                book != PSALMS && book != PROVERBS && (main || names_the_book(toks, i, book));
            self.say(book, counts, self.mark(toks, i));
        }
        self.hint = Some(Hint { books, end: b.end });
    }

    fn say(&mut self, book: usize, counts: bool, now: Mark) {
        let old = self.said.iter().position(|s| s.book == book);
        let mut s = old.map(|k| self.said.remove(k)).unwrap_or(Said {
            book,
            times: 0.0,
            last: now,
        });
        if counts {
            // Said twice in a breath is not twice the interest.
            let again = s.times > 0.0 && self.since(s.last, now) < 10.0;
            s.times += if again { 0.5 } else { 1.0 };
        }
        s.last = now;
        self.said.push(s);
    }

    /// What naming a book again and again, without a number, adds to it.
    fn repeated(&self, book: usize) -> f32 {
        let times = self
            .said
            .iter()
            .find(|s| s.book == book)
            .map_or(0.0, |s| s.times);
        (SAID * (times - SAID_FREE)).clamp(0.0, SAID_MOST)
    }

    /// How fresh a book is that was last used `then`: the last bare name counts too, if
    /// the sermon keeps naming it.
    fn freshest(&self, book: usize, then: Option<Mark>, now: Mark) -> f32 {
        let used = then.map_or(f32::INFINITY, |t| self.since(t, now) as f32);
        if self.repeated(book) == 0.0 {
            return used;
        }
        let said = self.said.iter().find(|s| s.book == book);
        said.map_or(used, |s| used.min(self.since(s.last, now) as f32))
    }

    /// How much a passage has been named and read. Its book's bare names count most for
    /// the chapter the sermon has spent most on, and less for the others.
    fn weight(&self, p: &Passage) -> f32 {
        let most = self
            .passages
            .iter()
            .filter(|q| q.book == p.book)
            .map(strength)
            .fold(0.01, f32::max);
        let mut share = strength(p) / most;
        if !self
            .passages
            .iter()
            .any(|q| q.book == p.book && q.turn > p.turn)
        {
            share = share.max(SAID_LATEST);
        }
        strength(p) + self.repeated(p.book) * share
    }

    /// Books named again and again of which no chapter has been given.
    fn chapterless(&self) -> impl Iterator<Item = (usize, f32)> + '_ {
        self.said
            .iter()
            .map(|s| (s.book, self.repeated(s.book)))
            .filter(|&(b, w)| w > 0.0 && !self.passages.iter().any(|p| p.book == b))
    }

    /// The books named earlier in the same sentence, however far back.
    fn in_sentence(&self, toks: &Toks, i: usize) -> &[usize] {
        match &self.hint {
            Some(h) if !toks.all()[h.end..i].iter().any(ends_phrase) => &h.books,
            _ => &[],
        }
    }

    /// The books a name just said in this phrase stands for.
    fn hinted(&self, toks: &Toks, i: usize) -> Option<Vec<usize>> {
        let h = self.hint.as_ref()?;
        let between = &toks.all()[h.end..i];
        // "look at Acts. Chapter 23", or a few words in the same sentence.
        let near = between.len() <= 1
            || (between.iter().filter(|t| t.kind == TK::Word).count() <= PHRASE_WORDS
                && !between.iter().any(ends_phrase));
        if !near {
            return None;
        }
        // John wrote four other books and Luke one: "John says in chapter 4", said
        // while in 1 John, is 1 John.
        let mut books = h.books.clone();
        for family in AUTHORS {
            if books == [family[0]] {
                let latest = self.passages.iter().max_by_key(|p| p.turn).map(|p| p.book);
                let anchor = self.anchor_index().map(|a| self.passages[a].book);
                for b in [latest, anchor].into_iter().flatten() {
                    if family.contains(&b) {
                        books = vec![b];
                        break;
                    }
                }
            }
        }
        Some(books)
    }

    // ---- Listening for a passage being read ----

    fn hear(&mut self, tok: &Tok, now: Mark) {
        let Some(bible) = self.bible.clone() else {
            return;
        };
        if tok.kind != TK::Word {
            return;
        }
        let Some(w) = bible.word(&tok.text) else {
            return;
        };
        if self.heard.contains(&w) && w != u32::MAX {
            return;
        }
        self.heard.push_back(w);
        if self.heard.len() > HEARD {
            self.heard.pop_front();
        }
        self.since_check += 1;
        if self.since_check < 4 || self.heard.len() < 8 {
            return;
        }
        self.since_check = 0;
        let heard: Vec<u32> = self.heard.iter().copied().collect();
        let mut best: Option<(usize, u16, f32, f32)> = None;
        for (k, p) in self.passages.iter().enumerate() {
            if let Some((v, sum, share)) = bible.fit(p.book, p.chapter, &heard) {
                if best.is_none_or(|b| sum > b.2) {
                    best = Some((k, v, sum, share));
                }
            }
        }
        if let Some((k, v, sum, share)) = best {
            if sum >= FIT_WEIGHT && share >= FIT_SHARE {
                self.turn += 1;
                let p = &mut self.passages[k];
                p.read = (p.read + READ).min(READ_MOST);
                p.last = now;
                p.turn = self.turn;
                p.verse = Some(v);
            }
        }
    }

    // ---- Continuations ----

    /// How well a passage in play suits a bare verse or chapter said now.
    fn score(&self, k: usize, top: f32, verse: Option<u16>, now: Mark) -> f32 {
        let p = &self.passages[k];
        let age = self.since(p.last, now) as f32;
        let mut s = MAIN * self.weight(p) / top.max(0.01) + RECENT * (-age / RECENT_SECS).exp();
        if let (Some(v), Some(l)) = (verse, p.verse) {
            let d = v as i32 - l as i32;
            if (0..=3).contains(&d) {
                s += NEAR;
            }
        }
        s
    }

    /// Passages that a bare number may still mean: the anchor always, the others until
    /// they fade.
    fn in_play(&self, now: Mark) -> Vec<usize> {
        let anchor = self.anchor_index();
        (0..self.passages.len())
            .filter(|&k| {
                Some(k) == anchor
                    || self.since(self.passages[k].last, now) <= self.opts.continuation_window_secs
            })
            .collect()
    }

    /// Continuations: "verse 17", "verses 8 through 13", "chapter 4", "the next
    /// verse", "the previous chapter". Returns the reference, the next token, and
    /// whether it moves the passage in use.
    fn continuation(&self, toks: &Toks, i: usize) -> Option<(Reference, usize, bool)> {
        if toks[i].kind != TK::Word {
            return None;
        }
        if self.opts.relative_verses {
            if let Some(found) = self.relative(toks, i) {
                return Some(found);
            }
        }
        if is_chapter_word(&toks[i]) {
            return self.bare_chapter(toks, i);
        }
        if is_verse_word(&toks[i]) {
            return self.bare_verse(toks, i);
        }
        None
    }

    /// "the next verse", and "the previous chapter" counted from the anchor.
    fn relative(&self, toks: &Toks, i: usize) -> Option<(Reference, usize, bool)> {
        let k = if toks[i].is_word("the") { i + 1 } else { i };
        let step: i32 = match toks.get(k)?.text.as_str() {
            "next" | "following" => 1,
            "previous" | "preceding" | "prior" => -1,
            _ => return None,
        };
        let now = Mark {
            pos: toks[i].start,
            time: self.times[i],
        };
        let vers = self.opts.versification;
        let word = toks.get(k + 1)?;
        if word.is_word("verse") {
            let p = self
                .passages
                .iter()
                .filter(|p| p.verse.is_some())
                .max_by_key(|p| p.turn)?;
            if self.since(p.last, now) > self.opts.continuation_window_secs {
                return None;
            }
            let v = p.verse? as i32 + step;
            if v < 1 || v > vers.verse_count(p.book, p.chapter) as i32 {
                return None;
            }
            let at = Point {
                chapter: p.chapter,
                verse: Some(v as u16),
            };
            let r = self.reading(p.book, at, at, k + 2);
            return Some((
                self.reference(toks, i, &r, 0.7, "relative verse"),
                k + 2,
                true,
            ));
        }
        if !word.is_word("chapter") {
            return None;
        }
        // "the next chapter of your life", "in the next chapter in our story"
        if toks.get(k + 2).is_some_and(|t| {
            t.is_word("of")
                || (t.is_word("in")
                    && toks
                        .get(k + 3)
                        .is_some_and(|t| t.kind == TK::Word && !is_verse_word(t)))
        }) {
            return None;
        }
        let a = &self.passages[self.anchor_index()?];
        let chapter = a.chapter as i32 + step;
        if chapter < 1 || chapter > vers.chapter_count(a.book) as i32 {
            return None;
        }
        let chapter = chapter as u16;
        let at = Point {
            chapter,
            verse: None,
        };
        let mut r = self.reading(a.book, at, at, k + 2);
        // "the previous chapter, in verse 14"
        let mut j = k + 2;
        for _ in 0..2 {
            if toks
                .get(j)
                .is_some_and(|t| t.is_punct(',') || t.is_word("in") || t.is_word("at"))
            {
                j += 1;
            }
        }
        if toks.get(j).is_some_and(is_verse_word) {
            if let Some(n) = read_number(toks, j + 1) {
                if let Some(x) = self.verses_at(toks, n.value, n.next, a.book, chapter) {
                    r = x;
                }
            }
        }
        let next = r.next;
        Some((
            self.reference(toks, i, &r, 0.7, "relative chapter"),
            next,
            false,
        ))
    }

    fn reading(&self, book: usize, start: Point, end: Point, next: usize) -> Reading {
        Reading {
            book,
            start,
            end,
            extra: Vec::new(),
            next,
            clamped: false,
            score: 0.0,
            turn: 0,
            anchor: false,
        }
    }

    /// Verse `v` of a chapter, with any range or list read from `after`.
    fn verses_at(
        &self,
        toks: &Toks,
        v: u32,
        after: usize,
        book: usize,
        chapter: u16,
    ) -> Option<Reading> {
        let vers = self.opts.versification;
        if v < 1 || v > vers.verse_count(book, chapter) as u32 {
            return None;
        }
        let run = read_verse_tail(toks, after, book, chapter, v as u16, vers);
        let mut r = self.reading(
            book,
            Point {
                chapter,
                verse: Some(v as u16),
            },
            Point {
                chapter: run.last_chapter,
                verse: Some(run.last),
            },
            run.next.max(after),
        );
        r.extra = run.extra;
        r.clamped = run.clamped;
        Some(r)
    }

    /// The books a bare "chapter N" may mean, each with its score.
    fn books_for(&self, toks: &Toks, i: usize, now: Mark, chapter: u16) -> Vec<Choice> {
        let vers = self.opts.versification;
        let has =
            |b: usize| !vers.is_single_chapter(b) && chapter as usize <= vers.chapter_count(b);
        let anchor = self.anchor_index();
        let play = self.in_play(now);
        let sum = |b: usize| -> f32 {
            self.passages
                .iter()
                .filter(|p| p.book == b)
                .map(strength)
                .sum::<f32>()
                + self.repeated(b)
        };
        let new: Vec<usize> = self.chapterless().map(|s| s.0).collect();
        let top = play
            .iter()
            .map(|&k| sum(self.passages[k].book))
            .chain(new.iter().map(|&b| sum(b)))
            .fold(0.01, f32::max);
        let mut out: Vec<Choice> = Vec::new();
        for &k in &play {
            let p = &self.passages[k];
            if !has(p.book) {
                continue;
            }
            if let Some(c) = out.iter_mut().find(|c| c.book == p.book) {
                if p.turn > c.turn {
                    c.turn = p.turn;
                    c.last = p.last;
                }
                c.anchor |= Some(k) == anchor;
            } else {
                out.push(Choice {
                    book: p.book,
                    score: 0.0,
                    turn: p.turn,
                    last: p.last,
                    anchor: Some(k) == anchor,
                });
            }
        }
        for c in &mut out {
            let age = self.freshest(c.book, Some(c.last), now);
            c.score = BOOK_MAIN * sum(c.book) / top + BOOK_RECENT * (-age / BOOK_RECENT_SECS).exp();
            if self.find(c.book, chapter).is_some() {
                c.score += BOOK_KNOWN;
            }
        }
        for book in new.into_iter().filter(|&b| has(b)) {
            out.push(Choice {
                book,
                score: BOOK_MAIN * sum(book) / top
                    + BOOK_RECENT * (-self.freshest(book, None, now) / BOOK_RECENT_SECS).exp(),
                turn: 0,
                last: now,
                anchor: false,
            });
        }
        if let Some(books) = self.hinted(toks, i) {
            // "Ezekiel's valley in chapter 37", "Peter says in chapter 2".
            let mut known = false;
            for c in out.iter_mut().filter(|c| books.contains(&c.book)) {
                c.score += NAMED;
                known = true;
            }
            if !known && books.len() == 1 && has(books[0]) {
                out.push(Choice {
                    book: books[0],
                    score: NAMED,
                    turn: self.turn + 1,
                    last: now,
                    anchor: false,
                });
            }
        }
        if out.is_empty() {
            // Nothing to go on but a book named without a number: "We are in Hebrews
            // today. ... In chapter 8".
            if let Some(s) = self.latest_said(now, has) {
                out.push(Choice {
                    book: s.book,
                    score: 0.0,
                    turn: 0,
                    last: s.last,
                    anchor: false,
                });
            }
        }
        out
    }

    /// The book last named without a number, if it suits.
    fn latest_said(&self, now: Mark, suits: impl Fn(usize) -> bool) -> Option<&Said> {
        self.said.iter().rev().find(|s| {
            suits(s.book) && self.since(s.last, now) <= self.opts.continuation_window_secs
        })
    }

    fn bare_chapter(&self, toks: &Toks, i: usize) -> Option<(Reference, usize, bool)> {
        let n = read_number(toks, i + 1)?;
        if n.value < 1 || n.value > 150 {
            return None;
        }
        let chapter = n.value as u16;
        let now = Mark {
            pos: toks[i].start,
            time: self.times[i],
        };
        let vers = self.opts.versification;
        // "chapter 12 of Hebrews", "chapter 8, verse 20 of Luke": the book is named after.
        let mut named = match book_after(toks, n.next, vers) {
            Some((book, None, next)) => Some((book, next)),
            _ => None,
        };
        let after = named.map_or(n.next, |b| b.1);
        // "chapter 2, verse 5", "chapter 2:5", "chapter 1 in verse 3"
        let mut j = after;
        let mut verse = None;
        if toks.get(j).is_some_and(|t| t.is_punct(',')) {
            j += 1;
        }
        if toks
            .get(j)
            .is_some_and(|t| t.is_word("in") || t.is_word("at") || t.is_word("and"))
            && toks.get(j + 1).is_some_and(is_verse_word)
        {
            j += 1;
        }
        if toks.get(j).is_some_and(is_verse_word)
            || (j == after && toks.get(j).is_some_and(|t| t.is_punct(':')))
        {
            verse = read_number(toks, j + 1);
        }
        let mut end = after;
        if let (Some(m), None) = (verse, named) {
            let tail = verse_tail(toks, m, vers);
            if let Some((book, None, next)) = book_after(toks, tail, vers) {
                named = Some((book, next));
                end = next;
            }
        }
        let place = |book: usize| match verse {
            Some(m) => self.verses_at(toks, m.value, m.next, book, chapter),
            None => {
                let at = Point {
                    chapter,
                    verse: None,
                };
                Some(self.reading(book, at, at, after))
            }
        };
        if let Some((book, _)) = named {
            if chapter as usize > vers.chapter_count(book) {
                return None;
            }
            let mut r = place(book)?;
            r.next = r.next.max(end);
            let mut x = self.reference(toks, i, &r, 0.9, "book named after the chapter");
            x.kind = Kind::Explicit;
            return Some((x, r.next, true));
        }
        let found = self
            .books_for(toks, i, now, chapter)
            .into_iter()
            .filter_map(|c| {
                let r = place(c.book)?;
                Some(Reading {
                    score: c.score,
                    turn: c.turn,
                    anchor: c.anchor,
                    ..r
                })
            })
            .collect();
        self.answer(toks, i, found, "chapter continuation", 0.8)
    }

    fn bare_verse(&self, toks: &Toks, i: usize) -> Option<(Reference, usize, bool)> {
        let n = read_number(toks, i + 1)?;
        let v = n.value;
        if !(1..=200).contains(&v) {
            return None;
        }
        let vers = self.opts.versification;
        let now = Mark {
            pos: toks[i].start,
            time: self.times[i],
        };
        let tail = verse_tail(toks, n, vers);
        // The book, and perhaps the chapter, may be named after the verse:
        // "verse 11 in chapter 11 of Hebrews", "verse 4 of Romans 8".
        let mut named: Option<usize> = None;
        for at in [n.next, tail] {
            match book_after(toks, at, vers) {
                Some((book, Some(chapter), next)) => {
                    let mut r = self.verses_at(toks, v, n.next, book, chapter)?;
                    if at == n.next {
                        r = self.verses_at(toks, v, next, book, chapter)?;
                    }
                    r.next = r.next.max(next);
                    let mut x = self.reference(toks, i, &r, 0.9, "book named after the verse");
                    x.kind = Kind::Explicit;
                    let next = r.next;
                    return Some((x, next, true));
                }
                Some((book, None, _)) => {
                    named = Some(book);
                    break;
                }
                None => {}
            }
        }
        // Or only the chapter: "verse 23 with me in chapter 4", "verse 2 here in 15".
        let mut found: Vec<Reading> = Vec::new();
        if named.is_none() {
            for at in [n.next, tail] {
                let Some((chapter, next)) = chapter_after_verse(toks, at) else {
                    continue;
                };
                for c in self.books_for(toks, i, now, chapter) {
                    let from = if at == n.next { next } else { n.next };
                    if let Some(mut r) = self.verses_at(toks, v, from, c.book, chapter) {
                        r.next = r.next.max(next);
                        r.score = c.score;
                        r.turn = c.turn;
                        r.anchor = c.anchor;
                        found.push(r);
                    }
                }
                if !found.is_empty() {
                    return self.answer(toks, i, found, "verse continuation", 0.85);
                }
            }
        }

        let hinted = named.map(|b| vec![b]).or_else(|| self.hinted(toks, i));
        let anchor = self.anchor_index();
        let play = self.in_play(now);
        let top = play
            .iter()
            .map(|&k| self.weight(&self.passages[k]))
            .chain(self.chapterless().map(|s| s.1))
            .fold(0.0, f32::max);
        for &k in &play {
            let p = &self.passages[k];
            let Some(mut r) = self.verses_at(toks, v, n.next, p.book, p.chapter) else {
                continue;
            };
            r.score = self.score(k, top, Some(v as u16), now);
            // A range that runs off the end is a sign of the wrong chapter.
            if r.clamped {
                r.score -= 5.0;
            }
            if self.in_sentence(toks, i).contains(&p.book) {
                r.score += SAME_SENTENCE;
            }
            r.turn = p.turn;
            r.anchor = Some(k) == anchor;
            found.push(r);
        }
        // The book the sermon keeps naming, with no chapter given yet. In a book of one
        // chapter that is enough; in another the verse cannot be placed.
        let mut unplaced = 0.0f32;
        for (book, w) in self.chapterless() {
            let score = MAIN * w / top.max(0.01);
            if !vers.is_single_chapter(book) {
                unplaced = unplaced.max(score);
            } else if let Some(mut r) = self.verses_at(toks, v, n.next, book, 1) {
                let age = self.freshest(book, None, now);
                r.score = score + RECENT * (-age / RECENT_SECS).exp();
                found.push(r);
            }
        }
        if found.is_empty() && unplaced == 0.0 {
            // "Turn to Jude. ... Verse 3", with nothing else in play.
            if let Some(s) = self.latest_said(now, |b| vers.is_single_chapter(b)) {
                found.extend(self.verses_at(toks, v, n.next, s.book, 1));
            }
        }
        if let Some(books) = hinted {
            let mut known = false;
            for r in found.iter_mut().filter(|r| books.contains(&r.book)) {
                r.score += NAMED;
                known = true;
            }
            if !known && books.len() == 1 && vers.is_single_chapter(books[0]) {
                if let Some(mut r) = self.verses_at(toks, v, n.next, books[0], 1) {
                    r.score = NAMED;
                    r.turn = self.turn + 1;
                    found.push(r);
                }
            } else if !known && named.is_some() {
                return None;
            }
        }
        // Better no answer than a verse of the wrong book.
        if unplaced > 0.0 && found.iter().all(|r| r.score < unplaced) {
            return None;
        }
        self.answer(toks, i, found, "verse continuation", 0.85)
    }

    /// Put the readings in order and make the reference: the best one, with the
    /// anchor or the latest other passage as the alternative.
    fn answer(
        &self,
        toks: &Toks,
        i: usize,
        mut found: Vec<Reading>,
        note: &str,
        sure: f32,
    ) -> Option<(Reference, usize, bool)> {
        found.sort_by(|a, b| b.score.total_cmp(&a.score));
        if found.is_empty() {
            return None;
        }
        let first = found.remove(0);
        let mut rest: Vec<Reading> = Vec::new();
        let second = if first.anchor {
            (0..found.len()).max_by_key(|&k| found[k].turn)
        } else {
            found.iter().position(|r| r.anchor)
        };
        if let Some(k) = second {
            rest.push(found.remove(k));
        }
        rest.extend(found);
        rest.truncate(2);
        // Surest when the main passage is also the one last in use.
        let settled = first.anchor && rest.iter().all(|r| r.turn < first.turn);
        let conf = if settled || rest.is_empty() {
            sure
        } else {
            0.7
        };
        let mut r = self.reference(toks, i, &first, conf, note);
        r.alternatives = rest
            .iter()
            .map(|x| Alternative {
                reference: format_reference(x.book, x.start, x.end, &x.extra),
                book: book_name(x.book).to_string(),
                book_number: x.book + 1,
                start_point: x.start,
                end_point: x.end,
                extra: x.extra.clone(),
            })
            .collect();
        Some((r, first.next, true))
    }

    fn reference(&self, toks: &Toks, i: usize, r: &Reading, conf: f32, note: &str) -> Reference {
        let start = toks[i].start;
        let end = toks[r.next - 1].end;
        Reference {
            reference: format_reference(r.book, r.start, r.end, &r.extra),
            book: book_name(r.book).to_string(),
            book_number: r.book + 1,
            start_point: r.start,
            end_point: r.end,
            extra: r.extra.clone(),
            start,
            end,
            text: self.text[start..end].to_string(),
            confidence: if r.clamped { conf - 0.15 } else { conf },
            kind: Kind::Continuation,
            time: self.times[i],
            clamped: r.clamped,
            note: if r.clamped {
                format!("{note}, clamped")
            } else {
                note.to_string()
            },
            alternatives: Vec::new(),
        }
    }
}

/// How much a passage has been named and read.
fn strength(p: &Passage) -> f32 {
    p.named + p.read
}

/// Whether a bare name stands for the book. Many books are named after people who turn
/// up in other stories: those count only when spoken of as a book, "the book of Jonah",
/// "in James".
fn names_the_book(toks: &[Tok], i: usize, book: usize) -> bool {
    if !PEOPLE.contains(&book) {
        return true;
    }
    let before = |n: usize| i.checked_sub(n).map_or("", |k| toks[k].text.as_str());
    before(1) == "in"
        || (before(1) == "of"
            && matches!(
                before(2),
                "book" | "gospel" | "letter" | "epistle" | "prophecy"
            ))
}

/// The end of "14 through 16", before it is known which chapter the verses are in.
fn verse_tail(toks: &Toks, first: Num, vers: Versification) -> usize {
    let first_verse = first.value.clamp(1, 176) as u16;
    read_verse_tail(toks, first.next, PSALMS, 119, first_verse, vers).next
}

fn ends_phrase(t: &Tok) -> bool {
    matches!(t.kind, TK::Punct('.' | '?' | '!' | ';' | ':'))
}

/// Books that bear the name of someone met in other books: Joshua, Ruth, Ezra, Nehemiah,
/// Esther, Job, Isaiah, Jeremiah, Ezekiel, Daniel, Joel, Jonah, Micah, Zechariah,
/// Matthew, Mark, Luke, John, Titus, James.
const PEOPLE: &[usize] = &[
    5, 7, 14, 15, 16, 17, 22, 23, 25, 26, 28, 31, 32, 37, 39, 40, 41, 42, 55, 58,
];

/// Writers of more than one book, the book bearing the name first.
const AUTHORS: &[&[usize]] = &[
    // John, 1-3 John, Revelation
    &[42, 61, 62, 63, 65],
    // Luke, Acts
    &[41, 43],
];
