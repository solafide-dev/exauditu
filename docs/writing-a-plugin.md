# Writing a plugin

A plugin notices one kind of thing in what is said. The Bible plugin notices passages; the Phrases plugin notices wording that a church sets up itself. This guide is for a programmer who wants ExAuditu to notice something else.

Try the Phrases plugin first. It listens for any wording, takes numbers and names out of it, and needs no programming.

A plugin is written in Rust, lives in ExAuditu's own project, and is built into the program. There is no way to drop one into an installed copy.

## What a plugin does

It is given what was said, a few words at a time, and reports what it noticed. That is all. It does not send anything, start anything or keep a log: the user attaches [actions](reference/settings.md) to it, and ExAuditu fires them.

```text
pieces of text  ->  your plugin  ->  detections  ->  the log, and the user's actions
```

## The interface

It is in the crate `exauditu-plugin`, in `crates/exauditu-plugin/src/lib.rs`.

| Method | When it is called | What it does |
| --- | --- | --- |
| `info` | At any time | Says what the plugin is: its name, the details its detections carry, its settings, and an example |
| `configure` | At the start, and when the user changes a setting | Takes the settings. On a mistake it returns a sentence for the user, and changes nothing. |
| `on_text` | About twice a second while someone speaks | Takes the next piece of text and returns what was noticed |
| `on_next` | When the next word has begun, and may still grow: "six" may become "sixteen" | Returns what that already settles. You can leave it out; it only makes a detection come sooner. |
| `on_short_pause` | Half a second before `flush`, at the same pause | Returns what is plainly complete already. You can leave it out too. |
| `flush` | At a pause of a few seconds, and when listening stops | Returns anything that was held back, waiting for more words |
| `reset` | When a new session begins | Forgets everything that was said |

A `Piece` has `text`, and `start` and `end` in seconds of sound. The words in it will not change any more. A piece can end anywhere, in the middle of a sentence too, so what you listen for may be spread over two pieces or more.

A `Detection` has:

| Field | Meaning |
| --- | --- |
| `kind` | A word of your own for what it is, such as `reference` |
| `summary` | One line for the log. Two detections with the same summary count as the same thing said twice, and an action does not fire again for the second within its quiet time. |
| `confidence` | From 0 to 1. A new action fires from 0.85. |
| `heard` | The words that caused it |
| `start`, `end` | When they were said |
| `fields` | The details, by name. The user puts them in an action as `{{name}}`. |
| `alternatives` | Other things it may have been, the likeliest first, each with the same details |

## An example

This plugin notices a Bible translation being named, so that the slides can change to it.

Make a folder `crates/plugins/translations` with a `Cargo.toml`:

```toml
[package]
name = "exauditu-plugin-translations"
version.workspace = true
edition.workspace = true
license.workspace = true

[dependencies]
exauditu-plugin = { path = "../../exauditu-plugin" }
serde = { version = "1", features = ["derive"] }
serde_json = "1"
```

And `src/lib.rs`:

```rust
use exauditu_plugin::*;
use serde::Deserialize;
use serde_json::json;

/// What the user can set. `deny_unknown_fields` reports a misspelt name.
#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Set {
    names: Vec<String>,
}

impl Default for Set {
    fn default() -> Self {
        Set { names: vec!["King James".into(), "New International".into()] }
    }
}

#[derive(Default)]
pub struct TranslationsPlugin {
    set: Set,
    /// The end of what was said, in case a name is cut in two.
    tail: String,
}

fn found(name: &str, start: f64, end: f64) -> Detection {
    Detection {
        kind: "translation".into(),
        summary: name.into(),
        confidence: 0.9,
        heard: name.into(),
        start,
        end,
        fields: Fields::new().with("translation", name),
        alternatives: Vec::new(),
    }
}

impl Plugin for TranslationsPlugin {
    fn info(&self) -> PluginInfo {
        PluginInfo {
            name: "translations".into(),
            title: "Translations".into(),
            description: "Notices when a Bible translation is named.".into(),
            fields: vec![FieldInfo::new("translation", "The translation that was named", "King James")],
            settings: vec![SettingInfo {
                name: "names".into(),
                title: "Names".into(),
                description: "The names to listen for.".into(),
                kind: SettingKind::Lines,
                default: json!(Set::default().names),
                example: json!(["King James"]),
            }],
            label: "translation".into(),
            example: found("King James", 0.0, 1.0),
        }
    }

    fn configure(&mut self, settings: &Settings) -> Result<(), String> {
        let set: Set = settings.read()?;
        if set.names.iter().any(|n| n.trim().is_empty()) {
            return Err("a name is empty".into());
        }
        self.set = set;
        Ok(())
    }

    fn on_text(&mut self, piece: &Piece) -> Vec<Detection> {
        self.tail = format!("{} {}", self.tail, piece.text);
        let said = self.tail.to_lowercase();
        let mut out = Vec::new();
        let mut done = 0;
        for name in &self.set.names {
            if let Some(at) = said.rfind(&name.to_lowercase()) {
                out.push(found(name, piece.start, piece.end));
                done = done.max(at + name.len());
            }
        }
        // Keep only words not yet used, and no more than a name needs.
        let words: Vec<&str> = said.get(done..).unwrap_or("").split_whitespace().collect();
        self.tail = words[words.len().saturating_sub(5)..].join(" ");
        out
    }

    /// Nothing is held back here.
    fn flush(&mut self) -> Vec<Detection> {
        Vec::new()
    }

    fn reset(&mut self) {
        self.tail.clear();
    }
}

// Try it: a name spread over two pieces.
let mut plugin = TranslationsPlugin::default();
let piece = |text: &str| Piece { text: text.into(), start: 0.0, end: 1.0 };
assert!(plugin.on_text(&piece("I am reading from the King")).is_empty());
let heard = plugin.on_text(&piece("James this morning."));
assert_eq!(heard[0].summary, "King James");
assert!(plugin.on_text(&piece("Turn with me")).is_empty());
```

The last lines, from `// Try it`, belong in a test. Leave them out of `src/lib.rs`, or put them in a `#[test]`.

## Things to get right

- **Declare every detail in `info`.** The window offers them to the user, and an action that uses any other is refused. If a detail is sometimes missing, mark it with `.optional()`, and leave it out of `fields` when there is none.
- **Give every detail a value in the example.** The Test button sends it.
- **Hold back what may still grow.** "Hymn number three" may become "three hundred". Return nothing yet, and decide when more words come, or in `flush`.
- **Be honest about `confidence`.** Users set their actions by it.
- **Be quick.** `on_text` is called in the middle of listening. Load what is large in `configure`.
- **Open no connection, start no program, and read only files that the user named in a setting.** People trust that what is said stays on their computer unless they set up an action.
- **Write `description` and every mistake for a church volunteer**, not for a programmer.

## Adding it to the project

1. Add `"crates/plugins/translations"` to `members` in the `Cargo.toml` at the top.
2. Add `exauditu-plugin-translations = { path = "../plugins/translations" }` to the dependencies in `crates/exauditu-core/Cargo.toml`.
3. Add a line to the list in `crates/exauditu-core/src/plugins.rs`:

   ```rust,ignore
   Box::new(exauditu_plugin_translations::TranslationsPlugin::default()),
   ```

4. Write the reference pages again. The tables of details and settings are made from what `info` says:

   ```bash
   cargo run -p exauditu-core --example write-reference
   ```

The window, the settings file and the command line find it from there. Nothing else needs to change.

## Testing it

Put tests beside the code: give it pieces and look at what comes back. Try a phrase cut in two, a pause in the middle, and sentences that are close to what you listen for and are not it.

Then run it over a whole transcript, and read what it finds. No action is fired:

```bash
exauditu plugin test translations sermon.txt
```

The transcript is plain text. A line may begin with its time, `[0:12:04]`. The output of `exauditu listen --json` works too, and so does a transcript from ChurchKit.

Before you send it in:

```bash
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```
