# Speech engines

A speech engine is the part of ExAuditu that turns sound into words. It works on your own computer, and no sound is sent anywhere. You do not have to choose one: ExAuditu tries your computer and picks. This page is for when you want to know what it did, or choose for yourself.

![The Speech page](images/speech.png)

## The three engines

| Engine | Good at | Needs | Download |
| --- | --- | --- | --- |
| Nemotron | Quick and accurate. The first choice. | A fairly strong processor, and 2 GB of free memory | 661 MB |
| Zipformer | Quick and light. It misses more. | Nearly any computer of the last ten years | 190 MB |
| Whisper | The most accurate, but it answers only when the speaker pauses, some seconds later | A graphics card, and a copy of ExAuditu [built with it](https://github.com/solafide-dev/exauditu#building-with-whisper) | 574 MB |

All three understand English.

## How ExAuditu chooses

The first time you press **Start**, or when you press **Check this computer** under **Speech**, ExAuditu looks at how much memory is free. Then it gives Nemotron 12 seconds of sound, using about half of the computer's processor, because your slides need the rest. If Nemotron finishes in half that time or less, it is used. If not, Zipformer is.

The answer is remembered. **Check again** after you have changed something in the computer, and with the programs open that you use on a Sunday. Stop listening first.

## If the computer struggles during a service

When Nemotron has been more than 3 seconds behind the speaker for 10 seconds, ExAuditu changes to Zipformer, tells you, and goes on from the same place. It starts with Zipformer from then on, until you press **Check again**.

If any engine is ever 30 seconds behind, ExAuditu leaves out the sound it has not got to, says so, and goes on from the present. A verse that arrives half a minute late helps nobody.

## Choosing yourself

Under **Speech**, choose an engine instead of **Choose for me**. The one you choose is always used. If it falls behind, ExAuditu tells you, but does not change it.

In the [settings file](settings-file.md):

```toml
[speech]
engine = "zipformer"
```

`threads = 4` in the same section sets how many processor threads the engine may use. Fewer leaves more for other programs, and makes the engine slower.

## The models

What an engine knows about speech is in a file called its model. It is downloaded once, always the same version, and checked before it is used. Under **Speech** you can download one ahead of time, and read its licence.

If a download is cut off, start it again and it goes on from where it was.

The models are made by others and have licences of their own. Nemotron's is the NVIDIA Open Model License, which allows free use, in a church too. By using a model you accept its licence. A copy is kept beside each model.

They are kept in the `models` folder here:

| System | Place |
| --- | --- |
| Windows | `%LOCALAPPDATA%\exauditu\models` |
| macOS | `~/Library/Application Support/exauditu/models` |
| Linux | `~/.local/share/exauditu/models` |

### A computer without internet

Download the models on another computer that has ExAuditu, and copy the whole `models` folder to the same place on this one.
