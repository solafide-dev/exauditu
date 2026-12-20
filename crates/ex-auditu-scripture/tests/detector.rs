//! Detector tests. Every snippet is made up or quoted from the public-domain
//! King James Version; none comes from a church transcript.

use ex_auditu_scripture::{
    book_count, chapter_count, verse_count, Detector, Kind, Options, TimedSegment,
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
    assert_eq!(refs("Psalm 23, 1-8"), ["Psalm 23:1"]);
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
fn continuation_window_by_time() {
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
    let (_, r) = det.detect_segments(&far);
    assert!(r.iter().all(|r| r.kind != Kind::Continuation));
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
