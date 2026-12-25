//! Streams, and files of the less common kinds, read through the ffmpeg program.

use super::{read_pcm, Channel, Clock, PcmFormat, PcmSample, Queue};
use crate::engine::SAMPLE_RATE;
use crate::live::{Notice, NoticeCode};
use anyhow::{anyhow, bail, Context, Result};
use std::ffi::{OsStr, OsString};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The copy that comes with ExAuditu, beside the running program.
const OURS: &str = "exauditu-ffmpeg";

/// How long a stream may take to start, and how long it may then send nothing.
const STARTING: Duration = Duration::from_secs(30);
const SILENT: Duration = Duration::from_secs(15);
/// How often a stream that has dropped is tried again.
const RETRY: Duration = Duration::from_secs(2);

/// The ffmpeg to use: the one beside this program, or else the computer's own.
fn find() -> Result<PathBuf> {
    let beside = std::env::current_exe().ok();
    let beside = beside.as_deref().and_then(Path::parent);
    let path = std::env::var_os("PATH").unwrap_or_default();
    find_in(beside, &path).ok_or_else(|| {
        anyhow!(
            "ffmpeg is needed for this and was not found. Install ffmpeg, or put a copy \
             called {OURS}{} beside ExAuditu",
            std::env::consts::EXE_SUFFIX
        )
    })
}

fn find_in(beside: Option<&Path>, path: &OsStr) -> Option<PathBuf> {
    let named = |name: &str| format!("{name}{}", std::env::consts::EXE_SUFFIX);
    beside
        .map(|dir| dir.join(named(OURS)))
        .into_iter()
        .chain(std::env::split_paths(path).map(|dir| dir.join(named("ffmpeg"))))
        .find(|p| p.is_file())
}

/// What ffmpeg has said about itself.
#[derive(Default)]
struct Said {
    /// The input has a length, so it is a recording and not live.
    recording: bool,
    error: Option<String>,
}

impl Said {
    fn line(&mut self, line: &str) {
        if let Some((_, length)) = line.split_once("Duration: ") {
            self.recording |= length.starts_with(|c: char| c.is_ascii_digit());
        }
        for mark in ["[error] ", "[fatal] "] {
            if let Some((_, what)) = line.split_once(mark) {
                self.error = Some(what.trim().to_string());
            }
        }
    }
}

enum Next {
    Sound(Vec<f32>),
    /// Nothing for a moment.
    Nothing,
    End(Result<()>),
}

/// One run of ffmpeg.
struct Run {
    child: Child,
    sound: mpsc::Receiver<Result<Vec<f32>>>,
    said: Arc<Mutex<Said>>,
}

impl Drop for Run {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Run {
    fn start(input: &[OsString], channel: Channel) -> Result<Self> {
        let program = find()?;
        let mut command = Command::new(&program);
        command
            .args(["-nostdin", "-hide_banner", "-nostats"])
            .args(["-loglevel", "level+info"])
            .args(input)
            .args(["-map", "0:a:0", "-ar", &SAMPLE_RATE.to_string()])
            .args(["-c:a", "pcm_s16le", "-bitexact", "-f", "wav", "pipe:1"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            // No black window over whatever is on the screen.
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command
            .spawn()
            .with_context(|| format!("could not start {}", program.display()))?;
        let mut out = child.stdout.take().expect("asked for");
        let err = child.stderr.take().expect("asked for");

        let said = Arc::new(Mutex::new(Said::default()));
        let hears = said.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(err).split(b'\n').map_while(|l| l.ok()) {
                let line = String::from_utf8_lossy(&line);
                hears.lock().unwrap_or_else(|e| e.into_inner()).line(&line);
            }
        });
        let (give, sound) = mpsc::sync_channel(8);
        std::thread::spawn(move || {
            let result = header(&mut out).and_then(|format| {
                read_pcm(out, format, channel, &mut |x| give.send(Ok(x)).is_ok())
            });
            if let Err(e) = result {
                let _ = give.send(Err(e));
            }
        });
        Ok(Run { child, sound, said })
    }

    fn next(&mut self) -> Next {
        match self.sound.recv_timeout(Duration::from_millis(100)) {
            Ok(Ok(x)) => Next::Sound(x),
            Err(RecvTimeoutError::Timeout) => Next::Nothing,
            // It has closed its output. How it ended says why.
            ended => {
                let ok = self.child.wait().is_ok_and(|s| s.success());
                // Its last words may still be on their way.
                std::thread::sleep(Duration::from_millis(50));
                let said = self.said().error.take();
                Next::End(match (ok, said, ended) {
                    (true, _, Ok(Err(e))) => Err(e),
                    (true, ..) => Ok(()),
                    (false, Some(why), _) => Err(anyhow!(why)),
                    (false, None, _) => Err(anyhow!("ffmpeg failed")),
                })
            }
        }
    }

    fn said(&self) -> std::sync::MutexGuard<'_, Said> {
        self.said.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Wait for the first sound.
    fn first(&mut self, stop: &AtomicBool) -> Result<Vec<f32>> {
        let begun = Instant::now();
        loop {
            match self.next() {
                Next::Sound(x) if x.is_empty() => (),
                Next::Sound(x) => return Ok(x),
                Next::Nothing if stop.load(Ordering::Relaxed) => bail!("stopped"),
                Next::Nothing if begun.elapsed() > STARTING => bail!("nothing came from it"),
                Next::Nothing => (),
                Next::End(Err(e)) => return Err(e),
                Next::End(Ok(())) => bail!("there is no sound in it"),
            }
        }
    }
}

/// Read the start of a WAV file, as far as the samples.
fn header(from: &mut impl Read) -> Result<PcmFormat> {
    let mut start = [0; 12];
    from.read_exact(&mut start)
        .map_err(|_| anyhow!("there is no sound in it"))?;
    let (mut rate, mut channels) = (0, 0);
    loop {
        let mut head = [0; 8];
        from.read_exact(&mut head)?;
        let size = u32::from_le_bytes([head[4], head[5], head[6], head[7]]);
        if &head[..4] == b"data" {
            break;
        }
        if size > 1 << 20 {
            bail!("ffmpeg gave something that is not sound");
        }
        let mut body = vec![0; (size + size % 2) as usize];
        from.read_exact(&mut body)?;
        if &head[..4] == b"fmt " && body.len() >= 16 {
            channels = u16::from_le_bytes([body[2], body[3]]);
            rate = u32::from_le_bytes([body[4], body[5], body[6], body[7]]);
        }
    }
    if &start[..4] != b"RIFF" || rate == 0 || channels == 0 {
        bail!("ffmpeg gave something that is not sound");
    }
    Ok(PcmFormat {
        rate,
        channels,
        sample: PcmSample::S16,
    })
}

/// A file, once its first sound has been read.
pub(super) struct File {
    run: Run,
    first: Option<Vec<f32>>,
}

impl File {
    pub(super) fn open(path: &Path, channel: Channel, stop: &AtomicBool) -> Result<Self> {
        // Said to be a file, so that no name can be taken for an address.
        let mut name = OsString::from("file:");
        name.push(path);
        let mut run = Run::start(&["-i".into(), name], channel)?;
        let first = Some(run.first(stop)?);
        Ok(File { run, first })
    }

    /// The next piece, at 16 kHz.
    pub(super) fn next(&mut self, stop: &AtomicBool) -> Result<Option<Vec<f32>>> {
        if self.first.is_some() {
            return Ok(self.first.take());
        }
        loop {
            match self.run.next() {
                Next::Sound(x) => return Ok(Some(x)),
                Next::Nothing if stop.load(Ordering::Relaxed) => return Ok(None),
                Next::Nothing => (),
                Next::End(result) => return result.map(|()| None),
            }
        }
    }
}

/// An address without what may be secret in it: a name and password, or a key after "?".
fn shown(address: &str) -> String {
    let short = address.split(['?', '#']).next().unwrap_or_default();
    match short.split_once("://") {
        Some((kind, rest)) => {
            let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
            let host = host.rsplit('@').next().unwrap_or_default();
            format!("{kind}://{host}{path}")
        }
        None => short.to_string(),
    }
}

fn open_stream(address: &str, channel: Channel, stop: &AtomicBool) -> Result<(Run, Vec<f32>)> {
    let mut input = Vec::new();
    if address.to_lowercase().starts_with("rtsp") {
        // Over UDP, words go missing when the network is busy.
        input.extend(["-rtsp_transport".into(), "tcp".into()]);
    }
    input.extend(["-i".into(), OsString::from(address)]);
    let mut run = Run::start(&input, channel)?;
    let first = run.first(stop);
    // ffmpeg repeats the address in what it says.
    first
        .map(|x| (run, x))
        .map_err(|e| anyhow!(format!("{e:#}").replace(address, &shown(address))))
}

pub(super) fn stream(
    address: String,
    channel: Channel,
    stop: Arc<AtomicBool>,
) -> Result<(Arc<Queue>, String)> {
    let address = address.trim().to_string();
    let name = shown(&address);
    if !address.contains("://") {
        bail!("\"{name}\" is not the address of a stream: it should start with http://, rtmp:// or the like");
    }
    let (run, first) = open_stream(&address, channel, &stop)
        .with_context(|| format!("could not listen to {name}"))?;
    let queue = Arc::new(Queue::new(true));
    let to = queue.clone();
    let called = name.clone();
    std::thread::spawn(move || {
        keep_open(&address, &called, channel, (run, first), &to, &stop);
        to.end(None);
    });
    Ok((queue, name))
}

/// Pass the stream on, and open it again whenever it drops.
fn keep_open(
    address: &str,
    name: &str,
    channel: Channel,
    opened: (Run, Vec<f32>),
    to: &Queue,
    stop: &AtomicBool,
) {
    let (mut run, mut first) = opened;
    loop {
        // A recording comes as fast as the network goes, so it is held to the pace of speech.
        let recording = run.said().recording;
        let mut clock = Clock::new(recording);
        super::pass_on(to, &mut clock, first, stop);
        let mut heard = Instant::now();
        let why = loop {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            match run.next() {
                Next::Sound(x) => {
                    super::pass_on(to, &mut clock, x, stop);
                    heard = Instant::now();
                }
                Next::Nothing if heard.elapsed() > SILENT => break "nothing comes from it".into(),
                Next::Nothing => (),
                Next::End(Ok(())) if recording => return,
                Next::End(Ok(())) => break "it closed".to_string(),
                Next::End(Err(e)) => break format!("{e:#}").replace(address, name),
            }
        };
        drop(run);
        to.notice(Notice::new(
            NoticeCode::StreamLost,
            format!("The stream has stopped ({name}: {why}). Trying it again"),
        ));
        // So that the words before and after are not run together.
        to.push(vec![0.0; 2 * SAMPLE_RATE]);
        (run, first) = loop {
            std::thread::sleep(RETRY);
            if stop.load(Ordering::Relaxed) {
                return;
            }
            if let Ok(opened) = open_stream(address, channel, stop) {
                break opened;
            }
        };
        to.notice(Notice::new(
            NoticeCode::StreamBack,
            format!("The stream is back: {name}"),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::super::{start, Heard, Source};
    use super::*;
    use std::io::Write;
    use std::net::TcpListener;

    #[test]
    fn the_copy_beside_the_program_comes_first() {
        let dir = std::env::temp_dir().join(format!("exauditu-ffmpeg-{}", std::process::id()));
        let (beside, path) = (dir.join("beside"), dir.join("path"));
        for d in [&beside, &path] {
            std::fs::create_dir_all(d).unwrap();
        }
        let name = |n: &str| format!("{n}{}", std::env::consts::EXE_SUFFIX);
        let list = std::env::join_paths([dir.join("none"), path.clone()]).unwrap();
        assert_eq!(find_in(Some(&beside), &list), None);
        let theirs = path.join(name("ffmpeg"));
        std::fs::write(&theirs, "").unwrap();
        assert_eq!(find_in(Some(&beside), &list), Some(theirs));
        let ours = beside.join(name(OURS));
        std::fs::write(&ours, "").unwrap();
        assert_eq!(find_in(Some(&beside), &list), Some(ours));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn secrets_in_an_address_are_not_shown() {
        for (address, want) in [
            (
                "https://a.example/live.m3u8?key=1",
                "https://a.example/live.m3u8",
            ),
            ("rtsp://me:pw@10.0.0.5:554/one", "rtsp://10.0.0.5:554/one"),
            ("srt://10.0.0.5:9000?passphrase=x", "srt://10.0.0.5:9000"),
            ("http://me:p@w@a.example", "http://a.example"),
        ] {
            assert_eq!(shown(address), want);
        }
    }

    #[test]
    fn what_ffmpeg_says() {
        let mut said = Said::default();
        said.line("[info]   Duration: N/A, start: 0.0, bitrate: 128 kb/s");
        assert!(!said.recording);
        said.line("[info]   Duration: 00:10:00.00, start: 0.0");
        assert!(said.recording);
        said.line("[in#0 @ 0x1] [error] Error opening input: Connection refused");
        assert_eq!(
            said.error.as_deref(),
            Some("Error opening input: Connection refused")
        );
    }

    fn wav(channels: u16, extra: bool, samples: &[i16]) -> Vec<u8> {
        let mut w = b"RIFF\xff\xff\xff\xffWAVE".to_vec();
        if extra {
            w.extend(b"LIST\x03\0\0\0abc\0");
        }
        w.extend(b"fmt \x10\0\0\0\x01\0");
        w.extend(channels.to_le_bytes());
        w.extend(16000u32.to_le_bytes());
        w.extend((32000 * channels as u32).to_le_bytes());
        w.extend((2 * channels).to_le_bytes());
        w.extend(16u16.to_le_bytes());
        w.extend(b"data\xff\xff\xff\xff");
        w.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
        w
    }

    #[test]
    fn the_start_of_a_wav() {
        for extra in [false, true] {
            let bytes = wav(2, extra, &[7]);
            let mut from = &bytes[..];
            let format = header(&mut from).unwrap();
            assert_eq!((format.rate, format.channels), (16000, 2));
            assert_eq!(from, 7i16.to_le_bytes());
        }
        assert!(header(&mut &b""[..]).is_err());
        assert!(header(&mut &[b'x'; 40][..]).is_err());
    }

    #[test]
    fn not_an_address() {
        let stop = Arc::new(AtomicBool::new(false));
        let error = start(Source::Stream("sermon".into()), Channel::Mix, stop);
        assert!(error.err().unwrap().to_string().contains("not the address"));
    }

    /// A stream that sends two seconds and drops, twice, then refuses.
    #[test]
    #[ignore = "needs ffmpeg"]
    fn a_stream_that_drops_is_opened_again() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/live?key=secret", server.local_addr().unwrap());
        std::thread::spawn(move || {
            for client in server.incoming().take(2) {
                let mut client = client.unwrap();
                let mut asked = [0; 1024];
                let _ = client.read(&mut asked);
                let sound = wav(1, false, &[8000; 32000]);
                let _ = client.write_all(b"HTTP/1.0 200 OK\r\nContent-Type: audio/wav\r\n\r\n");
                let _ = client.write_all(&sound);
            }
        });
        let stop = Arc::new(AtomicBool::new(false));
        let (queue, name) = start(Source::Stream(address), Channel::Mix, stop.clone()).unwrap();
        assert!(!name.contains("secret"));
        let (mut loud, mut codes) = (0, Vec::new());
        let begun = Instant::now();
        while codes.len() < 3 && begun.elapsed() < Duration::from_secs(60) {
            match queue.next() {
                Heard::Samples(x) => loud += x.iter().filter(|v| **v > 0.2).count(),
                Heard::Notice(n) => {
                    assert!(!n.text.contains("secret"), "{}", n.text);
                    codes.push(n.code)
                }
                _ => (),
            }
        }
        stop.store(true, Ordering::Relaxed);
        use NoticeCode::{StreamBack, StreamLost};
        assert_eq!(codes, [StreamLost, StreamBack, StreamLost]);
        assert_eq!(loud, 64000);
    }
}
