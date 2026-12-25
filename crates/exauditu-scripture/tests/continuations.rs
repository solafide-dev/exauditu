//! Which passage a bare "verse 17" or "chapter 4" means. Every sentence is made up,
//! or is from the public-domain King James Version.

use exauditu_scripture::{BibleText, Detector, Kind, Reference, TimedSegment};
use std::sync::Arc;

fn sermon(lines: &[(f64, &str)]) -> Vec<TimedSegment> {
    lines
        .iter()
        .map(|(start, text)| TimedSegment {
            start: *start,
            text: text.to_string(),
        })
        .collect()
}

fn listen(lines: &[(f64, &str)]) -> Vec<Reference> {
    Detector::default().detect_segments(&sermon(lines)).1
}

/// The last reference, and the alternatives given with it.
fn last(lines: &[(f64, &str)]) -> (String, Vec<String>) {
    let r = listen(lines).pop().expect("a reference");
    (
        r.reference,
        r.alternatives.into_iter().map(|a| a.reference).collect(),
    )
}

/// The opening of a made-up sermon on Mark 11.
const MARK: &[(f64, &str)] = &[
    (0.0, "Open your Bibles to Mark 11."),
    (20.0, "Mark 11, verse 1 is where we begin."),
    (200.0, "Notice the colt in verse 4."),
    (420.0, "They answer in verse 6."),
];

fn after(
    opening: &[(f64, &'static str)],
    more: &[(f64, &'static str)],
) -> Vec<(f64, &'static str)> {
    opening.iter().chain(more).copied().collect()
}

// ---- A: back to the main passage ----

#[test]
fn a_verse_returns_to_the_main_passage() {
    let (first, others) = last(&after(
        MARK,
        &[
            (600.0, "The crowd is singing Psalm 118, verses 25 and 26."),
            (740.0, "So what did he come to do? Verse 11."),
        ],
    ));
    assert_eq!(first, "Mark 11:11");
    assert_eq!(others[0], "Psalm 118:11");
}

#[test]
fn a_verse_stays_with_a_passage_just_named() {
    let (first, others) = last(&after(
        MARK,
        &[
            (600.0, "The crowd is singing Psalm 118, verse 25."),
            (612.0, "And verse 26 blesses the one who comes."),
        ],
    ));
    assert_eq!(first, "Psalm 118:26");
    assert_eq!(others[0], "Mark 11:26");
}

#[test]
fn a_verse_stays_with_a_book_named_in_its_sentence() {
    let refs = listen(&after(
        MARK,
        &[
            (600.0, "James 1, verse 13, says who does not tempt us."),
            (
                655.0,
                "Now look how closely James, a careful writer with a plain style, ties verse 13 back to verse 2 for us.",
            ),
        ],
    ));
    let n = refs.len();
    assert_eq!(refs[n - 2].reference, "James 1:13");
    assert_eq!(refs[n - 1].reference, "James 1:2");
}

#[test]
fn a_chapter_returns_to_the_main_book() {
    let (first, others) = last(&[
        (0.0, "We are in Zephaniah chapter 1 this morning."),
        (60.0, "Zephaniah 1, verse 7 says be silent."),
        (400.0, "Then Zephaniah 2, verse 3 says seek the Lord."),
        (900.0, "Revelation 7-9 has a great multitude."),
        (960.0, "We will finish with the song in chapter 3."),
    ]);
    assert_eq!(first, "Zephaniah 3");
    assert_eq!(others, ["Revelation 3"]);
}

#[test]
fn json_lists_alternatives_only_when_there_are_some() {
    let refs = listen(&after(
        MARK,
        &[(600.0, "Psalm 118, verse 25."), (750.0, "Verse 11.")],
    ));
    let json = |r: &Reference| serde_json::to_value(r).unwrap();
    assert!(json(&refs[0]).get("alternatives").is_none());
    let last = json(refs.last().unwrap());
    assert_eq!(last["reference"], "Mark 11:11");
    assert_eq!(last["alternatives"][0]["reference"], "Psalm 118:11");
    assert_eq!(last["alternatives"][0]["start_point"]["verse"], 11);
}

// ---- B: bare names ----

#[test]
fn a_person_is_not_a_book() {
    let acts = &[
        (0.0, "Acts 15, verse 36, some days after."),
        (15.0, "Barnabas would take John, whose surname was Mark."),
        (50.0, "The council met earlier in chapter 15."),
        (110.0, "Its letter is in verses 22 through 35."),
    ];
    let refs: Vec<String> = listen(acts).into_iter().map(|r| r.reference).collect();
    assert_eq!(refs, ["Acts 15:36", "Acts 15", "Acts 15:22-35"]);
}

#[test]
fn a_passing_book_name_changes_nothing() {
    let (first, _) = last(&[
        (0.0, "Romans 15, verse 14."),
        (60.0, "His trouble with 1 Corinthians was another matter."),
        (120.0, "He greets his friends by name in chapter 16."),
    ]);
    assert_eq!(first, "Romans 16");
}

#[test]
fn a_name_with_a_number_in_the_same_phrase_is_a_book() {
    let (first, _) = last(&after(
        MARK,
        &[(600.0, "Think of Ezekiel's valley in chapter 37.")],
    ));
    assert_eq!(first, "Ezekiel 37");
    let (first, _) = last(&after(
        MARK,
        &[
            (600.0, "James 4, verse 13, is about plans."),
            (900.0, "James says in verse 16 that it is boasting."),
        ],
    ));
    assert_eq!(first, "James 4:16");
}

#[test]
fn john_in_his_letter_is_not_his_gospel() {
    let (first, _) = last(&[
        (0.0, "We are in 1 John 2 tonight."),
        (30.0, "And John says in chapter 4 that God is love."),
    ]);
    assert_eq!(first, "1 John 4");
}

// ---- C: chapters of the same book ----

#[test]
fn the_previous_chapter_is_for_that_mention_only() {
    let refs = listen(&[
        (0.0, "Matthew 15, verse 21, is our text."),
        (30.0, "Matthew 15 has two miracles."),
        (90.0, "Compare the previous chapter in verse 14."),
        (100.0, "The disciples ask about bread, verse 33."),
    ]);
    let n = refs.len();
    assert_eq!(refs[n - 2].reference, "Matthew 14:14");
    assert_eq!(refs[n - 1].reference, "Matthew 15:33");
}

#[test]
fn relative_chapters_count_from_the_main_passage() {
    let (first, _) = last(&after(
        MARK,
        &[
            (600.0, "Psalm 118, verse 25."),
            (603.0, "The next chapter opens with a parable."),
        ],
    ));
    assert_eq!(first, "Mark 12");
    // Nothing to do with the Bible, and past the end of the book.
    let n = listen(MARK).len();
    let life = after(MARK, &[(600.0, "It is the next chapter of your life.")]);
    assert_eq!(listen(&life).len(), n);
    assert!(listen(&[(0.0, "Jude 3. The next chapter is short.")]).len() == 1);
}

#[test]
fn an_earlier_chapter_does_not_take_over() {
    let (first, others) = last(&[
        (0.0, "Matthew 9, verse 14."),
        (30.0, "Matthew 9 comes after two healings."),
        (300.0, "The question is in verse 14."),
        (600.0, "We met the crowd in Matthew 8."),
        (700.0, "Who is asking, in verse 14?"),
    ]);
    assert_eq!(first, "Matthew 9:14");
    assert_eq!(others[0], "Matthew 8:14");
}

#[test]
fn a_chapter_or_book_named_after_the_verse() {
    let (first, _) = last(&[
        (0.0, "Revelation 15, verses 2 through 4."),
        (60.0, "The harps are in verse 2 here in 15."),
    ]);
    assert_eq!(first, "Revelation 15:2");
    let r = listen(&after(
        MARK,
        &[(600.0, "Look at chapter 8, verse 20 of Luke.")],
    ))
    .pop()
    .unwrap();
    assert_eq!(r.reference, "Luke 8:20");
    assert_eq!(r.kind, Kind::Explicit);
}

// ---- D: a verse the held passage does not have ----

#[test]
fn a_verse_out_of_range_goes_to_a_passage_that_has_it() {
    // 1 Thessalonians 4 has 18 verses.
    let (first, others) = last(&[
        (0.0, "John 11, verse 1."),
        (
            400.0,
            "Paul says in 1 Thessalonians 4, verse 13, not to grieve so.",
        ),
        (405.0, "Now read verse 38."),
    ]);
    assert_eq!(first, "John 11:38");
    assert!(others.is_empty());
}

#[test]
fn a_range_out_of_bounds_goes_to_a_passage_that_has_it() {
    // John 15 has 27 verses, Acts 15 has 41.
    let r = listen(&[
        (0.0, "Acts 15, verse 1."),
        (400.0, "John 15 calls him the vine."),
        (405.0, "Now verses 22 through 35."),
    ])
    .pop()
    .unwrap();
    assert_eq!(r.reference, "Acts 15:22-35");
    assert!(!r.clamped);
}

#[test]
fn the_main_passage_lasts_and_side_passages_fade() {
    let opening = after(MARK, &[(600.0, "Psalm 118, verse 25.")]);
    // Mark 11 has 33 verses and Psalm 118 only 29; Psalm 118 fades in 10 minutes.
    let (first, others) = last(&after(&opening, &[(3600.0, "Look at verse 12.")]));
    assert_eq!(first, "Mark 11:12");
    assert!(others.is_empty());
}

// ---- Reading aloud ----

/// Two chapters' worth of King James Version, for listening without the full text.
const KJV: &str = "\\id PSA
\\c 23
\\v 1 The LORD is my shepherd; I shall not want.
\\v 2 He maketh me to lie down in green pastures: he leadeth me beside the still waters.
\\v 3 He restoreth my soul: he leadeth me in the paths of righteousness for his name's sake.
\\v 4 Yea, though I walk through the valley of the shadow of death, I will fear no evil.
\\id JHN
\\c 10
\\v 1 Verily, verily, I say unto you, He that entereth not by the door into the sheepfold, but climbeth up some other way, the same is a thief and a robber.
\\v 2 But he that entereth in by the door is the shepherd of the sheep.
";

#[test]
fn reading_a_passage_aloud_brings_it_back() {
    let talk = &[
        (0.0, "Psalm 23."),
        (100.0, "John 10, verse 1."),
        (110.0, "John 10 is the same shepherd."),
        (
            300.0,
            "He makes me lie down in green pastures. He leads me beside still waters. He restores my soul. He leads me in paths of righteousness for his name's sake.",
        ),
        (310.0, "Now verse 4."),
    ];
    assert_eq!(last(talk).0, "John 10:4");
    let mut bible = scriptorium::Bible::default();
    scriptorium::readers::usfm::parse_usfm(KJV, "test", &mut bible);
    let bible = Arc::new(BibleText::new(&bible));
    let heard = Detector::default().with_bible(bible);
    let (_, refs) = heard.detect_segments(&sermon(talk));
    let r = refs.last().unwrap();
    assert_eq!(r.reference, "Psalm 23:4");
    assert_eq!(r.alternatives[0].reference, "John 10:4");
}

#[cfg(feature = "bsb")]
#[test]
fn the_built_in_bible_is_used() {
    let mut s = Detector::default().with_bible(BibleText::bsb()).session();
    s.push_text("Psalm 23 and John 10.");
    for _ in 0..3 {
        s.push_text("He makes me lie down in green pastures, he leads me beside still waters, he restores my soul, he leads me in the paths of righteousness.");
    }
    assert_eq!(s.anchor().as_deref(), Some("Psalm 23"));
}

// ---- Live use ----

const LIVE: &[(f64, &str)] = &[
    (0.0, "Turn to Mark"),
    (2.0, "chapter 11, starting in verse 1"),
    (6.0, "and we will read it."),
    (90.0, "Notice verse"),
    (91.0, "4, the colt."),
    (300.0, "It is Psalm 118, verses 25"),
    (303.0, "through 26. The next verse"),
    (306.0, "is a lamp. So verse 11"),
    (308.0, "of Mark 11 and the previous chapter"),
    (310.0, "in verse 45 agree."),
];

#[test]
fn answers_never_depend_on_later_speech() {
    let all = sermon(LIVE);
    let (_, whole) = Detector::default().detect_segments(&all);
    assert!(whole.len() >= 6);
    for n in 0..=all.len() {
        let mut s = Detector::default().session();
        let given: Vec<Reference> = all[..n].iter().flat_map(|x| s.push(x)).collect();
        assert_eq!(given, whole[..given.len()], "after {n} pieces");
    }
}

#[test]
fn a_session_answers_as_soon_as_the_phrase_is_over() {
    let mut s = Detector::default().session();
    let push = |s: &mut exauditu_scripture::Session, t: &str| -> Vec<String> {
        s.push_text(t).into_iter().map(|r| r.reference).collect()
    };
    assert_eq!(push(&mut s, "Romans 8."), ["Romans 8"]);
    // "verse 28" could still be "verse 28 through 30".
    assert!(push(&mut s, "Look at verse 28").is_empty());
    assert_eq!(push(&mut s, "through 30."), ["Romans 8:28-30"]);
    assert!(push(&mut s, "and verse 31").is_empty());
    let held = s.flush();
    assert_eq!(held[0].reference, "Romans 8:31");
    assert_eq!(&s.text()[held[0].start..held[0].end], "verse 31");
    assert!(s.flush().is_empty());
    assert_eq!(s.anchor().as_deref(), Some("Romans 8"));
}

// ---- A book named again and again, without a number ----

/// A made-up sermon on Hosea that never says which chapter it is in, with a passage
/// from elsewhere given in full.
const HOSEA: &[(f64, &str)] = &[
    (0.0, "Our book this morning is Hosea."),
    (40.0, "Hosea lived in a hard time."),
    (90.0, "What a picture Hosea paints for us."),
    (150.0, "Compare Galatians 3, verse 11, on living by faith."),
    (200.0, "Hosea knew that long before."),
    (260.0, "The people would not listen to Hosea."),
];

#[test]
fn a_chapter_goes_to_the_book_that_keeps_being_named() {
    let (first, others) = last(&after(HOSEA, &[(330.0, "It begins in chapter 2.")]));
    assert_eq!(first, "Hosea 2");
    assert_eq!(others, ["Galatians 2"]);
}

#[test]
fn a_verse_follows_once_the_chapter_is_known() {
    let (first, _) = last(&after(
        HOSEA,
        &[
            (330.0, "It begins in chapter 2."),
            (500.0, "He speaks to her heart in verse 14."),
        ],
    ));
    assert_eq!(first, "Hosea 2:14");
}

#[test]
fn a_verse_without_a_known_chapter_gets_no_answer() {
    let refs = listen(&after(HOSEA, &[(330.0, "Notice the anger in verse 9.")]));
    assert_eq!(refs.last().unwrap().reference, "Galatians 3:11");
    // Moments after the other passage it is still that passage.
    let refs = listen(&after(&HOSEA[..4], &[(158.0, "And verse 12 goes on.")]));
    assert_eq!(refs.last().unwrap().reference, "Galatians 3:12");
}

#[test]
fn a_book_of_one_chapter_needs_no_chapter() {
    let (first, _) = last(&[
        (0.0, "Turn with me to Obadiah."),
        (60.0, "It opens in verse 1."),
    ]);
    assert_eq!(first, "Obadiah 1");
    let (first, _) = last(&[
        (0.0, "Turn with me to Obadiah."),
        (30.0, "Obadiah speaks to Edom."),
        (60.0, "The pride Obadiah saw is ours."),
        (100.0, "Genesis 25, verse 30, is where Edom got the name."),
        (180.0, "And Obadiah is short."),
        (240.0, "The nations drink in verse 16."),
    ]);
    assert_eq!(first, "Obadiah 16");
}

#[test]
fn people_in_a_story_do_not_become_the_main_book() {
    let (first, _) = last(&[
        (0.0, "Acts 12, verse 1, and Herod the king."),
        (40.0, "James was dear to John."),
        (80.0, "John had lost James."),
        (120.0, "What would John do without James?"),
        (160.0, "James was gone, and John wept."),
        (200.0, "So John prayed."),
        (400.0, "The church prays in verse 5."),
        (700.0, "It goes back to chapter 4."),
    ]);
    assert_eq!(first, "Acts 4");
}

#[test]
fn a_book_named_twice_in_passing_changes_nothing() {
    let (first, _) = last(&[
        (0.0, "Romans 1, verse 16, is our text."),
        (60.0, "It leans on Habakkuk."),
        (120.0, "We will come to Habakkuk another day."),
        (180.0, "Now chapter 3."),
    ]);
    assert_eq!(first, "Romans 3");
}

#[test]
fn a_preview_shows_a_reference_early_and_settles_nothing() {
    let piece = |start: f64, text: &str| TimedSegment {
        start,
        text: text.to_string(),
    };
    let names = |found: Vec<Reference>| -> Vec<(String, usize)> {
        found.into_iter().map(|r| (r.reference, r.start)).collect()
    };
    let detector = Detector::default();
    let mut session = detector.session();
    assert!(session.push(&piece(0.0, "John")).is_empty());
    assert!(session.push(&piece(0.4, "three")).is_empty());
    assert_eq!(names(session.preview(None)), [("John 3".to_string(), 0)]);
    let tail = piece(0.8, "sixteen");
    assert_eq!(
        names(session.preview(Some(&tail))),
        [("John 3:16".to_string(), 0)]
    );
    // The preview left no trace.
    assert_eq!(names(session.preview(None)), [("John 3".to_string(), 0)]);
    session.push(&tail);
    let found = session.push(&piece(1.2, "says"));
    assert_eq!(names(found), [("John 3:16".to_string(), 0)]);
}

/// What is found as speech arrives: a word at a time, and with `peek` each word first as it
/// grows, a letter at a time. With each reference, the word being heard when it came.
fn as_spoken(text: &str, peek: bool) -> Vec<(String, String)> {
    let mut s = Detector::default().session();
    let mut out = Vec::new();
    let mut take = |found: Vec<Reference>, at: &str| {
        out.extend(found.into_iter().map(|r| (r.reference, at.to_string())));
    };
    for word in text.split(' ') {
        if peek {
            for (i, c) in word.char_indices() {
                take(s.next_begins(&word[..i + c.len_utf8()]), word);
            }
        }
        take(s.push_text(word), word);
    }
    take(s.flush(), "");
    out
}

#[test]
fn a_word_that_has_begun_settles_the_reference_before_it() {
    let one = |text| {
        let got = as_spoken(text, true);
        assert_eq!(got.len(), 1, "{text}: {got:?}");
        got.into_iter().next().unwrap()
    };
    let at = |a: &str, b: &str| (a.to_string(), b.to_string());
    // The next word is enough.
    assert_eq!(one("John three sixteen says that"), at("John 3:16", "says"));
    let mut s = Detector::default().session();
    s.push_text("John three sixteen");
    assert_eq!(s.next_begins("sa").len(), 0); // It may be Samuel.
    assert_eq!(s.next_begins("say")[0].reference, "John 3:16");
    // But not while more may follow, and never the short form.
    assert_eq!(
        one("John three sixteen through eighteen David said"),
        at("John 3:16-18", "David")
    );
    assert_eq!(
        one("First Samuel twenty eight David said"),
        at("1 Samuel 28", "David")
    );
    assert_eq!(
        one("Psalm one nineteen verse one oh five David said"),
        at("Psalm 119:105", "David")
    );
    assert_eq!(one("John three. Sixteen people came").0, "John 3");
    assert_eq!(one("John three sixteen").1, "");
}

/// Hearing a word before it is whole never changes what is found, only when.
#[test]
fn the_same_is_found_however_words_arrive() {
    let only = |v: Vec<(String, String)>| v.into_iter().map(|r| r.0).collect::<Vec<_>>();
    for text in [
        "John three sixteen through eighteen says",
        "First Samuel twenty eight. David went out.",
        "Psalm one nineteen verse one oh five it says",
        "John three. Sixteen people came to him.",
        "John three verse sixteen and verse eighteen say so",
        "Romans 8 , verse 28 to the end of the chapter . Look at the next verse . Then verse 31 .",
        "Look at verse 20 in Jude and then verse four back in First John chapter two",
        "Ephesians two eight nine and ten Paul writes chapter four next",
        "Second Timothy three sixteen Second Peter one twenty one the prophets",
        "Mark eleven one hundred people came . Now verse eleven . Verse twenty four",
        "Psalm one hundred eighteen verse twenty five it is a prayer",
        "Genesis one one to two three God rested",
        "in chapter thirty seven Ezekiel saw bones in verse seven they came together",
    ] {
        assert_eq!(
            only(as_spoken(text, true)),
            only(as_spoken(text, false)),
            "{text}"
        );
    }
}
