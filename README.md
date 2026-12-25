<p align="center">
  <img src="docs/images/banner.png" alt="ExAuditu: live transcription and speech-triggered actions" width="800">
</p>

# ExAuditu

ExAuditu listens to a sermon as it is preached. It writes down the words as they are spoken, and says which Bible passage has just been named, about a second after the preacher says it. It is free, from [Sola Fide](https://solafide.dev).

- **Everything happens on your own computer.** No sound and no text is sent anywhere. The internet is needed once, to download the speech model.
- **It hears whatever your computer hears**: a microphone, the feed from the sound desk, a recording, or sound sent by another program.
- **It picks the speech engine that suits your computer**, by trying it. No special graphics card is needed.
- **Other programs can use what it hears.** It can write every word and every passage as [JSON](#json-for-other-programs), so that something else can act on it.

It is a command-line program: you type a command in a window, and it answers there. ExAuditu is meant to grow into a tool that does things when something is said, of any kind; the Bible references are the first thing it can recognize. It works beside [VivaVox](https://github.com/solafide-dev/vivavox) and any other audio source, and is separate from [ChurchKit](https://github.com/solafide-dev/church-kit).

The name comes from Romans 10:17 in the Vulgate, *fides ex auditu*, "faith comes from hearing" (*ex auditu*, Latin for "from hearing").

## Install it

ExAuditu runs on Windows, macOS and Linux. You build it on your computer once, which takes a few minutes and three steps.

**1. Install Rust and Git.** Get Rust from [rustup.rs](https://rustup.rs) and Git from [git-scm.com](https://git-scm.com/downloads). On Windows, say yes when Rust offers to install the Visual Studio C++ tools. On Linux, also install the sound library's files: `sudo apt install build-essential libasound2-dev`.

**2. Get ExAuditu and build it.** Open a terminal (on Windows, PowerShell) and type:

```bash
git clone https://github.com/solafide-dev/exauditu
cd exauditu
cargo install --path crates/exauditu
```

Build it from inside its folder, as here, because it has settings there that the build needs.

**3. Let it look at your computer:**

```bash
exauditu check
```

This downloads the speech model, tries it for a few seconds and tells you what it chose. The two models it chooses between are 850 MB together, and are downloaded once. If a download is cut off, type the command again and it carries on.

## Use it

See which sound inputs there are:

```bash
exauditu devices
```

Listen to the computer's usual input, or to one you name. Part of the name is enough:

```bash
exauditu listen
exauditu listen --device "Line In"
```

You will see something like this, with the passages marked `>>`:

```text
[0:12:04] Turn with me to the gospel of John chapter three
    >> John 3
[0:12:07] verse sixteen
    >> John 3:16
[0:12:08] For God so loved the world.
```

A passage is shown as soon as it could be complete, so "John three" shows John 3, and John 3:16 follows when "sixteen" is said. If the words after it show it was no passage at all, it says `>> not John 3`. Press Ctrl+C to stop.

If the sound input is unplugged, ExAuditu says so, waits, and carries on when it is back.

**A recording.** WAV, MP3, M4A, FLAC and OGG files work, as fast as your computer can go. Other kinds, such as Opus or a video, work when [ffmpeg](https://ffmpeg.org/download.html) is installed. With `--real-time` it takes as long as the recording, which is a good way to see how it will do on a Sunday:

```bash
exauditu listen --file sermon.mp3
exauditu listen --file sermon.mp3 --real-time
```

**A sound desk with many channels.** If the desk sends each microphone as a channel of its own, listen only to the preacher's. Here, the third:

```bash
exauditu listen --device "USB Mixer" --channel 3
```

**A stream.** ExAuditu can listen to an internet or network stream (HTTP audio, HLS, RTMP, RTSP or SRT). This needs [ffmpeg](https://ffmpeg.org/download.html). If the stream drops, ExAuditu says so and keeps trying until it is back:

```bash
exauditu listen --stream https://example.org/live.m3u8
```

**Sound from another program.** Anything that can send plain samples can feed it, as ffmpeg does here:

```bash
ffmpeg -loglevel error -i service.mkv -f s16le -ac 1 -ar 16000 - | exauditu listen --stdin
```

The samples are 16-bit little-endian, one channel, 16,000 a second. For others, say so with `--rate`, `--channels` and `--format f32le`.

## Choosing an engine

A speech engine is the part that turns sound into words. There are three, and unless you say otherwise ExAuditu chooses between the first two.

| Engine | Good at | Needs | Download |
| --- | --- | --- | --- |
| `nemotron` | Quick and accurate. The first choice. | A fairly strong processor, and 2 GB of free memory | 661 MB |
| `zipformer` | Quick and light. Misses more. | Nearly any computer of the last ten years | 190 MB |
| `whisper` | The most accurate, but it answers only when the speaker pauses, some seconds later. | A graphics card, and [a build that includes it](#building-with-whisper) | 574 MB |

**How it chooses.** It looks at how much memory is free, then gives Nemotron 12 seconds of sound, on about half the processor's cores, because your presentation software needs the rest. If Nemotron finishes in half that time or less, it is used. If not, Zipformer is. The answer is remembered. To see it, or to check again after changing something in the computer:

```bash
exauditu check
exauditu check --again
```

**If the computer struggles during a service.** When Nemotron has been more than 3 seconds behind the speaker for 10 seconds, ExAuditu changes to Zipformer, tells you, and goes on from the same place. It then starts with Zipformer from there on, until you type `exauditu check --again`.

If an engine is ever 30 seconds behind, ExAuditu leaves out the sound it has not got to, says so, and goes on from the present.

**Choosing yourself.** Name one for this time:

```bash
exauditu listen --engine zipformer
```

Or for always, in the settings file. This command makes the file, if there is none, and says where it is:

```bash
exauditu settings
```

Open it in any text editor. It explains each setting: what to listen to (`[audio]`), and the engine and how many processor threads it may use (`[speech]`). What you type after `listen` goes before the file. An engine you name is always used, whatever the computer; if it falls behind, ExAuditu tells you but does not change it.

### The models

`exauditu models` lists the speech models, their licences and where they are kept. `exauditu models fetch` downloads the two that are chosen between, so that a computer can be made ready while it has internet; add a name, such as `whisper`, for another.

They come from the public pages of the projects that prepare them, always the same version, and each file is checked before it is used. Nemotron is licensed by NVIDIA Corporation under the NVIDIA Open Model License: free to use, in a church too. Please read it: using the model means accepting it. The licence is kept beside each model, and all are in [`licenses/`](licenses) and [NOTICE](NOTICE).

## JSON, for other programs

With `--json`, `listen` writes one JSON object to a line, as things happen, on standard output. Messages for a person go to standard error.

```bash
exauditu listen --json
```

Every line has:

| Field | Meaning |
| --- | --- |
| `type` | What happened: `started`, `partial`, `final`, `reference`, `notice` or `stopped` |
| `elapsed` | Seconds since listening began, by the clock |
| `heard` | Seconds of sound the engine has worked through. With live sound, `elapsed` less `heard` is how far behind it is. |

All other times (`start`, `end`) are seconds of sound from the beginning, counting any that was left out. New fields and types may be added; ignore those you do not know.

**`started`** comes first: `engine` (`nemotron`, `zipformer` or `whisper`), `threads`, `reason` (one line on why that engine) and `source`.

**`partial`** is the phrase being spoken, all of it so far. **`final`** is the same phrase when it is over; it will not change.

```json
{"elapsed":6.131,"heard":5.6,"type":"partial","phrase":3,"start":3.2,"end":5.44,"text":"turn to John three","settled":3,"words":[{"text":"turn","start":3.2,"end":3.44},{"text":"to","start":3.52,"end":3.6},{"text":"John","start":4.4,"end":4.64},{"text":"three","start":5.2,"end":5.44}]}
```

| Field | Meaning |
| --- | --- |
| `phrase` | Its number. Each `partial` replaces the one before with the same number, and so does the `final`. |
| `text` | The words as they were heard: "one Samuel twenty eight" stays that way here |
| `settled` | How many words, from the first, will not change. Only the last word ever may. |
| `words` | Each word with its times |

**`reference`** is a Bible passage:

```json
{"elapsed":6.695,"heard":6.16,"type":"reference","id":4,"state":"early","reference":"John 3:16","book":"John","book_number":43,"from":{"chapter":3,"verse":16},"to":{"chapter":3,"verse":16},"kind":"explicit","confidence":0.97,"text":"John three sixteen","start":4.4,"end":5.92}
```

| Field | Meaning |
| --- | --- |
| `id` | Its number. The same number again is a correction, and replaces the one before. |
| `state` | `early`: right if nothing more is said; "John 3" may yet become "John 3:16". `certain`: the speaker has gone on, and this is it. `withdrawn`: it was no reference after all. |
| `reference` | As it is written: `John 3:16-18` |
| `book`, `book_number` | The name, and 1 for Genesis to 66 for Revelation |
| `from`, `to` | The first and last chapter and verse. `verse` is null when only a chapter was named. |
| `also` | More verses, when a list was named: the 18 of `John 3:16, 18`. Left out when there are none. |
| `kind` | `explicit` when the book was named, `continuation` for a bare "verse 17" |
| `confidence` | From 0 to 1 |
| `text`, `start`, `end` | The words it was found in, and when they were said |
| `alternatives` | Other passages a bare "verse 17" may mean, the likeliest first. Left out when there are none. |

To act at once, use `early` and be ready to correct it. To act once, wait for `certain`, which comes with the next words, or after 2.5 seconds of silence.

**`notice`** is something a person should know. `text` says it, and `code` is one of `behind` (the engine cannot keep up), `engine_changed`, `sound_dropped` (some was left out to catch up), `device_lost`, `device_back`, `stream_lost`, `stream_back` and `source_failed`.

**`stopped`** comes last.

`exauditu devices --json` and `exauditu check --json` write one JSON object or list each.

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

### As a library

`exauditu-speech` has one interface for every engine, and `live::listen`, which does all of the above and calls you with each event. That includes `What::Level`, about ten times a second, for a sound meter; the program does not print it.

```rust
use exauditu_speech::{audio::{Channel, Source}, live, EngineKind};

let plan = live::Plan {
    engine: EngineKind::Nemotron,
    threads: 4,
    reason: "a test".into(),
    fallback: Some(EngineKind::Zipformer),
};
live::listen(plan, Source::Device(None), Channel::Mix, stop, &mut |event| {
    println!("{:?}", event.what);
})?;
```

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

A piece that stops in the middle of what may be a reference ("Look at verse 4") is held until the next piece or `flush`. `session.preview` says what it would be if nothing more were said.

### Building with Whisper

Whisper is left out of the usual build, because it needs more to build, and a program that has it will not start on a computer without a graphics driver.

```bash
cargo install --path crates/exauditu --features whisper
exauditu listen --engine whisper
```

It also needs [CMake](https://cmake.org) and [LLVM](https://llvm.org) (for libclang), and, on Windows and Linux, the [Vulkan SDK](https://vulkan.lunarg.com). On Ubuntu: `sudo apt install cmake libclang-dev libvulkan-dev glslc spirv-headers`.

On Windows and Linux it uses Vulkan rather than NVIDIA's CUDA. Vulkan is part of every graphics driver, so there is nothing more to install, and it runs on AMD and Intel cards and on NVIDIA cards as old as the GTX 900 series, which new versions of CUDA have dropped. On a Mac it uses Metal.

### Tests

```bash
cargo test --workspace
```

These need no model. One of them is left out unless asked for, because it needs ffmpeg: `cargo test -p exauditu-speech --lib -- --ignored`. One more test runs the real engines on recordings of your own:

```bash
exauditu models fetch
EXAUDITU_TEST_AUDIO=sermon.wav cargo test -p exauditu-speech --release -- --ignored
```

Set `EXAUDITU_HOME` to a folder to keep models and settings there instead of the usual place.

### Measuring the detector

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

### Regenerating the data

```bash
python3 scripts/generate-versification.py
```

This fetches the pinned `sillsdev/libpalaso` UBS/Paratext `.vrs.txt` files and regenerates `crates/exauditu-scripture/src/versification.rs`. Pass `--from-dir <path>` to regenerate offline from local `.vrs.txt` files.

There is no Bible text here to regenerate: it comes with Scriptorium, at the release named in `Cargo.toml`.

### Layout

- `crates/exauditu`: the `exauditu` program.
- `crates/exauditu-speech`: sound input, the speech engines and models, the choice between them, and listening.
- `crates/exauditu-core`: the plugins put together with the actions they fire, their settings and the log of each session. Its [INTERFACE.md](crates/exauditu-core/INTERFACE.md) describes it.
- `crates/exauditu-plugin`: what a plugin is. See [Writing a plugin](docs/writing-a-plugin.md).
- `crates/plugins/`: the plugins, Bible and Phrases. Their details are in [docs/reference/plugins.md](docs/reference/plugins.md), and their settings in [docs/reference/settings.md](docs/reference/settings.md).
- `crates/exauditu-scripture`: the reference detector and versification tables.
- `crates/exauditu-eval`: the `exauditu-eval` tool, for measuring the detector.
- `scripts/`: writes the versification tables, and fetches the speech library with a checksum.
- `branding/` and `docs/images/`: logo, icon, and README banner.
- `licenses/`: the licences of the speech models. `NOTICE`: everything by others that is used here.

## License

MIT, the same as ChurchKit and VivaVox. See [LICENSE](LICENSE) and [NOTICE](NOTICE). The speech models have [licences of their own](#the-models).
