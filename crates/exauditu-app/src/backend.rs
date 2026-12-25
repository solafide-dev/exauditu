//! Every call the window makes to the rest of ExAuditu.
//!
//! [`Program`] listens, over `exauditu-speech`, and gives what is said to the [`Hub`] of
//! `exauditu-core`, which has the plugins, their actions and the log. The window is told of
//! everything in JSON; the hub's events reach it as they are in that crate's INTERFACE.md.

use crate::guess::Guess;
use anyhow::{bail, Context, Result};
use exauditu_core::{paths, settings_file, Action, AppSettings, Hub, LogSettings, Piece};
use exauditu_speech::audio::{self, Heard, Source};
use exauditu_speech::choose::{self, Machine};
use exauditu_speech::live::{self, NoticeCode, Plan, Spoken, What};
use exauditu_speech::settings::{self, AudioSettings, EngineSetting, SourceKind, SpeechSettings};
use exauditu_speech::{models, EngineKind};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Told of each event, as the window gets it.
pub type Say = Arc<dyn Fn(Value) + Send + Sync>;

/// Write keys of a section of the settings file. All else in it, comments too, stays.
fn write(section: &str, keys: Value) -> Result<(), String> {
    let keys = keys.as_object().cloned().unwrap_or_default();
    settings_file::edit(&paths::settings_file()?, |doc| {
        settings_file::set_keys(doc, section, &keys)
    })
}

fn load_audio() -> Result<AudioSettings> {
    Ok(settings::load()?.audio)
}

fn load_speech() -> Result<SpeechSettings> {
    Ok(settings::load()?.speech)
}

/// What to listen to. What is missing is said in the window's own words.
fn source(audio: &AudioSettings) -> Result<Source> {
    match audio.source {
        SourceKind::File if audio.file.is_none() => {
            bail!("no file is chosen. Choose one under Audio")
        }
        SourceKind::Stream if audio.stream.is_none() => {
            bail!("there is no stream address. Give one under Audio")
        }
        _ => audio.source(true),
    }
}

/// The source, for a person.
fn source_name(audio: &AudioSettings) -> String {
    match audio.source {
        SourceKind::Input => audio
            .input
            .clone()
            .unwrap_or_else(|| "The computer's usual input".into()),
        SourceKind::File => {
            audio
                .file
                .as_ref()
                .map_or("No file chosen".into(), |f| match f.file_name() {
                    Some(name) => name.to_string_lossy().into_owned(),
                    None => f.display().to_string(),
                })
        }
        SourceKind::Stream => audio.stream.clone().unwrap_or_else(|| "No address".into()),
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

pub struct Program {
    hub: Hub,
    out: Say,
    /// What is wrong with the settings file, until a window has been told.
    wrong: Mutex<Option<String>>,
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
    pub fn new(out: impl Fn(Value) + Send + Sync + 'static) -> Result<Arc<Self>, String> {
        let out: Say = Arc::new(out);
        let memory = Arc::new(Mutex::new(Memory::default()));
        let (to, keep) = (out.clone(), memory.clone());
        let from_hub = move |e: &exauditu_core::Event| {
            let e = serde_json::to_value(e).unwrap_or_default();
            if e["type"] != "problem" && e["test"] != true {
                let events = &mut lock(&keep).events;
                events.push_back(e.clone());
                if events.len() > 1500 {
                    events.pop_front();
                }
            }
            to(e);
        };
        let (hub, wrong) =
            Hub::open_anyway(paths::settings_file()?, Some(paths::data_dir()?), from_hub)?;
        Ok(Arc::new(Program {
            hub,
            wrong: Mutex::new(wrong),
            out,
            memory,
            status: Mutex::new(Status {
                state: State::Stopped,
                doing: None,
                source: load_audio().map_or(String::new(), |a| source_name(&a)),
                engine: engine_now(),
                reason: String::new(),
            }),
            run: Mutex::new(None),
            meter: Mutex::new(None),
            checking: AtomicBool::new(false),
            fetching: Mutex::new(()),
        }))
    }

    pub fn hub(&self) -> &Hub {
        &self.hub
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
        for p in self.hub.plugins() {
            titles.insert(p.name, p.title.into());
        }
        let mut events = vec![status_event(&self.status())];
        let memory = lock(&self.memory);
        events.extend(memory.phrases.iter().cloned());
        events.extend(memory.events.iter().cloned());
        // Mistakes in the settings, which were found before there was a window.
        if let Some(text) = lock(&self.wrong).take() {
            events.push(json!({ "type": "note", "problem": true, "text": text }));
        } else if let Some(p) = self.hub.problems().first() {
            let mut p = serde_json::to_value(p).unwrap_or_default();
            p["type"] = "problem".into();
            events.push(p);
        }
        json!({
            "version": env!("CARGO_PKG_VERSION"),
            "titles": titles,
            "events": events,
        })
    }

    // Listening

    pub fn start(self: &Arc<Self>) -> Result<(), String> {
        // It may have been changed in a text editor since.
        self.hub.reload()?;
        let audio = load_audio().map_err(plain)?;
        let source = source(&audio).map_err(plain)?;
        let stop = Arc::new(AtomicBool::new(false));
        {
            let mut run = lock(&self.run);
            if run.is_some() {
                return Ok(());
            }
            *run = Some(stop.clone());
        }
        self.stop_meter();
        // What still waits from the last time is about to leave the window.
        self.hub.lapse_all();
        {
            let mut memory = lock(&self.memory);
            memory.phrases.clear();
            memory.events.clear();
        }
        self.say(json!({ "type": "began" }));
        self.change(|s| {
            s.state = State::Starting;
            s.source = source_name(&audio);
        });
        let me = self.clone();
        std::thread::spawn(move || {
            let result = me.listen(&audio, source, &stop);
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
        let limit = Duration::from_secs(4);
        while lock(&self.run).is_some() && begun.elapsed() < limit {
            std::thread::sleep(Duration::from_millis(50));
        }
        self.hub.lapse_all();
        self.hub.wait_idle(limit.saturating_sub(begun.elapsed()));
    }

    fn listen(
        self: &Arc<Self>,
        audio: &AudioSettings,
        source: Source,
        stop: &Arc<AtomicBool>,
    ) -> Result<()> {
        let (plan, auto) = self.plan(stop)?;
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        let next = plan.fallback;
        self.change(|s| s.doing = Some(format!("Loading {}", plan.engine)));
        let bible = self.hub.settings().plugins.get("bible").cloned();
        let mut guess = Guess::new(&bible.unwrap_or_default());
        let result = live::listen(plan, source, audio.channel(), stop.clone(), &mut |e| {
            let heard = e.heard;
            match e.what {
                What::Started {
                    engine,
                    reason,
                    source,
                    ..
                } => {
                    if let Err(e) = self.hub.start_session() {
                        self.problem(format!("There will be no log this time: {e}"));
                    }
                    let name = if audio.source == SourceKind::Input {
                        source
                    } else {
                        source_name(audio)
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
                }
                What::Partial(p) => {
                    guess.spoken(&p);
                    self.show(p, false)
                }
                What::Final(p) => {
                    guess.spoken(&p);
                    self.show(p, true)
                }
                What::Settled(p) => {
                    guess.settled(&p);
                    self.hub.on_text(&Piece {
                        text: p.text,
                        start: p.start,
                        end: p.end,
                    })
                }
                What::Next(begun) => self.hub.on_next(&begun),
                What::ShortPause => {
                    guess.short_pause();
                    self.hub.on_short_pause()
                }
                What::Pause => {
                    guess.pause();
                    self.hub.flush()
                }
                What::Level { peak } => {
                    self.say(json!({ "type": "level", "level": peak }));
                    // It comes about ten times a second, which suits this too.
                    if let Some(h) = guess.look(heard) {
                        self.say(match h {
                            Some(h) => json!({ "type": "hearing", "summary": h.summary, "heard": h.heard, "start": h.start, "end": h.end }),
                            None => json!({ "type": "hearing", "summary": null }),
                        });
                    }
                }
                What::Stopped => (),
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
        self.hub.end_session();
        result
    }

    /// Show what is being said.
    fn show(&self, p: Spoken, over: bool) {
        let e = json!({ "type": "phrase", "id": p.phrase, "text": p.text, "start": p.start, "end": p.end, "settled": over });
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
        let speech = load_speech()?;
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
            let result = load_speech()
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
        let speech = load_speech().map_err(plain)?;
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
            "engine": speech.engine.id(),
            "machine": format!("{}, {} cores, {:.0} GB of memory ({:.0} GB free)",
                machine.processor, machine.cores, gb(machine.memory_mb), gb(machine.free_memory_mb)),
            "choice": choice,
            "models": models,
        }))
    }

    pub fn set_engine(&self, engine: &str) -> Result<(), String> {
        let engine: EngineSetting = engine.parse()?;
        write("speech", json!({ "engine": engine }))?;
        if self.status().state == State::Stopped {
            self.change(|s| s.engine = engine_now());
        }
        Ok(())
    }

    // Sound

    pub fn devices(&self) -> Result<Vec<audio::Device>, String> {
        audio::devices().map_err(plain)
    }

    pub fn audio(&self) -> Result<AudioSettings, String> {
        load_audio().map_err(plain)
    }

    pub fn set_audio(&self, audio: &AudioSettings) -> Result<(), String> {
        write("audio", json!(audio))?;
        if self.status().state == State::Stopped {
            self.change(|s| s.source = source_name(audio));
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
        let audio = load_audio().map_err(plain)?;
        if audio.source != SourceKind::Input {
            return Ok("The level moves while ExAuditu is listening.".into());
        }
        self.open_meter(&audio).map_err(plain)?;
        Ok("Speak, and the level should move.".into())
    }

    fn open_meter(self: &Arc<Self>, audio: &AudioSettings) -> Result<()> {
        let stop = Arc::new(AtomicBool::new(false));
        if let Some(old) = lock(&self.meter).replace(stop.clone()) {
            old.store(true, Ordering::Relaxed);
        }
        let (queue, _) = audio::start(source(audio)?, audio.channel(), stop.clone())?;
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
        let (settings, problems) = (self.hub.settings(), self.hub.problems());
        let all = self.hub.plugins().into_iter().map(|p| {
            let set = settings.plugins.get(&p.name).cloned().unwrap_or_default();
            let wrong: Vec<_> = problems.iter().filter(|x| x.plugin == p.name).collect();
            let mut out = json!(p);
            out["enabled"] = json!(set.enabled);
            out["actions"] = json!(set.actions);
            out["values"] = json!(set.settings);
            out["problems"] = json!(wrong);
            out
        });
        all.collect()
    }

    pub fn set_plugin(&self, plugin: &str, settings: Value) -> Result<(), String> {
        let settings = serde_json::from_value(settings).map_err(|e| e.to_string())?;
        self.hub.set_plugin_settings(plugin, &settings)
    }

    pub fn save_action(
        &self,
        plugin: &str,
        replaces: Option<&str>,
        action: Value,
    ) -> Result<(), String> {
        self.hub
            .save_action(plugin, replaces, &read_action(action)?)
    }

    /// Fire an action once, saved or not, and wait for its result.
    pub fn test_action(&self, plugin: &str, action: Value) -> Result<Value, String> {
        Ok(json!(self.hub.test_draft(plugin, &read_action(action)?)?))
    }

    pub fn general(&self, open_at_login: bool) -> Result<Value, String> {
        let file = paths::settings_file()?;
        Ok(json!({
            "open_at_login": open_at_login,
            "listen_on_open": AppSettings::load(&file)?.listen_on_open,
            "log": self.hub.settings().log,
            "logs_folder": paths::data_dir()?.join("sessions"),
            "settings_file": file,
        }))
    }

    pub fn set_general(&self, general: &General) -> Result<(), String> {
        if general.log != self.hub.settings().log {
            self.hub.set_log(&general.log)?;
        }
        AppSettings {
            listen_on_open: general.listen_on_open,
        }
        .save(&paths::settings_file()?)
    }

    /// Start at once, if that is set.
    pub fn opened(self: &Arc<Self>) {
        match paths::settings_file().and_then(|f| AppSettings::load(&f)) {
            Ok(app) if app.listen_on_open => {
                if let Err(e) = self.start() {
                    self.problem(e);
                }
            }
            Ok(_) => (),
            Err(e) => self.problem(e),
        }
    }
}

fn read_action(action: Value) -> Result<Action, String> {
    serde_json::from_value(action).map_err(|e| format!("This action has a mistake: {e}"))
}

/// `[app]` in the settings file, `[log]`, and whether the system opens ExAuditu.
#[derive(Debug, Deserialize)]
pub struct General {
    pub open_at_login: bool,
    listen_on_open: bool,
    log: LogSettings,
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
    match load_speech() {
        Ok(SpeechSettings {
            engine: EngineSetting::Named(e),
            ..
        }) => engine_words(e, false),
        _ => "Engine chosen automatically".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_missing_is_said_in_the_windows_words() {
        let mut audio = AudioSettings {
            source: SourceKind::Stream,
            ..AudioSettings::default()
        };
        assert!(source(&audio).is_err_and(|e| e.to_string().contains("under Audio")));
        audio.stream = Some("https://example.org/live".into());
        assert!(matches!(source(&audio), Ok(Source::Stream(_))));
        audio.source = SourceKind::File;
        assert!(source(&audio).is_err_and(|e| e.to_string().contains("under Audio")));
        audio.file = Some("/a/sunday.mp3".into());
        assert!(matches!(
            source(&audio),
            Ok(Source::File {
                real_time: true,
                ..
            })
        ));
        assert_eq!(source_name(&audio), "sunday.mp3");
    }

    #[test]
    fn errors_have_no_command_line_in_them() {
        let e =
            anyhow::anyhow!("there is no sound input called \"X\". To see them: exauditu devices");
        assert_eq!(plain(e), "There is no sound input called \"X\"");
    }
}
