//! The hub: text to the plugins, their detections to the actions, and an event for each
//! thing that happens.

use crate::check::{check, with_common};
use crate::event::{now, stamp, Sent};
use crate::log::SessionLog;
use crate::run::{detail, run};
use crate::settings::read;
use crate::{settings_file, *};
use exauditu_plugin::confidence;
use std::collections::{HashMap, HashSet, VecDeque};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// How long a detection waits for a click.
pub const LAPSE: Duration = Duration::from_secs(60);
/// The most detections one action may be behind.
const MOST_QUEUED: usize = 20;

/// See `INTERFACE.md`.
pub struct Hub {
    inner: Arc<Inner>,
}

type Callback = Box<dyn Fn(&Event) + Send + Sync>;
type ActionId = (String, String);

struct Inner {
    /// One change to the settings at a time.
    changing: Mutex<()>,
    store: Store,
    data: Option<PathBuf>,
    lapse: Duration,
    /// Locked before `state` when both are needed, and `out` after it. No lock is held while
    /// an event is given to the callback.
    plugins: Mutex<Vec<Slot>>,
    state: Mutex<State>,
    /// Told when a detection begins to wait, and at the end.
    waiting_changed: Condvar,
    lanes: Mutex<HashMap<ActionId, VecDeque<Job>>>,
    lanes_changed: Condvar,
    out: Mutex<Out>,
    callback: Callback,
}

/// Where the settings are.
enum Store {
    File(PathBuf),
    Memory(Mutex<String>),
}

struct Slot {
    plugin: Box<dyn Plugin>,
    info: Arc<PluginInfo>,
    /// The settings it runs with. None until some have worked.
    set: Option<Settings>,
}

#[derive(Default)]
struct State {
    settings: HubSettings,
    problems: Vec<Problem>,
    /// Actions that cannot be fired.
    broken: HashSet<ActionId>,
    waiting: VecDeque<Entry>,
    /// When, in seconds of sound, each action was last fired for each summary.
    fired: HashMap<(ActionId, String), f64>,
    /// Detections that may still change, by plugin and the plugin's own number.
    open: HashMap<(String, u64), Open>,
    detections: u64,
    waits: u64,
    over: bool,
}

/// A detection that may still change.
struct Open {
    /// The last report of it.
    last: Sent,
    /// What each action has done about it, by name.
    acted: HashMap<String, Acted>,
}

#[derive(Clone)]
enum Acted {
    /// It fired, and this is the summary it was given.
    Fired(String),
    /// A person chose another reading for it, which stands.
    Chosen,
    /// Nobody wanted it, or nobody came.
    LetGo,
}

struct Entry {
    waiting: Waiting,
    /// Every report that has been shown, the newest last. A click means the one that was on
    /// the screen.
    shown: Vec<Sent>,
    actions: Vec<Action>,
    until: Instant,
}

struct Job {
    action: Action,
    sent: Sent,
}

/// Events on their way to the callback.
#[derive(Default)]
struct Out {
    queue: VecDeque<Event>,
    busy: bool,
    log: Option<SessionLog>,
    log_failed: bool,
}

/// A panic elsewhere must not stop the listening, so a poisoned lock is used as it is.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Hub {
    /// Settings from a file, which need not exist yet. Logs go in `sessions` in `data`.
    pub fn open(
        file: PathBuf,
        data: Option<PathBuf>,
        on_event: impl Fn(&Event) + Send + Sync + 'static,
    ) -> Result<Hub, String> {
        let (hub, read) = Hub::build(
            built_in(),
            Store::File(file),
            data,
            LAPSE,
            Box::new(on_event),
        )?;
        read.map(|()| hub)
    }

    /// The same, for a window, which must open whatever is in the file. If it cannot be
    /// read, the hub has the usual settings, and the second answer says what is wrong. The
    /// file is not written over: every change is refused until it is mended.
    pub fn open_anyway(
        file: PathBuf,
        data: Option<PathBuf>,
        on_event: impl Fn(&Event) + Send + Sync + 'static,
    ) -> Result<(Hub, Option<String>), String> {
        let (hub, read) = Hub::build(
            built_in(),
            Store::File(file),
            data,
            LAPSE,
            Box::new(on_event),
        )?;
        if read.is_err() {
            hub.inner.apply("")?;
        }
        Ok((hub, read.err()))
    }

    /// Settings held in memory. Nothing is read or written.
    pub fn new(settings: HubSettings, on_event: impl Fn(&Event) + Send + Sync + 'static) -> Hub {
        Hub::with_plugins(built_in(), settings, LAPSE, on_event)
    }

    /// The same with plugins of your own, and another time before a wait lapses.
    pub fn with_plugins(
        plugins: Vec<Box<dyn Plugin>>,
        settings: HubSettings,
        lapse: Duration,
        on_event: impl Fn(&Event) + Send + Sync + 'static,
    ) -> Hub {
        let text = settings_file::edit_text("", |doc| {
            settings_file::set_log(doc, &settings.log)?;
            for (name, p) in &settings.plugins {
                settings_file::set_enabled(doc, name, p.enabled)?;
                settings_file::set_plugin(doc, name, &p.settings)?;
                for a in &p.actions {
                    settings_file::set_action(doc, name, None, a)?;
                }
            }
            Ok(())
        })
        .expect("settings can always be written");
        let store = Store::Memory(Mutex::new(text));
        let (hub, read) = Hub::build(plugins, store, None, lapse, Box::new(on_event))
            .expect("a thread can be started");
        read.expect("they were just written");
        hub
    }

    fn build(
        plugins: Vec<Box<dyn Plugin>>,
        store: Store,
        data: Option<PathBuf>,
        lapse: Duration,
        callback: Callback,
    ) -> Result<(Hub, Result<(), String>), String> {
        let slots = plugins
            .into_iter()
            .map(|plugin| Slot {
                info: Arc::new(with_common(plugin.info())),
                plugin,
                set: None,
            })
            .collect();
        let inner = Arc::new(Inner {
            changing: Mutex::default(),
            store,
            data,
            lapse,
            plugins: Mutex::new(slots),
            state: Mutex::default(),
            waiting_changed: Condvar::new(),
            lanes: Mutex::default(),
            lanes_changed: Condvar::new(),
            out: Mutex::default(),
            callback,
        });
        let read = inner.load();
        let clock = inner.clone();
        std::thread::Builder::new()
            .name("exauditu-lapse".into())
            .spawn(move || clock.watch())
            .map_err(|e| format!("could not start a thread: {e}"))?;
        Ok((Hub { inner }, read))
    }

    // Listening

    /// Forget the last session, and begin a log. The answer is its path. On an error
    /// listening works, without a log.
    pub fn start_session(&self) -> Result<Option<PathBuf>, String> {
        self.reset();
        let settings = lock(&self.inner.state).settings.log.clone();
        let mut out = lock(&self.inner.out);
        out.log = None;
        out.log_failed = false;
        let Some(data) = &self.inner.data else {
            return Ok(None);
        };
        let folder = data.join("sessions");
        let log = SessionLog::start(&folder, &settings)
            .map_err(|e| format!("no log can be kept in {}: {e}", folder.display()))?;
        let path = log.path().to_path_buf();
        out.log = Some(log);
        Ok(Some(path))
    }

    /// Give a piece of settled text to every plugin that is on.
    pub fn on_text(&self, piece: &Piece) {
        self.inner.save(|log, settings| log.piece(piece, settings));
        self.inner.ask_plugins(|p| p.on_text(piece));
    }

    /// The next word as far as it has been heard, which may still grow, or None when nobody has
    /// gone on yet. Call it after each `on_text`, and whenever the word changes. With it the
    /// plugins report early; without it they report only what is settled.
    pub fn on_next(&self, begun: Option<&Piece>) {
        self.inner.ask_plugins(|p| p.on_next(begun));
    }

    /// The speaker has paused for a moment. A plugin may have something that is complete.
    pub fn on_short_pause(&self) {
        self.inner.ask_plugins(|p| p.on_short_pause());
    }

    /// The speaker has paused: settle what the plugins hold back.
    pub fn flush(&self) {
        self.inner.save(|log, _| log.pause());
        self.inner.ask_plugins(|p| p.flush());
    }

    /// Listening has stopped. Results that are still to come go in the same log.
    pub fn end_session(&self) {
        self.flush();
    }

    /// Have every plugin forget what was said.
    pub fn reset(&self) {
        for slot in lock(&self.inner.plugins).iter_mut() {
            slot.plugin.reset();
        }
        let mut state = lock(&self.inner.state);
        state.fired.clear();
        state.open.clear();
    }

    // Waiting for a click

    /// Those waiting now, the oldest first.
    pub fn waiting(&self) -> Vec<Waiting> {
        let state = lock(&self.inner.state);
        state.waiting.iter().map(|e| e.waiting.clone()).collect()
    }

    /// Fire what is waiting, as it is or as one of its alternatives. `revision` is the one the
    /// person saw, which may have changed since; None fires the newest.
    pub fn fire(
        &self,
        waiting_id: u64,
        revision: Option<u32>,
        alternative: Option<usize>,
    ) -> Result<(), String> {
        let mut jobs = Vec::new();
        {
            let mut state = lock(&self.inner.state);
            let i = state.find(waiting_id)?;
            let shown = &state.waiting[i].shown;
            let newest = shown.last().expect("one was shown").clone();
            let mut sent = shown
                .iter()
                .find(|s| Some(s.revision) == revision)
                .unwrap_or(&newest)
                .clone();
            if alternative.is_some_and(|n| n >= sent.alternatives.len()) {
                return Err("there is no such alternative".into());
            }
            let entry = state.waiting.remove(i).expect("just found");
            if let Some(n) = alternative {
                sent.pick(n);
            }
            sent.at = now();
            for a in entry.actions {
                state.note(&a, &sent);
                let mut last = &sent;
                jobs.push((a.clone(), sent.clone()));
                // It changed in the moment before the click.
                if alternative.is_none() && a.corrections && newest.summary != sent.summary {
                    state.note(&a, &newest);
                    last = &newest;
                    let update = Update::Correction;
                    jobs.push((
                        a.clone(),
                        Sent {
                            update,
                            ..newest.clone()
                        },
                    ));
                }
                let acted = match alternative {
                    Some(_) => Acted::Chosen,
                    None => Acted::Fired(last.summary.clone()),
                };
                state.acted(&entry.waiting, &a.name, acted);
            }
            self.inner
                .queue(ended(&entry.waiting, Ended::Fired, alternative));
        }
        self.inner.give_out();
        for (action, sent) in jobs {
            self.inner.submit(action, sent);
        }
        Ok(())
    }

    /// Let go of what is waiting.
    pub fn dismiss(&self, waiting_id: u64) -> Result<(), String> {
        {
            let mut state = lock(&self.inner.state);
            let i = state.find(waiting_id)?;
            let entry = state.waiting.remove(i).expect("just found");
            state.let_go(&entry);
            self.inner
                .queue(ended(&entry.waiting, Ended::Dismissed, None));
        }
        self.inner.give_out();
        Ok(())
    }

    /// Lapse everything that waits, now: nobody is left to click.
    pub fn lapse_all(&self) {
        {
            let mut state = lock(&self.inner.state);
            for entry in std::mem::take(&mut state.waiting) {
                state.let_go(&entry);
                self.inner.queue(ended(&entry.waiting, Ended::Lapsed, None));
            }
        }
        self.inner.give_out();
    }

    // Tests of actions

    /// Fire an action once with the plugin's example, and wait for the result.
    pub fn test_action(&self, plugin: &str, action: &str) -> Result<ActionResult, String> {
        let found = {
            let state = lock(&self.inner.state);
            let known = state.settings.plugins.get(plugin);
            let known = known.and_then(|p| p.actions.iter().find(|a| a.name == action));
            match known {
                Some(a) => a.clone(),
                None => {
                    let why = state
                        .problems
                        .iter()
                        .find(|p| p.plugin == plugin && p.action.as_deref() == Some(action));
                    return Err(match why {
                        Some(p) => format!("the action \"{action}\" has a mistake: {}", p.text),
                        None => format!("the {plugin} plugin has no action called \"{action}\""),
                    });
                }
            }
        };
        self.test_draft(plugin, &found)
    }

    /// The same for an action that has not been saved.
    pub fn test_draft(&self, plugin: &str, action: &Action) -> Result<ActionResult, String> {
        let info = self.inner.info(plugin)?;
        check(action, &info)?;
        let example = &info.example;
        let mut fields = example.fields.clone();
        // An action for one trigger is tried as if that trigger had been heard.
        for (name, value) in action.only.iter() {
            if fields.get(name).is_some() {
                fields.set(name, value.clone());
            }
        }
        let sent = Sent {
            at: now(),
            test: true,
            id: None,
            revision: 1,
            update: Update::New,
            settled: true,
            plugin: plugin.into(),
            kind: example.kind.clone(),
            summary: example.summary.clone(),
            confidence: confidence(example.confidence),
            heard: example.heard.clone(),
            start: example.start,
            end: example.end,
            fields,
            alternatives: Vec::new(),
        };
        let result = perform(action, &sent);
        self.inner.emit(What::Action(result.clone()));
        Ok(result)
    }

    // The settings

    /// Every plugin, on or off, with the fields its actions may use.
    pub fn plugins(&self) -> Vec<PluginInfo> {
        lock(&self.inner.plugins)
            .iter()
            .map(|s| (*s.info).clone())
            .collect()
    }

    /// The settings, with every plugin in them. What has a mistake is in
    /// [`Hub::problems`] instead.
    pub fn settings(&self) -> HubSettings {
        lock(&self.inner.state).settings.clone()
    }

    /// The mistakes in the settings as they are now.
    pub fn problems(&self) -> Vec<Problem> {
        lock(&self.inner.state).problems.clone()
    }

    /// Whether an action can work, without saving it.
    pub fn check_action(&self, plugin: &str, action: &Action) -> Result<(), String> {
        check(action, &*self.inner.info(plugin)?)
    }

    pub fn set_enabled(&self, plugin: &str, on: bool) -> Result<(), String> {
        self.inner.info(plugin)?;
        let _one = lock(&self.inner.changing);
        let was = lock(&self.inner.state).on(plugin);
        self.inner
            .change(|doc| settings_file::set_enabled(doc, plugin, on))?;
        if on && !was {
            // What was said before it was off is not what is being spoken of now.
            for s in lock(&self.inner.plugins).iter_mut() {
                if s.info.name == plugin {
                    s.plugin.reset();
                }
            }
        }
        if !on {
            self.inner.let_go_of(plugin);
        }
        Ok(())
    }

    /// Set all of a plugin's own settings. One left out has its default again.
    pub fn set_plugin_settings(&self, plugin: &str, settings: &Settings) -> Result<(), String> {
        let _one = lock(&self.inner.changing);
        self.inner.configure(plugin, settings)?;
        self.inner
            .change(|doc| settings_file::set_plugin(doc, plugin, settings))
            .inspect_err(|_| {
                // The file still has the old ones, so the plugin goes back to them.
                let _ = self.inner.load();
            })
    }

    /// Save an action: a new one, or in place of the one called `replaces`.
    pub fn save_action(
        &self,
        plugin: &str,
        replaces: Option<&str>,
        action: &Action,
    ) -> Result<(), String> {
        check(action, &*self.inner.info(plugin)?)?;
        let _one = lock(&self.inner.changing);
        let taken = replaces != Some(action.name.as_str())
            && lock(&self.inner.state)
                .settings
                .plugins
                .get(plugin)
                .is_some_and(|p| p.actions.iter().any(|a| a.name == action.name));
        if taken {
            return Err(format!(
                "there is already an action called \"{}\"",
                action.name
            ));
        }
        self.inner
            .change(|doc| settings_file::set_action(doc, plugin, replaces, action))
    }

    pub fn remove_action(&self, plugin: &str, name: &str) -> Result<(), String> {
        self.inner.info(plugin)?;
        let _one = lock(&self.inner.changing);
        self.inner
            .change(|doc| settings_file::remove_action(doc, plugin, name))
    }

    pub fn set_log(&self, log: &LogSettings) -> Result<(), String> {
        let _one = lock(&self.inner.changing);
        self.inner.change(|doc| settings_file::set_log(doc, log))
    }

    /// Read the settings again, after something else has changed the file.
    pub fn reload(&self) -> Result<(), String> {
        let _one = lock(&self.inner.changing);
        self.inner.load()
    }

    /// Wait until no action is running and every event has been given out. False if that
    /// took longer than `limit`.
    pub fn wait_idle(&self, limit: Duration) -> bool {
        let until = Instant::now() + limit;
        let mut lanes = lock(&self.inner.lanes);
        loop {
            if lanes.is_empty() {
                let out = lock(&self.inner.out);
                if !out.busy && out.queue.is_empty() {
                    return true;
                }
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            // The callback has no signal of its own, so look now and then.
            let (l, _) = self
                .inner
                .lanes_changed
                .wait_timeout(lanes, left.min(Duration::from_millis(20)))
                .unwrap_or_else(|e| e.into_inner());
            lanes = l;
        }
    }
}

impl Drop for Hub {
    fn drop(&mut self) {
        lock(&self.inner.state).over = true;
        self.inner.waiting_changed.notify_all();
    }
}

impl Sent {
    /// Take one of the alternatives; what it replaces becomes the first of them.
    fn pick(&mut self, n: usize) {
        let new = self.alternatives.remove(n);
        let old = Reading {
            summary: std::mem::replace(&mut self.summary, new.summary),
            fields: std::mem::replace(&mut self.fields, new.fields),
        };
        self.alternatives.insert(0, old);
    }
}

impl State {
    fn find(&self, waiting_id: u64) -> Result<usize, String> {
        self.waiting
            .iter()
            .position(|e| e.waiting.id == waiting_id)
            .ok_or_else(|| "it is no longer waiting".into())
    }

    /// Have a report wait for a click, for these actions: in place of the last report of the
    /// same detection, if that is waiting. The answer is the event that tells of it.
    fn wait(&mut self, sent: Sent, actions: Vec<Action>, lapse: Duration) -> Option<What> {
        let same = |e: &Entry| Some(e.waiting.detection) == sent.id;
        let known = self.waiting.iter().position(same);
        if actions.is_empty() {
            let over = self.waiting.remove(known?)?;
            return Some(ended(&over.waiting, Ended::Withdrawn, None));
        }
        let (id, lapses_at) = match known {
            Some(i) => {
                let w = &self.waiting[i].waiting;
                (w.id, w.lapses_at.clone())
            }
            None => {
                self.waits += 1;
                (self.waits, stamp(chrono::Local::now() + lapse))
            }
        };
        let waiting = Waiting {
            id,
            detection: sent.id.unwrap_or_default(),
            revision: sent.revision,
            settled: sent.settled,
            plugin: sent.plugin.clone(),
            summary: sent.summary.clone(),
            confidence: sent.confidence,
            heard: sent.heard.clone(),
            alternatives: sent
                .alternatives
                .iter()
                .map(|a| a.summary.clone())
                .collect(),
            actions: actions.iter().map(|a| a.name.clone()).collect(),
            lapses_at,
        };
        match known {
            Some(i) => {
                let e = &mut self.waiting[i];
                e.waiting = waiting.clone();
                e.shown.push(sent);
                e.actions = actions;
            }
            None => self.waiting.push_back(Entry {
                waiting: waiting.clone(),
                shown: vec![sent],
                actions,
                until: Instant::now() + lapse,
            }),
        }
        Some(What::Waiting(waiting))
    }

    fn on(&self, plugin: &str) -> bool {
        self.settings.plugins.get(plugin).is_none_or(|p| p.enabled)
    }

    /// Remember that an action is fired for this, for its quiet time.
    fn note(&mut self, a: &Action, sent: &Sent) {
        let id = (sent.plugin.clone(), a.name.clone());
        self.fired.insert((id, sent.summary.clone()), sent.end);
    }

    /// Remember what an action has done, while the detection may still change.
    fn acted(&mut self, w: &Waiting, action: &str, acted: Acted) {
        let open = self.open.values_mut();
        if let Some(open) = open.into_iter().find(|o| o.last.id == Some(w.detection)) {
            open.acted.insert(action.into(), acted);
        }
    }

    fn let_go(&mut self, entry: &Entry) {
        for a in &entry.actions {
            self.acted(&entry.waiting, &a.name, Acted::LetGo);
        }
    }

    /// What an action does about a report, and if nothing, why. `acted` is what it did about
    /// an earlier report of the same detection.
    fn decide(&self, a: &Action, sent: &Sent, acted: Option<&Acted>) -> (Does, Option<String>) {
        let id = (sent.plugin.clone(), a.name.clone());
        let nothing = |why: &str| (Does::Nothing, Some(why.to_string()));
        if self.broken.contains(&id) {
            return nothing("it has a mistake in its settings");
        }
        let not_for = a.only.iter().find_map(|(name, wanted)| {
            let matches = detail(sent, name).is_some_and(|v| {
                v == *wanted || v.to_string().to_lowercase() == wanted.to_string().to_lowercase()
            });
            (!matches).then(|| format!("only when {name} is {wanted}"))
        });
        let unsure = (a.fire == Fire::Above && sent.confidence < a.confidence)
            .then(|| format!("less sure than {}", a.confidence));
        match acted {
            Some(Acted::Fired(summary)) => {
                if *summary == sent.summary {
                    return (Does::Fired, None);
                }
                if !a.corrections {
                    return (Does::Fired, Some("its corrections are off".into()));
                }
                // What it was given is known to be wrong. Once this is settled there is
                // nothing better to wait for.
                return match not_for.or(unsure.filter(|_| !sent.settled)) {
                    Some(why) => (Does::Fired, Some(why)),
                    None => (Does::Correct, None),
                };
            }
            Some(Acted::Chosen) => return (Does::Fired, None),
            Some(Acted::LetGo) => return nothing("it was let go"),
            None => {}
        }
        if let Some(why) = not_for.or(unsure) {
            return (Does::Nothing, Some(why));
        }
        if let Some(last) = self.fired.get(&(id, sent.summary.clone())) {
            if sent.start >= *last && sent.start - last < a.quiet || sent.end == *last {
                return nothing("just fired for the same");
            }
        }
        if a.fire == Fire::Ask {
            let again = self.waiting.iter().any(|e| {
                Some(e.waiting.detection) != sent.id
                    && e.waiting.plugin == sent.plugin
                    && e.waiting.summary == sent.summary
                    && e.waiting.actions.contains(&a.name)
            });
            if again {
                return nothing("already waiting for a click");
            }
            return (Does::Wait, None);
        }
        (Does::Fire, None)
    }
}

fn ended(w: &Waiting, how: Ended, alternative: Option<usize>) -> What {
    What::WaitingEnded(WaitingEnded {
        id: w.id,
        detection: w.detection,
        how,
        alternative,
    })
}

/// Run an action now, on this thread.
fn perform(action: &Action, sent: &Sent) -> ActionResult {
    let started = Instant::now();
    let outcome = catch_unwind(AssertUnwindSafe(|| run(action, sent)));
    let (ok, result, reply) = match outcome {
        Ok(o) => (o.ok, o.result, o.reply),
        Err(_) => (
            false,
            "ExAuditu failed while running it".into(),
            String::new(),
        ),
    };
    ActionResult {
        detection: sent.id,
        revision: sent.revision,
        update: sent.update,
        plugin: sent.plugin.clone(),
        action: action.name.clone(),
        kind: action.kind,
        summary: sent.summary.clone(),
        ok,
        result,
        reply,
        ms: started.elapsed().as_millis() as u64,
        test: sent.test,
    }
}

impl Inner {
    fn info(&self, plugin: &str) -> Result<Arc<PluginInfo>, String> {
        lock(&self.plugins)
            .iter()
            .find(|s| s.info.name == plugin)
            .map(|s| s.info.clone())
            .ok_or_else(|| format!("there is no plugin called \"{plugin}\""))
    }

    // Events

    /// Give an event to the log and the callback. If the callback is busy, on this thread
    /// or another, it gets this one next; so events arrive one at a time and in order.
    fn emit(&self, what: What) {
        self.queue(what);
        self.give_out();
    }

    /// The first half of that, which may be done with `state` locked: then the events are in
    /// the order in which things happened. [`Inner::give_out`] must follow, with no lock held.
    fn queue(&self, what: What) {
        let event = Event::now(what);
        let mut out = lock(&self.out);
        let failed = match out.log.as_mut().map(|l| l.event(&event)) {
            Some(Err(e)) => Some(e),
            _ => None,
        };
        out.queue.push_back(event);
        if let Some(e) = failed {
            self.log_failed(&mut out, &e);
        }
    }

    fn give_out(&self) {
        let mut out = lock(&self.out);
        if out.busy {
            return;
        }
        out.busy = true;
        while let Some(event) = out.queue.pop_front() {
            drop(out);
            let _ = catch_unwind(AssertUnwindSafe(|| (self.callback)(&event)));
            out = lock(&self.out);
        }
        out.busy = false;
    }

    /// Say once in a session that the log cannot be written.
    fn log_failed(&self, out: &mut Out, e: &std::io::Error) {
        if !std::mem::replace(&mut out.log_failed, true) {
            out.queue.push_back(Event::now(What::Problem(Problem {
                plugin: String::new(),
                action: None,
                text: format!("the log cannot be written: {e}"),
            })));
        }
    }

    /// Write to the transcript, and say once if that fails.
    fn save(&self, write: impl FnOnce(&mut SessionLog, &LogSettings) -> std::io::Result<()>) {
        let settings = lock(&self.state).settings.log.clone();
        let failed = {
            let mut out = lock(&self.out);
            match out.log.as_mut().map(|l| write(l, &settings)) {
                Some(Err(e)) if !out.log_failed => {
                    out.log_failed = true;
                    Some(e)
                }
                _ => None,
            }
        };
        if let Some(e) = failed {
            self.emit(What::Problem(Problem {
                plugin: String::new(),
                action: None,
                text: format!("the transcript cannot be saved: {e}"),
            }));
        }
    }

    // Detections

    fn ask_plugins(self: &Arc<Self>, mut ask: impl FnMut(&mut dyn Plugin) -> Vec<Detection>) {
        let mut found = Vec::new();
        let mut problems = Vec::new();
        {
            let mut plugins = lock(&self.plugins);
            for slot in plugins.iter_mut() {
                if slot.set.is_none() || !lock(&self.state).on(&slot.info.name) {
                    continue;
                }
                match catch_unwind(AssertUnwindSafe(|| ask(&mut *slot.plugin))) {
                    Ok(d) => found.extend(d.into_iter().map(|d| (slot.info.clone(), d))),
                    Err(_) => {
                        // Better to forget the sermon so far than to stop hearing it.
                        let _ = catch_unwind(AssertUnwindSafe(|| slot.plugin.reset()));
                        problems.push(Problem {
                            plugin: slot.info.name.clone(),
                            action: None,
                            text: "the plugin failed, and has started afresh".into(),
                        });
                    }
                }
            }
        }
        for p in problems {
            let plugin = p.plugin.clone();
            self.emit(What::Problem(p));
            self.let_go_of(&plugin);
        }
        for (info, d) in found {
            self.detected(&info, d);
        }
    }

    /// A plugin no longer follows what it reported: none of it will be settled.
    fn let_go_of(self: &Arc<Self>, plugin: &str) {
        let open: Vec<(u64, Sent)> = {
            let state = lock(&self.state);
            let its = state.open.iter().filter(|((name, _), _)| name == plugin);
            its.map(|((_, number), o)| (*number, o.last.clone()))
                .collect()
        };
        for (number, last) in open {
            let gone = Sent {
                at: now(),
                settled: true,
                confidence: 0.0,
                ..last
            };
            self.reported(number, gone);
        }
    }

    fn detected(self: &Arc<Self>, info: &PluginInfo, d: Detection) {
        let reading = |fields: Fields| Reading {
            summary: fields
                .get(&info.label)
                .map(|v| v.to_string())
                .unwrap_or_default(),
            fields,
        };
        let sent = Sent {
            at: now(),
            test: false,
            id: None,
            revision: 1,
            update: Update::New,
            // Without a number, nothing more could be said of it.
            settled: d.settled || d.id == 0,
            plugin: info.name.clone(),
            kind: d.kind,
            summary: d.summary,
            confidence: confidence(d.confidence),
            heard: d.heard,
            start: d.start,
            end: d.end,
            fields: d.fields,
            alternatives: d.alternatives.into_iter().map(reading).collect(),
        };
        self.reported(d.id, sent);
    }

    /// A report of a detection: the first, or a later one under the plugin's same `number`.
    fn reported(self: &Arc<Self>, number: u64, mut sent: Sent) {
        let key = (sent.plugin.clone(), number);
        let mut fire = Vec::new();
        let mut decisions = Vec::new();
        {
            let mut state = lock(&self.state);
            let open = state.open.remove(&key);
            let withdrawn = number != 0 && sent.settled && sent.confidence == 0.0;
            if open.is_none() && withdrawn {
                // Nobody had heard of it.
                return;
            }
            let mut acted = HashMap::new();
            let mut update = Update::New;
            if let Some(open) = open {
                sent.id = open.last.id;
                sent.revision = open.last.revision + 1;
                update = match () {
                    _ if withdrawn => Update::Withdrawn,
                    _ if open.last.summary != sent.summary => Update::Correction,
                    _ => Update::Confidence,
                };
                acted = open.acted;
            } else {
                state.detections += 1;
                sent.id = Some(state.detections);
            }
            let actions = state
                .settings
                .plugins
                .get(&sent.plugin)
                .map(|p| p.actions.clone())
                .unwrap_or_default();
            let mut ask = Vec::new();
            for a in actions {
                let before = acted.get(&a.name);
                sent.update = match before {
                    Some(_) => Update::Correction,
                    None => Update::New,
                };
                let (does, why) = match (withdrawn, before) {
                    (true, Some(Acted::Fired(_) | Acted::Chosen)) => (Does::Fired, None),
                    (true, _) => (Does::Nothing, Some("it was nothing after all".into())),
                    _ => state.decide(&a, &sent, before),
                };
                decisions.push(Decision {
                    action: a.name.clone(),
                    does,
                    why,
                });
                match does {
                    Does::Fire | Does::Correct => {
                        state.note(&a, &sent);
                        acted.insert(a.name.clone(), Acted::Fired(sent.summary.clone()));
                        fire.push((a, sent.clone()));
                    }
                    Does::Wait => ask.push(a),
                    Does::Fired | Does::Nothing => {}
                }
            }
            sent.update = Update::New;
            if !sent.settled {
                let last = sent.clone();
                state.open.insert(key, Open { last, acted });
            }
            let s = sent.clone();
            self.queue(What::Detection(Found {
                id: s.id.unwrap_or_default(),
                revision: s.revision,
                update,
                settled: s.settled,
                plugin: s.plugin,
                kind: s.kind,
                summary: s.summary,
                confidence: s.confidence,
                heard: s.heard,
                start: s.start,
                end: s.end,
                fields: s.fields,
                alternatives: s.alternatives,
                no_action: decisions.iter().all(|d| d.does == Does::Nothing),
                actions: decisions,
            }));
            if let Some(event) = state.wait(sent, ask, self.lapse) {
                self.queue(event);
            }
        }
        self.waiting_changed.notify_all();
        self.give_out();
        for (a, sent) in fire {
            self.submit(a, sent);
        }
    }

    /// Lapse what has waited too long, until the hub is gone.
    fn watch(&self) {
        let mut state = lock(&self.state);
        while !state.over {
            // They all wait as long, so the first is the first to lapse.
            let Some(until) = state.waiting.front().map(|e| e.until) else {
                state = self
                    .waiting_changed
                    .wait(state)
                    .unwrap_or_else(|e| e.into_inner());
                continue;
            };
            let left = until.saturating_duration_since(Instant::now());
            if !left.is_zero() {
                let (s, _) = self
                    .waiting_changed
                    .wait_timeout(state, left)
                    .unwrap_or_else(|e| e.into_inner());
                state = s;
                continue;
            }
            let entry = state.waiting.pop_front().expect("just seen");
            state.let_go(&entry);
            self.queue(ended(&entry.waiting, Ended::Lapsed, None));
            drop(state);
            self.give_out();
            state = lock(&self.state);
        }
    }

    // Actions

    /// Run an action on a thread of its own, after any it is still busy with.
    fn submit(self: &Arc<Self>, action: Action, sent: Sent) {
        let id = (sent.plugin.clone(), action.name.clone());
        let refuse = |action: &Action, sent: &Sent, why: &str| {
            self.emit(What::Action(ActionResult {
                detection: sent.id,
                revision: sent.revision,
                update: sent.update,
                plugin: sent.plugin.clone(),
                action: action.name.clone(),
                kind: action.kind,
                summary: sent.summary.clone(),
                ok: false,
                result: why.into(),
                reply: String::new(),
                ms: 0,
                test: false,
            }))
        };
        let mut lanes = lock(&self.lanes);
        if let Some(lane) = lanes.get_mut(&id) {
            if lane.len() >= MOST_QUEUED {
                drop(lanes);
                refuse(
                    &action,
                    &sent,
                    "not run: it is still busy with those before",
                );
                return;
            }
            lane.push_back(Job { action, sent });
            return;
        }
        lanes.insert(id.clone(), VecDeque::from([Job { action, sent }]));
        drop(lanes);
        let me = self.clone();
        let lane = id.clone();
        let started = std::thread::Builder::new()
            .name("exauditu-action".into())
            .spawn(move || me.work(&lane));
        if let Err(e) = started {
            let jobs = lock(&self.lanes).remove(&id).unwrap_or_default();
            for j in jobs {
                refuse(&j.action, &j.sent, &format!("not run: {e}"));
            }
        }
    }

    /// Do an action's jobs in order, until there are none.
    fn work(&self, id: &ActionId) {
        loop {
            let job = {
                let mut lanes = lock(&self.lanes);
                match lanes.get_mut(id).and_then(VecDeque::pop_front) {
                    Some(job) => job,
                    None => {
                        lanes.remove(id);
                        self.lanes_changed.notify_all();
                        return;
                    }
                }
            };
            let result = perform(&job.action, &job.sent);
            self.emit(What::Action(result));
        }
    }

    // Settings

    /// Change the file, then use what it says. Call with `changing` held.
    fn change(
        &self,
        change: impl FnOnce(&mut toml_edit::DocumentMut) -> Result<(), String>,
    ) -> Result<(), String> {
        match &self.store {
            Store::File(path) => settings_file::edit(path, change)?,
            Store::Memory(text) => {
                let mut text = lock(text);
                *text = settings_file::edit_text(&text, change)?;
            }
        }
        self.load()
    }

    /// Give a plugin its settings.
    fn configure(&self, plugin: &str, settings: &Settings) -> Result<(), String> {
        let mut plugins = lock(&self.plugins);
        let slot = plugins
            .iter_mut()
            .find(|s| s.info.name == plugin)
            .ok_or_else(|| format!("there is no plugin called \"{plugin}\""))?;
        if slot.set.as_ref() != Some(settings) {
            slot.plugin.configure(settings)?;
            slot.set = Some(settings.clone());
            slot.info = Arc::new(with_common(slot.plugin.info()));
        }
        Ok(())
    }

    /// Read the settings and use them.
    fn load(&self) -> Result<(), String> {
        let text = match &self.store {
            Store::File(path) => settings_file::read(path)?,
            Store::Memory(text) => lock(text).clone(),
        };
        self.apply(&text)
    }

    fn apply(&self, text: &str) -> Result<(), String> {
        let doc = settings_file::parse(text)?;
        let (mut settings, mut problems) = read(&settings_file::to_json(doc.as_item()));
        let infos: Vec<String> = lock(&self.plugins)
            .iter()
            .map(|s| s.info.name.clone())
            .collect();
        for name in settings.plugins.keys() {
            if !infos.contains(name) {
                problems.push(Problem {
                    plugin: name.clone(),
                    action: None,
                    text: format!("there is no plugin called \"{name}\""),
                });
            }
        }
        settings.plugins.retain(|name, _| infos.contains(name));
        let mut broken = HashSet::new();
        for name in &infos {
            let set = settings.plugins.entry(name.clone()).or_default();
            if let Err(text) = self.configure(name, &set.settings) {
                problems.push(Problem {
                    plugin: name.clone(),
                    action: None,
                    text,
                });
            }
            let info = self.info(name)?;
            for a in &set.actions {
                if let Err(text) = check(a, &info) {
                    broken.insert((name.clone(), a.name.clone()));
                    problems.push(Problem {
                        plugin: name.clone(),
                        action: Some(a.name.clone()),
                        text,
                    });
                }
            }
        }
        let before = {
            let mut state = lock(&self.state);
            state.settings = settings;
            state.broken = broken;
            std::mem::replace(&mut state.problems, problems.clone())
        };
        for p in problems {
            if !before.contains(&p) {
                self.emit(What::Problem(p));
            }
        }
        Ok(())
    }
}
