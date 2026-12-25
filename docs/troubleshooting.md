# When something goes wrong

Find what you see below. ExAuditu also says what is wrong in a strip under the tabs, and marks a mistake in a plugin or an action in red under **Plugins**.

## No words appear

**Look at the level.** Open **Audio** and have someone speak.

- **The level does not move.** ExAuditu hears nothing.
  - Is the right input chosen? Try the others in the list.
  - Is the microphone or the desk's output turned on, and turned up?
  - On a Mac, open **System Settings**, **Privacy & Security**, **Microphone**, and see that ExAuditu is allowed.
  - On Windows, open **Settings**, **Privacy & security**, **Microphone**, and see that desktop apps are allowed.
- **The level moves, but there are no words.** Look at the Live page: it must say **Listening**. If it says **Getting ready**, wait; the first time it downloads a speech model. If music is playing, that is right: it writes down speech, not song.
- **The input you use is not in the list.** Plug it in, then open the page again. If it is still missing, the computer itself does not see it, so look in its own sound settings.

**"There is no sound input called ..."** means the input chosen is not there now. Plug it in, or choose another.

**A stream does not start.** See that the address is that of the stream itself, not of a web page. Try it in a player such as VLC. If it does not play there, the address is wrong or the stream is not running.

## The words are wrong

- **Many wrong words** nearly always means poor sound. Take the sound from the desk rather than from the room, and choose the preacher's channel. See [Audio sources](audio-sources.md#a-sound-input).
- **It got worse since last week.** Look under **Speech**. If the computer fell behind, ExAuditu changed to the lighter engine, which misses more. Press **Check again**.
- **Names and unusual words** are the hardest for any engine. Under Phrases, you can list more than one way of hearing the same thing.

## It is falling behind

If ExAuditu says it is some seconds behind the speaker, the computer has too much to do.

1. Close what you do not need, web browsers first.
2. See that a laptop is plugged in. Many are slow on their battery.
3. Under **Speech**, choose **Zipformer**, the lightest engine.

With **Choose for me**, ExAuditu makes that change by itself. [Speech engines](speech-engines.md#if-the-computer-struggles-during-a-service) says how.

## A passage was not noticed

- **Was it named?** ExAuditu hears "John three sixteen". It does not recognize a verse read aloud without saying where it is from.
- **Is it in the transcript?** If the words came out wrong there, see [The words are wrong](#the-words-are-wrong).
- **Is it only a little late?** A passage appears about a second after it is named, with a dashed border while it may still change. An action fires when ExAuditu is sure enough for it, which may be a second or two later. See [How sure is sure enough](actions.md#how-sure-is-sure-enough).
- **The wrong passage for "verse 17"?** ExAuditu works out which passage is meant, and can be mistaken. An action that waits for a click lets you choose. See [the Bible plugin](bible-plugin.md#when-only-verse-17-is-said).

## A phrase was not noticed

See [If a trigger is not heard](phrases-plugin.md#if-a-trigger-is-not-heard).

## An action did not fire

Look at the log on the Live page. Under each detection is a line for each action.

| It says | What it means |
| --- | --- |
| no action | This plugin has no action. Add one under **Plugins**. |
| Not yet | The detection may still change, and the action may still fire. The reason it has not is beside it. |
| Corrected | What it fired for turned out to be something else, and it fired again with that |
| Not corrected | The same, but it did not fire again. The reason is beside it. |
| Not fired, less sure than 0.85 | The plugin was not sure enough. Lower the action's confidence, or let it wait for a click. |
| Not fired, only when ... | The action is limited to some detections, and this was not one |
| Not fired, just fired for the same | It was named twice within a few seconds. See [Quiet time](actions.md#quiet-time). |
| Not fired, it has a mistake in its settings | Look under **Plugins**, where the mistake is explained in red |
| Nobody pressed Fire in time | It waited for a click for a minute, and then went away |
| Failed | It was fired, and did not work. The reason is beside it. |

For what each reason means, see [If an action fails](actions.md#if-an-action-fails). Press **Test** in the action to try it again without a preacher.

## The wrong verse is shown for a moment

If the slides show John 3 and then John 3:16, the action fires before the verse has been named, and is then corrected. That is what a low level does. Raise the action's confidence: from 0.7 it seldom happens. See [How sure is sure enough](actions.md#how-sure-is-sure-enough).

## The settings file has a mistake

If you changed the [settings file](settings-file.md) by hand and ExAuditu says it has a mistake, open it and look at the line it names. The usual causes are a missing quotation mark, and `\` in a path where `/` is needed. Until it is right, ExAuditu will not listen, and it changes nothing in the file.

If you cannot find the mistake, give the file another name and open ExAuditu again. It starts with the usual settings, and you can copy your own back a section at a time.

## Looking back at a service

ExAuditu keeps a log of each time it listened, with all it noticed and what each action did. [The settings file](settings-file.md#logs-and-transcripts) says where the logs are.

## Still stuck

Ask at [github.com/solafide-dev/exauditu/issues](https://github.com/solafide-dev/exauditu/issues). Say which system you use, what you did, and what ExAuditu said. Leave out passwords, and read through anything you copy from the settings file or a log first: the page is public.
