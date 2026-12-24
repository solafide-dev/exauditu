//! Hearing a passage read aloud: comparing spoken words with the text of the
//! passages already in play. This is not a search of the whole Bible for a quoted
//! verse; it only answers "which of these chapters is being read?".

use crate::versification::Versification;
use std::collections::HashMap;

/// The words of a Bible translation, for telling which of the passages already
/// named is being read. Any translation will do: words are compared loosely, so a
/// preacher may read from another one.
pub struct BibleText {
    /// `books[book][chapter - 1][verse - 1]` = the verse's distinct words, sorted.
    books: Vec<Vec<Vec<Vec<u32>>>>,
    ids: HashMap<String, u32>,
    /// How much hearing each word tells, 0 to 1: rare words more than common ones.
    weight: Vec<f32>,
}

/// Words too common to tell one passage from another.
const COMMON: &[&str] = &[
    "a", "about", "after", "again", "all", "also", "am", "an", "and", "any", "are", "as", "at",
    "be", "because", "been", "before", "being", "but", "by", "can", "come", "could", "did", "do",
    "does", "down", "even", "every", "for", "from", "get", "go", "going", "got", "had", "has",
    "have", "he", "her", "here", "hers", "him", "his", "how", "i", "if", "in", "into", "is", "it",
    "its", "just", "know", "let", "like", "look", "make", "may", "me", "might", "more", "my", "no",
    "not", "now", "of", "on", "one", "or", "our", "out", "over", "own", "said", "say", "saying",
    "says", "see", "shall", "she", "should", "so", "some", "than", "that", "the", "their", "them",
    "then", "there", "these", "they", "thing", "things", "this", "those", "thou", "thy", "to",
    "unto", "up", "upon", "us", "was", "we", "were", "what", "when", "where", "which", "who",
    "whom", "will", "with", "would", "ye", "you", "your",
];

/// A rough word stem, so "loveth", "loves" and "loved" agree.
fn stem(word: &str) -> &str {
    for end in ["eth", "est", "ing", "ed", "es", "s", "e"] {
        if let Some(s) = word.strip_suffix(end) {
            if s.len() >= 3 {
                return s;
            }
        }
    }
    word
}

impl BibleText {
    /// Read a Bible text with one verse on each line: the reference, a tab and the
    /// words ("John 3:16\tFor God so loved the world..."). Lines that are not a
    /// verse are skipped. Verses are numbered as in English Bibles.
    pub fn parse(text: &str) -> Self {
        let english = Versification::English;
        let mut books: Vec<Vec<Vec<Vec<u32>>>> = vec![Vec::new(); english.book_count()];
        let mut ids: HashMap<String, u32> = HashMap::new();
        let mut seen: Vec<u32> = Vec::new();
        let mut verses = 0u32;
        for line in text.lines() {
            let Some((reference, words)) = line.split_once('\t') else {
                continue;
            };
            let Some((name, place)) = reference.rsplit_once(' ') else {
                continue;
            };
            let Some((chapter, verse)) = place.split_once(':') else {
                continue;
            };
            let (Some(book), Ok(chapter), Ok(verse)) = (
                english.book_index(if name == "Psalm" { "Psalms" } else { name }),
                chapter.parse::<usize>(),
                verse.parse::<usize>(),
            ) else {
                continue;
            };
            if !(1..=200).contains(&chapter) || !(1..=200).contains(&verse) {
                continue;
            }
            let mut set: Vec<u32> = Vec::new();
            for w in words.split(|c: char| !c.is_alphabetic()) {
                let w = w.to_lowercase();
                if w.len() < 2 || COMMON.contains(&w.as_str()) {
                    continue;
                }
                let next = ids.len() as u32;
                set.push(*ids.entry(stem(&w).to_string()).or_insert(next));
            }
            set.sort_unstable();
            set.dedup();
            seen.resize(ids.len(), 0);
            for &w in &set {
                seen[w as usize] += 1;
            }
            verses += 1;
            let chapters = &mut books[book];
            if chapters.len() < chapter {
                chapters.resize(chapter, Vec::new());
            }
            let c = &mut chapters[chapter - 1];
            if c.len() < verse {
                c.resize(verse, Vec::new());
            }
            c[verse - 1] = set;
        }
        // A word in one verse of every 1,000 or fewer counts in full.
        let full = 1000f32.ln();
        let weight = seen
            .iter()
            .map(|&n| ((verses.max(1) as f32 / n.max(1) as f32).ln() / full).clamp(0.0, 1.0))
            .collect();
        BibleText { books, ids, weight }
    }

    /// The Berean Standard Bible (public domain), built in with the `bsb` feature.
    #[cfg(feature = "bsb")]
    pub fn bsb() -> std::sync::Arc<BibleText> {
        static BSB: std::sync::OnceLock<std::sync::Arc<BibleText>> = std::sync::OnceLock::new();
        BSB.get_or_init(|| std::sync::Arc::new(BibleText::parse(include_str!("../data/bsb.txt"))))
            .clone()
    }

    /// The number for a spoken word: None for a common word, which is not compared.
    /// A word this Bible does not have counts against a match, and gets `UNKNOWN`.
    pub(crate) fn word(&self, word: &str) -> Option<u32> {
        if word.len() < 2 || COMMON.contains(&word) {
            return None;
        }
        Some(self.ids.get(stem(word)).copied().unwrap_or(UNKNOWN))
    }

    /// How well the words heard fit a verse of the chapter (with the one after it,
    /// as reading runs on): the best verse, and the weight of the words shared as a
    /// sum and as a share of what was heard.
    pub(crate) fn fit(&self, book: usize, chapter: u16, heard: &[u32]) -> Option<(u16, f32, f32)> {
        let c = self.books.get(book)?.get(chapter as usize - 1)?;
        let total: f32 = heard.iter().map(|&w| self.weigh(w)).sum();
        let mut best: Option<(u16, f32, f32)> = None;
        for v in 0..c.len() {
            let mut sum = 0.0;
            let mut last = 0;
            for &w in heard {
                if c[v].binary_search(&w).is_ok() {
                    sum += self.weigh(w);
                } else if c.get(v + 1).is_some_and(|n| n.binary_search(&w).is_ok()) {
                    sum += self.weigh(w);
                    last = 1;
                }
            }
            if best.is_none_or(|b| sum > b.1) {
                best = Some((v as u16 + 1 + last, sum, sum / total.max(0.01)));
            }
        }
        best
    }

    fn weigh(&self, w: u32) -> f32 {
        self.weight.get(w as usize).copied().unwrap_or(0.6)
    }
}

/// A spoken word that is nowhere in the Bible text.
const UNKNOWN: u32 = u32::MAX;
