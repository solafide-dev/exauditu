# Plugins and their details

<!-- Written by `cargo run -p exauditu-core --example write-reference`. Do not edit. -->

Each plugin notices one kind of thing in what is said, and gives the details of it. An action uses a detail by its name in double brackets, such as `{{reference}}`.

## Bible

Hears Bible references, such as "John three sixteen", and works out which passage a later "verse 17" means.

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

## Phrases

Listens for wording of your own, such as "let's pray" or "hymn number {number}".

Besides these, each detail that a trigger names is there under its own name: `hymn number {number}` gives `{{number}}`.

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

## Any plugin

These are there whatever the plugin.

| Detail | Type | What it is | Example |
| --- | --- | --- | --- |
| `{{plugin}}` | text | The name of the plugin | `bible` |
| `{{summary}}` | text | The detection in a few words, as the log shows it | `John 3:16-18` |
| `{{heard}}` | text | The words that were spoken | `John three, sixteen to eighteen` |
| `{{confidence}}` | number | How sure the plugin is, from 0 to 1 | `0.97` |
| `{{settled}}` | true or false | `true` when this will not change any more, `false` while more words may still change it | `true` |
| `{{update}}` | text | `new` the first time the action fires for something, `correction` when it fires again because that was something else | `new` |
| `{{revision}}` | number | Which report of the detection this is, counted from 1. A later one is newer. | `1` |
