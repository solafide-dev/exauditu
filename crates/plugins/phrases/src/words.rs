//! Words as they are compared: lower case, no punctuation, and numbers read as numbers.

/// A word that was said.
#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    /// As compared: "lets".
    pub plain: String,
    /// As it was written: "Let's".
    pub raw: String,
    /// What was written between the word before and this one.
    pub gap: String,
    pub start: f64,
    pub end: f64,
}

/// The words so far, and what has been written after the last of them.
#[derive(Debug, Clone, Default)]
pub struct Words {
    pub list: Vec<Word>,
    tail: String,
}

fn is_apostrophe(c: char) -> bool {
    matches!(c, '\'' | '\u{2019}' | '\u{2018}')
}

impl Words {
    pub fn push(&mut self, text: &str, start: f64, end: f64) {
        self.tail.push(' ');
        let chars: Vec<char> = text.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            if !chars[i].is_alphanumeric() {
                self.tail.push(chars[i]);
                i += 1;
                continue;
            }
            let from = i;
            let mut plain = String::new();
            while i < chars.len() {
                let c = chars[i];
                let next = chars.get(i + 1);
                // Marks inside a word or a number, which are left out: "let's", "1,000".
                let inside = is_apostrophe(c) && next.is_some_and(|n| n.is_alphanumeric())
                    || c == ',' && chars[i - 1].is_ascii_digit() && thousands(&chars[i + 1..]);
                if c.is_alphanumeric() {
                    plain.extend(c.to_lowercase());
                } else if !inside {
                    break;
                }
                i += 1;
            }
            self.list.push(Word {
                plain,
                raw: chars[from..i].iter().collect(),
                gap: std::mem::take(&mut self.tail),
                start,
                end,
            });
        }
    }

    /// Forget the first `n` words.
    pub fn forget(&mut self, n: usize) {
        self.list.drain(..n);
    }

    /// Whether what is written before word `i` ends a phrase. `i` may be one past the last.
    pub fn stop(&self, i: usize) -> bool {
        self.mark(i, &['.', '!', '?', ';', ':', ','])
    }

    /// The same for the end of a sentence.
    pub fn sentence(&self, i: usize) -> bool {
        self.mark(i, &['.', '!', '?'])
    }

    fn mark(&self, i: usize, marks: &[char]) -> bool {
        let gap = self.list.get(i).map_or(&self.tail, |w| &w.gap);
        gap.contains(marks)
    }

    /// Words `from` to `to` as they were written.
    pub fn raw(&self, from: usize, to: usize) -> String {
        let mut out = String::new();
        for (i, w) in self.list[from..to].iter().enumerate() {
            if i > 0 {
                out.push_str(&w.gap);
            }
            out.push_str(&w.raw);
        }
        out.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

/// Whether exactly three digits come next, as after the comma in "1,000".
fn thousands(rest: &[char]) -> bool {
    rest.len() >= 3
        && rest[..3].iter().all(char::is_ascii_digit)
        && !rest.get(3).is_some_and(|c| c.is_alphanumeric())
}

/// A number that was said.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Number {
    pub value: f64,
    /// The word after it.
    pub next: usize,
    /// More words could still belong to it.
    pub open: bool,
}

const SMALL: [&str; 20] = [
    "zero",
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
];
const TENS: [&str; 8] = [
    "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
];

/// Reads the number that begins at word `at`: "342", "three hundred and forty two", and as
/// people say hymn numbers, "three forty two" and "one oh five".
pub fn number(words: &Words, at: usize) -> Option<Number> {
    let mut r = Reader {
        words,
        first: at,
        open: false,
    };
    if let Some(value) = r.digits(at) {
        // "3 hundred" is not worth waiting for, but is read when it is there.
        if r.is(at + 1, "hundred") || r.is(at + 1, "thousand") {
            let (value, next) = r.cardinal(at)?;
            return Some(Number {
                value: value as f64,
                next,
                open: r.open,
            });
        }
        return Some(Number {
            value: value as f64,
            next: at + 1,
            open: false,
        });
    }
    let (value, mut next) = r.cardinal(at)?;
    let mut said = value.to_string();
    let mut parts = 1;
    while said.len() < 9 && r.digits(next).is_none() {
        let part = if r.is(next, "oh") || r.is(next, "o") {
            Some((0, next + 1))
        } else {
            r.cardinal(next)
        };
        let Some((value, after)) = part else { break };
        said.push_str(&value.to_string());
        next = after;
        parts += 1;
    }
    let value = if parts == 1 {
        value as f64
    } else {
        said.parse().ok()?
    };
    Some(Number {
        value,
        next,
        open: r.open,
    })
}

struct Reader<'a> {
    words: &'a Words,
    first: usize,
    open: bool,
}

impl Reader<'_> {
    fn get(&mut self, i: usize) -> Option<&str> {
        if i > self.first && self.words.stop(i) {
            return None;
        }
        let word = self.words.list.get(i);
        self.open |= word.is_none();
        word.map(|w| w.plain.as_str())
    }
    fn is(&mut self, i: usize, word: &str) -> bool {
        self.get(i) == Some(word)
    }
    fn digits(&mut self, i: usize) -> Option<u64> {
        let w = self.get(i)?;
        (w.len() <= 12 && w.bytes().all(|b| b.is_ascii_digit()))
            .then(|| w.parse().ok())
            .flatten()
    }
    fn under_100(&mut self, i: usize) -> Option<(u64, usize)> {
        let w = self.get(i)?;
        if let Some(n) = SMALL.iter().position(|s| *s == w) {
            return Some((n as u64, i + 1));
        }
        if let Some(t) = TENS.iter().position(|s| *s == w) {
            let tens = (t as u64 + 2) * 10;
            let unit = self
                .get(i + 1)
                .and_then(|w| SMALL[1..10].iter().position(|s| *s == w));
            return Some(match unit {
                Some(u) => (tens + u as u64 + 1, i + 2),
                None => (tens, i + 1),
            });
        }
        self.digits(i).map(|n| (n, i + 1))
    }
    /// What follows "hundred" or "thousand": "forty two", "and forty two".
    fn rest(&mut self, i: usize, thousand: bool) -> Option<(u64, usize)> {
        let i = if self.is(i, "and") { i + 1 } else { i };
        if thousand {
            self.under_1000(i)
        } else {
            self.under_100(i).filter(|r| r.0 < 100)
        }
    }
    fn under_1000(&mut self, i: usize) -> Option<(u64, usize)> {
        let (n, next) = self.under_100(i)?;
        if !(1..100).contains(&n) || !self.is(next, "hundred") {
            return Some((n, next));
        }
        Some(match self.rest(next + 1, false) {
            Some((more, after)) => (n * 100 + more, after),
            None => (n * 100, next + 1),
        })
    }
    fn cardinal(&mut self, i: usize) -> Option<(u64, usize)> {
        let (n, next) = self.under_1000(i)?;
        if !(1..1000).contains(&n) || !self.is(next, "thousand") {
            return Some((n, next));
        }
        Some(match self.rest(next + 1, true) {
            Some((more, after)) => (n * 1000 + more, after),
            None => (n * 1000, next + 1),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Option<(f64, usize)> {
        let mut w = Words::default();
        w.push(text, 0.0, 0.0);
        number(&w, 0).map(|n| (n.value, n.next))
    }

    #[test]
    fn numbers_as_people_say_them() {
        for (said, value, words) in [
            ("342", 342.0, 1),
            ("1,204 people", 1204.0, 1),
            ("8, 9", 8.0, 1),
            ("seven", 7.0, 1),
            ("forty-two people", 42.0, 2),
            ("three hundred and forty two", 342.0, 5),
            ("three hundred forty two", 342.0, 4),
            ("three forty two", 342.0, 3),
            ("three four two", 342.0, 3),
            ("one oh five", 105.0, 3),
            ("three hundred and then", 300.0, 2),
            ("two thousand and twenty six", 2026.0, 5),
            ("nineteen eighty four", 1984.0, 3),
            ("ninety. Five of them", 90.0, 1),
            ("one, two, three", 1.0, 1),
            ("3 hundred", 300.0, 2),
        ] {
            assert_eq!(read(said), Some((value, words)), "{said}");
        }
        for said in ["and five", "oh five", "hundred", "people", "4th"] {
            assert_eq!(read(said), None, "{said}");
        }
    }
}
