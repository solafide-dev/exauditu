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
- Tracks continuations from the last named passage within a configurable time or character window: `verse 17`, `verses 8 through 13`, `the next verse`, `chapter 4`.
- Checks chapter and verse counts against UBS/Paratext versification tables from [SIL Global's `libpalaso`](https://github.com/sillsdev/libpalaso) (MIT License; see [NOTICE](NOTICE)). Defaults to the standard English versification (`Versification::English`, matching modern English Bibles and FreeShow), with `Original` (Hebrew Masoretic/BHS + Greek NT), `Vulgate`, and `Septuagint` tables bundled and selectable via `Options::versification`. The Rust tables are generated reproducibly by `scripts/generate-versification.py`.
- Rejects nonexistent start chapters and start verses (`John 3:99` is ignored), and clamps ranges whose end runs past the chapter or book's length (`Psalm 23, 1-8` becomes `Psalm 23:1-6` with `clamped: true`, lowered confidence, and `"clamped"` in `note`).

Quote matching (recognizing a verse read aloud without its citation) is not built yet.

### Evaluation on sermon transcripts (M0)

The detector was run over ChurchKit sermon transcripts, and stratified samples were labeled by hand.

| | Labeled | Result |
| --- | --- | --- |
| Precision, explicit references | 150 detections | 99.3% (149 right, 1 partly right, 0 wrong) |
| Precision, continuations | 150 detections | 60.0% (90 right, 60 wrong) |
| Recall, explicit references | 23 spoken in 60 windows | 100% (23 found) |
| Recall, continuations | 13 spoken in 60 windows | 30.8% (4 found) |

The single explicit partial hit is a hyphenated chapter-verse transcription (`1 Corinthians 10-12` read as a chapter range). Most continuation mistakes are the wrong book or chapter: the speaker moves to another passage without naming it with a number, or a person's name that is also a book name changes the context. The recall windows are few, so the recall figures are rough.

## Running it

```bash
cargo build --workspace --release

# References in a piece of text, as JSON
./target/release/exauditu-eval detect "first Corinthians thirteen four"

# Run over ChurchKit transcripts (church folders with data/transcripts/*.json)
./target/release/exauditu-eval run path/to/church-a path/to/church-b -o eval-out --sample 300 --windows 60

# After filling in the labels in the sample files
./target/release/exauditu-eval score eval-out
```

`run` writes a summary (counts per church, the most common references, and a check against each sermon's recorded passage), every detection, a sample of detections for labeling precision, and a sample of transcript windows for labeling recall. `score` reads the labels back.

Church transcripts are not part of this repository. The tests use made-up sentences and public-domain King James Version wording.

## Regenerating versification tables

```bash
python3 scripts/generate-versification.py
```

This fetches the pinned `sillsdev/libpalaso` UBS/Paratext `.vrs.txt` files and regenerates `crates/exauditu-scripture/src/versification.rs`. Pass `--from-dir <path>` to regenerate offline from local `.vrs.txt` files.

## Layout

- `crates/exauditu-scripture`: the reference detector library and versification tables.
- `crates/exauditu-eval`: the `exauditu-eval` command-line tool.
- `scripts/generate-versification.py`: reproducible generator for `versification.rs`.
- `branding/` and `docs/images/`: logo, icon, and README banner.
- `NOTICE`: third-party data attribution (SIL Global `libpalaso`, MIT License).

## License

MIT, the same as ChurchKit and VivaVox. See [LICENSE](LICENSE) and [NOTICE](NOTICE).
