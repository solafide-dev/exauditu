# Audio sources

ExAuditu can listen to a sound input of the computer, to a recording, or to an internet stream. Choose which under **Audio** in the window. A change is used the next time you press **Start**.

![The Audio page](images/audio.png)

## A sound input

This is what you want on a Sunday. A sound input is a microphone, or a cable from the sound desk.

**The sound desk is better than a microphone in the room.** ExAuditu then hears the preacher alone, without the echo of the room or the person coughing in the third row. Many desks have a USB socket, and appear in the list by their name. For others, take a cable from a spare output of the desk to the computer's line input.

Watch **Level** while someone speaks. It should move well up with their voice, and turn red only now and then, if at all. If it is nearly still, turn that output up on the desk. If it is red all the time, turn it down.

If you do not choose an input, ExAuditu uses the computer's usual one.

### A desk that sends many channels

Some desks send each microphone to the computer as a channel of its own. Then a **Channel** choice appears. Pick the preacher's. The person who runs the desk will know the number. Left alone, all channels are mixed together, so the band is heard along with the preacher.

### If the input is unplugged

ExAuditu says so and waits. When it is plugged in again, listening goes on by itself.

### Sharing an input

ExAuditu only listens, so other programs, such as [VivaVox](https://github.com/solafide-dev/vivavox) recording the service, can usually use the same input at the same time. If one of them says the input is busy, look in its settings for "exclusive mode" and turn that off.

## A recording

Choose **A file**, then the recording. Any common kind works: MP3, WAV, M4A, FLAC, or the sound of a video.

In the window a recording is heard at the pace it was spoken, just as on a Sunday. So it is the best way to practise: every word, passage and action comes when it would have. Remember that actions are fired for real.

To get through a recording as fast as the computer can, use [the command line](command-line.md#a-recording).

## A stream

Choose **A stream** and type its address. ExAuditu can listen to:

- sound on the web, whose address begins with `http` or `https`, including those that end in `.m3u8`;
- the kinds that cameras and streaming programs use, whose address begins with `rtmp`, `rtsp` or `srt`.

The address of a web page, such as a YouTube page, will not do. It has to be the address of the stream itself, which the program or service that makes the stream can tell you.

If the stream drops, ExAuditu says so and keeps trying until it is back. What was said meanwhile is lost.

A stream runs some seconds behind the room, so passages come that much later. In the building, use a sound input.

## In the settings file

The same three, as they are written in the [settings file](settings-file.md):

```toml
[audio]
source = "input"
input = "USB Mixer"
channel = 3
```

```toml
[audio]
source = "file"
file = "C:/Recordings/sunday.mp3"
```

```toml
[audio]
source = "stream"
stream = "https://example.org/live.m3u8"
```

Part of an input's name is enough. The command `exauditu devices` lists them.
