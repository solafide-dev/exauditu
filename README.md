# Ex Auditu

Ex Auditu is a free tool from [Sola Fide](https://solafide.dev) that transcribes speech live and can be set up to take actions when certain things are said. The first built-in example is the Bible: when a preacher names or continues a scripture reference, Ex Auditu notices it, so that something can be done with it, such as offering the verse to the person running the presentation software.

It is a second product beside [VivaVox](https://github.com/solafide-dev/vivavox), the audio recorder. It is designed to work with VivaVox's live audio, and to take audio from other sources too.

The name is Latin for "from hearing", from Romans 10:17 in the Vulgate: *fides ex auditu*, "faith comes from hearing".

## Status

**Milestone M0: the Bible reference detector, run offline over recorded sermon transcripts.** It is a library and a command-line evaluation tool. There is no live transcription, no actions and no app yet.

## Plan

| Milestone | What |
| --- | --- |
| M0 | Bible reference detector, checked against recorded sermon transcripts (this is where the project is now) |
| M1 | Live transcription engine |
| M2 | Actions, and offering a detected verse as a suggestion to the operator |
| M3 | Live audio feed from VivaVox |
| M4 | Desktop app |
| M5 | Plugins, so other people can add their own triggers and actions |

## The detector

The crate `ex-auditu-scripture` finds Bible references in text and returns, for each one, the canonical reference, the character span, a confidence and a kind: **explicit** when the book is named in the match, **continuation** when the book and chapter are carried over from the reference named earlier.

It handles:

- Book names, including numbered books ("1 Corinthians", "first Corinthians", "II John"), common spelling variants and mishearings, and abbreviations with or without a period ("Matt 5:9", "Matt. 5:9", "1 Cor 13:4").
- Written and spoken numbers: "John 3:16", "John 3.16", "first Corinthians thirteen four", "John chapter three verse sixteen", "Romans eight twenty-eight", "Romans 8".
- Ranges and lists: "verses 8 through 13", "Genesis 1:1-2:3", "John 3:16, 18", "Ephesians 2, 8, 9, and 10", "verse 34 through the end of the chapter".
- Continuations: "verse 17", "the next verse", "the previous verse", "chapter 4", "chapter 3, verse 6", within a time or distance window after the last reference (10 minutes by default).
- A chapter named after the verse: "verse 23 with me in chapter 4", "Verse 12, chapter 5", "verse 1 of chapter 7".
- A book named after the verse: "verse 20 in Jude", "verse 11 in chapter 11 of Hebrews".
- Checks against real chapter and verse counts, using the versification of the King James Version (public domain), taken from [solafide-dev/gobible](https://github.com/solafide-dev/gobible). So "John 3:99" is not reported, and "Psalm 23, 1-8" stops at verse 1 because Psalm 23 has 6 verses.

The detector was written for this project. No existing parser was reused.

**Not done yet:** quote matching, that is, noticing a verse that is read aloud without its citation. See the TODO in `crates/ex-auditu-scripture/src/lib.rs`.

### Results on sermon transcripts (M0)

The detector was run over the ChurchKit transcripts of three churches, and samples were labeled by hand.

| | Labeled | Result |
| --- | --- | --- |
| Precision, explicit references | 150 detections | 98.7% (148 right, 2 partly right, 0 wrong) |
| Precision, continuations | 150 detections | 60.0% (90 right, 60 wrong) |
| Recall, explicit references | 23 spoken in 60 windows | 100% (23 found) |
| Recall, continuations | 13 spoken in 60 windows | 30.8% (4 found) |

Most continuation mistakes are the wrong book or chapter: the speaker moves to another passage without naming it with a number, or a person's name that is also a book name changes the context. The recall windows are few, so the recall figures are rough.

## Running it

```
cargo build --workspace --release

# References in a piece of text, as JSON
./target/release/ex-auditu-eval detect "first Corinthians thirteen four"

# Run over ChurchKit transcripts (church folders with data/transcripts/*.json)
./target/release/ex-auditu-eval run path/to/church-a path/to/church-b -o eval-out --sample 300 --windows 60

# After filling in the labels in the sample files
./target/release/ex-auditu-eval score eval-out
```

`run` writes a summary (counts per church, the most common references, and a check against each sermon's recorded passage), every detection, a sample of detections for labeling precision, and a sample of transcript windows for labeling recall. `score` reads the labels back.

Church transcripts are not part of this repository. The tests use made-up sentences and public-domain King James Version wording.

## Layout

- `crates/ex-auditu-scripture`: the reference detector library.
- `crates/ex-auditu-eval`: the `ex-auditu-eval` command-line tool.

## License

MIT, the same as ChurchKit and VivaVox. See [LICENSE](LICENSE).
