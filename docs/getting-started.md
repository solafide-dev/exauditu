# Getting started

ExAuditu listens to your service, writes down what is said, and notices Bible passages and phrases in it. This guide takes you from nothing to the first passage on your screen. Allow a quarter of an hour, most of it waiting for a download.

Do it on the computer you will use on Sunday, on a day that is not Sunday.

## 1. Install it

Download the installer for your computer from the [releases page](https://github.com/solafide-dev/exauditu/releases), and open it. There is one for each system, and it has everything ExAuditu needs.

| System | Which file |
| --- | --- |
| Windows | The one that ends in `-setup.exe` |
| Mac | The one that ends in `.dmg`: `aarch64` for a Mac with an Apple chip, `x64` for one with an Intel chip |
| Linux | `.deb`, `.rpm` or `.AppImage`, whichever your system takes |

If the page has nothing to download yet, the [README](https://github.com/solafide-dev/exauditu#building-it-yourself) shows how to build ExAuditu yourself.

Your computer may warn you the first time, because the installer does not carry a paid signature:

- **Windows** says "Windows protected your PC". Choose **More info**, then **Run anyway**.
- **A Mac** says the app cannot be opened. Open **System Settings**, then **Privacy & Security**, and choose **Open Anyway**. When it asks to use the microphone, say yes.

## 2. Choose the sound

Open ExAuditu and go to **Audio**. Under **Sound input**, choose where the preacher's voice comes in: the feed from the sound desk if there is one, or a microphone.

Have someone speak, and watch **Level**. It should move with their voice. If it does not, choose another input.

No sound desk at hand? Choose **A file** and pick a recording of a sermon. ExAuditu listens to it as if it were being preached now, which is a good way to try everything out. [Audio sources](audio-sources.md) says more about each kind.

## 3. Press Start

Go to **Live** and press **Start**.

The first time, ExAuditu downloads what it needs to understand speech, up to 850 MB, and tries it on your computer to see what suits it. This takes a few minutes and happens once. After that it starts in a few seconds, and needs no internet.

![The Live page: the words on the left, what was noticed on the right](images/live.png)

When it says **Listening**, speak. The words appear on the left. Say "Turn with me to John three sixteen, for God so loved the world", and **John 3:16** appears in the log on the right, with "no action" under it. Nothing was sent anywhere: you have not asked for anything to be done yet.

A passage appears about a second after it is named. "John three" might still become "John three sixteen", so at first it has a dashed border, and says that it may still change. As more words are heard the same entry changes to John 3:16 and its bar fills up. When it is certain, the border is whole and the words on the left are marked in yellow. An action fires as soon as ExAuditu is sure enough for it, and you choose [how sure that is](actions.md#how-sure-is-sure-enough).

## 4. Have it do something

This is where it becomes useful: ExAuditu can tell your slides program which verse was named, or start a program of yours.

1. Go to **Plugins**. Under **Bible**, choose **Add an action**.
2. Give it a name, choose its type, and fill it in. [Actions](actions.md) has an example of each.
3. Press **Test with John 3:16-18**. It is done once, for real, and you see whether it worked.
4. Press **Save**.

Until you trust it, choose **Wait for a click** beside **When to fire**. Each passage then waits at the top of the Live page, and is sent only when you press **Fire**.

## 5. Before Sunday

- **Listen to a whole sermon** with your real sound, and look at the log afterwards.
- **Have it ready by itself**, if you like: under **Settings** it can start with the computer, and start listening when it opens.
- **Closing the window does not stop it.** It goes on beside the clock, or in the menu bar on a Mac. To end it, choose **Quit** there.

## What next

- [The Bible plugin](bible-plugin.md): what it hears, and what it gives your actions
- [The Phrases plugin](phrases-plugin.md): listening for words of your own, such as a hymn number
- [When something goes wrong](troubleshooting.md)
