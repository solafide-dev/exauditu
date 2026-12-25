//! The hub from outside: text in, actions fired, events out.

use exauditu_core::*;
use serde_json::{json, Value as Json};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

const SOON: Duration = Duration::from_secs(20);

/// A plugin that notices whatever it is told to: "summary@confidence@alternative". With a
/// number before it, "7:summary@...", it is an early report of that detection, and with an
/// "!", "7!summary@...", the last one.
struct Echo;

impl Plugin for Echo {
    fn info(&self) -> PluginInfo {
        let example = detection("example", 0.9, None, 0.0);
        PluginInfo {
            name: "echo".into(),
            title: "Echo".into(),
            fields: vec![
                FieldInfo::new("word", "", "example"),
                FieldInfo::new("number", "", 7.0),
                FieldInfo::new("rare", "", "x").optional(),
            ],
            label: "word".into(),
            example,
            ..Default::default()
        }
    }
    fn configure(&mut self, settings: &Settings) -> Result<(), String> {
        match settings.0.get("bad") {
            Some(_) => Err("bad was set".into()),
            None => Ok(()),
        }
    }
    fn on_text(&mut self, p: &Piece) -> Vec<Detection> {
        assert!(p.text != "panic", "as the test wants");
        let mut parts = p.text.split('@');
        let word = parts.next().unwrap();
        let sure = parts.next().map_or(0.9, |c| c.parse().unwrap());
        let (id, settled, word) = match word.split_once([':', '!']) {
            Some((n, w)) if n.parse::<u64>().is_ok() => {
                (n.parse().unwrap(), !word.starts_with(&format!("{n}:")), w)
            }
            _ => (0, true, word),
        };
        vec![Detection {
            id,
            settled,
            ..detection(word, sure, parts.next(), p.start)
        }]
    }
    fn flush(&mut self) -> Vec<Detection> {
        Vec::new()
    }
    fn reset(&mut self) {}
}

fn detection(word: &str, confidence: f32, other: Option<&str>, at: f64) -> Detection {
    let fields = |w: &str| Fields::new().with("word", w).with("number", 7.0);
    Detection {
        kind: "echo".into(),
        summary: word.into(),
        confidence,
        heard: word.into(),
        start: at,
        end: at + 1.0,
        fields: fields(word),
        alternatives: other.map(fields).into_iter().collect(),
        ..Detection::default()
    }
}

struct Rig {
    hub: Hub,
    events: Receiver<Event>,
}

impl Rig {
    fn new(actions: Vec<Json>) -> Rig {
        Rig::lapsing(actions, LAPSE)
    }
    fn lapsing(actions: Vec<Json>, lapse: Duration) -> Rig {
        let settings: HubSettings =
            serde_json::from_value(json!({"plugins": {"echo": {"actions": actions}}})).unwrap();
        let (tell, events) = channel();
        let tell = Mutex::new(tell);
        let hub = Hub::with_plugins(vec![Box::new(Echo)], settings, lapse, move |e| {
            let _ = tell.lock().unwrap().send(e.clone());
        });
        assert_eq!(hub.problems(), []);
        Rig { hub, events }
    }
    fn say(&self, text: &str, at: f64) {
        self.hub.on_text(&Piece {
            text: text.into(),
            start: at,
            end: at + 1.0,
        });
    }
    /// Say it, and what the only action does about it.
    fn does(&self, text: &str, at: f64) -> (Does, String) {
        self.say(text, at);
        loop {
            if let What::Detection(d) = self.next() {
                let a = d.actions[0].clone();
                assert_eq!(d.no_action, a.does == Does::Nothing);
                return (a.does, a.why.unwrap_or_default());
            }
        }
    }
    fn next(&self) -> What {
        self.events.recv_timeout(SOON).expect("an event").what
    }
    fn next_detection(&self) -> What {
        loop {
            let e = self.next();
            if matches!(e, What::Detection(_)) {
                return e;
            }
        }
    }
    fn result(&self) -> ActionResult {
        loop {
            if let What::Action(r) = self.next() {
                return r;
            }
        }
    }
    fn wait(&self) -> Waiting {
        loop {
            if let What::Waiting(w) = self.next() {
                return w;
            }
        }
    }
    fn ended(&self) -> WaitingEnded {
        loop {
            if let What::WaitingEnded(w) = self.next() {
                return w;
            }
        }
    }
}

/// A web server that gives each request to the test and always answers the same.
fn server(answer: &'static str, delay: Duration) -> (String, Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = format!("http://{}", listener.local_addr().unwrap());
    let (tell, requests) = channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { return };
            let mut got = Vec::new();
            let mut buffer = [0; 4096];
            loop {
                let text = String::from_utf8_lossy(&got).into_owned();
                if let Some((head, body)) = text.split_once("\r\n\r\n") {
                    let length = head
                        .lines()
                        .find_map(|l| {
                            l.to_lowercase()
                                .strip_prefix("content-length:")?
                                .trim()
                                .parse()
                                .ok()
                        })
                        .unwrap_or(0);
                    if body.len() >= length {
                        break;
                    }
                }
                match s.read(&mut buffer) {
                    Ok(n @ 1..) => got.extend(&buffer[..n]),
                    _ => break,
                }
            }
            let _ = tell.send(String::from_utf8_lossy(&got).into_owned());
            std::thread::sleep(delay);
            let _ = s.write_all(answer.as_bytes());
        }
    });
    (at, requests)
}

const OK: &str = "HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nshown";
const NASTY: &str = "x\"; rm -rf / #' $(reboot) `id` & \\";

fn body(request: &str) -> Json {
    serde_json::from_str(request.split_once("\r\n\r\n").unwrap().1).unwrap()
}

/// An action that does nothing much, wherever the tests run.
fn harmless(more: Json) -> Json {
    static AT: OnceLock<String> = OnceLock::new();
    let at = AT.get_or_init(|| server(OK, Duration::ZERO).0);
    let mut a = json!({"name": "a", "url": at});
    a.as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    a
}

#[test]
fn a_webhook_is_given_the_whole_detection() {
    let (url, requests) = server(OK, Duration::ZERO);
    let rig = Rig::new(vec![
        json!({"name": "hook", "url": url, "secret": "s3cret"}),
    ]);
    rig.say(&format!("{NASTY}@0.9@other"), 4.0);
    let r = rig.result();
    assert!(r.ok, "{r:?}");
    assert_eq!(
        (r.result.as_str(), r.reply.as_str(), r.detection),
        ("200 OK", "shown", Some(1))
    );
    let request = requests.recv_timeout(SOON).unwrap();
    assert!(request.starts_with("POST / HTTP/1.1"));
    assert!(request.to_lowercase().contains("x-exauditu-secret: s3cret"));
    let mut b = body(&request);
    assert!(b["at"].take().is_string());
    assert_eq!(
        b,
        json!({"at": null, "test": false, "id": 1, "revision": 1, "update": "new",
            "settled": true, "plugin": "echo", "kind": "echo",
            "summary": NASTY, "confidence": 0.9, "heard": NASTY, "start": 4.0, "end": 5.0,
            "fields": {"word": NASTY, "number": 7},
            "alternatives": [{"summary": "other", "fields": {"word": "other", "number": 7}}]})
    );
}

#[test]
fn an_api_call_escapes_what_was_said() {
    let (url, requests) = server(OK, Duration::ZERO);
    let rig = Rig::new(vec![json!({
        "name": "call", "type": "api", "method": "PUT",
        "url": format!("{url}/v/{{{{word}}}}?n={{{{number}}}}&r={{{{rare}}}}"),
        "headers": {"X-Word": "{{word}}", "Authorization": "Bearer abc"},
        "body": r#"{"say": "it is {{word}}", "n": {{number}}, "rare": {{rare}}, "sure": {{confidence}}}"#
    })]);
    let said = format!("{NASTY}\r\nX-Evil: 1");
    rig.say(&said, 0.0);
    assert!(rig.result().ok);
    let request = requests.recv_timeout(SOON).unwrap();
    let first = request.lines().next().unwrap();
    assert!(
        first.starts_with("PUT /v/x%22%3B%20rm%20-rf%20%2F%20%23%27%20")
            && first.ends_with("?n=7&r= HTTP/1.1"),
        "{first}"
    );
    assert!(!request
        .lines()
        .any(|l| l.to_lowercase().starts_with("x-evil")));
    assert!(request
        .to_lowercase()
        .contains("content-type: application/json"));
    assert_eq!(
        body(&request),
        json!({"say": format!("it is {said}"), "n": 7, "rare": null, "sure": 0.9})
    );
}

#[test]
fn requests_that_fail_say_why_and_are_not_tried_again() {
    let tried = |answer, delay, limit: f64| {
        let (url, requests) = server(answer, delay);
        let rig = Rig::new(vec![json!({"name": "a", "url": url, "time_limit": limit})]);
        rig.say("one", 0.0);
        let r = rig.result();
        assert!(!r.ok);
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(requests.try_iter().count(), 1);
        r
    };
    let r = tried(
        "HTTP/1.1 422 Unprocessable Entity\r\nContent-Length: 8\r\nConnection: close\r\n\r\nno verse",
        Duration::ZERO,
        10.0,
    );
    assert_eq!(
        (r.result.as_str(), r.reply.as_str()),
        ("422 Unprocessable Entity", "no verse")
    );
    let r = tried(
        "HTTP/1.1 302 Found\r\nLocation: http://elsewhere/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        Duration::ZERO,
        10.0,
    );
    assert!(r.result.contains("moved to http://elsewhere/"));
    let r = tried(OK, Duration::from_secs(5), 0.3);
    assert_eq!(r.result, "no answer within 0.3 seconds");
    assert!(r.ms < 3000);

    let closed = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let rig = Rig::new(vec![
        json!({"name": "a", "url": format!("http://{closed}")}),
    ]);
    rig.say("one", 0.0);
    assert!(rig.result().result.contains("nothing is listening"));
}

#[cfg(unix)]
mod commands {
    use super::*;

    fn script(dir: &tempfile::TempDir, text: &str) -> String {
        let path = dir.path().join("script.sh");
        std::fs::write(&path, text).unwrap();
        path.display().to_string()
    }

    #[test]
    fn what_was_said_is_one_argument_and_never_a_command() {
        let dir = tempfile::tempdir().unwrap();
        let s = script(&dir, "printf '%s\\n' \"$#\" \"$@\"; pwd; cat");
        let rig = Rig::new(vec![json!({
            "name": "c", "type": "command", "program": "/bin/sh", "folder": dir.path(),
            "args": [s, "--word", "{{word}}", "n={{number}}"]
        })]);
        let said = "\"; touch evil; $(touch evil) `touch evil` '";
        rig.say(said, 0.0);
        let r = rig.result();
        assert_eq!((r.ok, r.result.as_str()), (true, "exit 0"), "{r:?}");
        let lines: Vec<&str> = r.reply.lines().collect();
        assert_eq!(lines[..4], ["3", "--word", said, "n=7"]);
        assert!(lines[4].ends_with(dir.path().file_name().unwrap().to_str().unwrap()));
        let given: Json = serde_json::from_str(lines[5]).unwrap();
        assert_eq!(given["fields"]["word"], said);
        assert!(!dir.path().join("evil").exists());
    }

    #[test]
    fn failures_and_the_time_limit() {
        let dir = tempfile::tempdir().unwrap();
        let s = script(&dir, "echo wrong >&2; exit 3");
        let run = |program: &str, args: Vec<&str>| {
            let rig = Rig::new(vec![
                json!({"name": "c", "type": "command", "program": program,
                "args": args, "time_limit": 0.5}),
            ]);
            rig.say("one", 0.0);
            rig.result()
        };
        let r = run("/bin/sh", vec![&s]);
        assert_eq!(
            (r.ok, r.result.as_str(), r.reply.as_str()),
            (false, "exit 3", "wrong")
        );
        assert!(run("/no/such/program", vec![])
            .result
            .contains("could not start"));

        // What it started is stopped too, or it would hold the output open.
        let s = script(&dir, "echo begun; sleep 41.5 & sleep 41.5");
        let started = Instant::now();
        let r = run("/bin/sh", vec![&s]);
        assert!(started.elapsed() < Duration::from_secs(10));
        assert!(!r.ok && r.result.contains("still running after 0.5 seconds"));
        assert_eq!(r.reply, "begun");

        // More output than a pipe holds, and input it never reads.
        let s = script(&dir, "head -c 300000 /dev/zero | tr '\\0' x");
        let r = run("/bin/sh", vec![&s]);
        assert!(
            r.ok && r.reply.len() == 2003,
            "{} {}",
            r.result,
            r.reply.len()
        );
    }
}

#[test]
fn when_an_action_fires() {
    let rig = Rig::new(vec![harmless(json!({"fire": "auto"}))]);
    assert_eq!(rig.does("a@0.01", 0.0).0, Does::Fire);

    // A new one: from 0.85.
    let rig = Rig::new(vec![harmless(json!({}))]);
    assert_eq!(rig.does("a@0.85", 0.0).0, Does::Fire);
    assert_eq!(
        rig.does("b@0.849", 0.0),
        (Does::Nothing, "less sure than 0.85".into())
    );

    let rig = Rig::new(vec![harmless(
        json!({"only": {"word": "Yes", "number": "7"}}),
    )]);
    assert_eq!(rig.does("yes", 0.0).0, Does::Fire);
    assert_eq!(
        rig.does("no", 0.0),
        (Does::Nothing, "only when word is Yes".into())
    );

    let rig = Rig::new(vec![]);
    rig.say("a", 0.0);
    let What::Detection(d) = rig.next() else {
        panic!()
    };
    assert!(d.no_action && d.actions.is_empty());
}

/// Say each, and what the only action does about it.
fn does(rig: &Rig, said: &[&str]) -> Vec<Does> {
    said.iter().map(|s| rig.does(s, 0.0).0).collect()
}

#[test]
fn an_action_fires_once_when_the_detection_is_sure_enough() {
    use Does::*;
    let level = |c: f64| Rig::new(vec![harmless(json!({"confidence": c}))]);
    let grows = ["1:John 3:16@0.6", "1:John 3:16@0.92", "1!John 3:16@1"];
    assert_eq!(does(&level(0.5), &grows), [Fire, Fired, Fired]);
    assert_eq!(does(&level(0.85), &grows), [Nothing, Fire, Fired]);
    assert_eq!(does(&level(0.95), &grows), [Nothing, Nothing, Fire]);
    let auto = Rig::new(vec![harmless(json!({"fire": "auto"}))]);
    assert_eq!(does(&auto, &["1:a@0.01", "1!a@1"]), [Fire, Fired]);
    // The number is free again, and this is another detection.
    auto.say("1!b", 9.0);
    let What::Detection(d) = auto.next_detection() else {
        panic!()
    };
    assert_eq!((d.id, d.revision, d.update), (2, 1, Update::New));
}

#[test]
fn a_change_after_it_fired_is_sent_as_a_correction() {
    use Does::*;
    let (url, requests) = server(OK, Duration::ZERO);
    let rig = Rig::new(vec![json!({"name": "a", "url": url, "confidence": 0.5})]);
    let said = [
        "1:John 3@0.6",
        "1:John 3@0.7",
        "1:John 3:16@0.4",
        "1!John 3:16@1",
    ];
    // It waits until the new reading is sure enough too. Quiet time does not stop it.
    assert_eq!(does(&rig, &said), [Fire, Fired, Fired, Correct]);
    assert!(rig.hub.wait_idle(SOON));
    let sent: Vec<Json> = requests.try_iter().map(|r| body(&r)).collect();
    let told = |b: &Json| {
        json!([
            b["id"],
            b["summary"],
            b["update"],
            b["revision"],
            b["settled"]
        ])
    };
    assert_eq!(
        sent.iter().map(told).collect::<Vec<_>>(),
        [
            json!([1, "John 3", "new", 1, false]),
            json!([1, "John 3:16", "correction", 4, true])
        ]
    );

    // What was sent is wrong, so the settled reading goes even if it is less sure.
    let sure = Rig::new(vec![harmless(json!({"confidence": 0.85}))]);
    assert_eq!(
        does(&sure, &["1:a@0.9", "1:b@0.8", "1!b@0.7"]),
        [Fire, Fired, Correct]
    );
    let off = Rig::new(vec![harmless(json!({"corrections": false}))]);
    assert_eq!(does(&off, &["1:a@0.9", "1!b@1"]), [Fire, Fired]);
    let only = Rig::new(vec![harmless(json!({"only": {"word": "a"}}))]);
    assert_eq!(does(&only, &["1:a@0.9", "1!b@1"]), [Fire, Fired]);
    // A detail that every detection has can be asked for too.
    let settled = Rig::new(vec![harmless(
        json!({"fire": "auto", "only": {"settled": true}}),
    )]);
    assert_eq!(does(&settled, &["1:a@0.9", "1!a@1"]), [Nothing, Fire]);
}

#[test]
fn what_was_nothing_after_all_fires_nothing() {
    let rig = Rig::new(vec![
        harmless(json!({"fire": "ask"})),
        harmless(json!({"name": "b", "fire": "auto"})),
    ]);
    rig.say("1:a@0.4", 0.0);
    let w = rig.wait();
    rig.say("1!a@0", 0.0);
    let e = rig.ended();
    assert_eq!((e.id, e.how), (w.id, Ended::Withdrawn));
    assert_eq!(rig.hub.waiting(), []);
    assert!(rig.hub.wait_idle(SOON));
    let events: Vec<What> = rig.events.try_iter().map(|e| e.what).collect();
    assert!(!events.iter().any(|e| matches!(e, What::Waiting(_))));
    // One that nobody had heard of is not told at all.
    rig.say("5!a@0", 0.0);
    assert!(rig.events.try_iter().next().is_none());
}

#[test]
fn a_waiting_card_follows_the_detection() {
    let rig = Rig::new(vec![harmless(json!({"fire": "ask"}))]);
    rig.say("1:John 3@0.4", 0.0);
    let first = rig.wait();
    rig.say("1:John 3:16@0.9", 0.0);
    let second = rig.wait();
    assert_eq!((second.id, &*second.summary), (first.id, "John 3:16"));
    assert_eq!((first.revision, second.revision), (1, 2));
    assert_eq!(rig.hub.waiting(), std::slice::from_ref(&second));
    // Clicked as it changed: what was on the screen is fired, and then corrected.
    rig.hub.fire(first.id, Some(1), None).unwrap();
    let (one, two) = (rig.result(), rig.result());
    assert_eq!((&*one.summary, one.update), ("John 3", Update::New));
    assert_eq!(
        (&*two.summary, two.update),
        ("John 3:16", Update::Correction)
    );
    // And it goes on being corrected, without waiting again.
    assert_eq!(rig.does("1!John 3:16-18@1", 0.0).0, Does::Correct);
    assert_eq!(rig.result().summary, "John 3:16-18");

    // What a person chose stands, and what they let go stays away.
    rig.say("2:x@0.5@y", 20.0);
    rig.hub.fire(rig.wait().id, None, Some(0)).unwrap();
    assert_eq!(rig.does("2!z@1", 20.0).0, Does::Fired);
    rig.say("3:p@0.5", 40.0);
    rig.hub.dismiss(rig.wait().id).unwrap();
    assert_eq!(rig.does("3!q@1", 40.0).0, Does::Nothing);
}

#[test]
fn a_plugin_that_is_turned_off_leaves_nothing_open() {
    let rig = Rig::new(vec![]);
    rig.say("1:a@0.4", 0.0);
    rig.next();
    rig.hub.set_enabled("echo", false).unwrap();
    let What::Detection(d) = rig.next_detection() else {
        panic!()
    };
    assert_eq!((d.id, d.update, d.settled), (1, Update::Withdrawn, true));
}

#[test]
fn quiet_time() {
    let rig = Rig::new(vec![harmless(json!({"quiet": 5}))]);
    assert_eq!(rig.does("a", 0.0).0, Does::Fire);
    assert_eq!(
        rig.does("a", 3.0),
        (Does::Nothing, "just fired for the same".into())
    );
    assert_eq!(rig.does("b", 3.0).0, Does::Fire);
    assert_eq!(rig.does("a", 6.5).0, Does::Fire);
    rig.hub.start_session().unwrap();
    assert_eq!(rig.does("a", 6.5).0, Does::Fire);
}

#[test]
fn waiting_for_a_click() {
    let rig = Rig::new(vec![
        harmless(json!({"fire": "ask"})),
        harmless(json!({"name": "b", "fire": "ask"})),
    ]);
    rig.say("first@0.7@second", 0.0);
    let w = rig.wait();
    assert_eq!(
        (w.alternatives.as_slice(), w.actions.len()),
        (&["second".to_string()][..], 2)
    );
    assert_eq!(rig.hub.waiting(), std::slice::from_ref(&w));
    // Said again, it does not wait twice.
    assert_eq!(
        rig.does("first@0.7", 20.0),
        (Does::Nothing, "already waiting for a click".into())
    );
    assert!(rig.hub.fire(w.id, None, Some(1)).is_err());
    rig.hub.fire(w.id, None, Some(0)).unwrap();
    let e = rig.ended();
    assert_eq!((e.id, e.how, e.alternative), (w.id, Ended::Fired, Some(0)));
    let (one, two) = (rig.result(), rig.result());
    assert_eq!(
        (one.summary.as_str(), two.summary.as_str()),
        ("second", "second")
    );
    assert_ne!(one.action, two.action);
    assert!(rig
        .hub
        .fire(w.id, None, None)
        .unwrap_err()
        .contains("no longer waiting"));

    rig.say("third", 40.0);
    let w = rig.wait();
    rig.hub.dismiss(w.id).unwrap();
    assert_eq!(rig.ended().how, Ended::Dismissed);
    assert_eq!(rig.hub.waiting(), []);
    assert!(rig.hub.wait_idle(SOON));
    assert!(rig
        .events
        .try_iter()
        .all(|e| !matches!(e.what, What::Action(_))));
}

#[test]
fn the_alternative_picked_is_what_is_sent() {
    let (url, requests) = server(OK, Duration::ZERO);
    let rig = Rig::new(vec![json!({"name": "a", "url": url, "fire": "ask"})]);
    rig.say("first@0.7@second", 0.0);
    rig.hub.fire(rig.wait().id, None, Some(0)).unwrap();
    let b = body(&requests.recv_timeout(SOON).unwrap());
    assert_eq!(
        (&b["summary"], &b["fields"]["word"]),
        (&json!("second"), &json!("second"))
    );
    assert_eq!(b["alternatives"][0]["summary"], "first");
}

#[test]
fn what_waits_lapses() {
    let rig = Rig::lapsing(
        vec![harmless(json!({"fire": "ask"}))],
        Duration::from_millis(150),
    );
    rig.say("one", 0.0);
    rig.say("two", 9.0);
    let w = rig.wait();
    let (a, b) = (rig.ended(), rig.ended());
    assert_eq!((a.id, a.how, b.how), (w.id, Ended::Lapsed, Ended::Lapsed));
    assert!(rig.hub.fire(w.id, None, None).is_err());
    assert_eq!(rig.hub.waiting(), []);
}

#[test]
fn a_slow_action_holds_nothing_up_and_keeps_its_order() {
    let (url, requests) = server(OK, Duration::from_millis(200));
    let rig = Rig::new(vec![json!({"name": "a", "url": url})]);
    let started = Instant::now();
    for (i, word) in ["one", "two", "three"].iter().enumerate() {
        rig.say(word, i as f64);
    }
    assert!(
        started.elapsed() < Duration::from_millis(190),
        "{:?}",
        started.elapsed()
    );
    assert!(!rig.hub.wait_idle(Duration::from_millis(10)));
    assert!(rig.hub.wait_idle(SOON));
    let sent: Vec<Json> = requests
        .try_iter()
        .map(|r| body(&r)["summary"].clone())
        .collect();
    assert_eq!(sent, ["one", "two", "three"]);
}

#[test]
fn an_action_far_behind_is_not_piled_upon() {
    let (url, _requests) = server(OK, Duration::from_secs(60));
    let rig = Rig::new(vec![json!({"name": "a", "url": url})]);
    for i in 0..30 {
        rig.say(&format!("w{i}"), i as f64);
    }
    assert!(rig.result().result.contains("still busy"));
}

#[test]
fn the_callback_may_use_the_hub() {
    let slot: Arc<OnceLock<Hub>> = Arc::default();
    let (tell, done) = channel();
    let (tell, inner) = (Mutex::new(tell), slot.clone());
    let settings = json!({"plugins": {"echo": {"actions": [harmless(json!({"fire": "ask"}))]}}});
    let hub = Hub::with_plugins(
        vec![Box::new(Echo)],
        serde_json::from_value(settings).unwrap(),
        LAPSE,
        move |e| match &e.what {
            What::Waiting(w) => inner.get().unwrap().fire(w.id, None, None).unwrap(),
            What::Action(r) => tell.lock().unwrap().send(r.ok).unwrap(),
            _ => {}
        },
    );
    let hub = slot.get_or_init(|| hub);
    hub.on_text(&Piece {
        text: "a".into(),
        start: 0.0,
        end: 1.0,
    });
    assert!(done.recv_timeout(SOON).unwrap());
}

#[test]
fn a_plugin_that_fails_does_not_stop_the_listening() {
    let rig = Rig::new(vec![]);
    rig.say("panic", 0.0);
    assert!(matches!(rig.next(), What::Problem(p) if p.plugin == "echo"));
    rig.say("a", 1.0);
    assert!(matches!(rig.next(), What::Detection(_)));
}

#[test]
fn testing_an_action() {
    let (url, requests) = server(OK, Duration::ZERO);
    let rig = Rig::new(vec![
        json!({"name": "a", "url": url, "fire": "ask", "only": {"word": "offering"}}),
    ]);
    let r = rig.hub.test_action("echo", "a").unwrap();
    assert!(r.ok && r.test && r.detection.is_none());
    assert_eq!(rig.result(), r);
    let b = body(&requests.recv_timeout(SOON).unwrap());
    assert_eq!(
        (&b["test"], &b["fields"]["word"]),
        (&json!(true), &json!("offering"))
    );
    assert!(rig.hub.test_action("echo", "none").is_err());
    let (ok, text) = cli::action_test(&rig.hub, "echo", "a", false).unwrap();
    assert!(
        ok && text.starts_with("Fired \"a\" with example: 200 OK"),
        "{text}"
    );
    let (_, text) = cli::action_test(&rig.hub, "echo", "a", true).unwrap();
    assert_eq!(
        serde_json::from_str::<Json>(&text).unwrap()["reply"],
        "shown"
    );
}

#[test]
fn mistakes_in_an_action_are_explained() {
    let rig = Rig::new(vec![]);
    for (action, says) in [
        (json!({"url": "http://x"}), "a name"),
        (json!({"name": "a"}), "http://"),
        (json!({"name": "a", "url": "ftp://x"}), "http://"),
        (
            json!({"name": "a", "url": "http://{{word}}/x"}),
            "must be fixed",
        ),
        (
            json!({"name": "a", "url": "http://x/{{wrod}}"}),
            "word, number, rare, plugin",
        ),
        (json!({"name": "a", "url": "http://x/a b"}), "%20"),
        (
            json!({"name": "a", "url": "http://x", "confidence": 2}),
            "from 0 to 1",
        ),
        (
            json!({"name": "a", "url": "http://x", "only": {"wrod": 1}}),
            "no detail called",
        ),
        (
            json!({"name": "a", "url": "http://x", "secret": "a\nb"}),
            "one line",
        ),
        (
            json!({"name": "a", "type": "api", "url": "http://x", "body": "{\"a\": {{word}}"}),
            "not right JSON",
        ),
        (
            json!({"name": "a", "type": "api", "url": "http://x", "method": "GET", "body": "x"}),
            "no body",
        ),
        (
            json!({"name": "a", "type": "api", "url": "http://x", "method": "FETCH"}),
            "one of GET",
        ),
        (json!({"name": "a", "type": "command"}), "program"),
        (
            json!({"name": "a", "type": "command", "program": "bin/x"}),
            "whole path",
        ),
        (
            json!({"name": "a", "type": "command", "program": "{{word}}"}),
            "must be fixed",
        ),
        (
            json!({"name": "a", "type": "command", "program": "sh", "args": ["-c", "echo {{word}}"]}),
            "as commands",
        ),
        (
            json!({"name": "a", "type": "command", "program": "bash", "args": ["-lc", "x", "{{word}}"]}),
            "as commands",
        ),
        (
            json!({"name": "a", "type": "command", "program": "CMD.exe", "args": ["/k", "{{word}}"]}),
            "as commands",
        ),
        (
            json!({"name": "a", "type": "command", "program": "x.bat", "args": ["{{word}}"]}),
            "as commands",
        ),
        (
            json!({"name": "a", "type": "command", "program": "powershell.exe", "args": ["{{word}}"]}),
            "as commands",
        ),
    ] {
        let a: Action = serde_json::from_value(action.clone()).unwrap();
        let e = rig.hub.check_action("echo", &a).unwrap_err();
        assert!(e.contains(says), "{action}: {e}");
        assert!(rig.hub.save_action("echo", None, &a).is_err());
    }
    for good in [
        json!({"name": "a", "type": "command", "program": "x.bat", "args": ["fixed"]}),
        json!({"name": "a", "type": "command", "program": "powershell", "args": ["-File", "x.ps1", "{{word}}"]}),
        json!({"name": "a", "type": "api", "url": "http://x/{{word}}", "method": "GET"}),
    ] {
        rig.hub
            .check_action("echo", &serde_json::from_value(good).unwrap())
            .unwrap();
    }
}
