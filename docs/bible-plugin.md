# The Bible plugin

The Bible plugin listens for Bible passages. When the preacher says "John three sixteen", it reports John 3:16, with the words of the verse. When only "verse 17" is said later, it works out which passage is meant.

It is on from the start, and needs no setting up. By itself it only writes what it hears in the log. To put the verse on a screen or send it somewhere, give it an [action](actions.md).

## What it hears

| What is said | What it reports |
| --- | --- |
| John three sixteen | John 3:16 |
| first Corinthians thirteen four through seven | 1 Corinthians 13:4-7 |
| Psalm one oh two | Psalm 102 |
| verse 20 in Jude | Jude 20 |
| Genesis 1:1 to 2:3 | Genesis 1:1-2:3 |
| John 3:16, 18 | John 3:16, 18 |

It knows how many chapters and verses each book has. "John 3:99" is not a verse, so it is not reported. "Psalm 23, 1 to 8" becomes Psalm 23:1-6, because the psalm ends there.

It hears a passage being **named**. It does not recognize a verse that is read aloud without saying where it is from.

## When only "verse 17" is said

A preacher names the passage once, and after that says "verse 17", "the next verse" or "chapter 4". The plugin follows along:

| What is said, in order | What it reports |
| --- | --- |
| Turn with me to Romans 8 | Romans 8 |
| Look at verse 28 | Romans 8:28 |
| And the next verse | Romans 8:29 |

The book and chapter that are named most are taken to be the sermon's passage. If another passage was in use a moment ago, it may not be clear which one is meant. The plugin then reports the likelier, says it is less sure, and gives the other as an alternative.

## How sure it is

Each passage comes with a confidence, from 0 to 1. The plugin reports a passage as soon as it hears one, and the confidence goes up as more words confirm it. This is "John chapter three, verse sixteen", as it is spoken:

| Heard so far | Reported | Confidence, about |
| --- | --- | --- |
| John chapter three | John 3 | 0.45 |
| John chapter three, verse sixteen | John 3:16 | 0.9 |
| The same, with a moment of silence | John 3:16 | 0.95 |
| The next words, or a pause | John 3:16, settled | 1 |

It is one detection all the way, which grows. Once it is **settled** it does not change any more. That happens when the next words cannot belong to it, or after a pause: 2 seconds when a verse was named, and 2.5 when only a chapter was, because the verse may still come.

The early figures are counted, not guessed. In recordings of sermons, a chapter that had just been named was all there was to it a little under half the time; mostly a verse followed. A verse that had just been named was right 92 times in 100. After "John three sixteen to", more is certain to come, and the confidence drops until it does.

When it is settled, the confidence is:

| What was said | Confidence, about |
| --- | --- |
| The book was named: "John three sixteen" | 0.95 or more |
| Only "verse 28", with no doubt about the passage | 0.85 |
| Only "verse 28", and it could be one of two passages | 0.7 |
| "The next verse" | 0.7 |

A new action fires from 0.85. So it fires on a named verse almost at once, and on "verse 28" when that is settled and not in doubt. To decide the others yourself, add a second action that [waits for a click](actions.md#when-an-action-fires). To choose another level, see [How sure is sure enough](actions.md#how-sure-is-sure-enough).

## The details it gives

Use these in an action, by name, in double brackets.

<!-- table: bible details -->

| Detail | Type | What it is | Example |
| --- | --- | --- | --- |
| `{{reference}}` | text | The passage, as it is usually written | `John 3:16-18` |
| `{{osis}}` | text | The passage in OSIS form, which many Bible programs read. When verses are listed (`John 3:16, 18`) there is a space between them. | `John.3.16-John.3.18` |
| `{{book}}` | text | The name of the book | `John` |
| `{{book_number}}` | number | The number of the book, from 1 for Genesis to 66 for Revelation | `43` |
| `{{chapter}}` | number | The first chapter | `3` |
| `{{verse}}` | number | The first verse. Left out when only a chapter was named. | `16` |
| `{{end_chapter}}` | number | The last chapter. The same as `chapter` unless the passage runs on into another. | `3` |
| `{{end_verse}}` | number | The last verse. The same as `verse` when there is only one. | `18` |
| `{{kind}}` | text | `explicit` when the book was named, `continuation` for a later "verse 17" or "chapter 4" | `explicit` |
| `{{text}}` | text | The words of the passage, in the Bible in use. Empty when the passage has more than 200 verses, or is not in that Bible. | `For God so loved the world that He gave His one an...` |
| `{{heard}}` | text | The words that were spoken | `John three, sixteen to eighteen` |
| `{{confidence}}` | number | How sure the plugin is, from 0 to 1 | `0.97` |
| `{{plugin}}` | text | The name of the plugin | `bible` |
| `{{summary}}` | text | The detection in a few words, as the log shows it | `John 3:16-18` |
| `{{settled}}` | true or false | `true` when this will not change any more, `false` while more words may still change it | `true` |
| `{{update}}` | text | `new` the first time the action fires for something, `correction` when it fires again because that was something else | `new` |
| `{{revision}}` | number | Which report of the detection this is, counted from 1. A later one is newer. | `1` |

<!-- end of table -->

Three things to know:

- When only a chapter is named, there is no `verse` and no `end_verse`. `text` is then the whole chapter.
- With `min_confidence`, a passage is not reported until the plugin is that sure. A high figure means later as well as fewer.
- `text` can be long. If your screen has room for one verse, limit the action to what you want, or send `{{reference}}` and let the presentation program find the words.

## Settings

Change these in the window under Plugins, or in the [settings file](settings-file.md) under `[plugins.bible]`.

<!-- table: bible settings -->

| Setting | What it does | If left out | Example |
| --- | --- | --- | --- |
| `enabled` | Whether the plugin listens. | `true` | `enabled = false` |
| `bible` | Your own Bible file, for the words of each passage: OSIS, USFM, USX, Zefania or a SWORD module, as a file, a folder or a zip. Left empty, the Berean Standard Bible, which is built in. | `""` | `bible = "C:/church/bible.xml"` |
| `continuations` | Also report a verse or chapter named without its book, by working out which passage is meant. | `true` | `continuations = false` |
| `min_confidence` | Do not report a passage the plugin is less sure of than this, from 0 to 1. | `0.0` | `min_confidence = 0.6` |
| `versification` | How chapters and verses are numbered in the Bible you preach from. One of `"english"` (English Bibles), `"original"` (Hebrew and Greek texts), `"vulgate"` (The Latin Vulgate), `"septuagint"` (The Septuagint). | `"english"` | `versification = "vulgate"` |

<!-- end of table -->

### Using your own Bible

The words come from the Berean Standard Bible, which is built in and free for anyone to use. To have them from the Bible your church reads, get it as a file in one of the forms in the table, and point the plugin at it:

```toml
[plugins.bible]
bible = "C:/church/bible.xml"
```

Please check that your church may use that Bible in this way. Most modern ones are under copyright.

If the file cannot be read, ExAuditu says so. It goes on with the Bible it was using, if it had one.

### Only passages that are named in full

If "verse 17" causes you trouble, turn that part off:

```toml
[plugins.bible]
continuations = false
```
