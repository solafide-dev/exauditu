<p align="center">
  <img src="docs/images/banner.png" alt="ExAuditu: live transcription and speech-triggered actions" width="800">
</p>

# ExAuditu

ExAuditu is a free tool from [Sola Fide](https://solafide.dev) that listens to live audio, transcribes it locally, and triggers actions from what is spoken. Its built-in example is recognizing Bible references during a sermon and suggesting or presenting the verse in [FreeShow](https://freeshow.app) or other church software. It is designed to work alongside [VivaVox](https://github.com/solafide-dev/vivavox) or any other audio source, and ships separately from [ChurchKit](https://github.com/solafide-dev/church-kit).

The name comes from Romans 10:17 in the Vulgate, *fides ex auditu*, "faith comes from hearing" (*ex auditu*, Latin for "from hearing").

## Current scope (M0): Bible reference detector

This workspace currently contains the offline Bible reference detector (`exauditu-scripture`) and an evaluation CLI (`exauditu-eval`) used to measure accuracy on real sermon transcripts before adding live transcription, rules, and actions.

What the detector does:

- Finds explicit references in spoken and written forms: `John 3:16`, `first Corinthians thirteen four`, `Romans 8`, `1 Cor. 13:4`, `Genesis 1:1-2:3`, `John 3:16, 18`, `Ephesians 2, 8, 9, and 10`, and book/chapter named after the verse (`verse 20 in Jude`, `verse 23 with me in chapter 4`).
- Follows continuations: `verse 17`, `verses 8 through 13`, `the next verse`, `chapter 4`, `the previous chapter`. See [Which passage is meant](#which-passage-is-meant).
- Checks chapter and verse counts against UBS/Paratext versification tables from [SIL Global's `libpalaso`](https://github.com/sillsdev/libpalaso) (MIT License; see [NOTICE](NOTICE)). Defaults to the standard English versification (`Versification::English`, matching modern English Bibles and FreeShow), with `Original` (Hebrew Masoretic/BHS + Greek NT), `Vulgate`, and `Septuagint` tables bundled and selectable via `Options::versification`. The Rust tables are generated reproducibly by `scripts/generate-versification.py`.
- Rejects nonexistent start chapters and start verses (`John 3:99` is ignored), and clamps ranges whose end runs past the chapter or book's length (`Psalm 23, 1-8` becomes `Psalm 23:1-6` with `clamped: true`, lowered confidence, and `"clamped"` in `note`).

Quote matching (recognizing a verse read aloud when its passage has not been named) is not built yet.

### Which passage is meant

A preacher names a passage once and then says only "verse 11", often after a detour through another book. The detector works out which passage is meant from what has been said so far. Nobody types the sermon's passage in, and it never uses later speech, so it works live.

- **The main passage.** The book and chapter named most and read aloud most is the sermon's main passage, and lasts the whole sermon. Every other passage is a side passage, and fades 10 minutes after it was last used.
- **Back to the main passage.** A bare verse or chapter goes to the main passage, unless a side passage was in use moments ago. The one not chosen is given in `alternatives`, so an operator can pick it: `Mark 11:11`, then `Psalm 118:11`.
- **Names.** A bare book or person's name changes the book only if a chapter or verse follows in the same phrase: "Ezekiel's valley in chapter 37" does, "John, whose surname was Mark" does not.
- **A book named again and again** without a number counts toward the main passage, in proportion to how often it is said. The first two times count for nothing, and names shared with people in the stories (John, James, Jonah and so on) count only when spoken of as a book ("in James", "the book of Jonah") or when that book is already the main one. "Chapter 2" then goes to that book. A bare "verse 9" gets no answer while no chapter of it is known, rather than a guess, unless a side passage outweighs the book or the book has only one chapter.
- **The next and the previous chapter** are counted from the main passage, for that mention only.
- **A verse a passage does not have** goes to the likeliest earlier passage that has it.

To hear a passage being read, the words spoken are compared with the text of the passages already named, in the [Berean Standard Bible](https://berean.bible) (public domain). The comparison is loose, so the preacher may read from another translation. The library works without the text; the `bsb` feature builds it in.

In JSON, `alternatives` is a list of up to two other references, the likeliest first. It is left out when there are none.

### Accuracy on sermon transcripts

Every place where a verse or chapter number is spoken without its book was labeled from the transcript, in two sets of sermons kept apart from the ones the rules were tuned on. **An AI made these labels**, not a person, without seeing any detector's answers. The same AI wrote the rules. "Before" is the detector that carried on from the last passage named. "Right" means the right book, chapter and first verse.

| Continuations right as the first suggestion | Before | Now | Now, first or second |
| --- | --- | --- | --- |
| First set: 40 sermons at random, 275 spoken | 46.2% (127) | 91.6% (252) | 94.2% (259) |
| Second set, leftover sermons: 50, 93 spoken | 29.0% (27) | 51.6% (48) | 52.7% (49) |
| Second set, book often named without a chapter: 16, 90 spoken | 42.2% (38) | 52.2% (47) | 63.3% (57) |

| Of the suggestions made, how many are right | Before | Now |
| --- | --- | --- |
| First set | 69.0% (127 of 184) | 92.6% (252 of 272) |
| Second set, leftover sermons | 45.0% (27 of 60) | 61.5% (48 of 78) |
| Second set, book often named without a chapter | 80.9% (38 of 47) | 54.7% (47 of 86) |

How to read these:

- The first set is a fair sample of the sermons, but its mistakes were read before the rule on repeated book names was written, so its figure is somewhat flattering. It was 86.9% (239) before that rule.
- The second set is harder than an ordinary sermon. The tuning sermons had been those where the passage is clearly named, and the second set is what was left. In two thirds of its continuations the passage had never been named with its number beforehand.
- The rule on repeated names raised the third row from 39 to 47 right, all in three sermons, and changed no first suggestion in the second row.
- Sermons differ a good deal. Resampling whole sermons gives 95% ranges of 87% to 95% for the first row and 32% to 74% for the second.
- Without the Bible text the first row is 90.5% (249), and the other two do not change.

Explicit references did not get worse. In random stretches of the two sets, 64 of the 65 spoken are found, and 63 were before.

The remaining mistakes are mostly of these kinds:

- **The main passage is never named with its number**: it is read aloud first, or shown on a screen, or announced as "Corinthians 10" without saying which letter. The detector then has only the side passages to choose from, and suggests one of them. This is by far the largest kind.
- A book named often, but mostly after the first verses have been discussed, or beside a passage read aloud at length.
- A side passage that is used for a while: the main passage is suggested first, and the right one is usually second.
- A new book named without a number a little too far from it, or together with another name, so the number goes to a passage already in play.

## Running it

```bash
cargo build --workspace --release

# References in a piece of text, as JSON
./target/release/exauditu-eval detect "first Corinthians thirteen four"

# References in transcript files, one line of JSON for each file
./target/release/exauditu-eval transcript path/to/transcript.json

# Run over ChurchKit transcripts (church folders with data/transcripts/*.json)
./target/release/exauditu-eval run path/to/church-a path/to/church-b -o eval-out --sample 300 --windows 60

# After filling in the labels in the sample files
./target/release/exauditu-eval score eval-out
```

`run` writes a summary (counts per church, the most common references, and a check against each sermon's recorded passage), every detection, a sample of detections for labeling precision, and a sample of transcript windows for labeling recall. `score` reads the labels back.

Both use the built-in Bible text; `--no-bible` turns that off.

Church transcripts are not part of this repository. The tests use made-up sentences and public-domain King James Version wording.

In a program, a session takes the transcript as it arrives:

```rust
use exauditu_scripture::{BibleText, Detector, TimedSegment};

let detector = Detector::default().with_bible(BibleText::bsb()); // needs the `bsb` feature
let mut session = detector.session();
for segment in segments {
    for found in session.push(&segment) {
        println!("{} {:?}", found.reference, found.alternatives);
    }
}
session.flush(); // at a long pause, and at the end
```

A piece that stops in the middle of what may be a reference ("Look at verse 4") is held until the next piece or `flush`.

## Regenerating the data

```bash
python3 scripts/generate-versification.py
```

This fetches the pinned `sillsdev/libpalaso` UBS/Paratext `.vrs.txt` files and regenerates `crates/exauditu-scripture/src/versification.rs`. Pass `--from-dir <path>` to regenerate offline from local `.vrs.txt` files.

```bash
python3 scripts/generate-bsb.py
```

This downloads the Berean Standard Bible from its publisher and writes `crates/exauditu-scripture/data/bsb.txt`. Pass `--from-json <path>` to write it from a ChurchKit `bsb.json` instead.

## Layout

- `crates/exauditu-scripture`: the reference detector library, versification tables and the Berean Standard Bible text.
- `crates/exauditu-eval`: the `exauditu-eval` command-line tool.
- `scripts/generate-versification.py`: reproducible generator for `versification.rs`.
- `scripts/generate-bsb.py`: writes the Bible text.
- `branding/` and `docs/images/`: logo, icon, and README banner.
- `NOTICE`: third-party data attribution (SIL Global `libpalaso`, MIT License; Berean Standard Bible, public domain).

## License

MIT, the same as ChurchKit and VivaVox. See [LICENSE](LICENSE) and [NOTICE](NOTICE).
