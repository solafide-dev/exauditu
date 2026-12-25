//! Running an action, once, within its time limit.

use crate::check::body_place;
use crate::event::Sent;
use crate::template::{fill, Place};
use crate::{Action, ActionKind};
use exauditu_plugin::Value;
use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use ureq::http::{self, HeaderValue};

/// The most characters of a reply that are kept.
const MOST_REPLY: usize = 2000;

pub(crate) struct Outcome {
    pub ok: bool,
    pub result: String,
    pub reply: String,
}

fn failed(result: impl Into<String>) -> Outcome {
    Outcome {
        ok: false,
        result: result.into(),
        reply: String::new(),
    }
}

pub(crate) fn run(a: &Action, sent: &Sent) -> Outcome {
    match a.kind {
        ActionKind::Command => command(a, sent),
        _ => request(a, sent).unwrap_or_else(|e| failed(explain(&e, a.time_limit))),
    }
}

/// A detail by name: the plugin's own, or one that every detection has.
pub(crate) fn detail(sent: &Sent, name: &str) -> Option<Value> {
    sent.fields.get(name).cloned().or_else(|| match name {
        "plugin" => Some(sent.plugin.clone().into()),
        "summary" => Some(sent.summary.clone().into()),
        "heard" => Some(sent.heard.clone().into()),
        "confidence" => Some(sent.confidence.into()),
        "settled" => Some(sent.settled.into()),
        "revision" => Some(sent.revision.into()),
        "update" => Some(sent.update.name().into()),
        _ => None,
    })
}

fn request(a: &Action, sent: &Sent) -> Result<Outcome, ureq::Error> {
    let get = |name: &str| detail(sent, name);
    let url = fill(&a.url, Place::Address, get);
    let mut request = http::Request::builder().uri(url);
    let body = if a.kind == ActionKind::Webhook {
        request = request
            .method("POST")
            .header("Content-Type", "application/json");
        if !a.secret.is_empty() {
            let secret = HeaderValue::from_bytes(a.secret.as_bytes()).map_err(http::Error::from)?;
            request = request.header(&a.secret_header, secret);
        }
        serde_json::to_string(sent).unwrap_or_default()
    } else {
        request = request.method(a.method.as_str());
        for (name, value) in &a.headers {
            let value = fill(value, Place::Line, get);
            let value = HeaderValue::from_bytes(value.as_bytes()).map_err(http::Error::from)?;
            request = request.header(name, value);
        }
        let (place, kind) = body_place(a);
        if let (Some(kind), false) = (kind, a.body.is_empty()) {
            request = request.header("Content-Type", kind);
        }
        fill(&a.body, place, get)
    };
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs_f64(a.time_limit)))
        .http_status_as_error(false)
        // Followed, a POST becomes a GET and a secret goes to another address.
        .max_redirects(0)
        // A DELETE may have a body.
        .allow_non_standard_methods(true)
        .user_agent("ExAuditu")
        .build()
        .into();
    let mut response = if body.is_empty() && matches!(a.method.as_str(), "GET" | "HEAD" | "DELETE")
    {
        agent.run(request.body(())?)?
    } else {
        agent.run(request.body(body)?)?
    };
    let status = response.status();
    let mut result = status.to_string();
    if status.is_redirection() {
        result = match response
            .headers()
            .get("location")
            .and_then(|l| l.to_str().ok())
        {
            Some(to) => format!("{result}: the address has moved to {to}"),
            None => format!("{result}: the address has moved"),
        };
    }
    let mut reply = Vec::new();
    // What it said is worth having even if it stops half way.
    let _ = response
        .body_mut()
        .as_reader()
        .take(4 * MOST_REPLY as u64)
        .read_to_end(&mut reply);
    Ok(Outcome {
        ok: status.is_success(),
        result,
        reply: cut(&reply),
    })
}

fn explain(e: &ureq::Error, limit: f64) -> String {
    match e {
        ureq::Error::Timeout(_) => format!("no answer within {limit} seconds"),
        ureq::Error::HostNotFound => "there is no computer with that name on the network".into(),
        ureq::Error::Io(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => {
            "refused: the computer is there, but nothing is listening at that address".into()
        }
        e => e.to_string(),
    }
}

/// Text from bytes, not too much of it.
fn cut(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let text = text.trim();
    match text.char_indices().nth(MOST_REPLY) {
        Some((i, _)) => format!("{}...", &text[..i]),
        None => text.into(),
    }
}

fn command(a: &Action, sent: &Sent) -> Outcome {
    let mut c = Command::new(&a.program);
    c.args(
        a.args
            .iter()
            .map(|x| fill(x, Place::Plain, |name| detail(sent, name))),
    )
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
    let own = std::path::Path::new(&a.program).parent();
    if !a.folder.is_empty() {
        c.current_dir(&a.folder);
    } else if let Some(own) = own.filter(|p| p.is_absolute()) {
        c.current_dir(own);
    }
    #[cfg(unix)]
    {
        // A group of its own, so that what it starts can be stopped with it.
        use std::os::unix::process::CommandExt;
        c.process_group(0);
    }
    #[cfg(windows)]
    {
        // No black window over the slides.
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    let started = Instant::now();
    let limit = Duration::from_secs_f64(a.time_limit);
    let mut child = match c.spawn() {
        Ok(child) => child,
        Err(e) if !a.folder.is_empty() && !std::path::Path::new(&a.folder).is_dir() => {
            return failed(format!(
                "could not start: there is no folder {}: {e}",
                a.folder
            ))
        }
        Err(e) => return failed(format!("could not start {}: {e}", a.program)),
    };

    // It may not read what it is given, and may write more than a pipe holds: neither may
    // keep us waiting.
    let mut stdin = child.stdin.take();
    let json = serde_json::to_string(sent).unwrap_or_default();
    let _ = std::thread::Builder::new().spawn(move || {
        if let Some(stdin) = &mut stdin {
            let _ = stdin.write_all(json.as_bytes());
        }
    });
    let (tell, told) = mpsc::channel();
    let out = child
        .stdout
        .take()
        .map(|s| Box::new(s) as Box<dyn Read + Send>);
    let err = child
        .stderr
        .take()
        .map(|s| Box::new(s) as Box<dyn Read + Send>);
    for (i, stream) in [out, err].into_iter().enumerate() {
        let (Some(mut stream), tell) = (stream, tell.clone()) else {
            continue;
        };
        let _ = std::thread::Builder::new().spawn(move || {
            let mut buffer = [0; 4096];
            while let Ok(n @ 1..) = stream.read(&mut buffer) {
                if tell.send((i, buffer[..n].to_vec())).is_err() {
                    break;
                }
            }
        });
    }
    drop(tell);

    let mut output = [Vec::new(), Vec::new()];
    let mut keep = |(i, bytes): (usize, Vec<u8>)| {
        let room = (4 * MOST_REPLY).saturating_sub(output[i].len());
        output[i].extend(bytes.into_iter().take(room));
    };
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if started.elapsed() < limit => {}
            _ => break None,
        }
        match told.recv_timeout(Duration::from_millis(10)) {
            Ok(bytes) => keep(bytes),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                std::thread::sleep(Duration::from_millis(10))
            }
        }
    };
    if status.is_none() {
        stop(&mut child);
    }
    // What it wrote last. Something it left running may hold the pipe open; do not wait for that.
    let until = Instant::now() + Duration::from_millis(500);
    while let Ok(bytes) = told.recv_timeout(until.saturating_duration_since(Instant::now())) {
        keep(bytes);
    }

    let [out, err] = output.map(|o| cut(&o));
    let reply = match (out.is_empty(), err.is_empty()) {
        (false, false) => format!("{out}\n{err}"),
        (true, _) => err,
        _ => out,
    };
    let (ok, result) = match status {
        None => (
            false,
            format!(
                "stopped: it was still running after {} seconds",
                a.time_limit
            ),
        ),
        Some(s) => match s.code() {
            Some(code) => (s.success(), format!("exit {code}")),
            None => (false, format!("it ended badly: {s}")),
        },
    };
    Outcome { ok, result, reply }
}

fn stop(child: &mut Child) {
    #[cfg(unix)]
    if let Ok(group) = i32::try_from(child.id()) {
        // SAFETY: a plain system call. The child is not yet waited for, so the number is
        // still its own.
        unsafe { libc::kill(-group, libc::SIGKILL) };
    }
    let _ = child.kill();
    let _ = child.wait();
}
