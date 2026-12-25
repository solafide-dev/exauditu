# Every setting

<!-- Written by `cargo run -p exauditu-core --example write-reference`. Do not edit. -->

These are the sections of the settings file. The window writes the same file, and leaves your comments as they are. [The settings file](../settings-file.md) says where it is and how to write in it.

## Sound: `[audio]`

| Setting | What it does | If left out |
| --- | --- | --- |
| `source` | What to listen to. `"input"`: a sound input of the computer. `"file"`: a recording. `"stream"`: an internet address. | `"input"` |
| `input` | For `"input"`: the name of the sound input, or part of it | the computer's usual input |
| `file` | For `"file"`: the recording, with its whole path | it must be given for `"file"` |
| `stream` | For `"stream"`: the address, beginning with `http`, `rtmp`, `rtsp` or `srt` | it must be given for `"stream"` |
| `channel` | Listen to one channel only, counted from 1, when a sound desk sends each microphone on its own | all are mixed together |

## Speech: `[speech]`

| Setting | What it does | If left out |
| --- | --- | --- |
| `engine` | What turns speech into text. `"auto"`: ExAuditu tries the computer and picks. `"nemotron"`: quick and accurate, for a fairly strong computer. `"zipformer"`: lighter, for an older one. `"whisper"`: the most accurate, on a graphics card, but later with each phrase. | `"auto"` |
| `threads` | How many processor threads the engine may use | about half the computer's cores |

## The Bible plugin: `[plugins.bible]`

| Setting | What it does | If left out | Example |
| --- | --- | --- | --- |
| `enabled` | Whether the plugin listens. | `true` | `enabled = false` |
| `bible` | Your own Bible file, for the words of each passage: OSIS, USFM, USX, Zefania or a SWORD module, as a file, a folder or a zip. Left empty, the Berean Standard Bible, which is built in. | `""` | `bible = "C:/church/bible.xml"` |
| `continuations` | Also report a verse or chapter named without its book, by working out which passage is meant. | `true` | `continuations = false` |
| `min_confidence` | Do not report a passage the plugin is less sure of than this, from 0 to 1. | `0.0` | `min_confidence = 0.6` |
| `versification` | How chapters and verses are numbered in the Bible you preach from. One of `"english"` (English Bibles), `"original"` (Hebrew and Greek texts), `"vulgate"` (The Latin Vulgate), `"septuagint"` (The Septuagint). | `"english"` | `versification = "vulgate"` |

## The Phrases plugin: `[plugins.phrases]`

| Setting | What it does | If left out | Example |
| --- | --- | --- | --- |
| `enabled` | Whether the plugin listens. | `true` | `enabled = false` |

### Triggers: `[[plugins.phrases.triggers]]`

What to listen for. One section for each.

| Setting | What it does | If left out | Example |
| --- | --- | --- | --- |
| `name` | A name of your own for the trigger. No two may be the same. | `""` | `name = "hymn"` |
| `listen` | One or more ways of saying it. Capital letters and punctuation make no difference. `{number}` stands for a number, in figures or in words. `{name:words}` stands for up to a few words, and `{verse:number}` for a number with a name of your own. | `[]` | `listen = ["hymn number {number}"]` |
| `regex` | Instead of lines, for those who know them. Named groups, `(?P<name>...)`, become details. Capital letters make no difference. | `""` | `regex = "hymn (?P<hymn>[0-9]+)"` |
| `quiet` | Seconds before the same words with the same details count again. | `10.0` | `quiet = 30` |

## Actions: `[[plugins.<plugin>.actions]]`

One section for each action, named after its plugin: `[[plugins.bible.actions]]`. With no action, what a plugin notices is only logged. The details each plugin gives are in [Plugins and their details](plugins.md).

| Setting | What it does | If left out |
| --- | --- | --- |
| `name` | Your name for it. No two actions of a plugin may have the same. | it must be given |
| `type` | `"webhook"`, `"api"` or `"command"` | `"webhook"` |
| `fire` | `"auto"`: at the first report. `"above"`: as soon as the plugin is as sure as `confidence`. `"ask"`: it waits in the window for a click, for a minute. | `"above"` |
| `confidence` | How sure the plugin must be for `"above"`, from 0 to 1 | `0.85` |
| `corrections` | If what it fired for turns out to be something else, `true` fires it again with that, marked as a correction. `false`: it fires once. | `true` |
| `only` | Fire only when details have these values: `{ kind = "explicit" }`. With more than one, all must match. | any |
| `quiet` | Seconds before the same detection fires this action again | `5` |
| `time_limit` | Seconds it may take. After that it is stopped, and logged as failed. | `10` |

### A webhook

| Setting | What it does | If left out |
| --- | --- | --- |
| `url` | The address that the whole detection is posted to, as JSON | it must be given |
| `secret` | A password of your own that is sent along, so that the other end knows it is you | none |
| `secret_header` | The name of the header the secret is sent in | `"X-ExAuditu-Secret"` |

### An API call

| Setting | What it does | If left out |
| --- | --- | --- |
| `url` | The address. Details may be used after its first `/`. | it must be given |
| `method` | `"GET"`, `"POST"`, `"PUT"`, `"PATCH"`, `"DELETE"` or `"HEAD"` | `"POST"` |
| `headers` | Headers to send: `{ Authorization = "Bearer abc" }`. Details may be used in the values. | none |
| `body` | What to send. Details may be used in it. If it begins with `{` or `[` it is sent as JSON, unless you give a `Content-Type` header. | empty |

### A command

The program is started directly, never through a shell, so nothing that is spoken can become a command. It is also given the detection as JSON on standard input.

| Setting | What it does | If left out |
| --- | --- | --- |
| `program` | The program to run, with its whole path | it must be given |
| `args` | What to give it, each in quotes of its own: `["--number", "{{number}}"]`. Details may be used in them. | none |
| `folder` | The folder to run it in | the program's own |

## Logs: `[log]`

| Setting | What it does | If left out |
| --- | --- | --- |
| `keep_days` | Days the log of a session is kept. `0` keeps them always. | `90` |
| `save_transcript` | Also save what was said, as a text file for each session. Saved transcripts are never removed for you. | `false` |
| `transcript_folder` | The folder for saved transcripts | beside the logs |

## The window: `[app]`

| Setting | What it does | If left out |
| --- | --- | --- |
| `listen_on_open` | For the window: start listening as soon as ExAuditu opens | `false` |

## An example

```toml
[audio]
source = "input"
input = "Line In (USB Audio)"

[speech]
engine = "auto"

[plugins.bible]
enabled = true
continuations = true

[[plugins.bible.actions]]
name = "Tell the slides computer"
type = "api"
method = "POST"
url = "http://192.168.1.20:8080/verse"
body = '{"ref": "{{reference}}", "text": "{{text}}"}'
fire = "above"
confidence = 0.85
only = { kind = "explicit" }

[[plugins.phrases.triggers]]
name = "hymn"
listen = ["hymn number {number}"]

[[plugins.phrases.actions]]
name = "Log the hymn"
type = "command"
program = "C:/church/hymn.exe"
args = ["--number", "{{number}}"]
fire = "auto"
only = { trigger = "hymn" }

[log]
keep_days = 90
```
