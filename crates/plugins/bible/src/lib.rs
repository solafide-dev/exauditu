//! The Bible plugin: hears Bible references ("John three sixteen", then "verse 17") and
//! gives each with the words of the passage. The hearing is done by `exauditu-scripture`;
//! every Bible text comes through Scriptorium.

use exauditu_plugin::*;
use exauditu_scripture::{
    Alternative, BibleText, Detector, Kind, Options, Point, Reference, Session, TimedSegment,
    Versification,
};
use scriptorium::Bible;
use serde_json::json;
use std::sync::Arc;

/// The most verses whose words are given with a detection. The longest chapter has 176.
const MOST_VERSES: usize = 200;

/// The Bible in use: its text, and its words for hearing a passage read aloud.
#[derive(Clone)]
enum InUse {
    BuiltIn,
    File(Arc<Bible>, Arc<BibleText>),
}

impl InUse {
    fn bible(&self) -> &Bible {
        match self {
            InUse::BuiltIn => scriptorium::bsb(),
            InUse::File(b, _) => b,
        }
    }
    fn words(&self) -> Arc<BibleText> {
        match self {
            InUse::BuiltIn => BibleText::bsb(),
            InUse::File(_, w) => w.clone(),
        }
    }
}

struct Set {
    versification: Versification,
    continuations: bool,
    min_confidence: f64,
    bible: String,
}

/// The plugin. It starts with its usual settings and the Berean Standard Bible.
pub struct BiblePlugin {
    set: Set,
    bible: InUse,
    session: Session,
    /// Where each piece begins in the session's text, and when it was said.
    pieces: Vec<(usize, f64, f64)>,
    /// The last number given to a detection.
    last_id: u64,
    /// Passages reported early, and not settled yet.
    open: Vec<Open>,
    /// Those that can no longer be settled, because the session they were in is gone.
    dropped: Vec<Detection>,
}

/// A passage that has been reported, and may still change.
struct Open {
    /// Its place in the session's text.
    from: usize,
    to: usize,
    /// The last report of it.
    said: Detection,
}

impl Default for BiblePlugin {
    fn default() -> Self {
        let set = Set {
            versification: Versification::English,
            continuations: true,
            min_confidence: 0.0,
            bible: String::new(),
        };
        let bible = InUse::BuiltIn;
        BiblePlugin {
            session: session(set.versification, &bible),
            set,
            bible,
            pieces: Vec::new(),
            last_id: 0,
            open: Vec::new(),
            dropped: Vec::new(),
        }
    }
}

fn session(versification: Versification, bible: &InUse) -> Session {
    Detector::new(Options {
        versification,
        ..Options::default()
    })
    .with_bible(bible.words())
    .session()
}

fn read(settings: &Settings) -> Result<Set, String> {
    let mut set = Set {
        versification: Versification::English,
        continuations: true,
        min_confidence: 0.0,
        bible: String::new(),
    };
    for (name, value) in &settings.0 {
        let wrong = |wanted: &str| format!("\"{name}\" must be {wanted}, not {value}");
        match name.as_str() {
            "versification" => {
                set.versification = serde_json::from_value(value.clone())
                    .map_err(|_| wrong("english, original, vulgate or septuagint"))?
            }
            "continuations" => {
                set.continuations = value.as_bool().ok_or_else(|| wrong("true or false"))?
            }
            "min_confidence" => {
                set.min_confidence = value
                    .as_f64()
                    .filter(|v| (0.0..=1.0).contains(v))
                    .ok_or_else(|| wrong("a number from 0 to 1"))?
            }
            "bible" => {
                set.bible = value
                    .as_str()
                    .ok_or_else(|| wrong("the path of a file, in quotes"))?
                    .trim()
                    .to_string()
            }
            _ => return Err(format!("the Bible plugin has no setting called \"{name}\"")),
        }
    }
    Ok(set)
}

impl BiblePlugin {
    /// The words of a passage in the Bible in use, on one line.
    fn text(&self, book: usize, from: Point, to: Point, extra: &[Point]) -> String {
        let bible = self.bible.bible();
        let Some(book) = u16::try_from(book)
            .ok()
            .and_then(|b| bible.book_by_number(b))
        else {
            return String::new();
        };
        let first = (from.chapter, from.verse.unwrap_or(1));
        let last = (to.chapter, to.verse.unwrap_or(u16::MAX));
        let mut words: Vec<&str> = Vec::new();
        for c in &book.chapters {
            for v in &c.verses {
                let at = (c.number, v.number);
                // A Bible may join verses 1 and 2; either one finds both.
                let until = (c.number, v.end_number.unwrap_or(v.number));
                let listed = extra.iter().any(|p| {
                    p.chapter == c.number
                        && p.verse.is_some_and(|n| (v.number..=until.1).contains(&n))
                });
                if v.number > 0 && ((until >= first && at <= last) || listed) {
                    words.push(&v.text);
                }
            }
        }
        if words.len() > MOST_VERSES {
            return String::new();
        }
        words.retain(|w| !w.is_empty());
        words.join(" ")
    }

    #[allow(clippy::too_many_arguments)]
    fn fields(
        &self,
        reference: &str,
        name: &str,
        number: usize,
        from: Point,
        to: Point,
        extra: &[Point],
        found: &Reference,
    ) -> Fields {
        let mut f = Fields::new()
            .with("reference", reference)
            .with("osis", osis(number, from, to, extra))
            .with("book", name)
            .with("book_number", number as u32)
            .with("chapter", from.chapter);
        if let Some(v) = from.verse {
            f.set("verse", v);
        }
        f.set("end_chapter", to.chapter);
        if let Some(v) = to.verse {
            f.set("end_verse", v);
        }
        f.with("kind", kind(found.kind))
            .with("text", self.text(number, from, to, extra))
            .with("heard", found.text.replace('\n', " "))
            .with("confidence", found.confidence)
    }

    fn wanted(&self, r: &Reference) -> bool {
        (self.set.continuations || r.kind == Kind::Explicit)
            && confidence(r.confidence) >= self.set.min_confidence
    }

    /// Take out the report of a passage at the same place, if there was one.
    fn take_open(&mut self, r: &Reference) -> Option<Open> {
        let same = |o: &Open| o.from < r.end && r.start < o.to;
        let i = self.open.iter().position(same)?;
        Some(self.open.remove(i))
    }

    fn new_id(&mut self) -> u64 {
        self.last_id += 1;
        self.last_id
    }

    /// Report what is settled now, under the number it had if it was reported early.
    fn settled(&mut self, found: Vec<Reference>) -> Vec<Detection> {
        let mut out = std::mem::take(&mut self.dropped);
        for r in found {
            let open = self.take_open(&r);
            if self.wanted(&r) {
                let id = open.map_or_else(|| self.new_id(), |o| o.said.id);
                out.push(Detection {
                    id,
                    ..self.detection(&r)
                });
            } else {
                out.extend(open.map(|o| nothing(o.said)));
            }
        }
        // What was before this place and is not among them was nothing after all.
        let to = self.session.settled_to();
        let (over, open) = std::mem::take(&mut self.open)
            .into_iter()
            .partition(|o| o.from < to);
        self.open = open;
        out.extend(over.into_iter().map(|o: Open| nothing(o.said)));
        out
    }

    /// Report what the words heard so far come to, as far as that is new.
    fn early(&mut self, begun: Option<&Piece>) -> Vec<Detection> {
        let growing = begun.map(|p| TimedSegment {
            start: p.start,
            text: without_dots(&p.text),
        });
        let found = self.session.preview(growing.as_ref());
        // Where the growing word stands in the text, for the time it was said.
        let end = self.session.text().len();
        self.pieces.extend(begun.map(|p| (end, p.start, p.end)));
        let mut out = Vec::new();
        let mut now = Vec::new();
        for r in found {
            let open = self.take_open(&r);
            if !self.wanted(&r) {
                // One already reported stays as it is until it is surer, or settled.
                now.extend(open);
                continue;
            }
            let new = Detection {
                id: open.as_ref().map_or(0, |o| o.said.id),
                settled: false,
                ..self.detection(&r)
            };
            let said = match open {
                Some(o) if o.said == new => new,
                _ => {
                    let id = if new.id == 0 { self.new_id() } else { new.id };
                    let new = Detection { id, ..new };
                    out.push(new.clone());
                    new
                }
            };
            now.push(Open {
                from: r.start,
                to: r.end,
                said,
            });
        }
        if begun.is_some() {
            self.pieces.pop();
            // Half a word may hide a reading for a moment.
            now.append(&mut self.open);
        }
        let gone = std::mem::replace(&mut self.open, now);
        out.extend(gone.into_iter().map(|o| nothing(o.said)));
        out
    }

    /// Begin a new session. What was reported in the old one can no longer be settled.
    fn start_afresh(&mut self) {
        self.session = session(self.set.versification, &self.bible);
        self.pieces.clear();
        let open = std::mem::take(&mut self.open);
        self.dropped
            .extend(open.into_iter().map(|o| nothing(o.said)));
    }

    fn detection(&self, r: &Reference) -> Detection {
        // The piece a place in the text is in.
        let piece = |at: usize| {
            let i = self.pieces.partition_point(|p| p.0 <= at);
            self.pieces
                .get(i.saturating_sub(1))
                .map_or((0.0, 0.0), |p| (p.1, p.2))
        };
        Detection {
            kind: "reference".into(),
            summary: r.reference.clone(),
            confidence: r.confidence,
            heard: r.text.replace('\n', " "),
            start: piece(r.start).0,
            end: piece(r.end.saturating_sub(1)).1,
            fields: self.fields(
                &r.reference,
                &r.book,
                r.book_number,
                r.start_point,
                r.end_point,
                &r.extra,
                r,
            ),
            alternatives: r
                .alternatives
                .iter()
                .map(|a: &Alternative| {
                    self.fields(
                        &a.reference,
                        &a.book,
                        a.book_number,
                        a.start_point,
                        a.end_point,
                        &a.extra,
                        r,
                    )
                })
                .collect(),
            ..Detection::default()
        }
    }
}

/// The last report of a passage that was none after all.
fn nothing(said: Detection) -> Detection {
    Detection {
        settled: true,
        confidence: 0.0,
        ..said
    }
}

/// Whisper writes "Proverbs..." when the speaker stops for a moment before "28:13". The
/// dots are not the end of anything.
fn without_dots(text: &str) -> String {
    let words = text
        .split(' ')
        .map(|w| w.trim_end_matches("...").trim_end_matches('\u{2026}'));
    words.collect::<Vec<_>>().join(" ")
}

fn kind(k: Kind) -> &'static str {
    match k {
        Kind::Explicit => "explicit",
        Kind::Continuation => "continuation",
    }
}

/// The reference as OSIS writes it: "John.3.16-John.3.18". Verses of a list have a space
/// between them.
fn osis(book: usize, from: Point, to: Point, extra: &[Point]) -> String {
    let name = u16::try_from(book)
        .ok()
        .and_then(scriptorium::books::by_number)
        .map_or("", |b| b.osis);
    let one = |p: Point| match p.verse {
        Some(v) => format!("{name}.{}.{v}", p.chapter),
        None => format!("{name}.{}", p.chapter),
    };
    let mut out = one(from);
    if from != to {
        out = format!("{out}-{}", one(to));
    }
    for p in extra {
        out = format!("{out} {}", one(*p));
    }
    out
}

impl Plugin for BiblePlugin {
    fn info(&self) -> PluginInfo {
        let example = {
            let at = |v| Point {
                chapter: 3,
                verse: Some(v),
            };
            self.detection(&Reference {
                reference: "John 3:16-18".into(),
                book: "John".into(),
                book_number: 43,
                start_point: at(16),
                end_point: at(18),
                extra: Vec::new(),
                start: 0,
                end: 0,
                text: "John three, sixteen to eighteen".into(),
                confidence: 0.97,
                kind: Kind::Explicit,
                time: None,
                clamped: false,
                note: String::new(),
                alternatives: Vec::new(),
            })
        };
        let field = |name: &str, description: &str| {
            let v = example.fields.get(name).expect("the example has them all");
            FieldInfo::new(name, description, v.clone())
        };
        let setting =
            |name: &str, title: &str, description: &str, kind, default, example| SettingInfo {
                name: name.into(),
                title: title.into(),
                description: description.into(),
                kind,
                default,
                example,
            };
        let choice = |value: &str, title: &str| Choice {
            value: value.into(),
            title: title.into(),
        };
        PluginInfo {
            name: "bible".into(),
            title: "Bible".into(),
            description: "Hears Bible references, such as \"John three sixteen\", and works out which passage a later \"verse 17\" means.".into(),
            fields: vec![
                field("reference", "The passage, as it is usually written"),
                field("osis", "The passage in OSIS form, which many Bible programs read. When verses are listed (`John 3:16, 18`) there is a space between them."),
                field("book", "The name of the book"),
                field("book_number", "The number of the book, from 1 for Genesis to 66 for Revelation"),
                field("chapter", "The first chapter"),
                field("verse", "The first verse. Left out when only a chapter was named.").optional(),
                field("end_chapter", "The last chapter. The same as `chapter` unless the passage runs on into another."),
                field("end_verse", "The last verse. The same as `verse` when there is only one.").optional(),
                field("kind", "`explicit` when the book was named, `continuation` for a later \"verse 17\" or \"chapter 4\""),
                field("text", "The words of the passage, in the Bible in use. Empty when the passage has more than 200 verses, or is not in that Bible."),
                field("heard", "The words that were spoken"),
                field("confidence", "How sure the plugin is, from 0 to 1"),
            ],
            settings: vec![
                setting("bible", "Bible in use", "Your own Bible file, for the words of each passage: OSIS, USFM, USX, Zefania or a SWORD module, as a file, a folder or a zip. Left empty, the Berean Standard Bible, which is built in.", SettingKind::File, json!(""), json!("C:/church/bible.xml")),
                setting("continuations", "Follow \"verse 17\"", "Also report a verse or chapter named without its book, by working out which passage is meant.", SettingKind::Switch, json!(true), json!(false)),
                setting("min_confidence", "Leave out if less sure than", "Do not report a passage the plugin is less sure of than this, from 0 to 1.", SettingKind::Number { min: 0.0, max: 1.0 }, json!(0.0), json!(0.6)),
                setting("versification", "Verse numbering", "How chapters and verses are numbered in the Bible you preach from.", SettingKind::Choice { of: vec![
                    choice("english", "English Bibles"),
                    choice("original", "Hebrew and Greek texts"),
                    choice("vulgate", "The Latin Vulgate"),
                    choice("septuagint", "The Septuagint"),
                ] }, json!("english"), json!("vulgate")),
            ],
            label: "reference".into(),
            example,
        }
    }

    fn configure(&mut self, settings: &Settings) -> Result<(), String> {
        let set = read(settings)?;
        let new_bible = set.bible != self.set.bible;
        if new_bible {
            self.bible = if set.bible.is_empty() {
                InUse::BuiltIn
            } else {
                let bible = scriptorium::open(&set.bible)
                    .map_err(|e| format!("the Bible file could not be read: {e}"))?;
                if bible.verse_count() == 0 {
                    return Err(format!(
                        "there are no verses in the Bible file {}",
                        set.bible
                    ));
                }
                let words = BibleText::new(&bible);
                InUse::File(Arc::new(bible), Arc::new(words))
            };
        }
        // Only these change what is heard. The others may be changed in the middle of a
        // sermon without forgetting its passage.
        let afresh = new_bible || set.versification != self.set.versification;
        self.set = set;
        if afresh {
            self.start_afresh();
        }
        Ok(())
    }

    fn on_text(&mut self, piece: &Piece) -> Vec<Detection> {
        let text = without_dots(&piece.text);
        let long = text.len();
        let found = self.session.push(&TimedSegment {
            start: piece.start,
            text,
        });
        let at = self.session.text().len() - long;
        self.pieces.push((at, piece.start, piece.end));
        self.settled(found)
    }

    fn on_next(&mut self, begun: Option<&Piece>) -> Vec<Detection> {
        let found = match begun {
            Some(p) => self.session.next_begins(&p.text),
            None => Vec::new(),
        };
        let mut out = self.settled(found);
        out.extend(self.early(begun));
        out
    }

    fn on_short_pause(&mut self) -> Vec<Detection> {
        let found = self.session.flush_verse();
        self.settled(found)
    }

    fn flush(&mut self) -> Vec<Detection> {
        let found = self.session.flush();
        self.settled(found)
    }

    fn reset(&mut self) {
        self.start_afresh();
        self.dropped.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(p: &mut BiblePlugin, v: serde_json::Value) -> Result<(), String> {
        p.configure(&serde_json::from_value(v).unwrap())
    }

    fn hear(p: &mut BiblePlugin, said: &[&str]) -> Vec<Detection> {
        let mut out = Vec::new();
        for (i, text) in said.iter().enumerate() {
            let start = i as f64 * 10.0;
            out.extend(p.on_text(&Piece {
                text: text.to_string(),
                start,
                end: start + 3.0,
            }));
        }
        out.extend(p.flush());
        out
    }

    fn json(f: &Fields) -> serde_json::Value {
        serde_json::to_value(f).unwrap()
    }

    #[test]
    fn a_pause_written_as_dots() {
        let d = hear(
            &mut BiblePlugin::default(),
            &["So Proverbs...", "2813 says"],
        );
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].summary, "Proverbs 28:13");
        assert_eq!((d[0].start, d[0].end), (0.0, 13.0));
        let d = hear(
            &mut BiblePlugin::default(),
            &["a distant mark...", "One arrow flew."],
        );
        assert_eq!(d, []);
    }

    #[test]
    fn a_word_that_cannot_go_on_is_enough() {
        let mut p = BiblePlugin::default();
        let piece = |text: &str, start| Piece {
            text: text.into(),
            start,
            end: start + 1.0,
        };
        assert_eq!(p.on_text(&piece("Turn to John three sixteen", 0.0)), []);
        assert!(!p.on_next(Some(&piece("th", 2.0)))[0].settled);
        let d = p.on_next(Some(&piece("Dav", 2.0)));
        assert_eq!((d.len(), d[0].summary.as_str()), (1, "John 3:16"));
        assert!(d[0].settled);
        assert_eq!((d[0].start, d[0].end), (0.0, 1.0));
        // Once only.
        assert_eq!(p.on_next(Some(&piece("David", 2.0))), []);
        assert_eq!(p.on_text(&piece("David says", 2.0)), []);
        assert_eq!(p.flush(), []);
    }

    /// Say words as the program gives them: each is seen to begin, then is whole.
    fn say(p: &mut BiblePlugin, words: &str) -> Vec<Detection> {
        let mut out = Vec::new();
        for w in words.split(' ') {
            let start = p.pieces.len() as f64;
            let piece = Piece {
                text: w.into(),
                start,
                end: start + 0.5,
            };
            out.extend(p.on_next(Some(&piece)));
            out.extend(p.on_text(&piece));
        }
        out.extend(p.on_next(None));
        out
    }

    fn reports(d: &[Detection]) -> Vec<(u64, &str, f64, bool)> {
        d.iter()
            .map(|d| (d.id, &*d.summary, confidence(d.confidence), d.settled))
            .collect()
    }

    #[test]
    fn a_passage_is_reported_at_once_and_grows_surer() {
        let mut p = BiblePlugin::default();
        let d = say(&mut p, "Turn to John three sixteen");
        assert_eq!(
            reports(&d),
            [
                (1, "John 3", 0.427, false),
                (1, "John 3:16", 0.892, false),
                (1, "John 3:16", 0.931, false)
            ]
        );
        // The time is that of the word it ends with, though that is not whole yet.
        assert_eq!((d[1].start, d[1].end), (2.0, 4.5));
        let d = say(&mut p, "to eighteen");
        assert_eq!(
            reports(&d),
            [
                (1, "John 3:16", 0.029, false),
                (1, "John 3:16-18", 0.931, false)
            ]
        );
        assert_eq!(
            reports(&p.on_short_pause()),
            [(1, "John 3:16-18", 0.97, true)]
        );
        assert_eq!(p.flush(), []);
        // The next one has a number of its own.
        assert_eq!(reports(&say(&mut p, "verse five"))[0].0, 2);
    }

    #[test]
    fn a_passage_that_was_none_is_taken_back() {
        let mut p = BiblePlugin::default();
        let d = say(&mut p, "I told Mark two");
        assert_eq!(reports(&d)[0].1, "Mark 2");
        assert_eq!(reports(&say(&mut p, "things")), [(1, "Mark 2", 0.0, true)]);
        assert_eq!(p.flush(), []);
        // So is one in the middle when the numbering of the Bible is changed.
        say(&mut p, "John three");
        set(&mut p, json!({"versification": "vulgate"})).unwrap();
        assert_eq!(reports(&p.flush()), [(2, "John 3", 0.0, true)]);
        // A new session has forgotten everything.
        say(&mut p, "John three");
        p.reset();
        assert_eq!(p.flush(), []);
    }

    #[test]
    fn early_reports_keep_to_the_settings() {
        let mut p = BiblePlugin::default();
        set(&mut p, json!({"min_confidence": 0.9})).unwrap();
        let d = say(&mut p, "John three sixteen");
        assert_eq!(reports(&d)[0], (1, "John 3:16", 0.931, false));
        // Less sure for a moment: the report stands until it is settled.
        assert_eq!(say(&mut p, "to"), []);
        assert_eq!(reports(&p.flush()), [(1, "John 3:16", 0.97, true)]);
        set(&mut p, json!({"continuations": false})).unwrap();
        assert_eq!(say(&mut p, "verse seventeen"), []);
        assert_eq!(p.flush(), []);
    }

    #[test]
    fn a_short_pause_is_enough_once_a_verse_is_named() {
        let mut p = BiblePlugin::default();
        let piece = Piece {
            text: "Turn to John three sixteen".into(),
            start: 0.0,
            end: 1.0,
        };
        assert_eq!(p.on_text(&piece), []);
        let d = p.on_short_pause();
        assert_eq!((d.len(), d[0].summary.as_str()), (1, "John 3:16"));
        assert_eq!(p.flush(), []);
    }

    #[test]
    fn a_chapter_alone_waits_for_the_long_pause() {
        let mut p = BiblePlugin::default();
        let piece = |text: &str, start| Piece {
            text: text.into(),
            start,
            end: start + 1.0,
        };
        p.on_text(&piece("Turn to John three", 0.0));
        assert_eq!(p.on_short_pause(), []);
        // The verse comes after a breath, and there is no "John 3" before it.
        assert_eq!(p.on_text(&piece("sixteen", 3.2)), []);
        let d = p.on_short_pause();
        assert_eq!((d.len(), d[0].summary.as_str()), (1, "John 3:16"));
        // With nothing after it, the chapter is what was meant.
        p.reset();
        p.on_text(&piece("Turn to John three", 0.0));
        assert_eq!(p.on_short_pause(), []);
        assert_eq!(p.flush()[0].summary, "John 3");
        // Nor is it over while the words say that more is to come.
        for more in ["through", "to", "and", ","] {
            p.reset();
            assert_eq!(
                p.on_text(&piece(&format!("John three sixteen {more}"), 0.0)),
                [],
                "{more}"
            );
            assert_eq!(p.on_short_pause(), [], "{more}");
            assert_eq!(p.flush()[0].summary, "John 3:16", "{more}");
        }
    }

    #[test]
    fn a_verse_has_every_field() {
        let d = hear(
            &mut BiblePlugin::default(),
            &["Good morning.", "Turn to John eleven thirty five please."],
        );
        assert_eq!(d.len(), 1);
        assert_eq!((d[0].start, d[0].end), (10.0, 13.0));
        let mut f = json(&d[0].fields);
        assert!(f["confidence"].take().as_f64().unwrap() > 0.8);
        assert_eq!(
            f,
            json!({"reference": "John 11:35", "osis": "John.11.35", "book": "John",
                "book_number": 43, "chapter": 11, "verse": 35, "end_chapter": 11, "end_verse": 35,
                "kind": "explicit", "text": "Jesus wept.", "heard": "John eleven thirty five",
                "confidence": null})
        );
    }

    #[test]
    fn ranges_lists_and_chapters() {
        let mut p = BiblePlugin::default();
        let one = |p: &mut BiblePlugin, s: &str| {
            p.reset();
            hear(p, &[s]).remove(0).fields
        };
        let f = one(&mut p, "Genesis 1:31 to 2:1 it says");
        assert_eq!(f.get("osis"), Some(&"Gen.1.31-Gen.2.1".into()));
        assert_eq!(f.get("end_chapter"), Some(&Value::Number(2.0)));
        let text = f.get("text").unwrap().to_string();
        assert!(text.starts_with("And God looked upon all") && text.contains("were completed"));

        let f = one(&mut p, "John 3:16, 18 it says");
        assert_eq!(f.get("osis"), Some(&"John.3.16 John.3.18".into()));

        let f = one(&mut p, "Look at Psalm 117 with me");
        assert_eq!(f.get("osis"), Some(&"Ps.117".into()));
        assert_eq!((f.get("verse"), f.get("end_verse")), (None, None));
        assert!(f.get("text").unwrap().to_string().ends_with("Hallelujah!"));
        // A psalm's title is a heading, not its first verse.
        let f = one(&mut p, "Look at Psalm 23, verse 1 with me");
        assert!(f
            .get("text")
            .unwrap()
            .to_string()
            .starts_with("The LORD is my shepherd"));
    }

    #[test]
    fn a_bare_verse_has_alternatives_with_the_same_fields() {
        let d = hear(
            &mut BiblePlugin::default(),
            &[
                "Open your Bibles to Mark 11, verse 1.",
                "Mark 11, verse 4 is the colt.",
                "They sing Psalm 118, verse 25 here.",
                "Look at verse 11 with me.",
            ],
        );
        let last = d.last().unwrap();
        assert_eq!(last.fields.get("kind"), Some(&"continuation".into()));
        assert_eq!(last.heard, "verse 11");
        let other = &last.alternatives[0];
        let names = |f: &Fields| f.iter().map(|(n, _)| n.to_string()).collect::<Vec<_>>();
        assert_eq!(names(other), names(&last.fields));
        assert_ne!(other.get("reference"), last.fields.get("reference"));
        assert!(!other.get("text").unwrap().to_string().is_empty());
    }

    #[test]
    fn settings() {
        let said = ["Romans 8 this morning.", "Look at verse 28 now."];
        let mut p = BiblePlugin::default();
        assert_eq!(hear(&mut p, &said).len(), 2);
        p.reset();
        set(&mut p, json!({"continuations": false})).unwrap();
        assert_eq!(hear(&mut p, &said).len(), 1);
        p.reset();
        set(&mut p, json!({"min_confidence": 1.0})).unwrap();
        assert_eq!(hear(&mut p, &said).len(), 0);
        // Psalm 9 has 21 verses in English Bibles and 39 in the Vulgate.
        p.reset();
        set(&mut p, json!({})).unwrap();
        assert_eq!(hear(&mut p, &["Psalm 9:30 it says"]).len(), 0);
        set(&mut p, json!({"versification": "vulgate"})).unwrap();
        assert_eq!(hear(&mut p, &["Psalm 9:30 it says"]).len(), 1);

        assert!(set(&mut p, json!({"versification": "greek"}))
            .unwrap_err()
            .contains("septuagint"));
        assert!(set(&mut p, json!({"continuation": true}))
            .unwrap_err()
            .contains("continuation"));
        assert!(set(&mut p, json!({"bible": "/no/such/file"})).is_err());
    }

    #[test]
    fn a_change_of_filter_keeps_the_passage() {
        let mut p = BiblePlugin::default();
        hear(&mut p, &["Romans 8 this morning."]);
        set(&mut p, json!({"min_confidence": 0.1})).unwrap();
        assert_eq!(
            hear(&mut p, &["Look at verse 28 now."])[0].summary,
            "Romans 8:28"
        );
    }

    #[test]
    fn a_bible_of_ones_own() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("own.usfm");
        std::fs::write(&file, "\\id JHN\n\\c 11\n\\v 34-35 Our own words.\n").unwrap();
        let mut p = BiblePlugin::default();
        set(&mut p, json!({"bible": file})).unwrap();
        let d = hear(&mut p, &["John 11:35 it says", "Mark 1:1 it says"]);
        assert_eq!(d[0].fields.get("text"), Some(&"Our own words.".into()));
        assert_eq!(d[1].fields.get("text"), Some(&"".into()));
        // A file that cannot be read changes nothing.
        assert!(set(&mut p, json!({"bible": "/no/such/file"})).is_err());
        p.reset();
        let d = hear(&mut p, &["John 11:35 it says"]);
        assert_eq!(d[0].fields.get("text"), Some(&"Our own words.".into()));
    }

    #[test]
    fn the_example_has_every_field() {
        let info = BiblePlugin::default().info();
        for f in &info.fields {
            assert!(info.example.fields.get(&f.name).is_some(), "{}", f.name);
        }
        assert_eq!(info.fields.len(), info.example.fields.iter().count());
        assert_eq!(
            info.example.fields.get("osis"),
            Some(&"John.3.16-John.3.18".into())
        );
    }
}
