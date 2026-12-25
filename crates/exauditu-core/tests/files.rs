//! The settings file, the logs, and the plugins that come with ExAuditu.

use exauditu_core::*;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const FILE: &str = r#"# My church's settings
[audio]
source = "input"   # the desk
input = "Line In (USB Audio)"

[plugins.bible]
enabled = true     # leave on
# We follow along.
continuations = true

# For the slides
[[plugins.bible.actions]]
name = "slides"    # by the piano
type = "api"
url = "http://192.168.1.20:8080/verse"   # Bob's computer
body = '{"ref": "{{reference}}"}'
fire = "above"
confidence = 0.9
only = { kind = "explicit" }

[[plugins.phrases.triggers]]
# Said every week
name = "pray"
listen = ["let's pray"]

[[plugins.phrases.triggers]]
name = "hymn"
listen = ["hymn number {number}"]  # any number

[speech]
engine = "auto"
# threads = 4
"#;

struct Rig {
    dir: tempfile::TempDir,
    file: PathBuf,
    events: Arc<Mutex<Vec<Event>>>,
}

fn rig(text: &str) -> (Rig, Hub) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.toml");
    if !text.is_empty() {
        std::fs::write(&file, text).unwrap();
    }
    let events = Arc::new(Mutex::new(Vec::new()));
    let to = events.clone();
    let hub = Hub::open(file.clone(), Some(dir.path().into()), move |e| {
        to.lock().unwrap().push(e.clone())
    })
    .unwrap();
    (Rig { dir, file, events }, hub)
}

fn read(p: &Path) -> String {
    std::fs::read_to_string(p).unwrap()
}

fn action(v: serde_json::Value) -> Action {
    serde_json::from_value(v).unwrap()
}

/// The lines of `new` that are not in `old`, and the other way round.
fn changed(old: &str, new: &str) -> (Vec<String>, Vec<String>) {
    let not_in = |a: &str, b: &str| {
        a.lines()
            .filter(|l| !l.is_empty() && !b.lines().any(|m| m == *l))
            .map(String::from)
            .collect()
    };
    (not_in(new, old), not_in(old, new))
}

#[test]
fn changing_a_setting_changes_only_its_line() {
    let (r, hub) = rig(FILE);
    assert_eq!(hub.problems(), []);

    hub.set_enabled("bible", false).unwrap();
    let now = read(&r.file);
    assert_eq!(
        changed(FILE, &now),
        (
            vec!["enabled = false     # leave on".into()],
            vec!["enabled = true     # leave on".into()]
        )
    );
    hub.set_enabled("bible", true).unwrap();
    assert_eq!(read(&r.file), FILE);

    let mut a = hub.settings().plugins["bible"].actions[0].clone();
    hub.save_action("bible", Some("slides"), &a).unwrap();
    assert_eq!(read(&r.file), FILE, "nothing was changed");
    a.name = "screen".into();
    a.confidence = 0.7;
    hub.save_action("bible", Some("slides"), &a).unwrap();
    assert_eq!(
        changed(FILE, &read(&r.file)).0,
        ["name = \"screen\"    # by the piano", "confidence = 0.7"]
    );
    assert_eq!(hub.settings().plugins["bible"].actions, [a]);
}

#[test]
fn adding_and_removing_leaves_the_rest() {
    let (r, hub) = rig(FILE);
    let program = if cfg!(windows) {
        "C:/true.exe"
    } else {
        "/bin/true"
    };
    let new = action(json!({"name": "log", "type": "command", "program": program,
        "args": ["{{number}}"], "only": {"trigger": "hymn"}, "quiet": 2.5}));
    hub.save_action("phrases", None, &new).unwrap();
    hub.set_log(&LogSettings {
        keep_days: 7,
        ..Default::default()
    })
    .unwrap();
    let now = read(&r.file);
    let (added, gone) = changed(FILE, &now);
    assert_eq!(gone, Vec::<String>::new());
    assert!(
        added.contains(&"[[plugins.phrases.actions]]".to_string())
            && added.contains(&"quiet = 2.5".into()),
        "{now}"
    );
    // A comment at the end stays with its section.
    assert!(now.contains("engine = \"auto\"\n# threads = 4\n"), "{now}");
    let again = Hub::open(r.file.clone(), None, |_| {}).unwrap();
    assert_eq!(again.settings(), hub.settings());
    assert_eq!(
        again.settings().plugins["phrases"].actions,
        std::slice::from_ref(&new)
    );
    assert_eq!(again.settings().log.keep_days, 7);
    assert!(hub
        .save_action("phrases", None, &new)
        .unwrap_err()
        .contains("already"));

    hub.remove_action("phrases", "log").unwrap();
    assert!(!read(&r.file).contains("[[plugins.phrases.actions]]"));
    assert!(hub.remove_action("phrases", "log").is_err());
}

#[test]
fn triggers_keep_their_comments_when_moved_and_changed() {
    let (r, hub) = rig(FILE);
    let set: Settings = serde_json::from_value(json!({"triggers": [
        {"name": "offering", "listen": ["the offering"]},
        {"name": "hymn", "listen": ["hymn number {number}"], "quiet": 30},
        {"name": "pray", "listen": ["let's pray", "let us pray"]},
    ]}))
    .unwrap();
    hub.set_plugin_settings("phrases", &set).unwrap();
    let now = read(&r.file);
    let at = |s: &str| now.find(s).unwrap_or_else(|| panic!("{s} in {now}"));
    assert!(
        at("\"offering\"") < at("\"hymn\"") && at("\"hymn\"") < at("# Said every week"),
        "{now}"
    );
    assert!(
        now.contains("listen = [\"hymn number {number}\"]  # any number\nquiet = 30\n"),
        "{now}"
    );
    assert!(now.contains("engine = \"auto\"\n# threads = 4"));
    let again = Hub::open(r.file.clone(), None, |_| {}).unwrap();
    assert_eq!(again.settings().plugins["phrases"].settings, set);

    let bad = serde_json::from_value(json!({"triggers": [{"name": "x"}]})).unwrap();
    assert!(hub.set_plugin_settings("phrases", &bad).is_err());
    assert_eq!(read(&r.file), now);
    assert_eq!(hub.settings().plugins["phrases"].settings, set);
}

#[test]
fn a_file_is_made_when_there_is_none() {
    let (r, hub) = rig("");
    assert!(!r.file.exists());
    hub.save_action(
        "bible",
        None,
        &action(json!({"name": "a", "url": "http://x/"})),
    )
    .unwrap();
    assert_eq!(
        read(&r.file).strip_prefix(settings_file::TEMPLATE).unwrap(),
        "\n[plugins.bible]\n\n[[plugins.bible.actions]]\nname = \"a\"\ntype = \"webhook\"\nurl = \"http://x/\"\nfire = \"above\"\nconfidence = 0.85\n"
    );
}

#[test]
fn a_mistake_leaves_the_rest_working() {
    let (r, hub) = rig(r#"
        [plugins.bible]
        [[plugins.bible.actions]]
        name = "good"
        url = "http://x/"
        [[plugins.bible.actions]]
        name = "typo"
        ulr = "http://x/"
        [[plugins.bible.actions]]
        name = "unknown"
        url = "http://x/{{hymn}}"
        [plugins.phrases]
        triggers = [{ name = "x" }]
        [plugins.other]
    "#);
    let problems = hub.problems();
    let about: Vec<_> = problems
        .iter()
        .map(|p| (p.plugin.as_str(), p.action.as_deref()))
        .collect();
    assert_eq!(
        about,
        [
            ("bible", Some("typo")),
            ("other", None),
            ("bible", Some("unknown")),
            ("phrases", None)
        ]
    );
    assert_eq!(r.events.lock().unwrap().len(), 4);
    let names: Vec<_> = hub.settings().plugins["bible"]
        .actions
        .iter()
        .map(|a| a.name.clone())
        .collect();
    assert_eq!(names, ["good", "unknown"]);
    // Changing another leaves the one that could not be read where it is, and it can be mended.
    hub.remove_action("bible", "good").unwrap();
    assert!(read(&r.file).contains("ulr"));
    hub.save_action(
        "bible",
        Some("typo"),
        &action(json!({"name": "typo", "url": "http://x/"})),
    )
    .unwrap();
    assert!(!hub
        .problems()
        .iter()
        .any(|p| p.action.as_deref() == Some("typo")));

    std::fs::write(&r.file, "not toml at all").unwrap();
    assert!(Hub::open(r.file.clone(), None, |_| {}).is_err());
    assert!(hub.reload().is_err());
}

#[test]
fn a_session_is_logged_and_its_words_only_when_asked() {
    let (r, hub) = rig("");
    let sessions = r.dir.path().join("sessions");
    std::fs::create_dir_all(&sessions).unwrap();
    for old in [
        "2020-01-05 10-00-00.jsonl",
        "2020-01-05 10-00-00.txt",
        "notes.jsonl",
    ] {
        std::fs::write(sessions.join(old), "x").unwrap();
    }
    let say = |t: &str| {
        hub.on_text(&Piece {
            text: t.into(),
            start: 3723.0,
            end: 3725.0,
        })
    };

    let log = hub.start_session().unwrap().unwrap();
    assert!(!sessions.join("2020-01-05 10-00-00.jsonl").exists());
    assert!(
        sessions.join("2020-01-05 10-00-00.txt").exists() && sessions.join("notes.jsonl").exists()
    );
    say("Turn to John 3:16 with me. A secret.");
    say("And Romans 8");
    assert_eq!(read(&log).lines().count(), 1);
    hub.end_session();
    let lines: Vec<String> = read(&log).lines().map(String::from).collect();
    let events: Vec<String> = r
        .events
        .lock()
        .unwrap()
        .iter()
        .map(Event::to_json)
        .collect();
    assert_eq!(lines, events);
    assert_eq!(lines.len(), 2);
    let first: Event = serde_json::from_str(&lines[0]).unwrap();
    assert!(matches!(first.what, What::Detection(d) if d.summary == "John 3:16" && d.no_action));
    assert!(!read(&log).contains("secret") && !log.with_extension("txt").exists());

    hub.set_log(&LogSettings {
        save_transcript: true,
        ..Default::default()
    })
    .unwrap();
    let second = hub.start_session().unwrap().unwrap();
    assert_ne!(second, log);
    // It comes a few words at a time, and is saved in lines.
    say("Good ");
    say("morning. ");
    say("Please sit");
    say(".");
    hub.end_session();
    say("Let us sing, all together, the first and the last verse of it,");
    say("standing. Now");
    say("we read.");
    hub.flush();
    assert_eq!(
        read(&second.with_extension("txt")),
        "[1:02:03] Good morning. Please sit.\n\
         [1:02:03] Let us sing, all together, the first and the last verse of it, standing. Now we read.\n"
    );
}

#[test]
fn a_plugin_that_is_off_hears_nothing() {
    let (r, hub) = rig("[plugins.bible]\nenabled = false\n");
    let say = || {
        hub.on_text(&Piece {
            text: "John 3:16 it says".into(),
            start: 0.0,
            end: 1.0,
        });
        r.events.lock().unwrap().len()
    };
    assert_eq!(say(), 0);
    hub.set_enabled("bible", true).unwrap();
    assert_eq!(say(), 1);
}

#[test]
fn the_command_line() {
    let (r, hub) = rig(FILE);
    let text = cli::plugins(&hub, false);
    for part in [
        "Bible (bible), on",
        "{{reference}}",
        "{{number}}",
        "slides (API call), fires when 0.9 sure or more",
    ] {
        assert!(text.contains(part), "{part} in {text}");
    }
    let v: serde_json::Value = serde_json::from_str(&cli::plugins(&hub, true)).unwrap();
    assert_eq!(v[0]["plugin"]["name"], "bible");
    assert_eq!(v[0]["actions"][0]["name"], "slides");

    let t = r.dir.path().join("t.txt");
    std::fs::write(
        &t,
        "[0:12:04] Turn to hymn number three forty two.\n[0:12:09] Now John 3:16.",
    )
    .unwrap();
    let text = cli::plugin_test(&hub, "phrases", &t, false).unwrap();
    assert_eq!(text, "[0:12:04] hymn · number 342  (1.00)  heard \"hymn number three forty two\"\n\n1 detection.\n");
    let text = cli::plugin_test(&hub, "bible", &t, true).unwrap();
    let reports: Vec<serde_json::Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert!(reports.len() > 1 && reports[0]["settled"] == false);
    let last = reports.last().unwrap();
    assert_eq!(
        (&last["summary"], &last["settled"], &last["id"]),
        (&"John 3:16".into(), &true.into(), &reports[0]["id"])
    );
    assert_eq!(last["revision"], reports.len());
    assert!(cli::plugin_test(&hub, "nothing", &t, false)
        .unwrap_err()
        .contains("bible, phrases"));
    assert!(r.events.lock().unwrap().is_empty());
}

#[test]
fn a_new_file_begins_with_its_explanations() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("new/settings.toml");
    settings_file::create(&file).unwrap();
    assert_eq!(read(&file), settings_file::TEMPLATE);
    settings_file::create(&file).unwrap();
    // As first written, it changes nothing.
    let hub = Hub::open(file.clone(), None, |_| {}).unwrap();
    assert_eq!(
        (hub.problems(), hub.settings().log),
        (vec![], LogSettings::default())
    );
    assert_eq!(AppSettings::load(&file).unwrap(), AppSettings::default());

    // The same whichever part writes first, and each keeps what the others wrote.
    let other = dir.path().join("other.toml");
    let hub = Hub::open(other.clone(), None, |_| {}).unwrap();
    hub.set_enabled("phrases", false).unwrap();
    AppSettings {
        listen_on_open: true,
    }
    .save(&other)
    .unwrap();
    settings_file::edit(&other, |doc| {
        let keys = serde_json::json!({"source": "file", "file": "/a.mp3", "input": null});
        settings_file::set_keys(doc, "audio", keys.as_object().unwrap())
    })
    .unwrap();
    let text = read(&other);
    assert!(text.starts_with("# ExAuditu settings."));
    assert!(text.contains("source = \"file\"\n"), "{text}");
    assert!(text.contains("listen_on_open = true"));
    assert!(text.contains("[plugins.phrases]\nenabled = false"));
    assert!(text.contains("# threads = 4"));
    assert!(AppSettings::load(&other).unwrap().listen_on_open);
}

#[test]
fn a_window_opens_whatever_is_in_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.toml");
    std::fs::write(&file, "[plugins.bible\nenabled = false").unwrap();
    let heard = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = heard.clone();
    let (hub, wrong) = Hub::open_anyway(file.clone(), None, move |_| {
        count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    })
    .unwrap();
    assert!(wrong.unwrap().contains("mistake"));
    hub.on_text(&Piece {
        text: "Turn to John 3:16 now please.".into(),
        start: 0.0,
        end: 1.0,
    });
    hub.flush();
    assert_eq!(heard.load(std::sync::atomic::Ordering::Relaxed), 1);
    // What is there is not written over.
    assert!(hub.set_enabled("bible", true).is_err());
    assert_eq!(read(&file), "[plugins.bible\nenabled = false");
    std::fs::write(&file, "[plugins.bible]\nenabled = false").unwrap();
    hub.reload().unwrap();
    assert!(!hub.settings().plugins["bible"].enabled);
}
