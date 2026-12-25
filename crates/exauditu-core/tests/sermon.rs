//! A short made-up sermon, a few words at a time, through both plugins and an action of each
//! type, to the lines of the session's log.

use exauditu_core::*;
use serde_json::{json, Value as Json};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

const SOON: Duration = Duration::from_secs(20);

/// Each piece ends anywhere, as live speech does. An empty one is a pause.
const SERMON: &[(f64, f64, &str)] = &[
    (0.0, 1.5, "Good morning everyone."),
    (1.5, 3.0, "Before we begin turn to hymn"),
    (3.0, 4.5, "number three forty"),
    (4.5, 6.0, "two in the blue book."),
    (60.0, 62.0, "Open your Bibles to John"),
    (62.0, 63.5, "eleven verse thirty"),
    (63.5, 65.0, "five please."),
    (70.0, 72.0, "It is the shortest verse there is."),
    (80.0, 81.0, "Now look at verse"),
    (81.0, 82.0, "thirty six"),
    (84.5, 84.5, ""),
    (90.0, 92.0, "And that is all for today."),
];

/// A web server that says OK to everything, and gives the test each request's first line and
/// body.
fn server() -> (String, Receiver<(String, Json)>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = format!("http://{}", listener.local_addr().unwrap());
    let (tell, requests) = channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut s = stream.unwrap();
            let mut got = Vec::new();
            let mut buffer = [0; 4096];
            let (first, body) = loop {
                let n = s.read(&mut buffer).unwrap();
                got.extend(&buffer[..n]);
                let text = String::from_utf8_lossy(&got).into_owned();
                let Some((head, body)) = text.split_once("\r\n\r\n") else {
                    continue;
                };
                let length: usize = head
                    .lines()
                    .find_map(|l| {
                        let l = l.to_lowercase();
                        l.strip_prefix("content-length:")?.trim().parse().ok()
                    })
                    .unwrap();
                if body.len() >= length {
                    break (head.lines().next().unwrap().to_string(), body.to_string());
                }
            };
            tell.send((first, serde_json::from_str(&body).unwrap()))
                .unwrap();
            s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .unwrap();
        }
    });
    (at, requests)
}

#[test]
fn a_sermon_from_its_words_to_its_log() {
    let (hook, hooked) = server();
    let (api, called) = server();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.toml");
    // A program that prints its argument, on each system.
    let (program, args) = if cfg!(windows) {
        let ps1 = dir.path().join("say.ps1");
        std::fs::write(&ps1, "param($n)\nWrite-Output \"hymn $n\"\n").unwrap();
        (
            "C:/Windows/System32/WindowsPowerShell/v1.0/powershell.exe",
            json!(["-ExecutionPolicy", "Bypass", "-File", ps1, "{{number}}"]),
        )
    } else {
        ("/bin/echo", json!(["hymn", "{{number}}"]))
    };
    std::fs::write(
        &file,
        format!(
            r#"
[audio]
source = "input"

[[plugins.bible.actions]]
name = "hook"
type = "webhook"
url = "{hook}/heard"
fire = "auto"

[[plugins.bible.actions]]
name = "slides"
type = "api"
url = "{api}/verse/{{{{osis}}}}"
body = '{{"ref": "{{{{reference}}}}", "text": "{{{{text}}}}"}}'
only = {{ kind = "explicit" }}

[[plugins.phrases.triggers]]
name = "hymn"
listen = ["hymn number {{number}}"]

[[plugins.phrases.actions]]
name = "program"
type = "command"
program = "{program}"
args = {args}
time_limit = 60
"#
        ),
    )
    .unwrap();

    let hub = Hub::open(file, Some(dir.path().into()), |_| {}).unwrap();
    assert_eq!(hub.problems(), []);
    let log = hub.start_session().unwrap().unwrap();
    for (start, end, text) in SERMON {
        if text.is_empty() {
            hub.flush();
        } else {
            hub.on_text(&Piece {
                text: text.to_string(),
                start: *start,
                end: *end,
            });
        }
        // So that results come in the order of what was said.
        assert!(hub.wait_idle(SOON));
    }
    hub.end_session();
    assert!(hub.wait_idle(SOON));

    let mut lines: Vec<Json> = std::fs::read_to_string(&log)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    for l in &mut lines {
        let l = l.as_object_mut().unwrap();
        let at = l.remove("at").unwrap();
        chrono::DateTime::parse_from_rfc3339(at.as_str().unwrap()).unwrap();
        if l["type"] == "action" {
            assert!(l.remove("ms").unwrap().is_u64());
        }
    }
    // Two actions for one detection run side by side: either may end first.
    lines.sort_by_key(|l| {
        let detection = l.get("detection").or(l.get("id")).unwrap().as_u64();
        (detection, l["type"] == "action", l["action"].to_string())
    });

    let verse = |n: u32, kind: &str, text: &str, heard: &str, confidence: Json| {
        json!({"reference": format!("John 11:{n}"), "osis": format!("John.11.{n}"),
            "book": "John", "book_number": 43, "chapter": 11, "verse": n, "end_chapter": 11,
            "end_verse": n, "kind": kind, "text": text, "heard": heard,
            "confidence": confidence})
    };
    let wept = verse(
        35,
        "explicit",
        "Jesus wept.",
        "John eleven verse thirty five",
        json!(1),
    );
    let loved = scriptorium_text(36);
    let went = |detection: u32, plugin: &str, action: &str, kind: &str, summary: &str| {
        let command = kind == "command";
        json!({"type": "action", "detection": detection, "revision": 1, "update": "new",
            "plugin": plugin, "action": action,
            "kind": kind, "summary": summary, "ok": true,
            "result": if command { "exit 0" } else { "200 OK" },
            "reply": if command { "hymn 342" } else { "" }, "test": false})
    };
    let wanted = [
        json!({"type": "detection", "id": 1, "revision": 1,
            "update": "new", "settled": true, "plugin": "phrases", "kind": "phrase",
            "summary": "hymn · number 342", "confidence": 1.0,
            "heard": "hymn number three forty two", "start": 1.5, "end": 6.0,
            "fields": {"trigger": "hymn", "heard": "hymn number three forty two", "number": 342},
            "alternatives": [], "actions": [{"action": "program", "does": "fire"}],
            "no_action": false}),
        went(1, "phrases", "program", "command", "hymn · number 342"),
        json!({"type": "detection", "id": 2, "revision": 1,
            "update": "new", "settled": true, "plugin": "bible", "kind": "reference",
            "summary": "John 11:35", "confidence": 1.0, "heard": "John eleven verse thirty five",
            "start": 60.0, "end": 65.0, "fields": wept, "alternatives": [],
            "actions": [{"action": "hook", "does": "fire"}, {"action": "slides", "does": "fire"}],
            "no_action": false}),
        went(2, "bible", "hook", "webhook", "John 11:35"),
        went(2, "bible", "slides", "api", "John 11:35"),
        // Held until the pause: more numbers might have come.
        json!({"type": "detection", "id": 3, "revision": 1,
            "update": "new", "settled": true, "plugin": "bible", "kind": "reference",
            "summary": "John 11:36", "confidence": 0.85, "heard": "verse thirty six",
            "start": 80.0, "end": 82.0,
            "fields": verse(36, "continuation", &loved, "verse thirty six", json!(0.85)),
            "alternatives": [],
            "actions": [{"action": "hook", "does": "fire"},
                {"action": "slides", "does": "nothing", "why": "only when kind is explicit"}],
            "no_action": false}),
        went(3, "bible", "hook", "webhook", "John 11:36"),
    ];
    for (got, want) in lines.iter().zip(&wanted) {
        assert_eq!(got, want);
    }
    assert_eq!(lines.len(), wanted.len());

    // And what each action was given.
    let (first, body) = hooked.recv_timeout(SOON).unwrap();
    assert_eq!(first, "POST /heard HTTP/1.1");
    assert_eq!(
        (&body["id"], &body["fields"]),
        (&json!(2), &wanted[2]["fields"])
    );
    assert_eq!(
        hooked.recv_timeout(SOON).unwrap().1["summary"],
        "John 11:36"
    );
    let (first, body) = called.recv_timeout(SOON).unwrap();
    assert_eq!(first, "POST /verse/John.11.35 HTTP/1.1");
    assert_eq!(body, json!({"ref": "John 11:35", "text": "Jesus wept."}));
    assert!(hooked.try_recv().is_err() && called.try_recv().is_err());
}

fn scriptorium_text(verse: u16) -> String {
    scriptorium::bsb()
        .verse(43, 11, verse)
        .unwrap()
        .text
        .clone()
}
