//! Detector tests. Every snippet is made up or quoted from the public-domain
//! King James Version; none comes from a church transcript.

use exauditu_scripture::{
    book_count, chapter_count, verse_count, Detector, Kind, Options, TimedSegment, Versification,
};

fn refs(text: &str) -> Vec<String> {
    Detector::default()
        .detect(text)
        .into_iter()
        .map(|r| r.reference)
        .collect()
}

fn kinds(text: &str) -> Vec<(String, Kind)> {
    Detector::default()
        .detect(text)
        .into_iter()
        .map(|r| (r.reference, r.kind))
        .collect()
}

#[test]
fn versification_counts() {
    assert_eq!(book_count(), 66);
    assert_eq!(chapter_count(18), 150); // Psalms
    assert_eq!(verse_count(18, 119), 176);
    assert_eq!(chapter_count(64), 1); // Jude
    assert_eq!(verse_count(42, 3), 36); // John 3
    let chapters: usize = (0..66).map(chapter_count).sum();
    assert_eq!(chapters, 1189);
}

#[test]
fn written_references() {
    assert_eq!(refs("Please open to John 3:16."), ["John 3:16"]);
    assert_eq!(refs("1 Cor 13:4"), ["1 Corinthians 13:4"]);
    assert_eq!(refs("1 Cor. 13:4"), ["1 Corinthians 13:4"]);
    assert_eq!(refs("Matt. 5:9"), ["Matthew 5:9"]);
    assert_eq!(refs("Romans 8.29"), ["Romans 8:29"]);
    assert_eq!(refs("Romans 8"), ["Romans 8"]);
    assert_eq!(refs("Genesis 1:1-2:3"), ["Genesis 1:1-2:3"]);
    assert_eq!(refs("John 3:16, 18"), ["John 3:16, 18"]);
    assert_eq!(refs("Ephesians 2, 8, 9, and 10"), ["Ephesians 2:8-10"]);
    assert_eq!(refs("III John 4"), ["3 John 4"]);
    assert_eq!(refs("First John 1:9"), ["1 John 1:9"]);
}

#[test]
fn spoken_references() {
    assert_eq!(
        refs("first Corinthians thirteen four"),
        ["1 Corinthians 13:4"]
    );
    assert_eq!(refs("John chapter three verse sixteen"), ["John 3:16"]);
    assert_eq!(refs("John three sixteen"), ["John 3:16"]);
    assert_eq!(refs("Romans eight twenty-eight"), ["Romans 8:28"]);
    assert_eq!(
        refs("Matthew chapter five verses nine through twelve"),
        ["Matthew 5:9-12"]
    );
    assert_eq!(
        refs("turn with me to second Timothy chapter two"),
        ["2 Timothy 2"]
    );
}

/// Some speech engines write every number as a word.
#[test]
fn numbers_written_as_words() {
    assert_eq!(
        refs("we read one Samuel twenty eight today"),
        ["1 Samuel 28"]
    );
    assert_eq!(
        refs("in two Timothy chapter three verse sixteen"),
        ["2 Timothy 3:16"]
    );
    assert_eq!(refs("open Psalm one hundred two"), ["Psalm 102"]);
    assert_eq!(refs("open Psalm one oh two verse four"), ["Psalm 102:4"]);
    assert_eq!(refs("open Psalm one thirty nine"), ["Psalm 139"]);
    assert_eq!(refs("open Psalm one verse three"), ["Psalm 1:3"]);
    assert_eq!(refs("Acts two thirty nine says"), ["Acts 2:39"]);
    assert_eq!(refs("this morning I read Mark four again"), ["Mark 4"]);
    // An engine that writes no capitals.
    assert_eq!(refs("and acts two thirty nine says"), ["Acts 2:39"]);
    assert_eq!(refs("we saw in mark four that"), ["Mark 4"]);
}

#[test]
fn numbers_written_as_words_invent_nothing() {
    for text in [
        "He aimed at a distant mark. One arrow fell short.",
        "he aimed at a distant mark one arrow fell short",
        "Mark one thing down on your list.",
        "I told Mark two things about it.",
        "there was only one John the crowd wanted",
        "the two Peter sent were late",
        "add numbers one to ten together",
        "he had a job two miles away",
        "one man acts two others watch",
    ] {
        assert_eq!(refs(text), Vec::<String>::new(), "{text}");
    }
}

#[test]
fn variants_and_transcription_quirks() {
    assert_eq!(refs("Revelations 1-9-20"), ["Revelation 1:9-20"]);
    assert_eq!(refs("Psalm 4610"), ["Psalm 46:10"]);
    assert_eq!(refs("Luke 135"), ["Luke 1:35"]);
}

#[test]
fn ordinary_words_are_not_books() {
    assert!(refs("he is 65 years old").is_empty());
    assert!(refs("Mark my words, 4 things matter").is_empty());
    assert!(refs("James said hello to 5 people").is_empty());
    assert!(refs("I am 40 years old").is_empty());
}

#[test]
fn invalid_references_are_rejected_or_trimmed() {
    // John 3 has 36 verses.
    assert!(refs("John 3:99").iter().all(|r| r != "John 3:99"));
    // Psalm 23 has 6 verses, so the range is cut at verse 1.
    assert_eq!(refs("Psalm 23, 1-8"), ["Psalm 23:1-6"]);
    // A repeated reference is two references, not "13:1".
    assert_eq!(
        refs("1 Corinthians 13, 1 Corinthians 13"),
        ["1 Corinthians 13", "1 Corinthians 13"]
    );
}

#[test]
fn book_named_after_the_verse() {
    assert_eq!(refs("Look at verse 20 in Jude."), ["Jude 20"]);
    assert_eq!(
        refs("Genesis 3. See verse 11 in chapter 11 of Hebrews."),
        ["Genesis 3", "Hebrews 11:11"]
    );
}

#[test]
fn continuations() {
    assert_eq!(
        kinds("Romans 8. Now look at verses 8 through 13."),
        [
            ("Romans 8".to_string(), Kind::Explicit),
            ("Romans 8:8-13".to_string(), Kind::Continuation)
        ]
    );
    assert_eq!(
        refs("John 3:16. The next verse says"),
        ["John 3:16", "John 3:17"]
    );
    assert_eq!(
        refs("John 3:16. The previous verse"),
        ["John 3:16", "John 3:15"]
    );
    assert_eq!(refs("Acts 2. In chapter 3 we see"), ["Acts 2", "Acts 3"]);
    assert_eq!(refs("Obadiah. verse 3"), ["Obadiah 3"]);
    assert_eq!(
        refs("1 Corinthians 13. verse 4 through 7"),
        ["1 Corinthians 13", "1 Corinthians 13:4-7"]
    );
    assert_eq!(
        refs("Matthew 10. verse 34 through the end of the chapter"),
        ["Matthew 10", "Matthew 10:34-42"]
    );
    assert_eq!(
        refs("Revelation 1. verse 7 of 18"),
        ["Revelation 1", "Revelation 18:7"]
    );
    assert_eq!(refs("John 1. chapter 3, verse 6"), ["John 1", "John 3:6"]);
    // No book named yet: nothing to continue from.
    assert!(refs("Look at verse 5.").is_empty());
    // Out of range for the chapter in view.
    assert_eq!(refs("John 3:16. verse 99"), ["John 3:16"]);
}

#[test]
fn chapter_named_after_the_verse() {
    assert_eq!(
        refs("Matthew 5. Look back at verse 23 with me in chapter 4."),
        ["Matthew 5", "Matthew 4:23"]
    );
    assert_eq!(
        refs("Ecclesiastes 5. Verse 12, chapter 5, he says"),
        ["Ecclesiastes 5", "Ecclesiastes 5:12"]
    );
    assert_eq!(
        refs("Ecclesiastes 6. verse 1 of chapter 7"),
        ["Ecclesiastes 6", "Ecclesiastes 7:1"]
    );
}

#[test]
fn capitalized_acts_sets_the_context() {
    assert_eq!(
        refs("Matthew 16. Go later and look at Acts. Chapter 23, and Paul"),
        ["Matthew 16", "Acts 23"]
    );
    // A passing mention with no chapter after it leaves the context alone.
    assert_eq!(
        refs("1 Corinthians 11, verse 17. What do we read in the book of Acts? In verse 18,"),
        ["1 Corinthians 11:17", "1 Corinthians 11:18"]
    );
}

#[test]
fn spans_point_at_the_matched_text() {
    let text = "Please open to John 3:16 today.";
    let found = Detector::default().detect(text);
    assert_eq!(found.len(), 1);
    assert_eq!(&text[found[0].start..found[0].end], "John 3:16");
    assert_eq!(found[0].text, "John 3:16");
}

#[test]
fn main_passage_outlasts_the_window() {
    let det = Detector::new(Options {
        continuation_window_secs: 60.0,
        ..Options::default()
    });
    let near = [
        TimedSegment {
            start: 0.0,
            text: "We are in Romans 8.".into(),
        },
        TimedSegment {
            start: 30.0,
            text: "Verse 28 tells us.".into(),
        },
    ];
    let (_, r) = det.detect_segments(&near);
    assert!(r
        .iter()
        .any(|r| r.reference == "Romans 8:28" && r.kind == Kind::Continuation));

    let far = [
        TimedSegment {
            start: 0.0,
            text: "We are in Romans 8.".into(),
        },
        TimedSegment {
            start: 600.0,
            text: "Verse 28 tells us.".into(),
        },
    ];
    // Romans 8 is the main passage, and that lasts the whole sermon.
    let (_, r) = det.detect_segments(&far);
    assert!(r.iter().any(|r| r.reference == "Romans 8:28"));
}

#[test]
fn public_domain_verses_quoted_with_citation() {
    // King James Version, public domain.
    assert_eq!(
        refs("For God so loved the world. John 3:16."),
        ["John 3:16"]
    );
    assert_eq!(
        refs("The LORD is my shepherd; I shall not want. Psalm 23, verse 1."),
        ["Psalm 23:1"]
    );
}

#[test]
fn range_clamping() {
    let d = Detector::default();

    // Verse range past chapter end: Psalm 23 has 6 verses.
    let rs = d.detect("Psalm 23, 1-8");
    assert_eq!(rs.len(), 1);
    assert_eq!(rs[0].reference, "Psalm 23:1-6");
    assert!(rs[0].clamped);
    assert!(rs[0].note.contains("clamped"));
    assert!(rs[0].confidence < 0.9);
    assert_eq!(rs[0].text, "Psalm 23, 1-8");

    // Spoken verse range past chapter end.
    let rs = d.detect("Psalm 23 verses 1 through 10");
    assert_eq!(rs.len(), 1);
    assert_eq!(rs[0].reference, "Psalm 23:1-6");
    assert!(rs[0].clamped);

    // Continuation verse range past chapter end.
    let rs = d.detect("Open to Psalm 23. Look at verses 2 through 9.");
    assert_eq!(rs.len(), 2);
    assert_eq!(rs[1].reference, "Psalm 23:2-6");
    assert_eq!(rs[1].kind, Kind::Continuation);
    assert!(rs[1].clamped);
    assert!(rs[1].note.contains("clamped"));
    assert!(rs[1].confidence < 0.75);

    // Cross-chapter range past destination chapter's verse count (Psalm 23 has 6 verses).
    let rs = d.detect("Psalm 22:1-23:9");
    assert_eq!(rs.len(), 1);
    assert_eq!(rs[0].reference, "Psalm 22:1-23:6");
    assert!(rs[0].clamped);

    // Cross-chapter range past book's chapter count (Genesis has 50 chapters, ch 50 has 26 verses).
    let rs = d.detect("Genesis 49:1-52:5");
    assert_eq!(rs.len(), 1);
    assert_eq!(rs[0].reference, "Genesis 49:1-50:26");
    assert!(rs[0].clamped);

    // Chapter range past book's end (Genesis has 50 chapters).
    let rs = d.detect("Genesis 48-55");
    assert_eq!(rs.len(), 1);
    assert_eq!(rs[0].reference, "Genesis 48-50");
    assert!(rs[0].clamped);

    // Spoken chapter range past book's end (Romans has 16 chapters).
    let rs = d.detect("Romans chapters 14 through 18");
    assert_eq!(rs.len(), 1);
    assert_eq!(rs[0].reference, "Romans 14-16");
    assert!(rs[0].clamped);

    // Nonexistent start verse or start chapter is still rejected.
    assert!(d.detect("John 3:99").is_empty());
    assert!(d.detect("John 3:99-105").is_empty());
    assert!(d.detect("John 25:1-5").is_empty());
    assert!(d.detect("Psalm 23:8-10").is_empty());

    // Normal in-bounds range is not clamped.
    let rs = d.detect("Psalm 23:1-6");
    assert_eq!(rs.len(), 1);
    assert_eq!(rs[0].reference, "Psalm 23:1-6");
    assert!(!rs[0].clamped);
    assert!(!rs[0].note.contains("clamped"));

    // Sentence-ending period followed by a numbered book is NOT a cross-chapter range.
    let rs = d.detect("1 Corinthians 6, verses 12-20. 1 Corinthians 6, verses 12-20.");
    assert_eq!(rs.len(), 2);
    assert_eq!(rs[0].reference, "1 Corinthians 6:12-20");
    assert!(!rs[0].clamped);
    assert_eq!(rs[1].reference, "1 Corinthians 6:12-20");
    assert!(!rs[1].clamped);

    // Invalid list item (not a range) is NOT clamped.
    let rs = d.detect("Psalm 23:1 and 8 minutes later");
    assert_eq!(rs.len(), 1);
    assert_eq!(rs[0].reference, "Psalm 23:1");
    assert!(!rs[0].clamped);
}

#[test]
fn versification_traditions_spot_checks() {
    let eng = Versification::English;
    let org = Versification::Original;
    let vul = Versification::Vulgate;
    let lxx = Versification::Septuagint;

    let psa = eng.book_index("Psalms").unwrap();
    let mal = eng.book_index("Malachi").unwrap();
    let jol = eng.book_index("Joel").unwrap();
    let rom = eng.book_index("Romans").unwrap();
    let jn3 = eng.book_index("3 John").unwrap();
    let rev = eng.book_index("Revelation").unwrap();

    // Psalm titles as verse 1 in Hebrew/Original (Ps 3, Ps 51).
    assert_eq!(eng.verse_count(psa, 3), 8);
    assert_eq!(org.verse_count(psa, 3), 9);
    assert_eq!(eng.verse_count(psa, 51), 19);
    assert_eq!(org.verse_count(psa, 51), 21);

    // Psalm numbering offset in Vulgate / LXX (English Ps 23 = Vulgate/LXX Ps 22).
    assert_eq!(eng.verse_count(psa, 23), 6);
    assert_eq!(vul.verse_count(psa, 22), 6);
    assert_eq!(lxx.verse_count(psa, 22), 6);
    assert_eq!(vul.verse_count(psa, 23), 10);
    assert_eq!(lxx.chapter_count(psa), 151);

    // Malachi 3/4 split: 4 chapters in English/Vulgate, 3 chapters (3:24) in Original/LXX.
    assert_eq!(eng.chapter_count(mal), 4);
    assert_eq!(eng.verse_count(mal, 4), 6);
    assert_eq!(org.chapter_count(mal), 3);
    assert_eq!(org.verse_count(mal, 3), 24);
    assert_eq!(lxx.chapter_count(mal), 3);

    // Joel 2/3 split: 3 chapters in English/Vulgate, 4 chapters in Original/LXX.
    assert_eq!(eng.chapter_count(jol), 3);
    assert_eq!(eng.verse_count(jol, 2), 32);
    assert_eq!(org.chapter_count(jol), 4);
    assert_eq!(org.verse_count(jol, 3), 5);
    assert_eq!(org.verse_count(jol, 4), 21);

    // Romans 16:25-27 present across traditions.
    assert_eq!(eng.verse_count(rom, 16), 27);
    assert_eq!(org.verse_count(rom, 16), 27);

    // Modern English versification includes 3 John 15 and Revelation 12:18.
    assert_eq!(eng.verse_count(jn3, 1), 15);
    assert_eq!(eng.verse_count(rev, 12), 18);

    // Detector honors selected versification tradition.
    let d_eng = Detector::default();
    let d_org = Detector::new(Options {
        versification: Versification::Original,
        ..Options::default()
    });
    assert!(d_eng.detect("Malachi 3:24").is_empty());
    assert_eq!(d_org.detect("Malachi 3:24")[0].reference, "Malachi 3:24");
    assert_eq!(d_eng.detect("Malachi 4:6")[0].reference, "Malachi 4:6");
    assert!(d_org.detect("Malachi 4:6").is_empty());
}
