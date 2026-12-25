//! The 66 books, their names as shown, and the spellings, abbreviations and
//! common mishearings that name them.

use crate::versification::{Versification, BOOK_NAMES};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NameKind {
    /// The usual full name.
    Full,
    /// A variant or a common mishearing ("Revelations", "Phillipians").
    Variant,
    /// An abbreviation ("Matt", "Rom"). Only accepted when followed by a number.
    Abbrev,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct BookName {
    pub book: usize,
    pub kind: NameKind,
    /// For a name shared by numbered books ("Corinthians"), the books it can mean.
    pub group: Option<&'static [usize]>,
}

struct Def {
    names: &'static [&'static str],
    variants: &'static [&'static str],
    abbrevs: &'static [&'static str],
}

const fn d(
    names: &'static [&'static str],
    variants: &'static [&'static str],
    abbrevs: &'static [&'static str],
) -> Def {
    Def {
        names,
        variants,
        abbrevs,
    }
}

// Indexed by canonical book order.
const DEFS: &[Def] = &[
    d(&["genesis"], &["genisis"], &["gen"]),
    d(&["exodus"], &[], &["exod", "exo"]),
    d(&["leviticus"], &["leveticus"], &["lev"]),
    d(&["numbers"], &[], &["num"]),
    d(&["deuteronomy"], &["deuteronemy", "dueteronomy"], &["deut"]),
    d(&["joshua"], &["josshua"], &["josh"]),
    d(&["judges"], &[], &["judg"]),
    d(&["ruth"], &[], &[]),
    d(&["samuel"], &["samual"], &["sam"]),
    d(&["samuel"], &["samual"], &["sam"]),
    d(&["kings"], &[], &["kgs"]),
    d(&["kings"], &[], &["kgs"]),
    d(
        &["chronicles"],
        &["cronicals", "chronicals"],
        &["chr", "chron"],
    ),
    d(
        &["chronicles"],
        &["cronicals", "chronicals"],
        &["chr", "chron"],
    ),
    d(&["ezra"], &[], &["ezr"]),
    d(&["nehemiah"], &["nehemia"], &["neh"]),
    d(&["esther"], &[], &["esth"]),
    d(&["job"], &[], &[]),
    d(&["psalms", "psalm"], &["psalm's"], &["ps", "psa"]),
    d(&["proverbs"], &[], &["prov"]),
    d(
        &["ecclesiastes"],
        &["ecclesiast", "ecclesiasties", "ecclesiates"],
        &["eccl", "eccles"],
    ),
    d(
        &[
            "song of solomon",
            "song of songs",
            "songs of solomon",
            "songs of songs",
        ],
        &["canticles", "song of solomon's"],
        &["sos"],
    ),
    d(&["isaiah"], &["isiah", "isaia", "isaiha"], &["isa"]),
    d(
        &["jeremiah"],
        &["jerimia", "jerimiahs", "jerimiah"],
        &["jer"],
    ),
    d(&["lamentations"], &[], &["lam"]),
    d(&["ezekiel"], &["ezekial", "ezekial", "ezekeel"], &["ezek"]),
    d(&["daniel"], &[], &["dan"]),
    d(&["hosea"], &["hosia"], &["hos"]),
    d(&["joel"], &[], &[]),
    d(&["amos"], &[], &[]),
    d(&["obadiah"], &["obadia"], &["obad"]),
    d(&["jonah"], &[], &["jon"]),
    d(&["micah"], &["mica"], &["mic"]),
    d(&["nahum"], &[], &["nah"]),
    d(&["habakkuk"], &["habakuk", "habacuc", "habakuk"], &["hab"]),
    d(&["zephaniah"], &["zephania"], &["zeph"]),
    d(&["haggai"], &["hagai"], &["hag"]),
    d(
        &["zechariah"],
        &["zachariah", "zecharia", "zacariah"],
        &["zech"],
    ),
    d(&["malachi"], &["malachi's", "malachai", "malaki"], &["mal"]),
    d(
        &["matthew"],
        &["mathew", "matthews", "mattheus"],
        &["matt", "mt"],
    ),
    d(&["mark"], &[], &["mk"]),
    d(&["luke"], &[], &["lk"]),
    d(&["john"], &[], &["jn"]),
    d(&["acts", "acts of the apostles"], &[], &[]),
    d(&["romans"], &[], &["rom"]),
    d(&["corinthians"], &["corinthans", "corintheans"], &["cor"]),
    d(&["corinthians"], &["corinthans", "corintheans"], &["cor"]),
    d(&["galatians"], &["galations", "galatian"], &["gal"]),
    d(&["ephesians"], &["ephesian", "ephhesians"], &["eph"]),
    d(
        &["philippians"],
        &["phillipians", "philipians", "phillippians", "filipians"],
        &["phil"],
    ),
    d(&["colossians"], &["colosians", "collosians"], &["col"]),
    d(
        &["thessalonians"],
        &["thesalonians", "thessolonians", "thessalonians'"],
        &["thess"],
    ),
    d(
        &["thessalonians"],
        &["thesalonians", "thessolonians", "thessalonians'"],
        &["thess"],
    ),
    d(&["timothy"], &["timothey"], &["tim"]),
    d(&["timothy"], &["timothey"], &["tim"]),
    d(&["titus"], &[], &["tit"]),
    d(&["philemon"], &["phileman", "philamon"], &["phlm"]),
    d(&["hebrews"], &[], &["heb"]),
    d(&["james"], &[], &["jas"]),
    d(&["peter"], &[], &["pet"]),
    d(&["peter"], &[], &["pet"]),
    d(&["john"], &[], &["jn"]),
    d(&["john"], &[], &["jn"]),
    d(&["john"], &[], &["jn"]),
    d(&["jude"], &[], &[]),
    d(
        &["revelation", "revelation of john", "apocalypse"],
        &["revelations"],
        &["rev"],
    ),
];

/// Abbreviations that are also ordinary words or initials; only accepted with a
/// following number and never at the start of a sentence check... (they are only
/// accepted when a chapter number follows, like all abbreviations).
pub(crate) struct BookTable {
    /// Lowercase name -> candidates.
    pub entries: Vec<(Vec<String>, Vec<BookName>)>,
    pub max_words: usize,
}

fn number_prefix(book: usize) -> Option<u8> {
    let n = BOOK_NAMES[book];
    match n.as_bytes()[0] {
        c @ b'1'..=b'3' if n.as_bytes().get(1) == Some(&b' ') => Some(c - b'0'),
        _ => None,
    }
}

impl BookTable {
    pub fn new() -> Self {
        let mut map: Vec<(Vec<String>, Vec<BookName>)> = Vec::new();
        let mut add = |name: &str, bn: BookName| {
            let words: Vec<String> = name.split(' ').map(|s| s.to_string()).collect();
            if let Some(e) = map.iter_mut().find(|(w, _)| *w == words) {
                if !e.1.iter().any(|x| x.book == bn.book) {
                    e.1.push(bn);
                }
            } else {
                map.push((words, vec![bn]));
            }
        };
        for (book, def) in DEFS.iter().enumerate() {
            let prefix = number_prefix(book);
            for (kind, list) in [
                (NameKind::Full, def.names),
                (NameKind::Variant, def.variants),
                (NameKind::Abbrev, def.abbrevs),
            ] {
                for name in list {
                    let bn = BookName {
                        book,
                        kind,
                        group: None,
                    };
                    match prefix {
                        None => add(name, bn),
                        Some(p) => {
                            let words = ["", "first", "second", "third"];
                            let digits = ["", "1", "2", "3"];
                            let ords = ["", "1st", "2nd", "3rd"];
                            let romans = ["", "i", "ii", "iii"];
                            for form in [words[p as usize], digits[p as usize], ords[p as usize]] {
                                add(&format!("{form} {name}"), bn);
                            }
                            // Roman numerals only for full names, and only "ii"/"iii":
                            // "I" is the pronoun.
                            if p > 1 && kind == NameKind::Full {
                                add(&format!("{} {name}", romans[p as usize]), bn);
                            }
                        }
                    }
                }
            }
        }
        // Bare names shared by numbered books: "Corinthians", "Samuel"...
        let shared: &[(&str, &[usize])] = &[
            ("samuel", &[8, 9]),
            ("kings", &[10, 11]),
            ("chronicles", &[12, 13]),
            ("corinthians", &[45, 46]),
            ("thessalonians", &[51, 52]),
            ("timothy", &[53, 54]),
            ("peter", &[59, 60]),
        ];
        for (name, group) in shared {
            let words = vec![name.to_string()];
            let bn = BookName {
                book: group[0],
                kind: NameKind::Full,
                group: Some(group),
            };
            if let Some(e) = map.iter_mut().find(|(w, _)| *w == words) {
                e.1 = vec![bn];
            } else {
                map.push((words, vec![bn]));
            }
        }
        let max_words = map.iter().map(|(w, _)| w.len()).max().unwrap_or(1);
        BookTable {
            entries: map,
            max_words,
        }
    }

    pub fn lookup(&self, words: &[String]) -> Option<&[BookName]> {
        self.entries
            .iter()
            .find(|(w, _)| w.as_slice() == words)
            .map(|(_, v)| v.as_slice())
    }

    /// Is there such a word in any name?
    pub fn any_word(&self, is: impl Fn(&str) -> bool) -> bool {
        self.entries.iter().any(|(w, _)| w.iter().any(|w| is(w)))
    }

    /// Do these words begin a longer name?
    pub fn starts_name(&self, words: &[&str]) -> bool {
        self.entries
            .iter()
            .any(|(w, _)| w.len() > words.len() && w.iter().zip(words).all(|(a, b)| a == b))
    }
}

/// The display name of a book, "Psalms" shown as "Psalm" for a single psalm.
pub fn book_name(book: usize) -> &'static str {
    Versification::English.book_name(book)
}

pub fn book_count() -> usize {
    Versification::English.book_count()
}

pub fn chapter_count(book: usize) -> usize {
    Versification::English.chapter_count(book)
}

/// Verses in a chapter (1-based chapter), or 0 if the chapter does not exist.
pub fn verse_count(book: usize, chapter: u16) -> u16 {
    Versification::English.verse_count(book, chapter)
}

/// Books with a single chapter, where "Jude 3" means Jude 1:3.
pub fn is_single_chapter(book: usize) -> bool {
    Versification::English.is_single_chapter(book)
}

/// Find a book by name, for callers that parse a reference string.
pub fn book_index(name: &str) -> Option<usize> {
    Versification::English.book_index(name)
}
