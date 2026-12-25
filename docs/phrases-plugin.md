# The Phrases plugin

The Phrases plugin listens for words of your own choosing: "let's pray", "hymn number 342", "please welcome John Smith". You say what to listen for, and an [action](actions.md) does the rest.

It hears nothing until you set up a trigger.

## Your first trigger

A trigger has a name and one or more lines to listen for. In the window, open Plugins, then Phrases, and add one. Or write it in the [settings file](settings-file.md):

```toml
[[plugins.phrases.triggers]]
name = "prayer"
listen = ["let's pray", "let us pray", "bow your heads"]
```

Any one of the lines will do. When one is heard, the log shows `prayer`.

Capital letters and punctuation make no difference: "Let's pray." and "lets pray" are the same. The words must come one after another, though. "Let's all pray" is not "let's pray", so add a line for each way your people say it.

## Taking a number out of what was said

Write `{number}` where a number is said:

```toml
[[plugins.phrases.triggers]]
name = "hymn"
listen = ["hymn number {number}", "hymn {number}"]
```

| What is said | What the log shows |
| --- | --- |
| Turn to hymn number 342 | hymn · number 342 |
| hymn number three hundred and forty two | hymn · number 342 |
| hymn number three forty two | hymn · number 342 |
| hymn one oh five | hymn · number 105 |

The number is now a detail that an action can use, as `{{number}}`. Notice the brackets: one pair in a line to listen for, two pairs in an action.

For two numbers, give each a name of its own:

```toml
[[plugins.phrases.triggers]]
name = "reading"
listen = ["page {page:number} verse {verse:number}"]
```

## Taking words out of what was said

Write `{name:words}` where some words are said. `name` can be any name you like, in small letters.

```toml
[[plugins.phrases.triggers]]
name = "welcome"
listen = ["please welcome {name:words} to the stage", "please welcome {name:words}"]
```

| What is said | What the log shows |
| --- | --- |
| Please welcome John Smith to the stage | welcome · name John Smith |
| Please welcome Ann Lee. | welcome · name Ann Lee |

How does it know where the name ends?

- If more of your line follows, the words stop there. This is the surest, so write such a line first.
- If not, they stop at the end of the phrase, at a pause, or after 8 words.

## Quiet time

People repeat themselves: "Hymn 342. That's hymn 342." The same words with the same details do not count again for 10 seconds. To change that, set `quiet` to a number of seconds:

```toml
[[plugins.phrases.triggers]]
name = "offering"
listen = ["the offering"]
quiet = 600
```

## An action for one trigger only

All your triggers share the plugin's actions. To tie an action to one trigger, use `only`:

```toml
[[plugins.phrases.triggers]]
name = "hymn"
listen = ["hymn number {number}"]

[[plugins.phrases.actions]]
name = "Show the hymn"
type = "api"
url = "http://192.168.1.20:8080/hymn/{{number}}"
only = { trigger = "hymn" }
```

[Actions](actions.md) has more.

## The details it gives

<!-- table: phrases details -->

| Detail | Type | What it is | Example |
| --- | --- | --- | --- |
| `{{trigger}}` | text | The name of the trigger that was heard | `hymn` |
| `{{heard}}` | text | The words that were spoken | `turn to hymn number 342` |
| `{{plugin}}` | text | The name of the plugin | `phrases` |
| `{{summary}}` | text | The detection in a few words, as the log shows it | `hymn` |
| `{{confidence}}` | number | How sure the plugin is, from 0 to 1 | `1` |
| `{{settled}}` | true or false | `true` when this will not change any more, `false` while more words may still change it | `true` |
| `{{update}}` | text | `new` the first time the action fires for something, `correction` when it fires again because that was something else | `new` |
| `{{revision}}` | number | Which report of the detection this is, counted from 1. A later one is newer. | `1` |

<!-- end of table -->

And every detail that you name in a trigger, under its own name. One that belongs to another trigger is empty.

## Settings

<!-- table: phrases settings -->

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

<!-- end of table -->

## Regular expressions

If you know regular expressions, a trigger can have one in place of its lines. Named groups become details. It sees the words just as the speech engine wrote them, so a number may come as "342" or as "three forty two".

```toml
[[plugins.phrases.triggers]]
name = "psalm"
regex = 'psalm\s+(?P<psalm>\d+)'
```

## If a trigger is not heard

Look at the transcript in the window, and see what the speech engine wrote. Names and unusual words are often misheard. Add a line with the words as it writes them.

To try your triggers on a transcript, without anyone speaking and without firing any action:

```bash
exauditu plugin test phrases sermon.txt
```
