//! The log of a session: its events, one line of JSON each. And, when it is turned on, a
//! transcript beside it.

use crate::{Event, LogSettings};
use chrono::{Days, Local, NaiveDate};
use exauditu_plugin::Piece;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub(crate) struct SessionLog {
    path: PathBuf,
    file: File,
    transcript: Option<(PathBuf, File)>,
    /// What is being said, until there is a line of it: when it began, and the words.
    line: Option<(f64, String)>,
}

/// A line of the transcript ends with a sentence once it is this long, and anyway at the
/// second.
const LINE: usize = 60;
const LONG_LINE: usize = 300;

impl SessionLog {
    /// Begin a log in the folder, and remove those that are too old.
    pub fn start(folder: &Path, settings: &LogSettings) -> io::Result<SessionLog> {
        fs::create_dir_all(folder)?;
        if settings.keep_days > 0 {
            remove_old(folder, settings.keep_days);
        }
        let name = Local::now().format("%Y-%m-%d %H-%M-%S").to_string();
        for n in 1.. {
            let more = if n == 1 {
                String::new()
            } else {
                format!(" {n}")
            };
            let path = folder.join(format!("{name}{more}.jsonl"));
            match private().create_new(true).open(&path) {
                Ok(file) => {
                    return Ok(SessionLog {
                        path,
                        file,
                        transcript: None,
                        line: None,
                    })
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists && n < 100 => {}
                Err(e) => return Err(e),
            }
        }
        unreachable!("the loop returns")
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn event(&mut self, event: &Event) -> io::Result<()> {
        writeln!(self.file, "{}", event.to_json())
    }

    /// Write what was said, if that is turned on. It comes a few words at a time, so they
    /// are gathered into lines.
    pub fn piece(&mut self, piece: &Piece, settings: &LogSettings) -> io::Result<()> {
        let text = piece.text.trim();
        if !settings.save_transcript || text.is_empty() {
            return Ok(());
        }
        let folder = match settings.transcript_folder.as_str() {
            "" => self.path.parent().unwrap_or(Path::new("")).to_path_buf(),
            other => PathBuf::from(other),
        };
        let path = folder.join(
            self.path
                .with_extension("txt")
                .file_name()
                .unwrap_or_default(),
        );
        if self.transcript.as_ref().is_none_or(|t| t.0 != path) {
            fs::create_dir_all(&folder)?;
            let file = private().create(true).open(&path)?;
            self.transcript = Some((path, file));
        }
        let (_, line) = self
            .line
            .get_or_insert_with(|| (piece.start, String::new()));
        if !line.is_empty() && text.contains(char::is_alphanumeric) {
            line.push(' ');
        }
        line.push_str(text);
        let sentence = text.ends_with(['.', '?', '!']);
        if sentence && line.len() >= LINE || line.len() >= LONG_LINE {
            return self.pause();
        }
        Ok(())
    }

    /// The speaker has paused, or stopped: end the line.
    pub fn pause(&mut self) -> io::Result<()> {
        let (Some((start, text)), Some((_, file))) = (self.line.take(), &mut self.transcript)
        else {
            return Ok(());
        };
        let t = start.max(0.0) as u64;
        writeln!(
            file,
            "[{}:{:02}:{:02}] {text}",
            t / 3600,
            t / 60 % 60,
            t % 60
        )
    }
}

/// Files only this user can read.
fn private() -> OpenOptions {
    let mut o = OpenOptions::new();
    o.append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    o
}

/// Remove logs begun more than `days` ago. Only files named as [`SessionLog::start`] names
/// them are looked at; transcripts are the user's own and stay.
fn remove_old(folder: &Path, days: u32) {
    let Some(oldest) = Local::now()
        .date_naive()
        .checked_sub_days(Days::new(days.into()))
    else {
        return;
    };
    for file in fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = file.file_name().to_string_lossy().into_owned();
        let begun = name
            .strip_suffix(".jsonl")
            .and_then(|n| n.get(..10))
            .and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok());
        if begun.is_some_and(|b| b < oldest) {
            let _ = fs::remove_file(file.path());
        }
    }
}
