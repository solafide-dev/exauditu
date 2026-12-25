//! The guides in `docs/` have to be true: every settings example is read as settings, and
//! every table of what is said is said to the plugins.

use exauditu_core::*;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

fn docs() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs")
}

fn guide(name: &str) -> String {
    std::fs::read_to_string(docs().join(name))
        .unwrap()
        .replace("\r\n", "\n")
}

/// The blocks of one language in a guide.
fn blocks<'a>(guide: &'a str, language: &str) -> Vec<&'a str> {
    guide
        .split(&format!("```{language}\n"))
        .skip(1)
        .map(|b| b.split("```").next().unwrap())
        .collect()
}

/// A path in an example, made one of this system's: a whole path begins differently.
fn local(toml: &str) -> String {
    if cfg!(windows) {
        toml.replace("\"/", "\"C:/")
    } else {
        toml.replace("C:/", "/")
    }
}

fn hub(toml: &str) -> (Hub, Arc<Mutex<Vec<Event>>>) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.toml");
    std::fs::write(&file, local(toml)).unwrap();
    let events = Arc::new(Mutex::new(Vec::new()));
    let to = events.clone();
    let hub = Hub::open(file, None, move |e| to.lock().unwrap().push(e.clone()))
        .unwrap_or_else(|e| panic!("{e}\n{toml}"));
    (hub, events)
}

/// What is found in some text, by summary, with how sure and with the alternatives.
fn heard(hub: &Hub, events: &Mutex<Vec<Event>>, said: &str) -> Vec<Found> {
    hub.on_text(&Piece {
        text: said.into(),
        start: 0.0,
        end: 1.0,
    });
    hub.flush();
    std::mem::take(&mut *events.lock().unwrap())
        .into_iter()
        .filter_map(|e| match e.what {
            What::Detection(d) => Some(d),
            _ => None,
        })
        .collect()
}

/// The rows of every table that begins with "What is said".
fn said(guide: &str) -> Vec<Vec<(String, String)>> {
    let mut tables = Vec::new();
    let mut lines = guide.lines();
    while let Some(line) = lines.next() {
        if line.starts_with("| What is said") {
            tables.push(
                lines
                    .by_ref()
                    .skip(1)
                    .take_while(|l| l.starts_with('|'))
                    .map(|l| {
                        let c: Vec<&str> = l.trim_matches('|').split(" | ").collect();
                        (c[0].trim().into(), c[1].trim().into())
                    })
                    .collect(),
            );
        }
    }
    tables
}

#[test]
fn every_settings_example_works() {
    let mut seen = 0;
    for name in [
        "bible-plugin.md",
        "phrases-plugin.md",
        "actions.md",
        "settings-file.md",
        "audio-sources.md",
        "speech-engines.md",
    ] {
        for toml in blocks(&guide(name), "toml") {
            // This one names a file that is not here.
            if toml.contains("bible.xml") {
                continue;
            }
            let (hub, _) = hub(toml);
            assert_eq!(hub.problems(), [], "{name}:\n{toml}");
            seen += 1;
        }
    }
    assert!(seen > 20, "{seen}");
}

#[test]
fn the_sound_and_speech_examples_use_settings_that_are_described() {
    let reference = guide("reference/settings.md");
    let guides = ["settings-file.md", "audio-sources.md", "speech-engines.md"].map(guide);
    for toml in guides.iter().flat_map(|g| blocks(g, "toml")) {
        let doc: toml_edit::DocumentMut = toml.parse().unwrap();
        for section in ["audio", "speech"] {
            let part = reference
                .split(&format!("`[{section}]`\n"))
                .nth(1)
                .unwrap()
                .split("\n## ")
                .next()
                .unwrap();
            for (key, _) in doc
                .get(section)
                .and_then(|t| t.as_table())
                .into_iter()
                .flatten()
            {
                assert!(part.contains(&format!("| `{key}` |")), "[{section}] {key}");
            }
        }
    }
}

#[test]
fn the_bible_plugin_hears_what_its_guide_says() {
    let guide = guide("bible-plugin.md");
    let tables = said(&guide);
    assert_eq!(tables.len(), 2);
    let (hub, events) = hub("");
    for (words, wanted) in &tables[0] {
        hub.reset();
        let found = heard(&hub, &events, words);
        let found: Vec<_> = found.iter().map(|d| d.summary.as_str()).collect();
        assert_eq!(found, [wanted], "{words}");
    }
    hub.reset();
    for (words, wanted) in &tables[1] {
        assert_eq!(&heard(&hub, &events, words)[0].summary, wanted, "{words}");
    }

    // How sure it is.
    let sure = |words: &[&str]| {
        hub.reset();
        words
            .iter()
            .flat_map(|w| heard(&hub, &events, w))
            .last()
            .unwrap()
    };
    assert!(sure(&["John three sixteen"]).confidence >= 0.95);
    assert_eq!(sure(&["Romans 8", "verse 28"]).confidence, 0.85);
    assert_eq!(sure(&["Romans 8:1", "the next verse"]).confidence, 0.7);
    let doubt = sure(&[
        "Romans 8:1",
        "Romans 8:2",
        "Now John 3:16",
        "Look at verse 5",
    ]);
    assert_eq!((doubt.confidence, doubt.alternatives.len()), (0.7, 1));

    assert!(heard(&hub, &events, "John 3:99").is_empty());
    hub.reset();
    assert_eq!(
        heard(&hub, &events, "Psalm 23, 1 to 8")[0].summary,
        "Psalm 23:1-6"
    );
}

#[test]
fn the_phrases_plugin_hears_what_its_guide_says() {
    let guide = guide("phrases-plugin.md");
    let trigger = |name: &str| {
        let name = format!("name = \"{name}\"");
        *blocks(&guide, "toml")
            .iter()
            .find(|b| b.contains(&name))
            .unwrap()
    };
    let tables = said(&guide);
    assert_eq!(tables.len(), 2);
    for (table, name) in tables.iter().zip(["hymn", "welcome"]) {
        let (hub, events) = hub(trigger(name));
        for (words, wanted) in table {
            hub.reset();
            let found = heard(&hub, &events, words);
            let found: Vec<_> = found.iter().map(|d| d.summary.as_str()).collect();
            assert_eq!(found, [wanted], "{words}");
        }
    }
    let (hub, events) = hub(trigger("prayer"));
    assert_eq!(heard(&hub, &events, "Let's pray.").len(), 1);
    assert!(heard(&hub, &events, "Let's all pray").is_empty());
}

#[test]
fn the_json_of_a_webhook_is_as_shown() {
    let guide = guide("actions.md");
    let shown: serde_json::Value = blocks(&guide, "json")
        .iter()
        .map(|b| serde_json::from_str(b).unwrap())
        .find(|v: &serde_json::Value| v.get("fields").is_some())
        .unwrap();
    let (hub, events) = hub("");
    let found = heard(&hub, &events, shown["heard"].as_str().unwrap()).remove(0);
    let real = serde_json::to_value(&found).unwrap();
    assert_eq!(shown["fields"], real["fields"]);
    for key in [
        "plugin",
        "kind",
        "summary",
        "confidence",
        "heard",
        "alternatives",
    ] {
        assert_eq!(shown[key], real[key], "{key}");
    }
}

/// The lines `exauditu listen --json` writes about a detection.
#[test]
fn the_json_of_the_command_line_is_as_shown() {
    let guide = guide("command-line.md");
    let lines: Vec<serde_json::Value> = blocks(&guide, "json")
        .iter()
        .flat_map(|b| b.lines())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let shown = lines.iter().find(|v| v["type"] == "detection").unwrap();
    let (hub, events) = hub("");
    let found = heard(&hub, &events, shown["heard"].as_str().unwrap()).remove(0);
    let real = serde_json::to_value(&found).unwrap();
    assert_eq!(shown["fields"], real["fields"]);
    for v in lines.iter().filter(|v| v.get("at").is_some()) {
        serde_json::from_value::<Event>(v.clone()).unwrap();
    }
}

/// The script for a Mac or Linux, run as the guide has it but in a folder of the test's.
#[cfg(unix)]
#[test]
fn the_script_in_the_guide_works() {
    let dir = tempfile::tempdir().unwrap();
    let church = dir.path().display().to_string();
    let guide = guide("actions.md").replace("/church/", &format!("{church}/"));
    std::fs::write(dir.path().join("hymn.sh"), blocks(&guide, "sh")[0]).unwrap();
    let toml = blocks(&guide, "toml")
        .into_iter()
        .find(|b| b.contains("hymn.sh"))
        .unwrap();
    let (hub, events) = hub(toml);
    heard(&hub, &events, "Turn to hymn number three forty two.");
    assert!(hub.wait_idle(std::time::Duration::from_secs(20)));
    let written = std::fs::read_to_string(dir.path().join("hymn.txt")).unwrap();
    assert_eq!(written, "Hymn 342\n");
}

/// Links between the guides lead somewhere, headings too.
#[test]
fn links_lead_somewhere() {
    let heading = |h: &str| -> String {
        h.trim_start_matches('#')
            .trim()
            .to_lowercase()
            .chars()
            .filter_map(|c| match c {
                ' ' => Some('-'),
                c if c.is_alphanumeric() || c == '-' || c == '_' => Some(c),
                _ => None,
            })
            .collect()
    };
    for folder in ["", "reference"] {
        for file in std::fs::read_dir(docs().join(folder)).unwrap() {
            let path = file.unwrap().path();
            if path.extension().is_none_or(|e| e != "md") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            for link in text.split("](").skip(1) {
                let link = link.split(')').next().unwrap();
                if link.contains("://") {
                    continue;
                }
                let (file, part) = link.split_once('#').unwrap_or((link, ""));
                let to = match file {
                    "" => path.clone(),
                    f => path.parent().unwrap().join(f),
                };
                if to.extension().is_some_and(|e| e == "png") {
                    assert!(to.exists(), "{link} in {}", path.display());
                    continue;
                }
                let there = std::fs::read_to_string(&to)
                    .unwrap_or_else(|_| panic!("{link} in {}", path.display()));
                assert!(
                    part.is_empty()
                        || there
                            .lines()
                            .any(|l| l.starts_with('#') && heading(l) == part),
                    "{link} in {}",
                    path.display()
                );
            }
        }
    }
}
