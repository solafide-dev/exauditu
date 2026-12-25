# The command line

Everything the window does while listening, the program `exauditu` does in a terminal. Use it on a computer with no screen, in a script of your own, or to give another program every word as it is spoken. It uses the same [settings file](settings-file.md) as the window, so what you set up in one works in the other.

The installer puts it on the computer along with the window. Open a new terminal (on Windows, PowerShell) and type `exauditu`.

- **On a Mac** it is inside the app: `/Applications/ExAuditu.app/Contents/MacOS/exauditu`.
- **With an AppImage**, put the command after its name: `./ExAuditu_amd64.AppImage devices`.

`exauditu --help` lists the commands, and `exauditu listen --help` explains one.

| Command | What it does |
| --- | --- |
| [`exauditu listen`](#listen) | Listens, shows the words and what is noticed, and fires your actions |
| [`exauditu --headless`](#without-a-window) | Runs with no window, by the settings file alone |
| [`exauditu devices`](#devices) | Lists the sound inputs |
| [`exauditu check`](#check) | Says which speech engine suits this computer |
| [`exauditu models`](#models) | Lists the speech models, or downloads them |
| [`exauditu plugins`](#plugins) | Lists the plugins, their details and your actions |
| [`exauditu plugin test`](#plugin-test) | Shows what a plugin notices in a transcript |
| [`exauditu action test`](#action-test) | Fires one action, once |
| [`exauditu settings`](#settings) | Makes the settings file, and says where it is |

## Listen

```bash
exauditu listen
```

It listens to what the settings file says, or else to the computer's usual input. You see something like this:

```text
[0:12:04] Turn with me to the gospel of John chapter three verse sixteen for God
    >> #7 John 3:16 (0.92, may change)
       Tell the slides computer: fired for #7 John 3:16, 200 OK
    >> #7 John 3:16 (1.00)
[0:12:09] so loved the world.
```

A line with `>>` is something a plugin noticed: its number, what it is, and how sure the plugin is. When it grows surer, or hears more, there is another line with the same number, until it is settled. Between them is each action, and how it went. Press Ctrl+C to stop. ExAuditu then waits for actions that are still running; press it again to leave at once.

An action that waits for a click cannot be fired here, since there is nothing to click. It is logged as lapsed.

A log is kept, as in the window.

### Another input

```bash
exauditu listen --device "Line In"
exauditu listen --device "USB Mixer" --channel 3
```

Part of the name is enough. `--channel` listens to one channel only, counted from 1.

### A recording

```bash
exauditu listen --file sermon.mp3
exauditu listen --file sermon.mp3 --real-time
```

It goes as fast as the computer can. With `--real-time` it takes as long as the recording, as in the window. **Your actions are fired for real**, so for a recording you may want to turn them off first, or use [`plugin test`](#plugin-test).

### A stream

```bash
exauditu listen --stream https://example.org/live.m3u8
```

### Sound from another program

```bash
ffmpeg -loglevel error -i service.mkv -f s16le -ac 1 -ar 16000 - | exauditu listen --stdin
```

`--stdin` takes plain samples with no header: 16-bit little-endian, one channel, 16,000 a second. For others, say so with `--rate`, `--channels` and `--format f32le`.

### Every option

| Option | What it does |
| --- | --- |
| `--device NAME` | The sound input, or part of its name |
| `--file PATH` | A recording instead |
| `--stream ADDRESS` | A stream instead |
| `--stdin` | Samples on standard input instead |
| `--rate HZ`, `--channels N`, `--format s16le` or `f32le` | How those samples are written |
| `--real-time` | Hear a recording at the pace it was spoken |
| `--channel N` | One channel only, counted from 1 |
| `--engine NAME` | `auto`, `nemotron`, `zipformer` or `whisper` |
| `--threads N` | Processor threads for the engine |
| `--json` | Write [JSON](#json-for-other-programs) instead |

What you type goes before the settings file, for this time only.

## Without a window

```bash
exauditu --headless
```

It listens to what the settings file says, as the window does when you press Start. Use it for a computer that starts listening by itself.

## Devices

```bash
exauditu devices
```

Lists the sound inputs, with how many channels each has. `--json` writes a list for a program.

## Check

```bash
exauditu check
exauditu check --again
```

Tries this computer once and says which engine it chose, and why. `--again` tries it again, after something in the computer has changed. `--threads N` tries it with that many processor threads, and `--json` writes the answer for a program. [Speech engines](speech-engines.md) explains the choice.

## Models

```bash
exauditu models
exauditu models fetch
exauditu models fetch zipformer
```

`models`, or `models list`, shows each speech model, its licence, and whether it is on this computer. `models fetch` downloads the two that ExAuditu chooses between, or the one you name.

## Plugins

```bash
exauditu plugins
```

Shows each plugin, the details it gives to actions, the actions you have set up, and any mistake in them. `--json` writes the same for a program.

## Plugin test

```bash
exauditu plugin test bible sermon.txt
```

Shows what a plugin notices in a transcript, and fires nothing. The words are given to it one at a time, so you also see it grow surer, as it does with live speech. Use it to try a new trigger on last Sunday's words. The transcript can be:

- a text file, where a line may begin with its time: `[0:12:04]`;
- what `exauditu listen --json` wrote;
- a [ChurchKit](https://github.com/solafide-dev/church-kit) transcript.

`--json` writes one report to a line, with `id`, `revision` and `settled` as [below](#lines-about-what-was-noticed).

## Action test

```bash
exauditu action test bible "Tell the slides computer"
```

Fires the action once, for real, with the plugin's example, and shows the answer. `--json` writes it for a program. If the action failed, the command ends with exit code 1.

## Settings

```bash
exauditu settings
```

Prints where the [settings file](settings-file.md) is. If there is none, it makes one that explains itself.

## If something fails

Messages for a person go to standard error. A command that worked ends with exit code 0, and one that failed with 1.

To keep the settings, logs and models in a folder of your own, set the environment variable `EXAUDITU_HOME` to it.

## JSON, for other programs

With `--json`, `listen` writes one JSON object to a line on standard output, as things happen.

```bash
exauditu listen --json
```

`type` says what each line is. There are two kinds of line: about listening, and about what was noticed. New types and fields may be added; pass over those you do not know.

### Lines about listening

Each of these has `elapsed`, seconds since listening began by the clock, and `heard`, seconds of sound that the engine has worked through. With live sound, `elapsed` less `heard` is how far behind it is. Other times (`start`, `end`) are seconds of sound from the beginning, counting any that was left out.

| `type` | What happened |
| --- | --- |
| `started` | Listening has begun. `engine`, `threads`, `reason` (one line on why that engine) and `source`. |
| `partial` | The phrase being spoken, all of it so far |
| `final` | The same phrase when it is over. It will not change. |
| `notice` | Something a person should know |
| `stopped` | Listening is over, and so are the actions. This is the last line. |

```json
{"elapsed":6.131,"heard":5.6,"type":"partial","phrase":3,"start":3.2,"end":5.44,"text":"turn to John three","settled":3,"words":[{"text":"turn","start":3.2,"end":3.44},{"text":"to","start":3.52,"end":3.6},{"text":"John","start":4.4,"end":4.64},{"text":"three","start":5.2,"end":5.44}]}
```

| Field | Meaning |
| --- | --- |
| `phrase` | Its number. Each `partial` replaces the one before with the same number, and so does the `final`. |
| `text` | The words as they were heard: "one Samuel twenty eight" stays that way |
| `settled` | How many words, from the first, will not change |
| `words` | Each word with its times |

A `notice` has `text`, for a person, and `code`:

| `code` | Meaning |
| --- | --- |
| `behind` | The engine cannot keep up |
| `engine_changed` | A lighter engine has taken over |
| `sound_dropped` | Some sound was left out to catch up |
| `device_lost`, `device_back` | The sound input was unplugged, or is back |
| `stream_lost`, `stream_back` | The same for a stream |
| `source_failed` | The sound stopped and will not come back |

### Lines about what was noticed

Each of these has `at`, the time by the clock on the wall. They are the same lines that are kept in the log.

| `type` | What happened |
| --- | --- |
| `detection` | A plugin noticed something, or has more to say of it |
| `waiting` | It waits for a click, for an action set to ask. Written again, with the same `id`, when the detection changes. |
| `waiting_ended` | It no longer waits. `how` is `fired`, `dismissed`, `lapsed`, or `withdrawn` when it was nothing after all. |
| `action` | An action ran |
| `problem` | A mistake in the settings, or a plugin that failed. It may come before `started`. |

```json
{"at":"2026-12-24T10:41:02.920-06:00","type":"detection","id":7,"revision":4,"update":"confidence","settled":true,"plugin":"bible","kind":"reference","summary":"John 11:35","confidence":0.97,"heard":"John eleven thirty five","start":812.4,"end":815.0,"fields":{"reference":"John 11:35","osis":"John.11.35","book":"John","book_number":43,"chapter":11,"verse":35,"end_chapter":11,"end_verse":35,"kind":"explicit","text":"Jesus wept.","heard":"John eleven thirty five","confidence":0.97},"alternatives":[],"actions":[{"action":"Tell the slides computer","does":"fired"}],"no_action":false}
{"at":"2026-12-24T10:41:01.204-06:00","type":"action","detection":7,"revision":2,"update":"new","plugin":"bible","action":"Tell the slides computer","kind":"api","summary":"John 11:35","ok":true,"result":"200 OK","reply":"","ms":84,"test":false}
```

| Field | Meaning |
| --- | --- |
| `id` | The number of the detection, the same in every report of it. An `action` or `waiting` line names it as `detection`. |
| `revision` | Counts the reports of a detection, from 1. Each takes the place of the one before. |
| `settled` | True for the last report. Until then it may still change. |
| `update` | What the report changes. `new`: the first. `confidence`: how sure the plugin is, or the words it heard. `correction`: what was found, such as John 3:16 where it was John 3. `withdrawn`: it was nothing after all. For an `action`, `new` or `correction`. |
| `summary` | The detection in a few words |
| `heard` | Here, the words that caused it |
| `fields` | The details of the plugin. They are listed in [Plugins and their details](reference/plugins.md). |
| `alternatives` | What else it may have been, the likeliest first, each with a `summary` and `fields` |
| `actions` | What each action does about it: `does` is `fire`; `correct`, to fire again with what has changed; `wait`; `fired`, when it did so for an earlier report; or `nothing`. `why` says why nothing, or why no correction. |
| `no_action` | True when nothing has fired and nothing waits |
| `ok`, `result`, `reply`, `ms` | For an `action`: whether it worked, one line on how, what came back, and how many milliseconds it took |

A detection is reported as soon as something is heard, and again as it grows surer: "John eleven", John 11 at 0.43; then "thirty five", John 11:35 at 0.89. The report with `"settled":true` is the last. It comes when the next words cannot belong to it, or after a pause: 2 seconds when a verse was named, and 2.5 when only a chapter was, because the verse may still come. For a program that wants each detection once and for good, take only the lines that are settled, and leave out those that are `withdrawn`.
