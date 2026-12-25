# Actions

A plugin notices things. An action does something about it: it tells another program, or starts one. You attach actions to a plugin, as many as you like. With none, what the plugin notices is only written in the log.

There are three types:

| Type | Use it when |
| --- | --- |
| [API call](#an-api-call) | Another program, such as one that shows slides, can be told what to do at a web address |
| [Webhook](#a-webhook) | Someone is writing a program to receive what ExAuditu hears, or you use a service that takes webhooks |
| [Command](#a-command) | You want to start a program or a script on this computer |

Add one in the window: open Plugins, choose the plugin, and add an action. The examples here are written as in the [settings file](settings-file.md). The names are the same in both.

## Using the details

Each plugin gives details of what it heard. Put one in an action by writing its name in double brackets: `{{reference}}` becomes `John 3:16`.

These work with every plugin:

<!-- table: every detail -->

| Detail | Type | What it is | Example |
| --- | --- | --- | --- |
| `{{plugin}}` | text | The name of the plugin | `bible` |
| `{{summary}}` | text | The detection in a few words, as the log shows it | `John 3:16-18` |
| `{{heard}}` | text | The words that were spoken | `John three, sixteen to eighteen` |
| `{{confidence}}` | number | How sure the plugin is, from 0 to 1 | `0.97` |
| `{{settled}}` | true or false | `true` when this will not change any more, `false` while more words may still change it | `true` |
| `{{update}}` | text | `new` the first time the action fires for something, `correction` when it fires again because that was something else | `new` |
| `{{revision}}` | number | Which report of the detection this is, counted from 1. A later one is newer. | `1` |

<!-- end of table -->

For the others, see [the Bible plugin](bible-plugin.md#the-details-it-gives) and [the Phrases plugin](phrases-plugin.md#the-details-it-gives). The window lists them too. A misspelt name is refused when you save.

You need not worry about odd characters in what was said. A detail is made safe for the place it goes to: an address, JSON, or a program's argument.

## An API call

Your presentation program may have what is called an API: a web address that makes it do something. Its own guide will say which address, and what to send. You copy that here, with details in the right places.

Say the presentation computer is at `192.168.1.20`, and its guide says to send the verse to `/verse` as JSON:

```toml
[[plugins.bible.actions]]
name = "Tell the slides computer"
type = "api"
method = "POST"
url = "http://192.168.1.20:8080/verse"
body = '{"ref": "{{reference}}", "text": "{{text}}"}'
```

For John 11:35, this is sent:

```json
{"ref": "John 11:35", "text": "Jesus wept."}
```

Some programs want everything in the address, and nothing else:

```toml
[[plugins.bible.actions]]
name = "Look the verse up"
type = "api"
method = "GET"
url = "http://192.168.1.20:8080/show?verse={{reference}}"
```

And some want a password in a header:

```toml
[[plugins.bible.actions]]
name = "Tell the slides computer"
type = "api"
url = "http://192.168.1.20:8080/verse"
headers = { Authorization = "Bearer my-password" }
body = '{"book": {{book_number}}, "chapter": {{chapter}}, "verse": {{verse}}}'
```

In JSON, put quotation marks around text, and none around a number. A number that is missing, such as the verse when only a chapter was named, is sent as `null`.

<!-- table: api -->

| Setting | What it does | If left out |
| --- | --- | --- |
| `url` | The address. Details may be used after its first `/`. | it must be given |
| `method` | `"GET"`, `"POST"`, `"PUT"`, `"PATCH"`, `"DELETE"` or `"HEAD"` | `"POST"` |
| `headers` | Headers to send: `{ Authorization = "Bearer abc" }`. Details may be used in the values. | none |
| `body` | What to send. Details may be used in it. If it begins with `{` or `[` it is sent as JSON, unless you give a `Content-Type` header. | empty |

<!-- end of table -->

## A webhook

A webhook sends everything about the detection, always in the same form. There is only an address to fill in:

```toml
[[plugins.bible.actions]]
name = "Notify the stream"
type = "webhook"
url = "https://example.org/exauditu"
secret = "a long password"
```

This is what arrives, as the body of a POST:

```json
{
  "at": "2026-12-24T10:41:02.120-06:00",
  "test": false,
  "id": 7,
  "plugin": "bible",
  "kind": "reference",
  "summary": "John 11:35",
  "confidence": 0.97,
  "heard": "John eleven thirty five",
  "start": 812.4,
  "end": 815.0,
  "fields": {
    "reference": "John 11:35",
    "osis": "John.11.35",
    "book": "John",
    "book_number": 43,
    "chapter": 11,
    "verse": 35,
    "end_chapter": 11,
    "end_verse": 35,
    "kind": "explicit",
    "text": "Jesus wept.",
    "heard": "John eleven thirty five",
    "confidence": 0.97
  },
  "alternatives": []
}
```

`start` and `end` are seconds from the beginning of listening. `fields` has the plugin's details. Each of `alternatives` is another passage it may have been, with a `summary` and `fields` of its own.

If you set a secret, it is sent in the header `X-ExAuditu-Secret`. The program that receives it should check it, so that nobody else can pretend to be you.

<!-- table: webhook -->

| Setting | What it does | If left out |
| --- | --- | --- |
| `url` | The address that the whole detection is posted to, as JSON | it must be given |
| `secret` | A password of your own that is sent along, so that the other end knows it is you | none |
| `secret_header` | The name of the header the secret is sent in | `"X-ExAuditu-Secret"` |

<!-- end of table -->

## A command

A command starts a program on this computer, and gives it the details as arguments. Each argument is in quotes of its own:

```toml
[[plugins.phrases.triggers]]
name = "hymn"
listen = ["hymn number {number}"]

[[plugins.phrases.actions]]
name = "Log the hymn"
type = "command"
program = "C:/church/hymn.exe"
args = ["--number", "{{number}}"]
only = { trigger = "hymn" }
```

In a path, write `/` where Windows writes `\`.

### A small script of your own

This writes the number of the hymn to a file, which a streaming program can show on the screen.

On Windows, save this as `C:/church/hymn.ps1`:

```powershell
param($number)
Set-Content C:/church/hymn.txt "Hymn $number"
```

```toml
[[plugins.phrases.triggers]]
name = "hymn"
listen = ["hymn number {number}"]

[[plugins.phrases.actions]]
name = "Hymn on the stream"
type = "command"
program = "C:/Windows/System32/WindowsPowerShell/v1.0/powershell.exe"
args = ["-ExecutionPolicy", "Bypass", "-File", "C:/church/hymn.ps1", "{{number}}"]
```

On a Mac or Linux, save this as `/church/hymn.sh`:

```sh
echo "Hymn $1" > /church/hymn.txt
```

```toml
[[plugins.phrases.triggers]]
name = "hymn"
listen = ["hymn number {number}"]

[[plugins.phrases.actions]]
name = "Hymn on the stream"
type = "command"
program = "/bin/sh"
args = ["/church/hymn.sh", "{{number}}"]
```

### What to know about commands

- **What is spoken can never become a command.** The program is started directly, and each detail is one argument. For the same reason, details are refused where a shell would read them as commands: after `sh -c`, in `cmd`, in the arguments of a `.bat` file, and in PowerShell without `-File`.
- **The program should finish quickly.** After 10 seconds it is stopped. If it needs longer, raise `time_limit`.
- **Exit code 0 means it worked.** Any other is logged as failed. What the program prints is kept in the log.
- **For programmers:** the program is also given the whole detection on standard input, as the same JSON that a webhook sends.

<!-- table: command -->

| Setting | What it does | If left out |
| --- | --- | --- |
| `program` | The program to run, with its whole path | it must be given |
| `args` | What to give it, each in quotes of its own: `["--number", "{{number}}"]`. Details may be used in them. | none |
| `folder` | The folder to run it in | the program's own |

<!-- end of table -->

## When an action fires

You choose this for each action, with `fire`:

| Setting | What happens |
| --- | --- |
| `"auto"` | It always fires |
| `"above"` | It fires when the plugin is sure enough. This is how a new action starts, from a confidence of 0.85. |
| `"ask"` | It waits in the window for you to click |

A detection that waits shows **Fire** and **Dismiss**. If the plugin was in doubt, it also offers what else it may have been, such as "Use Psalm 118:11". After a minute it goes away by itself, and nothing is fired.

These two work well together. The first acts when the passage is certain. The second lets you decide:

```toml
[[plugins.bible.actions]]
name = "Show it"
type = "api"
url = "http://192.168.1.20:8080/verse"
body = '{"ref": "{{reference}}"}'
fire = "above"
confidence = 0.95

[[plugins.bible.actions]]
name = "Ask me first"
type = "api"
url = "http://192.168.1.20:8080/verse"
body = '{"ref": "{{reference}}"}'
fire = "ask"
only = { kind = "continuation" }
```

## Only for some detections

With `only`, an action fires when a detail has the value you give:

```toml
[[plugins.bible.actions]]
name = "Named passages only"
type = "webhook"
url = "https://example.org/exauditu"
only = { kind = "explicit" }
```

With more than one, all must match: `only = { kind = "explicit", book = "John" }`. Capital letters make no difference.

## Quiet time

If the same passage is named twice within 5 seconds, the action fires once. Set `quiet` to another number of seconds to change that, or to `0` to fire every time.

## Try it before Sunday

Press **Test** in the window. The action is fired once, for real, with the plugin's example: John 3:16-18 for the Bible plugin. You see at once whether it worked, and what came back. From the command line:

```bash
exauditu action test bible "Tell the slides computer"
```

## Every setting

These are the same for all three types:

<!-- table: actions -->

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

<!-- end of table -->

## If an action fails

The log says why, with what the other program answered. ExAuditu does not try again, because by then the sermon has moved on. Listening goes on whatever happens to an action.

| The log says | What to do |
| --- | --- |
| `nothing is listening at that address` | The computer is there. Check that the program on it is running, and the number after the colon in the address. |
| `no answer within 10 seconds` | Check that both computers are on the same network, and that the other one's firewall lets ExAuditu in |
| `there is no computer with that name` | Check the spelling, or use the computer's number, such as `192.168.1.20` |
| `404 Not Found` | The program is there, but not that address. Check the part after the first `/`. |
| `401 Unauthorized` or `403 Forbidden` | It wants a password. Its guide says where to put it. |
| `the address has moved to ...` | Use the new address in the action |
| `could not start` | Check the whole path of the program |
| `still running after 10 seconds` | The program was stopped. Raise `time_limit` if it needs longer. |
