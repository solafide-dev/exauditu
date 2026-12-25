<p align="center">
  <img src="docs/images/banner.png" alt="ExAuditu: live transcription and speech-triggered actions" width="800">
</p>

# ExAuditu

ExAuditu listens to a sermon as it is preached, writes down the words, and notices things in them: a Bible passage being named, or a phrase you choose. Then it does what you have set up: it tells your slides program which verse was named, or starts a program of yours. It is free, from [Sola Fide](https://solafide.dev), and runs on Windows, macOS and Linux.

![The ExAuditu window: the words on the left, and on the right the passages noticed and the actions fired](docs/images/live.png)

- **Everything happens on your own computer.** No sound and no text is sent anywhere, except by the actions you set up. The internet is needed once, to download the speech model.
- **It hears what your computer hears**: a microphone, the feed from the sound desk, a recording, or an internet stream.
- **Two plugins come with it.** One hears [Bible passages](docs/bible-plugin.md), and follows along when only "verse 17" is said. The other hears [phrases of your own](docs/phrases-plugin.md), such as "hymn number 342".
- **You decide what happens.** An [action](docs/actions.md) can call a web address, or run a program. It can fire at once, as soon as ExAuditu is sure enough, or after you click. If more words change what was heard, John 3 to John 3:16, it is corrected.
- **It picks the speech engine that suits your computer**, by trying it. No special graphics card is needed.

It works beside [VivaVox](https://github.com/solafide-dev/vivavox), which records the service, and is separate from [ChurchKit](https://github.com/solafide-dev/church-kit).

The name comes from Romans 10:17 in the Vulgate, *fides ex auditu*, "faith comes from hearing" (*ex auditu*, Latin for "from hearing").

## Get it

Download the installer for your computer from the [releases page](https://github.com/solafide-dev/exauditu/releases). There is one installer for each system, with the window, the `exauditu` command and everything they need.

| System | Download |
| --- | --- |
| Windows | `ExAuditu_…_x64-setup.exe` |
| Mac with Apple silicon | `ExAuditu_…_aarch64.dmg` |
| Mac with an Intel processor | `ExAuditu_…_x64.dmg` |
| Linux | `ExAuditu_…_amd64.deb`, `.rpm` or `.AppImage` |

The releases so far are pre-releases, and the installers are not code-signed, so your system may warn you the first time. The release notes say how to open it all the same, and [Getting started](docs/getting-started.md) goes on from there.

## The window

ExAuditu sits beside the clock, and its window has five places:

| Place | What it is for |
| --- | --- |
| **Live** | Start and Stop. The words as they are spoken, what was noticed, and what was done about it. Anything waiting for your click is at the top. |
| **Plugins** | What to listen for, and the actions |
| **Audio** | Where the sound comes from |
| **Speech** | The speech engine, and its model |
| **Settings** | Starting by itself, and how long logs are kept |

To begin, choose the sound under **Audio** and press **Start** under **Live**. [Getting started](docs/getting-started.md) goes through it step by step, to the first passage sent to another program.

## The guides

| Guide | What it is for |
| --- | --- |
| [Getting started](docs/getting-started.md) | Installing, choosing the sound, and listening for the first time |
| [Audio sources](docs/audio-sources.md) | A sound input, a recording, or a stream |
| [Speech engines](docs/speech-engines.md) | The automatic choice, choosing one yourself, and the models |
| [The Bible plugin](docs/bible-plugin.md) | What it hears, and the details it gives |
| [The Phrases plugin](docs/phrases-plugin.md) | Listening for your own words |
| [Actions](docs/actions.md) | Doing something about it |
| [The settings file](docs/settings-file.md) | Every setting |
| [The command line](docs/command-line.md) | Every command, and JSON for other programs |
| [Writing a plugin](docs/writing-a-plugin.md) | For programmers |
| [When something goes wrong](docs/troubleshooting.md) | No sound, falling behind, an action failing |

They are also listed, in the order to read them, in [docs/README.md](docs/README.md).

## The command line

The `exauditu` command does the same without a window, with the same settings:

```bash
exauditu listen
```

```text
[0:12:04] Turn with me to the gospel of John chapter three verse sixteen for God
    >> #7 John 3:16 (0.92, may change)
       Tell the slides computer: fired for #7 John 3:16, 200 OK
    >> #7 John 3:16 (1.00)
[0:12:09] so loved the world.
```

`exauditu listen --json` writes every word and every detection as JSON, for another program to read. `exauditu devices` lists the sound inputs, `exauditu listen --file sermon.mp3` goes through a recording, and `exauditu --headless` runs by the settings file alone. [The command line](docs/command-line.md) has them all.

## Which references it finds

- Finds explicit references in spoken and written forms: `John 3:16`, `one Samuel twenty eight`, `Psalm one oh two`, `first Corinthians thirteen four`, `Romans 8`, `1 Cor. 13:4`, `Genesis 1:1-2:3`, `John 3:16, 18`, `Ephesians 2, 8, 9, and 10`, and book/chapter named after the verse (`verse 20 in Jude`, `verse 23 with me in chapter 4`).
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

To hear a passage being read, the words spoken are compared with the text of the passages already named, in the [Berean Standard Bible](https://berean.bible) (public domain). The comparison is loose, so the preacher may read from another translation. The text comes from [Scriptorium](https://github.com/solafide-dev/scriptorium), which carries that Bible and reads others. The library works without the text; the `bsb` feature builds it in.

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

## For developers

### Building it yourself

**1. Install Rust and Git.** Get Rust from [rustup.rs](https://rustup.rs) and Git from [git-scm.com](https://git-scm.com/downloads). On Windows, say yes when Rust offers to install the Visual Studio C++ tools. On Linux, also install what the window and the sound need:

```bash
sudo apt install build-essential curl libasound2-dev libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev
```

**2. Get ExAuditu**, and the two programs that the window carries with it. On Windows, type these in Git Bash:

```bash
git clone https://github.com/solafide-dev/exauditu
cd exauditu
scripts/fetch-ffmpeg.sh x86_64-unknown-linux-gnu
scripts/bundle-cli.sh
```

In place of `x86_64-unknown-linux-gnu`, give your own system: `x86_64-pc-windows-msvc` for Windows, `aarch64-apple-darwin` for a Mac with an Apple chip, or `x86_64-apple-darwin` for one with an Intel chip.

**3. Open the window:**

```bash
cargo run --release -p exauditu-app
```

To make the installers, `cargo install tauri-cli`, then `cargo tauri build` in `crates/exauditu-app`.

For the command line alone, step 2 needs only the first two lines, and then:

```bash
cargo install --path crates/exauditu
```

Build from inside the folder, because it has settings there that the build needs. A recording in an unusual format, or a stream, then needs [ffmpeg](https://ffmpeg.org/download.html) on the computer.

### As a library

`exauditu-speech` has one interface for every engine, and `live::listen`, which calls you with each event. `exauditu-core` has a `Hub`: give it the settled text, and it runs the plugins, fires the actions and keeps the log. The window and the command line are both made of these two.

```rust
use exauditu_core::{paths, Hub, Piece};
use exauditu_speech::{audio::{Channel, Source}, live::{self, What}, EngineKind};

let hub = Hub::open(paths::settings_file()?, Some(paths::data_dir()?), |event| {
    println!("{}", event.to_json());
})?;
hub.start_session()?;

let plan = live::Plan {
    engine: EngineKind::Nemotron,
    threads: 4,
    reason: "a test".into(),
    fallback: Some(EngineKind::Zipformer),
};
live::listen(plan, Source::Device(None), Channel::Mix, stop, &mut |event| match event.what {
    What::Settled(p) => hub.on_text(&piece(p)),
    What::Next(begun) => hub.on_next(begun.map(piece).as_ref()), // for early reports
    What::ShortPause => hub.on_short_pause(),
    What::Pause => hub.flush(),
    _ => {}
})?;
hub.end_session();

fn piece(p: live::Piece) -> Piece {
    Piece { text: p.text, start: p.start, end: p.end }
}
```

[INTERFACE.md](crates/exauditu-core/INTERFACE.md) describes the hub and its events.

`exauditu-scripture` is the reference detector by itself. A session takes the transcript as it arrives:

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

A piece that stops in the middle of what may be a reference ("Look at verse 4") is held until the next piece or `flush`. `session.preview` says what it would be if nothing more were said, with a confidence lowered to how likely that is.

### Building with Whisper

Whisper is left out of the usual build and of the installers, because it needs more to build, and a program that has it will not start on a computer without a graphics driver.

```bash
cargo install --path crates/exauditu --features whisper
exauditu listen --engine whisper
```

It also needs [CMake](https://cmake.org) and [LLVM](https://llvm.org) (for libclang), and, on Windows and Linux, the [Vulkan SDK](https://vulkan.lunarg.com). On Ubuntu: `sudo apt install cmake libclang-dev libvulkan-dev glslc spirv-headers`.

On Windows, have it built in a short folder, because the build makes very long paths that some of its tools cannot open. In PowerShell, before the first command above: `$env:CARGO_TARGET_DIR = "C:/t"`.

On Windows and Linux it uses Vulkan rather than NVIDIA's CUDA. Vulkan is part of every graphics driver, so there is nothing more to install, and it runs on AMD and Intel cards and on NVIDIA cards as old as the GTX 900 series, which new versions of CUDA have dropped. On a Mac it uses Metal.

### Tests

```bash
cargo test --workspace
node --test crates/exauditu-app/ui-tests/words.test.js
```

These need no model. One of them is left out unless asked for, because it needs ffmpeg: `cargo test -p exauditu-speech --lib -- --ignored`. One more test runs the real engines on recordings of your own:

```bash
exauditu models fetch
EXAUDITU_TEST_AUDIO=sermon.wav cargo test -p exauditu-speech --release -- --ignored
```

Set `EXAUDITU_HOME` to a folder to keep models and settings there instead of the usual place.

The tables of settings and details in the guides, and the pages in `docs/reference/`, are written from the code, and a test fails when they are out of date:

```bash
cargo run -p exauditu-core --example write-reference
```

### Measuring the detector

```bash
cargo build --workspace --release

# References in a piece of text, as JSON
./target/release/exauditu-eval detect "first Corinthians thirteen four"

# References in transcript files, one line of JSON for each file
./target/release/exauditu-eval transcript path/to/transcript.json

# How often an early reading stands, from what `exauditu listen --json` wrote
./target/release/exauditu-eval early monday.jsonl tuesday.jsonl

# Run over ChurchKit transcripts (church folders with data/transcripts/*.json)
./target/release/exauditu-eval run path/to/church-a path/to/church-b -o eval-out --sample 300 --windows 60

# After filling in the labels in the sample files
./target/release/exauditu-eval score eval-out
```

`run` writes a summary (counts per church, the most common references, and a check against each sermon's recorded passage), every detection, a sample of detections for labeling precision, and a sample of transcript windows for labeling recall. `score` reads the labels back.

The confidence of a passage that is not settled yet comes from the table that `early` prints. Its values are in `crates/exauditu-scripture/src/early.rs`.

`transcript` and `run` use the built-in Bible text; `--no-bible` turns that off.

Church transcripts are not part of this repository. The tests use made-up sentences and public-domain King James Version wording.

### Regenerating the data

```bash
python3 scripts/generate-versification.py
```

This fetches the pinned `sillsdev/libpalaso` UBS/Paratext `.vrs.txt` files and regenerates `crates/exauditu-scripture/src/versification.rs`. Pass `--from-dir <path>` to regenerate offline from local `.vrs.txt` files.

There is no Bible text here to regenerate: it comes with Scriptorium, at the release named in `Cargo.toml`.

### Layout

- `crates/exauditu-app`: the window, the tray icon and the installers. See [its README](crates/exauditu-app/README.md).
- `crates/exauditu`: the `exauditu` program for the command line.
- `crates/exauditu-speech`: sound input, the speech engines and models, the choice between them, and listening.
- `crates/exauditu-core`: the plugins put together with the actions they fire, their settings and the log of each session. Its [INTERFACE.md](crates/exauditu-core/INTERFACE.md) describes it.
- `crates/exauditu-plugin`: what a plugin is. See [Writing a plugin](docs/writing-a-plugin.md).
- `crates/plugins/`: the plugins, Bible and Phrases. Their details are in [docs/reference/plugins.md](docs/reference/plugins.md), and their settings in [docs/reference/settings.md](docs/reference/settings.md).
- `crates/exauditu-scripture`: the reference detector and versification tables.
- `crates/exauditu-eval`: the `exauditu-eval` tool, for measuring the detector.
- `scripts/`: writes the versification tables, fetches the speech library with a checksum, and fetches the ffmpeg that the installers carry.
- `branding/` and `docs/images/`: logo, icon, and README banner.
- `licenses/`: the licences of the speech models. `NOTICE`: everything by others that is used here.

## License

MIT, the same as ChurchKit and VivaVox. See [LICENSE](LICENSE) and [NOTICE](NOTICE). The speech models have [licences of their own](docs/speech-engines.md#the-models), in [`licenses/`](licenses). ffmpeg, a separate program that the installers carry, has its own too.
