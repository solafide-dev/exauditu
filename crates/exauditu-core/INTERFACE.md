# The interface of `exauditu-core`

For whoever builds on it: the window, and the command line. If the code and this file differ, one of them is a mistake.

The crate knows nothing of sound or speech. Give it pieces of settled text; it gives back events. It re-exports everything in `exauditu-plugin` (the plugin interface), so depending on `exauditu-core` is enough.

```rust
use exauditu_core::*;
use std::path::PathBuf;
```

Every type that crosses to a window implements `Serialize` and `Deserialize` unless it says otherwise. Field names in JSON are those written here.

## In short

```rust
let hub = Hub::open(paths::settings_file()?, Some(paths::data_dir()?), |event: &Event| {
    println!("{}", event.to_json());          // one line
})?;                                           // Err only if the file is not TOML

hub.start_session()?;                          // Start was pressed: forget, and open a new log
hub.on_text(&Piece { text: "Turn to John 3:16.".into(), start: 1.0, end: 3.2 });
hub.on_next(Some(&Piece { text: "Loo".into(), start: 3.4, end: 3.6 })); // the next word so far; None: none yet
hub.flush();                                   // at a pause: `What::Pause` of exauditu-speech
hub.end_session();                             // Stop was pressed: flushes. Results still to come go in this log.
```

`Hub` is `Send + Sync`, and every method takes `&self`: put it in an `Arc`. The callback is called from several threads, one event at a time, never while the hub holds a lock, so it may call the hub. Keep it quick, or send the event to a channel.

## Text in, detections out

```rust
pub struct Piece { pub text: String, pub start: f64, pub end: f64 }   // seconds of sound

pub enum Value { Text(String), Number(f64), Bool(bool) }               // plain JSON values; 3.0 is written 3
pub struct Fields(/* name -> Value, in order */);                      // a JSON object
// Fields: new(), get(name) -> Option<&Value>, set(name, value), with(name, value) -> Self, iter(), is_empty()

pub struct Detection {
    pub id: u64, pub settled: bool,                                    // 0 and true for a plugin that reports once
    pub kind: String, pub summary: String, pub confidence: f32, pub heard: String,
    pub start: f64, pub end: f64, pub fields: Fields, pub alternatives: Vec<Fields>,
}

pub trait Plugin: Send {
    fn info(&self) -> PluginInfo;
    fn configure(&mut self, settings: &Settings) -> Result<(), String>;
    fn on_text(&mut self, piece: &Piece) -> Vec<Detection>;
    fn on_next(&mut self, begun: Option<&Piece>) -> Vec<Detection> { vec![] } // the next word, which may still grow
    fn on_short_pause(&mut self) -> Vec<Detection> { vec![] }         // about 2 s without a word
    fn flush(&mut self) -> Vec<Detection>;
    fn reset(&mut self);
}
```

**Early reports.** A plugin may report a detection before it is certain, and again as it hears more. All reports of one detection have the same `id` (not 0, and not used again until `reset`). Each is whole and replaces the last, and is made only when something changed. `confidence` is how likely that report is to stand. The last has `settled` true and always comes, in `flush` at the latest; with a `confidence` of 0 it was nothing after all. A plugin that reports once leaves both as `Detection::default()` has them. A different `summary` is a change of what was found.

`Settings` is one plugin's own settings: a JSON object without `enabled` and `actions`.

```rust
pub struct PluginInfo {
    pub name: String,           // "bible": the name in the settings file and in events
    pub title: String,          // "Bible": for a person
    pub description: String,
    pub fields: Vec<FieldInfo>, // what {{name}} may be. For Phrases it follows the triggers set up.
    pub settings: Vec<SettingInfo>,
    pub label: String,          // the field that names an alternative: "reference"
    pub example: Detection,     // what Test sends
}
pub struct FieldInfo { pub name: String, pub kind: FieldKind, pub description: String, pub example: Value, pub optional: bool }
pub enum FieldKind { Text, Number, Bool }                              // "text", "number", "bool"

pub struct SettingInfo {
    pub name: String, pub title: String, pub description: String,
    pub kind: SettingKind,
    pub default: serde_json::Value,
    pub example: serde_json::Value,
}
#[serde(tag = "type")]
pub enum SettingKind {
    Switch,                                      // {"type":"switch"}: true or false
    Number { min: f64, max: f64 },               // {"type":"number","min":0,"max":1}
    Text,                                        // {"type":"text"}
    File,                                        // {"type":"file"}: a path to a file or folder; "" for none
    Choice { of: Vec<Choice> },                  // {"type":"choice","of":[{"value":"english","title":"English"}]}
    Lines,                                       // {"type":"lines"}: a list of texts
    List { of: Vec<SettingInfo> },               // {"type":"list","of":[...]}: a list of objects (the triggers)
}
pub struct Choice { pub value: String, pub title: String }
```

A window that can draw these seven kinds can draw the settings of any plugin.

## The hub

```rust
impl Hub {
    /// Settings from a file, which need not exist yet. `data` is the folder that logs go in
    /// (`sessions/` inside it); None keeps no logs.
    pub fn open(file: PathBuf, data: Option<PathBuf>, on_event: impl Fn(&Event) + Send + Sync + 'static) -> Result<Hub, String>;
    /// The same for a window, which must open whatever is in the file. The second answer says what is
    /// wrong with it, if anything. Then the usual settings are used, and changes are refused until it is mended.
    pub fn open_anyway(file: PathBuf, data: Option<PathBuf>, on_event: ...) -> Result<(Hub, Option<String>), String>;
    /// Settings held in memory only: nothing is read or written.
    pub fn new(settings: HubSettings, on_event: impl Fn(&Event) + Send + Sync + 'static) -> Hub;
    /// The same with plugins and times of your own (tests).
    pub fn with_plugins(plugins: Vec<Box<dyn Plugin>>, settings: HubSettings, lapse: Duration, on_event: ...) -> Hub;

    // Listening
    pub fn start_session(&self) -> Result<Option<PathBuf>, String>; // the log's path. On Err listening still works, unlogged.
    pub fn on_text(&self, piece: &Piece);
    pub fn on_next(&self, begun: Option<&Piece>);                   // after each on_text, and when the word changes. Without it: no early reports
    pub fn on_short_pause(&self);                                   // optional too
    pub fn flush(&self);
    pub fn end_session(&self);
    pub fn reset(&self);                                            // start_session does this too

    // Detections waiting for a click
    pub fn waiting(&self) -> Vec<Waiting>;                          // those open now, oldest first
    pub fn fire(&self, waiting_id: u64, revision: Option<u32>, alternative: Option<usize>) -> Result<(), String>; // the revision the person saw; None: the newest
    pub fn dismiss(&self, waiting_id: u64) -> Result<(), String>;   // Err: it is no longer waiting
    pub fn lapse_all(&self);                                        // nobody is left to click: before the program ends

    // Tests of actions. These wait for the result (up to its time limit): call them off the window's thread.
    // The result also arrives as an `action` event with "test": true.
    pub fn test_action(&self, plugin: &str, action: &str) -> Result<ActionResult, String>;
    pub fn test_draft(&self, plugin: &str, action: &Action) -> Result<ActionResult, String>; // one not saved yet

    // Reading the settings
    pub fn plugins(&self) -> Vec<PluginInfo>;      // every plugin, on or off
    pub fn settings(&self) -> HubSettings;         // as in the file
    pub fn problems(&self) -> Vec<Problem>;        // mistakes in the settings, now
    pub fn check_action(&self, plugin: &str, action: &Action) -> Result<(), String>; // what save_action would say

    // Changing them. Each one checks, writes the file (comments and other sections stay) and takes
    // effect at once. On Err nothing has changed; the text is for a person.
    pub fn set_enabled(&self, plugin: &str, on: bool) -> Result<(), String>;
    pub fn set_plugin_settings(&self, plugin: &str, settings: &Settings) -> Result<(), String>; // all of them; one left out returns to its default
    pub fn save_action(&self, plugin: &str, replaces: Option<&str>, action: &Action) -> Result<(), String>; // None: a new one
    pub fn remove_action(&self, plugin: &str, name: &str) -> Result<(), String>;
    pub fn set_log(&self, log: &LogSettings) -> Result<(), String>;
    pub fn reload(&self) -> Result<(), String>;    // the file was changed by something else

    /// Wait until no action is running. False if that took longer than `limit`.
    /// For the command line, before it ends.
    pub fn wait_idle(&self, limit: Duration) -> bool;
}
```

Actions run on threads of their own; `on_text` never waits for one. One action's firings run in order, so the last verse named is the last one sent.

## Settings

```rust
pub struct HubSettings { pub plugins: IndexMap<String, PluginSettings>, pub log: LogSettings }
pub struct PluginSettings { pub enabled: bool /* true */, pub actions: Vec<Action>, pub settings: Settings }
pub struct LogSettings {
    pub keep_days: u32,            // 90; 0 keeps them always
    pub save_transcript: bool,     // false
    pub transcript_folder: String, // "": beside the logs
}

pub struct Action {
    pub name: String,                      // one of its kind within a plugin
    #[serde(rename = "type")]
    pub kind: ActionKind,                  // "webhook", "api", "command"
    // Webhook: url, and secret if wanted
    pub url: String,
    pub secret: String,                    // "": none
    pub secret_header: String,             // "X-ExAuditu-Secret"
    // API call: url, and
    pub method: String,                    // "POST"
    pub headers: IndexMap<String, String>,
    pub body: String,
    // Command
    pub program: String,
    pub args: Vec<String>,
    pub folder: String,                    // "": the program's own folder
    // When
    pub fire: Fire,                        // "auto", "above" (new ones), "ask"
    pub confidence: f64,                   // 0.85; used by "above"
    pub corrections: bool,                 // true: fire again when what it fired for has changed
    pub only: Fields,                      // {"kind": "explicit"}: every one must match
    pub quiet: f64,                        // 5 seconds
    pub time_limit: f64,                   // 10 seconds
}
```

`Action::default()` is a new action as a form should first show it. In JSON to the hub any key may be left out; an unknown key is an error. In JSON from the hub, keys at their default are left out, except `name`, `type`, `fire` and `confidence`.

`{{name}}` works in `url` (after the host), `headers`, `body` and `args`. Not in `program`, `folder` or the host. They are refused too in the arguments of a shell that would read them as commands (`sh -c`, `cmd`, a `.bat` file, `powershell` without `-File`). `check_action` says so in words for the user.

The file has the shape of the design (`[plugins.bible]`, `[[plugins.bible.actions]]`, `[[plugins.phrases.triggers]]`, `[log]`). For a section that is not ours, such as `[audio]`, change the file with this, so that two writers cannot undo one another:

```rust
pub fn settings_file::edit(path: &Path, change: impl FnOnce(&mut toml_edit::DocumentMut) -> Result<(), String>) -> Result<(), String>;
pub fn settings_file::set_keys(doc: &mut toml_edit::DocumentMut, section: &str, keys: &serde_json::Map<String, serde_json::Value>) -> Result<(), String>; // null takes a key out
pub fn settings_file::create(path: &Path) -> Result<(), String>;   // unless there is one
```

If there is no file yet, `edit` begins with `settings_file::TEMPLATE`, which explains itself. `[app]` is the window's own section:

```rust
pub struct AppSettings { pub listen_on_open: bool }                // load(&Path), save(&self, &Path)
```

```rust
pub struct Problem { pub plugin: String /* "" when about the whole file or the log */, pub action: Option<String>, pub text: String }
```

An action with a problem is kept in the file and not fired. A plugin whose settings cannot be used goes on with the last that could; if there were none, it does not run.

## Places

```rust
pub fn paths::settings_file() -> Result<PathBuf, String>;   // the file exauditu-speech reads too
pub fn paths::data_dir() -> Result<PathBuf, String>;        // %LOCALAPPDATA%\exauditu, ~/.local/share/exauditu, ...
```

`EXAUDITU_HOME` puts both in one folder, as in `exauditu-speech`.

## Events

```rust
pub struct Event { pub at: String /* local time, RFC 3339 */, #[serde(flatten)] pub what: What }
#[serde(tag = "type")]
pub enum What { Detection(Found), Waiting(Waiting), WaitingEnded(WaitingEnded), Action(ActionResult), Problem(Problem) }
```

`event.to_json()` is one line. The same lines are the session's log. New types and keys may be added: ignore those you do not know. A key marked "or left out" is missing, not null. Ids count from 1 for as long as the hub lives.

**`detection`**: a plugin noticed something, or has more to say of it. Always sent, whether or not anything fires, and before the events of its actions. A report replaces the one before with the same `id`.

```json
{"at":"2026-12-24T10:41:02.120-06:00","type":"detection","id":7,"revision":3,"update":"confidence","settled":true,"plugin":"bible","kind":"reference","summary":"Mark 11:11","confidence":0.74,"heard":"Verse 11","start":812.4,"end":813.1,"fields":{"reference":"Mark 11:11","book":"Mark","chapter":11,"verse":11},"alternatives":[{"summary":"Psalm 118:11","fields":{"reference":"Psalm 118:11","book":"Psalms","chapter":118,"verse":11}}],"actions":[{"action":"Tell the slides computer","does":"wait"},{"action":"Notify the stream","does":"nothing","why":"less sure than 0.85"}],"no_action":false}
```

| Key | Meaning |
| --- | --- |
| `id` | Its number, the same in all its reports. Later events name it as `detection`. |
| `revision` | Counts its reports, from 1 |
| `update` | `new`: the first. `confidence`: the same was found, and how sure the plugin is (or `heard`) changed. `correction`: something else was found. `withdrawn`: it was nothing after all. |
| `settled` | This is the last report |
| `fields`, `alternatives` | The plugin's. Each alternative also has a `summary`, for a button: "Use Psalm 118:11". |
| `actions` | Each action of the plugin: `does` is `fire`, `correct` (again, with what changed), `wait`, `fired` (for an earlier report; nothing more now) or `nothing`. `why` says why nothing, or why no correction. |
| `no_action` | True when nothing has fired and nothing waits: show "no action". |

**`waiting`**: a detection waits for a click. One for each detection, whatever the number of actions waiting on it. Sent again with the same `id` when the detection changes: redraw the card where it is.

```json
{"at":"...","type":"waiting","id":3,"detection":7,"revision":3,"settled":true,"plugin":"bible","summary":"Mark 11:11","confidence":0.74,"heard":"Verse 11","alternatives":["Psalm 118:11"],"actions":["Tell the slides computer"],"lapses_at":"2026-12-24T10:42:02.121-06:00"}
```

`fire(3, Some(3), None)` fires it as revision 3 had it; `fire(3, Some(3), Some(0))` fires the first alternative instead, which is then never corrected. Both fire every action listed. If a newer revision came in before the click, that follows as a correction.

**`waiting_ended`**: take it off the screen. `how` is `fired`, `dismissed`, `lapsed` or `withdrawn`. `alternative` is the number of the one picked, or left out.

```json
{"at":"...","type":"waiting_ended","id":3,"detection":7,"how":"fired","alternative":0}
```

**`action`**: an action ran, and this is how it went.

```json
{"at":"...","type":"action","detection":7,"revision":3,"update":"new","plugin":"bible","action":"Tell the slides computer","kind":"api","summary":"Psalm 118:11","ok":true,"result":"200 OK","reply":"{\"shown\":true}","ms":84,"test":false}
{"at":"...","type":"action","detection":7,"revision":3,"update":"new","plugin":"bible","action":"Notify the stream","kind":"webhook","summary":"Mark 11:11","ok":false,"result":"no answer within 10 seconds","reply":"","ms":10003,"test":false}
```

| Key | Meaning |
| --- | --- |
| `detection` | The detection's `id`, or left out for a test |
| `revision`, `update` | The report it was fired with, and `new` or `correction` |
| `kind` | `webhook`, `api` or `command` |
| `ok`, `result` | Whether it worked, and one line on it: `200 OK`, `exit 0`, or what went wrong. An address that answers "moved" (3xx) counts as failed, and says where to. |
| `reply` | What came back: the answer's body, or what the program printed. At most 2,000 characters. |
| `ms` | How long it took, in milliseconds |

**`problem`**: a mistake in the settings, or a plugin that failed. The keys are those of `Problem`; `action` is left out when it is not about one.

```json
{"at":"...","type":"problem","plugin":"bible","text":"The Bible file D:\\bible.xml could not be read: ..."}
```

## When an action fires

Once for a detection: at the first report that passes its filter and its level, and is not in its quiet time. After that, only when the `summary` is no longer the one it was given: then it fires again as a correction, as soon as the new reading passes the filter and the level, or the filter alone once it is settled. A correction is not stopped by quiet time. After `corrections = false`, a pick of an alternative, a dismissal or a lapse, it does nothing more about that detection. A detection that is withdrawn fires nothing.

## What an action is given

A webhook's body, and a command's standard input, are the detection as JSON: the keys `id`, `revision`, `update` (`new` or `correction`), `settled`, `plugin`, `kind`, `summary`, `confidence`, `heard`, `start`, `end`, `fields` and `alternatives` of the event above, with `at` and `test`. When an alternative was picked, it is in `fields` and `summary`, and what it replaced is the first of `alternatives`.

## For the command line

Each returns the text to print, for a person or (`json`) for a program.

```rust
pub fn cli::plugins(hub: &Hub, json: bool) -> String;
pub fn cli::plugin_test(hub: &Hub, plugin: &str, transcript: &Path, json: bool) -> Result<String, String>; // fires nothing
pub fn cli::action_test(hub: &Hub, plugin: &str, action: &str, json: bool) -> Result<(bool, String), String>; // false: it failed
```

A transcript is plain text (a line may start with a time, `[0:12:04]`), the lines of `exauditu listen --json`, or a ChurchKit transcript.

## Reference pages

```rust
pub fn reference::pages() -> Vec<(&'static str, String)>;   // file name in docs/reference/, Markdown
```

```rust
pub fn reference::fill_tables(guide: &str) -> Result<String, String>;   // the tables inside a guide in docs/
```

`cargo run -p exauditu-core --example write-reference` writes both; a test fails when they are stale.
