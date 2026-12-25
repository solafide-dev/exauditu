//! Every call the window makes to the rest of ExAuditu.
//!
//! [`Program`] listens: sound, engines, models and the settings of those, over
//! `exauditu-speech`. Plugins, actions and detections are behind [`Hub`], whose methods are
//! those of `exauditu_core::Hub`, in JSON (see that crate's INTERFACE.md).
//!
//! What waits for the rest of the program is marked `AT WIRING`.

mod file;
#[cfg(feature = "sample")]
mod sample;

use anyhow::{bail, Context, Result};
use exauditu_speech::audio::{self, Channel, Heard, Source};
use exauditu_speech::choose::{self, Machine};
use exauditu_speech::live::{self, NoticeCode, Plan, Spoken, What};
use exauditu_speech::settings::{self as places, EngineSetting};
use exauditu_speech::{models, EngineKind};
use file::Section;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Told of each event, as the window gets it.
pub type Say = Arc<dyn Fn(Value) + Send + Sync>;

/// Plugins, their actions, and what they notice. Its events are those of INTERFACE.md, sent
/// through the [`Say`] it was made with.
pub trait Hub: Send + Sync {
    fn start_session(&self) -> Result<(), String>;
    fn on_text(&self, text: &str, start: f64, end: f64);
    fn flush(&self);
    fn end_session(&self);

    fn fire(&self, waiting: u64, alternative: Option<usize>) -> Result<(), String>;
    fn dismiss(&self, waiting: u64) -> Result<(), String>;
    /// Fire an action once, saved or not, and wait for its `ActionResult`.
    fn test_draft(&self, plugin: &str, action: Value) -> Result<Value, String>;

    /// A list of `PluginInfo`.
    fn plugins(&self) -> Value;
    /// `HubSettings`.
    fn settings(&self) -> Value;
    /// A list of `Problem`.
    fn problems(&self) -> Value;

    fn set_enabled(&self, plugin: &str, on: bool) -> Result<(), String>;
    fn set_plugin_settings(&self, plugin: &str, settings: Value) -> Result<(), String>;
    fn save_action(
        &self,
        plugin: &str,
        replaces: Option<&str>,
        action: Value,
    ) -> Result<(), String>;
    fn remove_action(&self, plugin: &str, name: &str) -> Result<(), String>;
    /// `LogSettings`.
    fn set_log(&self, log: Value) -> Result<(), String>;
}

/// AT WIRING: make the real hub here instead, and delete `NoHub` and `sample.rs`.
fn hub(say: Say) -> Arc<dyn Hub> {
    #[cfg(feature = "sample")]
    return Arc::new(sample::SampleHub::new(say));
    #[cfg(not(feature = "sample"))]
    {
        let _ = say;
        Arc::new(NoHub)
    }
}

/// A program without plugins: it writes down what is said and notices nothing.
#[cfg(not(feature = "sample"))]
struct NoHub;

#[cfg(not(feature = "sample"))]
const NONE: &str = "this copy of ExAuditu has no plugins";

#[cfg(not(feature = "sample"))]
impl Hub for NoHub {
    fn start_session(&self) -> Result<(), String> {
        Ok(())
    }
    fn on_text(&self, _: &str, _: f64, _: f64) {}
    fn flush(&self) {}
    fn end_session(&self) {}
    fn fire(&self, _: u64, _: Option<usize>) -> Result<(), String> {
        Err(NONE.into())
    }
    fn dismiss(&self, _: u64) -> Result<(), String> {
        Err(NONE.into())
    }
    fn test_draft(&self, _: &str, _: Value) -> Result<Value, String> {
        Err(NONE.into())
    }
    fn plugins(&self) -> Value {
        json!([])
    }
    fn settings(&self) -> Value {
        json!({ "plugins": {}, "log": { "keep_days": 90, "save_transcript": false, "transcript_folder": "" } })
    }
    fn problems(&self) -> Value {
        json!([])
    }
    fn set_enabled(&self, _: &str, _: bool) -> Result<(), String> {
        Err(NONE.into())
    }
    fn set_plugin_settings(&self, _: &str, _: Value) -> Result<(), String> {
        Err(NONE.into())
    }
    fn save_action(&self, _: &str, _: Option<&str>, _: Value) -> Result<(), String> {
        Err(NONE.into())
    }
    fn remove_action(&self, _: &str, _: &str) -> Result<(), String> {
        Err(NONE.into())
    }
    fn set_log(&self, _: Value) -> Result<(), String> {
        Err("this copy of ExAuditu keeps no logs".into())
    }
}

/// `[audio]` in the settings file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Audio {
    pub source: SourceKind,
    pub input: Option<String>,
    pub channel: Option<u16>,
    pub file: Option<PathBuf>,
    pub stream: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceKind {
    Input,
    File,
    Stream,
}

impl Audio {
    fn load() -> Result<Self> {
        let s = Section::load("audio")?;
        Ok(Audio {
            source: match s.text("source").as_deref() {
                None | Some("input") => SourceKind::Input,
                Some("file") => SourceKind::File,
                Some("stream") => SourceKind::Stream,
                Some(other) => bail!(
                    "the settings file has the sound source \"{other}\": use input, file or stream"
                ),
            },
            input: s.text("input"),
            channel: s.number("channel").and_then(|n| u16::try_from(n).ok()),
            file: s.text("file").map(PathBuf::from),
            stream: s.text("stream"),
        })
    }

    fn save(&self) -> Result<()> {
        let source = match self.source {
            SourceKind::Input => "input",
            SourceKind::File => "file",
            SourceKind::Stream => "stream",
        };
        let file = self.file.as_ref().map(|f| f.display().to_string());
        file::save(
            "audio",
            &[
                ("source", Some(source.into())),
                ("input", self.input.as_deref().map(Into::into)),
                ("channel", self.channel.map(|c| i64::from(c).into())),
                ("file", file.map(Into::into)),
                ("stream", self.stream.as_deref().map(Into::into)),
            ],
        )
    }

    fn channel(&self) -> Channel {
        // A channel is chosen for an input, and says nothing of a file.
        match (self.source, self.channel) {
            (SourceKind::Input, Some(c)) => Channel::Only(c),
            _ => Channel::Mix,
        }
    }

    fn source(&self) -> Result<Source> {
        Ok(match self.source {
            SourceKind::Input => Source::Device(self.input.clone()),
            SourceKind::File => Source::File {
                path: self
                    .file
                    .clone()
                    .context("no file is chosen. Choose one under Audio")?,
                real_time: true,
            },
            // AT WIRING: Source::Stream(url), when exauditu-speech has it.
            SourceKind::Stream => {
                self.stream
                    .as_ref()
                    .context("there is no stream address. Give one under Audio")?;
                bail!("this copy of ExAuditu cannot listen to a stream")
            }
        })
    }

    /// The source, for a person.
    fn name(&self) -> String {
        match self.source {
            SourceKind::Input => self
                .input
                .clone()
                .unwrap_or_else(|| "The computer's usual input".into()),
            SourceKind::File => {
                self.file
                    .as_ref()
                    .map_or("No file chosen".into(), |f| match f.file_name() {
                        Some(name) => name.to_string_lossy().into_owned(),
                        None => f.display().to_string(),
                    })
            }
            SourceKind::Stream => self.stream.clone().unwrap_or_else(|| "No address".into()),
        }
    }
}

/// `[speech]` in the settings file.
struct Speech {
    engine: EngineSetting,
    threads: Option<usize>,
}

impl Speech {
    fn load() -> Result<Self> {
        let s = Section::load("speech")?;
        Ok(Speech {
            engine: match s.text("engine") {
                Some(e) => e.parse().map_err(anyhow::Error::msg)?,
                None => EngineSetting::Auto,
            },
            threads: s.number("threads").and_then(|n| usize::try_from(n).ok()),
        })
    }
}

/// Whether ExAuditu is listening, and with what.
#[derive(Debug, Clone, Serialize)]
pub struct Status {
    pub state: State,
    /// While getting ready: what it is doing.
    pub doing: Option<String>,
    pub source: String,
    pub engine: String,
    pub reason: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Stopped,
    Starting,
    Listening,
    Stopping,
}

/// What a window that opens late must be told.
#[derive(Default)]
struct Memory {
    phrases: VecDeque<Value>,
    events: VecDeque<Value>,
}

/// Seconds without a new word after which the plugins are told of a pause.
const PAUSE: Duration = Duration::from_millis(2500);

pub struct Program {
    hub: Arc<dyn Hub>,
    out: Say,
    memory: Arc<Mutex<Memory>>,
    status: Mutex<Status>,
    /// The stop switch of the listening going on.
    run: Mutex<Option<Arc<AtomicBool>>>,
    meter: Mutex<Option<Arc<AtomicBool>>>,
    checking: AtomicBool,
    /// Held while a model is fetched: two at once would write the same file.
    fetching: Mutex<()>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// An error for a person looking at the window, who has no command line.
fn plain(e: anyhow::Error) -> String {
    let text = format!("{e:#}");
    let text = text
        .split_once(". To see them: ")
        .map_or(text.as_str(), |(before, _)| before);
    let mut chars = text.chars();
    chars.next().map_or(String::new(), |c| {
        c.to_uppercase().collect::<String>() + chars.as_str()
    })
}

impl Program {
    pub fn new(out: impl Fn(Value) + Send + Sync + 'static) -> Arc<Self> {
        let out: Say = Arc::new(out);
        let memory = Arc::new(Mutex::new(Memory::default()));
        let (to, keep) = (out.clone(), memory.clone());
        let from_hub: Say = Arc::new(move |e: Value| {
            if e["type"] != "problem" && e["test"] != true {
                let events = &mut lock(&keep).events;
                events.push_back(e.clone());
                if events.len() > 1500 {
                    events.pop_front();
                }
            }
            to(e);
        });
        Arc::new(Program {
            hub: hub(from_hub),
            out,
            memory,
            status: Mutex::new(Status {
                state: State::Stopped,
                doing: None,
                source: Audio::load().map_or(String::new(), |a| a.name()),
                engine: engine_now(),
                reason: String::new(),
            }),
            run: Mutex::new(None),
            meter: Mutex::new(None),
            checking: AtomicBool::new(false),
            fetching: Mutex::new(()),
        })
    }

    pub fn hub(&self) -> &dyn Hub {
        self.hub.as_ref()
    }

    fn say(&self, e: Value) {
        (self.out)(e);
    }

    fn problem(&self, text: String) {
        self.say(json!({ "type": "note", "problem": true, "text": text }));
    }

    pub fn status(&self) -> Status {
        lock(&self.status).clone()
    }

    fn change(&self, with: impl FnOnce(&mut Status)) {
        let now = {
            let mut s = lock(&self.status);
            with(&mut s);
            s.clone()
        };
        self.say(status_event(&now));
    }

    /// Everything a window that has just opened must know.
    pub fn snapshot(&self) -> Value {
        let mut titles = serde_json::Map::new();
        for p in self.hub.plugins().as_array().into_iter().flatten() {
            titles.insert(
                p["name"].as_str().unwrap_or_default().into(),
                p["title"].clone(),
            );
        }
        let mut events = vec![status_event(&self.status())];
        let memory = lock(&self.memory);
        events.extend(memory.phrases.iter().cloned());
        events.extend(memory.events.iter().cloned());
        json!({
            "version": env!("CARGO_PKG_VERSION"),
            "sample": cfg!(feature = "sample"),
            "titles": titles,
            "events": events,
        })
    }

    // Listening

    pub fn start(self: &Arc<Self>) -> Result<(), String> {
        let audio = Audio::load().map_err(plain)?;
        let source = audio.source().map_err(plain)?;
        let stop = Arc::new(AtomicBool::new(false));
        {
            let mut run = lock(&self.run);
            if run.is_some() {
                return Ok(());
            }
            *run = Some(stop.clone());
        }
        self.stop_meter();
        {
            let mut memory = lock(&self.memory);
            memory.phrases.clear();
            memory.events.clear();
        }
        self.say(json!({ "type": "began" }));
        self.change(|s| {
            s.state = State::Starting;
            s.source = audio.name();
        });
        let me = self.clone();
        std::thread::spawn(move || {
            let result = me.listen(&audio, source, &stop);
            me.stop_meter();
            if let Err(e) = result {
                // Stopped by hand while it was getting ready is no fault.
                if !stop.load(Ordering::Relaxed) {
                    me.problem(plain(e));
                }
            }
            *lock(&me.run) = None;
            me.change(|s| {
                s.state = State::Stopped;
                s.doing = None;
            });
        });
        Ok(())
    }

    pub fn stop(&self) {
        let Some(stop) = lock(&self.run).clone() else {
            return;
        };
        if !stop.swap(true, Ordering::Relaxed) {
            self.change(|s| s.state = State::Stopping);
        }
    }

    /// Stop, and wait a little for the last words and the log.
    pub fn stop_and_wait(&self) {
        self.stop();
        let begun = Instant::now();
        while lock(&self.run).is_some() && begun.elapsed() < Duration::from_secs(4) {
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn listen(
        self: &Arc<Self>,
        audio: &Audio,
        source: Source,
        stop: &Arc<AtomicBool>,
    ) -> Result<()> {
        #[cfg(feature = "sample")]
        if audio.source == SourceKind::Input {
            return sample::listen(self, stop);
        }
        let (plan, auto) = self.plan(stop)?;
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        let next = plan.fallback;
        self.change(|s| s.doing = Some(format!("Loading {}", plan.engine)));
        let feed = Arc::new(Mutex::new(Feed::default()));
        let mut session = None;
        let result = live::listen(plan, source, audio.channel(), stop.clone(), &mut |e| {
            match e.what {
                What::Started {
                    engine,
                    reason,
                    source,
                    ..
                } => {
                    session = Some(Session::begin(self, &feed));
                    let name = if audio.source == SourceKind::Input {
                        source
                    } else {
                        audio.name()
                    };
                    self.change(|s| {
                        // Stop may have been pressed while it loaded.
                        if s.state == State::Starting {
                            s.state = State::Listening;
                        }
                        s.doing = None;
                        s.source = name;
                        s.engine = engine_words(engine, auto);
                        s.reason = reason;
                    });
                    // AT WIRING: delete, and pass What::Level on as {"type":"level","level":peak}.
                    self.start_meter(audio);
                }
                What::Partial(p) => self.phrase(&feed, p, false),
                What::Final(p) => self.phrase(&feed, p, true),
                // The Bible plugin finds these in the text.
                What::Reference(_) | What::Stopped => (),
                What::Notice(n) => {
                    if n.code == NoticeCode::EngineChanged {
                        if auto {
                            let _ = choose::remember_fell_behind();
                        }
                        if let Some(next) = next {
                            self.change(|s| s.engine = engine_words(next, auto));
                        }
                    }
                    let problem =
                        matches!(n.code, NoticeCode::SourceFailed | NoticeCode::DeviceLost);
                    self.say(json!({ "type": "note", "problem": problem, "text": n.text }));
                }
            }
        });
        drop(session);
        result
    }

    /// Show what is being said, and give the plugins the words that will not change.
    fn phrase(&self, feed: &Mutex<Feed>, p: Spoken, over: bool) {
        if let Some((text, start, end)) = lock(feed).take(&p, over) {
            self.hub.on_text(&text, start, end);
        }
        self.show(p.phrase, &p.text, p.start, p.end, over);
    }

    fn show(&self, id: u64, text: &str, start: f64, end: f64, over: bool) {
        let e = json!({ "type": "phrase", "id": id, "text": text, "start": start, "end": end, "settled": over });
        {
            let phrases = &mut lock(&self.memory).phrases;
            if phrases.back().is_some_and(|last| last["id"] == e["id"]) {
                phrases.pop_back();
            }
            phrases.push_back(e.clone());
            if phrases.len() > 500 {
                phrases.pop_front();
            }
        }
        self.say(e);
    }

    /// Decide what to listen with, and have its model here. Also whether ExAuditu chose it.
    fn plan(&self, stop: &AtomicBool) -> Result<(Plan, bool)> {
        let speech = Speech::load()?;
        let machine = Machine::this()?;
        if let EngineSetting::Named(engine) = speech.engine {
            self.have(engine)?;
            return Ok((
                Plan {
                    engine,
                    threads: speech.threads.unwrap_or_else(|| machine.threads()),
                    reason: format!("{engine}: it was chosen under Speech"),
                    fallback: None,
                },
                false,
            ));
        }
        let choice = match choose::remembered(&machine) {
            Some(c) => c,
            None => self.check(&machine, speech.threads)?,
        };
        if stop.load(Ordering::Relaxed) {
            bail!("stopped");
        }
        self.have(choice.engine)?;
        // Fetched now, because the middle of a service is no time for a download.
        let mut fallback = None;
        if choice.engine == EngineKind::Nemotron {
            match self.have(EngineKind::Zipformer) {
                Ok(()) => fallback = Some(EngineKind::Zipformer),
                Err(e) => self.say(json!({ "type": "note", "problem": false,
                    "text": format!("There is no lighter engine to change to if this computer falls behind: {e:#}") })),
            }
        }
        Ok((
            Plan {
                engine: choice.engine,
                threads: speech.threads.unwrap_or(choice.threads),
                reason: choice.reason,
                fallback,
            },
            true,
        ))
    }

    // Models, and the check of this computer

    /// Make sure an engine can be used: built in, and its model here.
    fn have(&self, engine: EngineKind) -> Result<()> {
        if !engine.built_in() {
            bail!("this copy of ExAuditu was built without {engine}. Choose another under Speech");
        }
        let _one = lock(&self.fetching);
        if models::present(engine) {
            return Ok(());
        }
        self.doing(format!("Downloading the {engine} speech model"));
        let all = models::model(engine).size();
        let progress = |have: u64, over: bool| {
            self.say(json!({ "type": "download", "engine": engine, "have": have, "all": all, "over": over }));
        };
        progress(0, false);
        let mut last = Instant::now();
        let result = models::fetch(engine, &mut |have, _| {
            if last.elapsed() > Duration::from_millis(250) {
                last = Instant::now();
                progress(have, false);
            }
        });
        progress(all, true);
        result
            .map(|_| ())
            .with_context(|| format!("the {engine} speech model could not be downloaded"))
    }

    /// Say what is being done, wherever a person is waiting for it.
    fn doing(&self, text: String) {
        if self.checking.load(Ordering::Relaxed) {
            self.say(json!({ "type": "check", "doing": text }));
        }
        if self.status().state == State::Starting {
            self.change(|s| s.doing = Some(text));
        }
    }

    pub fn fetch_model(self: &Arc<Self>, engine: EngineKind) {
        let me = self.clone();
        std::thread::spawn(move || {
            if let Err(e) = me.have(engine) {
                me.problem(plain(e));
            }
        });
    }

    fn check(&self, machine: &Machine, threads: Option<usize>) -> Result<choose::Choice> {
        let choice = choose::choose(machine, threads, &mut |engine, threads| {
            self.have(engine)?;
            self.doing(format!("Trying {engine} for a few seconds"));
            choose::time(exauditu_speech::load(engine, threads)?.as_mut())
        });
        choose::remember(machine, &choice)?;
        Ok(choice)
    }

    pub fn check_computer(self: &Arc<Self>) -> Result<(), String> {
        if lock(&self.run).is_some() {
            return Err("Stop listening first: the check needs the computer to itself.".into());
        }
        if self.checking.swap(true, Ordering::Relaxed) {
            return Ok(());
        }
        self.doing("Looking at this computer".into());
        let me = self.clone();
        std::thread::spawn(move || {
            let result = Speech::load()
                .and_then(|s| me.check(&Machine::this()?, s.threads))
                .map_err(plain);
            me.checking.store(false, Ordering::Relaxed);
            me.say(json!({ "type": "check", "doing": null }));
            if let Err(e) = result {
                me.problem(e);
            }
        });
        Ok(())
    }

    /// The engine in use, this computer, the choice made for it, and the models.
    pub fn speech(&self) -> Result<Value, String> {
        let speech = Speech::load().map_err(plain)?;
        let machine = Machine::this().map_err(plain)?;
        let gb = |mb: u64| mb as f64 / 1024.0;
        let choice = choose::remembered(&machine).map(|c| {
            json!({
                "engine_name": c.engine.name(),
                "reason": c.reason.replace("To try Nemotron again: exauditu check --again", "Press Check again to try Nemotron again"),
                "keeps_up": c.keeps_up,
            })
        });
        let about = |engine| {
            match engine {
            EngineKind::Nemotron => {
                "Quick and accurate. It needs a fairly strong processor and 2 GB of free memory."
            }
            EngineKind::Zipformer => "Quick and light, for an older computer. It misses more.",
            EngineKind::Whisper => {
                "The most accurate, on a graphics card. It answers only when the speaker pauses, some seconds later."
            }
        }
        };
        let models: Vec<Value> = EngineKind::ALL
            .into_iter()
            .map(|engine| {
                let m = models::model(engine);
                json!({
                    "engine": engine, "name": engine.name(), "about": about(engine),
                    "built_in": engine.built_in(), "present": models::present(engine),
                    "title": m.title, "notice": m.notice, "licence": m.licence,
                    "licence_text": m.licence_text, "source": m.source, "size": m.size(),
                })
            })
            .collect();
        Ok(json!({
            "engine": match speech.engine {
                EngineSetting::Auto => "auto",
                EngineSetting::Named(e) => e.id(),
            },
            "machine": format!("{}, {} cores, {:.0} GB of memory ({:.0} GB free)",
                machine.processor, machine.cores, gb(machine.memory_mb), gb(machine.free_memory_mb)),
            "choice": choice,
            "models": models,
        }))
    }

    pub fn set_engine(&self, engine: &str) -> Result<(), String> {
        let engine: EngineSetting = engine.parse()?;
        let id = match engine {
            EngineSetting::Auto => "auto",
            EngineSetting::Named(e) => e.id(),
        };
        file::save("speech", &[("engine", Some(id.into()))]).map_err(plain)?;
        if self.status().state == State::Stopped {
            self.change(|s| s.engine = engine_now());
        }
        Ok(())
    }

    // Sound

    pub fn devices(&self) -> Result<Vec<audio::Device>, String> {
        audio::devices().map_err(plain)
    }

    pub fn audio(&self) -> Result<Audio, String> {
        Audio::load().map_err(plain)
    }

    pub fn set_audio(&self, audio: &Audio) -> Result<(), String> {
        audio.save().map_err(plain)?;
        if self.status().state == State::Stopped {
            self.change(|s| s.source = audio.name());
        }
        Ok(())
    }

    /// Show the level of the source chosen, for the Audio page. The answer is a line to show
    /// under it.
    pub fn meter(self: &Arc<Self>, on: bool) -> Result<String, String> {
        if lock(&self.run).is_some() {
            return Ok("This is the sound ExAuditu is listening to now.".into());
        }
        self.stop_meter();
        if !on {
            return Ok(String::new());
        }
        let audio = Audio::load().map_err(plain)?;
        if audio.source != SourceKind::Input {
            return Ok("The level moves while ExAuditu is listening.".into());
        }
        self.open_meter(&audio).map_err(plain)?;
        Ok("Speak, and the level should move.".into())
    }

    /// The level while listening, from opening the same sound a second time.
    fn start_meter(self: &Arc<Self>, audio: &Audio) {
        let (me, audio) = (self.clone(), audio.clone());
        std::thread::spawn(move || {
            // Some inputs can be opened only once. Then there is no level, and all else works.
            let _ = me.open_meter(&audio);
        });
    }

    fn open_meter(self: &Arc<Self>, audio: &Audio) -> Result<()> {
        let stop = Arc::new(AtomicBool::new(false));
        if let Some(old) = lock(&self.meter).replace(stop.clone()) {
            old.store(true, Ordering::Relaxed);
        }
        let (queue, _) = audio::start(audio.source()?, audio.channel(), stop.clone())?;
        let me = self.clone();
        std::thread::spawn(move || {
            let (mut peak, mut last) = (0.0_f32, Instant::now());
            while !stop.load(Ordering::Relaxed) {
                match queue.next() {
                    Heard::Samples(x) => peak = x.iter().fold(peak, |p, s| p.max(s.abs())),
                    Heard::End(_) => break,
                    _ => (),
                }
                if last.elapsed() >= Duration::from_millis(100) {
                    me.say(json!({ "type": "level", "level": peak }));
                    (peak, last) = (0.0, Instant::now());
                }
            }
        });
        Ok(())
    }

    fn stop_meter(&self) {
        if let Some(stop) = lock(&self.meter).take() {
            stop.store(true, Ordering::Relaxed);
        }
    }

    // Plugins, and the program's own settings

    /// Each plugin's information, with what is set for it.
    pub fn plugins(&self) -> Value {
        let (mut all, settings, problems) =
            (self.hub.plugins(), self.hub.settings(), self.hub.problems());
        for p in all.as_array_mut().into_iter().flatten() {
            let name = p["name"].as_str().unwrap_or_default().to_string();
            let set = &settings["plugins"][&name];
            let or = |v: &Value, usual: Value| if v.is_null() { usual } else { v.clone() };
            p["enabled"] = or(&set["enabled"], json!(true));
            p["actions"] = or(&set["actions"], json!([]));
            p["values"] = or(&set["settings"], json!({}));
            p["problems"] = problems
                .as_array()
                .into_iter()
                .flatten()
                .filter(|x| x["plugin"] == name.as_str())
                .cloned()
                .collect();
        }
        all
    }

    pub fn general(&self, open_at_login: bool) -> Result<Value, String> {
        let section = Section::load("app").map_err(plain)?;
        Ok(json!({
            "open_at_login": open_at_login,
            "listen_on_open": section.is_on("listen_on_open"),
            "log": self.hub.settings()["log"],
            "logs_folder": places::data_dir().map_err(plain)?.join("sessions"),
            "settings_file": places::path().map_err(plain)?,
        }))
    }

    pub fn set_general(&self, general: &General) -> Result<(), String> {
        if general.log != self.hub.settings()["log"] {
            self.hub.set_log(general.log.clone())?;
        }
        file::save(
            "app",
            &[("listen_on_open", Some(general.listen_on_open.into()))],
        )
        .map_err(plain)
    }

    /// Start at once, if that is set.
    pub fn opened(self: &Arc<Self>) {
        match Section::load("app") {
            Ok(s) if s.is_on("listen_on_open") => {
                if let Err(e) = self.start() {
                    self.problem(e);
                }
            }
            Ok(_) => (),
            Err(e) => self.problem(plain(e)),
        }
    }
}

/// `[app]` in the settings file, `[log]`, and whether the system opens ExAuditu.
#[derive(Debug, Deserialize)]
pub struct General {
    pub open_at_login: bool,
    listen_on_open: bool,
    log: Value,
}

fn status_event(s: &Status) -> Value {
    let mut e = serde_json::to_value(s).unwrap_or_default();
    e["type"] = "status".into();
    e
}

fn engine_words(engine: EngineKind, auto: bool) -> String {
    format!(
        "{engine}{}",
        if auto { ", chosen automatically" } else { "" }
    )
}

/// The engine that would be used, before listening has begun.
fn engine_now() -> String {
    match Speech::load() {
        Ok(Speech {
            engine: EngineSetting::Named(e),
            ..
        }) => engine_words(e, false),
        _ => "Engine chosen automatically".into(),
    }
}

/// Which words the plugins have been given.
#[derive(Default)]
struct Feed {
    phrase: u64,
    given: usize,
    /// When the last words were given, until the pause after them has been dealt with.
    last: Option<Instant>,
}

impl Feed {
    /// The words of a phrase that are settled and new.
    fn take(&mut self, p: &Spoken, over: bool) -> Option<(String, f64, f64)> {
        if p.phrase != self.phrase {
            (self.phrase, self.given) = (p.phrase, 0);
        }
        let settled = if over {
            p.words.len()
        } else {
            p.settled.min(p.words.len())
        };
        let new = p.words.get(self.given..settled)?;
        let (first, last) = (new.first()?, new.last()?);
        self.given = settled;
        self.last = Some(Instant::now());
        Some((exauditu_speech::engine::join(new), first.start, last.end))
    }

    fn paused(&mut self) -> bool {
        let paused = self.last.is_some_and(|t| t.elapsed() >= PAUSE);
        if paused {
            self.last = None;
        }
        paused
    }
}

/// The plugins' side of one listening: begun with it, told of pauses, and ended when dropped.
struct Session {
    hub: Arc<dyn Hub>,
    over: Arc<AtomicBool>,
}

impl Session {
    fn begin(program: &Program, feed: &Arc<Mutex<Feed>>) -> Self {
        let hub = program.hub.clone();
        if let Err(e) = hub.start_session() {
            program.problem(format!("There will be no log this time: {e}"));
        }
        let over = Arc::new(AtomicBool::new(false));
        let (h, f, o) = (hub.clone(), feed.clone(), over.clone());
        std::thread::spawn(move || {
            while !o.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(200));
                let paused = lock(&f).paused();
                if paused && !o.load(Ordering::Relaxed) {
                    h.flush();
                }
            }
        });
        Session { hub, over }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.over.store(true, Ordering::Relaxed);
        self.hub.end_session();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use exauditu_speech::Word;

    fn spoken(phrase: u64, text: &str, settled: usize) -> Spoken {
        let words: Vec<Word> = text
            .split(' ')
            .enumerate()
            .map(|(i, w)| Word {
                text: w.into(),
                start: i as f64,
                end: i as f64 + 0.5,
            })
            .collect();
        Spoken {
            phrase,
            start: 0.0,
            end: words.len() as f64,
            text: text.into(),
            settled,
            words,
        }
    }

    #[test]
    fn each_word_is_given_once_and_only_when_settled() {
        let mut f = Feed::default();
        assert_eq!(f.take(&spoken(0, "turn to", 0), false), None);
        let got = f.take(&spoken(0, "turn to John three", 2), false);
        assert_eq!(got, Some(("turn to".into(), 0.0, 1.5)));
        assert_eq!(f.take(&spoken(0, "turn to John three", 2), false), None);
        let got = f.take(&spoken(0, "turn to John three.", 2), true);
        assert_eq!(got, Some(("John three.".into(), 2.0, 3.5)));
        // The next phrase begins again, and a final may come with no partial before it.
        let got = f.take(&spoken(1, "Verse 16.", 0), true);
        assert_eq!(got, Some(("Verse 16.".into(), 0.0, 1.5)));
    }

    #[test]
    fn a_pause_is_told_once() {
        let mut f = Feed::default();
        assert!(!f.paused());
        f.last = Instant::now().checked_sub(PAUSE);
        assert!(f.paused());
        assert!(!f.paused());
    }

    #[test]
    fn errors_have_no_command_line_in_them() {
        let e =
            anyhow::anyhow!("there is no sound input called \"X\". To see them: exauditu devices");
        assert_eq!(plain(e), "There is no sound input called \"X\"");
    }
}
