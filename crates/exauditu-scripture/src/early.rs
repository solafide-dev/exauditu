//! How likely a reading is to stand, before the words after it are known.
//!
//! "John three" may be all, or the start of "John three sixteen". What has been heard so far
//! says a good deal about which: after "John three, verse" more is certain to come, and after
//! "John three sixteen" it seldom does.

use crate::detect::*;

/// What there is to go on. The chances are measured, not guessed: `exauditu-eval early` counts
/// how often each kind of reading was what the plugin settled on, in the words that two speech
/// engines wrote for 13 recordings of sermons. They are (right + 1) / (all + 2), so that a
/// small count is not taken for certainty.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Outlook {
    /// The words say that more is coming: "John three, verse", "verses four", "sixteen through".
    More,
    /// It ends with "twenty" or the like, just heard: often the start of "twenty four".
    Tens,
    /// "verse six of", "verse nine, chapter": its place may be named after it.
    Place,
    /// A chapter whose number has just been heard, and may still grow.
    NewChapter,
    /// A chapter, and no word more.
    Chapter,
    /// A verse whose number has just been heard, and may still grow.
    NewVerse,
    /// A verse, and no word more.
    Verse,
    /// A verse or a chapter with another word after it.
    WentOn,
    /// "John three sixteen to eighteen".
    Range,
}

impl Outlook {
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Outlook::More => "more is coming",
            Outlook::Tens => "ends with a ten",
            Outlook::Place => "a place may follow",
            Outlook::NewChapter => "a chapter, just heard",
            Outlook::Chapter => "a chapter, heard whole",
            Outlook::NewVerse => "a verse, just heard",
            Outlook::Verse => "a verse, heard whole",
            Outlook::WentOn => "another word after it",
            Outlook::Range => "a range",
        }
    }

    /// The share of such readings that stood.
    pub(crate) const fn stands(self) -> f32 {
        match self {
            Outlook::More => 0.03,
            Outlook::Tens => 0.11,
            Outlook::Place => 0.40,
            Outlook::NewChapter => 0.45,
            Outlook::Chapter => 0.60,
            Outlook::NewVerse => 0.92,
            Outlook::Verse => 0.96,
            Outlook::WentOn => 0.97,
            Outlook::Range => 0.96,
        }
    }
}

/// Look at what has been heard after a reading. `next` is the first token after it. With
/// `growing`, the last token of all is a word that may still be added to.
pub(crate) fn outlook(r: &Reference, toks: &[Tok], next: usize, growing: bool) -> Outlook {
    let is = |i: usize, words: &[&str]| {
        toks.get(i).is_some_and(|t| {
            t.kind == TK::Word
                && if growing && i + 1 == toks.len() {
                    words.iter().any(|w| w.starts_with(&t.text))
                } else {
                    words.contains(&t.text.as_str())
                }
        })
    };
    let ranged = r.start_point != r.end_point || !r.extra.is_empty();
    let chapter = r.start_point.verse.is_none();
    let mut at = next;
    while toks.get(at).is_some_and(|t| t.is_punct(',')) {
        at += 1;
    }
    let over = at >= toks.len();
    let last = &toks[next - 1];
    if ranged {
        return Outlook::Range;
    }
    let number = |i: usize| toks.get(i).is_some_and(|t| t.kind == TK::Num) || is(i, NUMBERS);
    if chapter && (is(at, VERSE) || number(at)) {
        return Outlook::More;
    }
    if !chapter {
        let words = &toks[..next];
        let from = words.partition_point(|t| t.start < r.start);
        let plural = words[from..].iter().any(|t| t.is_word("verses"));
        let range = toks.get(at).is_some_and(Tok::is_dash) || is(at, RANGE);
        if range || plural && (over || is(at, &["and"])) {
            return Outlook::More;
        }
    }
    if growing && next == toks.len() && TENS.contains(&last.text.as_str()) {
        return Outlook::Tens;
    }
    if !over {
        return if !chapter && r.kind == Kind::Continuation && is(at, PLACE) {
            Outlook::Place
        } else {
            Outlook::WentOn
        };
    }
    match (growing && next == toks.len(), chapter) {
        (true, true) => Outlook::NewChapter,
        (true, false) => Outlook::NewVerse,
        (false, true) => Outlook::Chapter,
        (false, false) => Outlook::Verse,
    }
}

const VERSE: &[&str] = &["verse", "verses", "starting", "beginning"];
const RANGE: &[&str] = &["through", "thru", "to", "until", "till"];
const PLACE: &[&str] = &["in", "of", "chapter"];
const TENS: &[&str] = &[
    "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety", "hundred",
];
const NUMBERS: &[&str] = &[
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
    "twenty",
    "thirty",
    "forty",
    "fifty",
    "sixty",
    "seventy",
    "eighty",
    "ninety",
    "hundred",
];

#[cfg(test)]
mod tests {
    use crate::{Detector, TimedSegment};

    /// What a preview says of the last reading, and how it is lowered.
    fn hears(whole: &str, growing: Option<&str>) -> (String, String, f32) {
        let mut s = Detector::default().session();
        s.push_text("Romans 8 it says.");
        s.push_text(whole);
        let growing = growing.map(|w| TimedSegment {
            start: 0.0,
            text: w.into(),
        });
        let r = s.preview(growing.as_ref()).pop().expect("a reading");
        (r.reference, r.note, r.confidence)
    }

    #[test]
    fn what_has_been_heard_says_how_likely_a_reading_is_to_stand() {
        for (whole, growing, reference, outlook) in [
            ("John", Some("three"), "John 3", "a chapter, just heard"),
            ("John three", None, "John 3", "a chapter, heard whole"),
            ("John three", Some("ver"), "John 3", "more is coming"),
            ("John three", Some("sixt"), "John 3", "more is coming"),
            ("John three", Some("starting"), "John 3", "more is coming"),
            (
                "John chapter three , verses",
                None,
                "John 3",
                "more is coming",
            ),
            (
                "John three",
                Some("there"),
                "John 3",
                "another word after it",
            ),
            ("John", Some("twenty"), "John 20", "ends with a ten"),
            ("John twenty", None, "John 20", "a chapter, heard whole"),
            ("John three", Some("six"), "John 3:6", "a verse, just heard"),
            (
                "John three sixteen",
                None,
                "John 3:16",
                "a verse, heard whole",
            ),
            (
                "John three sixteen",
                Some("to"),
                "John 3:16",
                "more is coming",
            ),
            (
                "John three verses",
                Some("four"),
                "John 3:4",
                "more is coming",
            ),
            (
                "John three sixteen",
                Some("and"),
                "John 3:16",
                "another word after it",
            ),
            (
                "John three sixteen to",
                Some("eighteen"),
                "John 3:16-18",
                "a range",
            ),
            ("verse", Some("six"), "Romans 8:6", "a verse, just heard"),
            ("verse six", Some("of"), "Romans 8:6", "a place may follow"),
        ] {
            let (r, note, _) = hears(whole, growing);
            assert_eq!(
                (r.as_str(), note.as_str()),
                (reference, outlook),
                "{whole} {growing:?}"
            );
        }
        // It is lowered from what it will be when it is settled: 1 here, and 0.85.
        assert_eq!(hears("John three verse sixteen", None).2, 0.96);
        assert_eq!(hears("verse six", None).2, 0.85 * 0.96);
    }
}
