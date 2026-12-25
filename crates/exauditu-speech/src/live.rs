//! Listening: sound in, events out.

use crate::audio::{self, Channel, Heard, Queue, Source};
use crate::engine::{join, Engine, EngineKind, Phrase, Update, Word, SAMPLE_RATE};
use anyhow::Result;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Something that happened, with when.
#[derive(Debug, Clone, Serialize)]
pub struct Event {
    /// Seconds since listening began, by the clock.
    pub elapsed: f64,
    /// Seconds of sound the engine has heard. Behind `elapsed` by how far it lags.
    pub heard: f64,
    #[serde(flatten)]
    pub what: What,
}

/// What happened. Times in it are in seconds of sound from the start.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum What {
    Started {
        engine: EngineKind,
        threads: usize,
        /// Why this engine, in one line.
        reason: String,
        source: String,
    },
    /// The phrase being spoken, all of it so far. It replaces the last with its number.
    Partial(Spoken),
    /// A phrase that is over and will not change.
    Final(Spoken),
    /// Words that will not change, each given once and in order. For whatever acts on what
    /// is said; to show it, [`What::Partial`] and [`What::Final`] are enough.
    Settled(Piece),
    /// The word being spoken now, as far as it has been heard, or None when nobody has gone on
    /// yet. It may still grow, "six" into "sixteen", and is given in [`What::Settled`] when it
    /// is whole. Given after each [`What::Settled`], and whenever the word changes.
    Next(Option<Piece>),
    /// The speaker has paused for a moment: enough for what is plainly complete.
    ShortPause,
    /// The speaker has paused, so what was said last is complete. Given once for each pause.
    Pause,
    Notice(Notice),
    /// How loud the sound coming in is, for a meter: the peak since the last, 0 to 1.
    /// About ten times a second.
    Level {
        peak: f32,
    },
    Stopped,
}

#[derive(Debug, Clone, Serialize)]
pub struct Spoken {
    pub phrase: u64,
    pub start: f64,
    pub end: f64,
    pub text: String,
    /// How many of the words, from the first, will not change.
    pub settled: usize,
    pub words: Vec<Word>,
}

/// A few words, with when they were said.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Piece {
    pub text: String,
    pub start: f64,
    pub end: f64,
}

/// Something a person should know.
#[derive(Debug, Clone, Serialize)]
pub struct Notice {
    pub code: NoticeCode,
    pub text: String,
}

impl Notice {
    pub fn new(code: NoticeCode, text: String) -> Self {
        Notice { code, text }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NoticeCode {
    /// The engine cannot keep up.
    Behind,
    /// Another engine has taken over.
    EngineChanged,
    /// Sound was left out to catch up.
    SoundDropped,
    DeviceLost,
    DeviceBack,
    StreamLost,
    StreamBack,
    /// The source failed.
    SourceFailed,
}

/// What to listen with.
pub struct Plan {
    pub engine: EngineKind,
    pub threads: usize,
    pub reason: String,
    /// What to change to if the engine falls behind. None when a person named the engine.
    pub fallback: Option<EngineKind>,
}

/// Listen until the source ends or `stop` is set. The engine is loaded first, so that no
/// sound is missed.
pub fn listen(
    plan: Plan,
    source: Source,
    channel: Channel,
    stop: Arc<AtomicBool>,
    on: &mut dyn FnMut(Event),
) -> Result<()> {
    let engine = crate::load(plan.engine, plan.threads)?;
    let (queue, name) = audio::start(source, channel, stop.clone())?;
    let threads = plan.threads;
    run(
        plan,
        engine,
        &mut |kind| crate::load(kind, threads),
        &queue,
        name,
        &stop,
        on,
    )
}

type Loader<'a> = dyn FnMut(EngineKind) -> Result<Box<dyn Engine>> + 'a;

fn run(
    mut plan: Plan,
    mut engine: Box<dyn Engine>,
    load: &mut Loader,
    queue: &Queue,
    source: String,
    stop: &AtomicBool,
    on: &mut dyn FnMut(Event),
) -> Result<()> {
    let begun = Instant::now();
    let mut samples = 0usize;
    let mut follow = Follower::default();
    let mut watch = Watch::default();
    let mut places = Places::new(0.0, 0);
    let mut say = |samples: usize, what: What| {
        on(Event {
            elapsed: round(begun.elapsed().as_secs_f64()),
            heard: round(seconds(samples)),
            what,
        })
    };
    say(
        0,
        What::Started {
            engine: plan.engine,
            threads: plan.threads,
            reason: plan.reason.clone(),
            source,
        },
    );
    let mut fault = None;
    let mut level = Instant::now();
    loop {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        if level.elapsed() >= LEVEL_EVERY {
            level = Instant::now();
            let peak = queue.take_peak();
            say(samples, What::Level { peak });
        }
        let updates = match queue.next() {
            Heard::Samples(x) => {
                let updates = engine.accept(&x)?;
                samples += x.len();
                places.fed += x.len();
                updates
            }
            Heard::LeftOut(n) => {
                // A silence, so that the words before and after are not run together.
                let updates = engine.accept(&vec![0.0; GAP * SAMPLE_RATE])?;
                samples += n;
                places.gap(GAP * SAMPLE_RATE, samples);
                let text = format!(
                    "{} was too far behind, so {:.0} seconds of sound were left out",
                    plan.engine,
                    seconds(n)
                );
                say(
                    samples,
                    What::Notice(Notice::new(NoticeCode::SoundDropped, text)),
                );
                updates
            }
            Heard::Notice(n) => {
                say(samples, What::Notice(n));
                continue;
            }
            Heard::End(e) => {
                fault = e;
                break;
            }
            Heard::Nothing => {
                // An input that was unplugged gives no silence to measure.
                if let Some(pause) = follow.silent() {
                    say(samples, pause);
                }
                continue;
            }
        };
        for u in updates {
            for what in follow.update(places.put(u)) {
                say(samples, what);
            }
        }
        if let Some(pause) = follow.paused(seconds(samples)) {
            say(samples, pause);
        }
        let behind = queue.behind();
        if !watch.behind(begun.elapsed().as_secs_f64(), behind) {
            continue;
        }
        let Some(next) = plan.fallback.take() else {
            let text = format!(
                "{} is {behind:.0} seconds behind the speaker: this computer cannot keep up with it",
                plan.engine
            );
            say(samples, What::Notice(Notice::new(NoticeCode::Behind, text)));
            continue;
        };
        match load(next) {
            Ok(new) => {
                for u in engine.finish()? {
                    for what in follow.update(places.put(u)) {
                        say(samples, what);
                    }
                }
                engine = new;
                places = Places::new(seconds(samples), follow.next_phrase);
                let text = format!(
                    "{} fell {behind:.0} seconds behind the speaker, so ExAuditu has changed to {next}, \
                     which is lighter",
                    plan.engine
                );
                plan.engine = next;
                say(
                    samples,
                    What::Notice(Notice::new(NoticeCode::EngineChanged, text)),
                );
            }
            Err(e) => {
                let text = format!(
                    "{} is {behind:.0} seconds behind the speaker, and {next} could not take over: {e:#}",
                    plan.engine
                );
                say(samples, What::Notice(Notice::new(NoticeCode::Behind, text)));
            }
        }
    }
    for u in engine.finish()? {
        for what in follow.update(places.put(u)) {
            say(samples, what);
        }
    }
    if let Some(pause) = follow.paused(f64::INFINITY) {
        say(samples, pause);
    }
    if let Some(e) = fault {
        let text = format!("The sound stopped: {e:#}");
        say(
            samples,
            What::Notice(Notice::new(NoticeCode::SourceFailed, text)),
        );
    }
    say(samples, What::Stopped);
    Ok(())
}

/// Between two levels. Sound often comes a tenth of a second at a time, so a little less.
const LEVEL_EVERY: Duration = Duration::from_millis(90);

fn seconds(samples: usize) -> f64 {
    samples as f64 / SAMPLE_RATE as f64
}

fn round(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

/// Seconds of silence put where sound was left out: enough to end the phrase.
const GAP: usize = 2;

/// Where what an engine says belongs in the whole. An engine counts from when it was
/// started, and knows nothing of sound that was left out.
struct Places {
    /// Samples the engine has been given.
    fed: usize,
    /// From this second of the engine's, add this many.
    add: Vec<(f64, f64)>,
    phrases: u64,
}

impl Places {
    fn new(since: f64, phrases: u64) -> Self {
        Places {
            fed: 0,
            add: vec![(0.0, since)],
            phrases,
        }
    }

    /// The engine was given `silence`, and what follows is at `now`.
    fn gap(&mut self, silence: usize, now: usize) {
        self.fed += silence;
        let engine = seconds(self.fed);
        self.add.push((engine, seconds(now) - engine));
        // What is said is never older than the last few.
        if self.add.len() > 8 {
            self.add.remove(0);
        }
    }

    fn time(&self, t: f64) -> f64 {
        let step = self.add.iter().rev().find(|(from, _)| t >= *from);
        round(t + step.unwrap_or(&self.add[0]).1)
    }

    fn put(&self, mut u: Update) -> Update {
        let (Update::Partial(p) | Update::Final(p)) = &mut u;
        p.id += self.phrases;
        for w in &mut p.words {
            // By its beginning, so that no word is stretched over a gap.
            let long = w.end - w.start;
            w.start = self.time(w.start);
            w.end = round(w.start + long);
        }
        u
    }
}

/// Notices an engine that has been behind for some time. A moment behind is nothing: other
/// programs start, and Whisper works in bursts.
#[derive(Default)]
struct Watch {
    from: Option<f64>,
}

/// Seconds behind that are too many, and how long it must last.
const BEHIND: f64 = 3.0;
const LASTING: f64 = 10.0;

impl Watch {
    /// Told the time and how far behind the engine is, says when to act. After that it
    /// starts afresh.
    fn behind(&mut self, now: f64, behind: f64) -> bool {
        if behind <= BEHIND {
            self.from = None;
            return false;
        }
        let from = *self.from.get_or_insert(now);
        if now - from < LASTING {
            return false;
        }
        // Not again for a minute, if nothing can be done about it.
        self.from = Some(now + 60.0 - LASTING);
        true
    }
}

/// With no new word for this many seconds, the speaker has paused.
const PAUSE: f64 = 2.5;
/// And for this many, for a moment. In 290 passages of 13 sermons, a named verse was never
/// added to after a pause this long. After 1.5 seconds it was.
const SHORT_PAUSE: f64 = 2.0;

/// Knows which words have been given out as settled.
#[derive(Default)]
struct Follower {
    /// The phrase being spoken, and how many of its words have been given.
    phrase: u64,
    given: usize,
    next_phrase: u64,
    /// When the last word given ended, and when it was given, until the pause after it has
    /// been told.
    last: Option<(f64, Instant)>,
    /// The short pause after it has been told.
    short_told: bool,
    /// The word being spoken, which has not been given. It is no pause while there is one.
    open: Option<Piece>,
}

impl Follower {
    fn update(&mut self, u: Update) -> Vec<What> {
        let (phrase, over) = match u {
            Update::Partial(p) => (p, false),
            Update::Final(p) => (p, true),
        };
        if phrase.id != self.phrase {
            (self.phrase, self.given) = (phrase.id, 0);
        }
        self.next_phrase = phrase.id + 1;
        let settled = if over {
            phrase.words.len()
        } else {
            phrase.settled.min(phrase.words.len())
        };
        let new = phrase.words.get(self.given..settled).unwrap_or_default();
        let piece = new.first().zip(new.last()).map(|(first, last)| Piece {
            text: join(new),
            start: first.start,
            end: last.end,
        });
        self.given = self.given.max(settled);
        let open = phrase.words.get(settled).map(|w| Piece {
            text: w.text.clone(),
            start: w.start,
            end: w.end,
        });
        let spoken = spoken(phrase, settled);
        let mut out = vec![if over {
            What::Final(spoken)
        } else {
            What::Partial(spoken)
        }];
        let changed = piece.is_some() || open != self.open;
        if let Some(piece) = piece {
            self.last = Some((piece.end, Instant::now()));
            self.short_told = false;
            out.push(What::Settled(piece));
        }
        if changed {
            out.push(What::Next(open.clone()));
            self.open = open;
        }
        out
    }

    /// The pause that has just come to be, if any, now that this much sound has been heard.
    fn paused(&mut self, heard: f64) -> Option<What> {
        match self.open {
            Some(_) => None,
            None => self.quiet(heard - self.last?.0),
        }
    }

    /// The same by the clock, when no sound comes in.
    fn silent(&mut self) -> Option<What> {
        // The engine cannot finish a word without more sound, so an open one is no matter.
        self.quiet(self.last?.1.elapsed().as_secs_f64())
    }

    /// Each pause is told once.
    fn quiet(&mut self, seconds: f64) -> Option<What> {
        if seconds >= PAUSE {
            self.last = None;
            return Some(What::Pause);
        }
        let short = seconds >= SHORT_PAUSE && !self.short_told;
        self.short_told |= short;
        short.then_some(What::ShortPause)
    }
}

fn spoken(p: Phrase, settled: usize) -> Spoken {
    Spoken {
        phrase: p.id,
        start: p.start(),
        end: p.end(),
        text: p.text(),
        settled,
        words: p.words,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(text: &str, start: f64) -> Word {
        Word {
            text: text.into(),
            start,
            end: start + 0.3,
        }
    }

    /// A line of words, one every 0.4 seconds.
    fn line(id: u64, from: f64, text: &str, settled: usize) -> Phrase {
        let words = text.split(' ').enumerate();
        Phrase {
            id,
            words: words.map(|(i, w)| word(w, from + 0.4 * i as f64)).collect(),
            settled,
        }
    }

    fn settled(events: &[What]) -> Option<(&str, f64, f64)> {
        events.iter().find_map(|e| match e {
            What::Settled(p) => Some((p.text.as_str(), p.start, p.end)),
            _ => None,
        })
    }

    #[test]
    fn each_word_is_given_once_and_only_when_settled() {
        let mut f = Follower::default();
        let got = f.update(Update::Partial(line(0, 0.0, "turn to", 0)));
        assert!(matches!(&got[..], [What::Partial(_), What::Next(Some(w))] if w.text == "turn"));
        let got = f.update(Update::Partial(line(0, 0.0, "turn to John three", 2)));
        assert_eq!(settled(&got), Some(("turn to", 0.0, 0.7)));
        let got = f.update(Update::Partial(line(0, 0.0, "turn to John three", 2)));
        assert_eq!(settled(&got), None);
        // Punctuation that came late goes back against its word.
        let got = f.update(Update::Final(line(0, 0.0, "turn to John three .", 2)));
        assert!(matches!(got[0], What::Final(_)));
        assert_eq!(settled(&got).unwrap().0, "John three.");
        // The next phrase begins again, and a final may come with no partial before it.
        let got = f.update(Update::Final(line(1, 3.0, "Verse 16.", 0)));
        assert_eq!(settled(&got).unwrap().0, "Verse 16.");
    }

    #[test]
    fn a_word_being_spoken_is_no_pause() {
        let mut f = Follower::default();
        // "three" ends at 0.7. "Sixteen" comes two and a half seconds later.
        f.update(Update::Partial(line(0, 0.0, "John three", 2)));
        assert!(matches!(f.paused(2.8), Some(What::ShortPause)));
        let mut p = line(0, 0.0, "John three six", 2);
        p.words[2] = word("six", 3.0);
        let got = f.update(Update::Partial(p.clone()));
        assert!(matches!(&got[..], [What::Partial(_), What::Next(Some(w))] if w.text == "six"));
        assert!(f.paused(3.4).is_none());
        // The same again says nothing new.
        assert_eq!(f.update(Update::Partial(p.clone())).len(), 1);
        p.words[2].text = "sixteen".into();
        p.settled = 3;
        let got = f.update(Update::Partial(p));
        assert_eq!(settled(&got).unwrap().0, "sixteen");
        assert!(f.paused(5.0).is_none());
        assert!(matches!(f.paused(5.8), Some(What::Pause)));
    }

    #[test]
    fn each_pause_is_told_once() {
        let mut f = Follower::default();
        assert!(f.paused(9.0).is_none() && f.silent().is_none());
        // The last word ends at 1.1.
        f.update(Update::Partial(line(0, 0.0, "read Romans eight", 3)));
        assert!(f.paused(3.0).is_none());
        assert!(matches!(f.paused(3.2), Some(What::ShortPause)));
        assert!(f.paused(3.5).is_none());
        assert!(matches!(f.paused(3.7), Some(What::Pause)));
        assert!(f.paused(9.0).is_none());
        f.update(Update::Final(line(1, 9.0, "Amen.", 1)));
        assert!(f.silent().is_none());
        // At the end, whatever was said last is complete.
        assert!(matches!(f.paused(f64::INFINITY), Some(What::Pause)));
        f.last = Instant::now()
            .checked_sub(Duration::from_secs(3))
            .map(|t| (9.0, t));
        assert!(matches!(f.silent(), Some(What::Pause)));
        assert!(f.silent().is_none());
    }

    #[test]
    fn times_go_on_past_sound_that_was_left_out() {
        let at = |p: &Places, t| {
            let Update::Final(p) = p.put(Update::Final(line(3, t, "Amen", 1))) else {
                unreachable!()
            };
            (p.id, p.words[0].start)
        };
        let mut p = Places::new(100.0, 5);
        p.fed = 10 * SAMPLE_RATE;
        assert_eq!(at(&p, 9.0), (8, 109.0));
        // Thirty seconds are left out, and two of silence put in.
        p.gap(2 * SAMPLE_RATE, 140 * SAMPLE_RATE);
        assert_eq!(at(&p, 9.0), (8, 109.0));
        assert_eq!(at(&p, 12.5), (8, 140.5));
    }

    #[test]
    fn a_passing_delay_is_nothing_and_a_lasting_one_is_acted_on() {
        let mut w = Watch::default();
        assert!(!w.behind(0.0, 5.0) && !w.behind(9.0, 5.0));
        assert!(!w.behind(9.5, 1.0));
        assert!(!w.behind(10.5, 5.0) && !w.behind(20.0, 5.0));
        assert!(w.behind(20.5, 5.0));
        assert!(!w.behind(60.0, 5.0) && w.behind(81.0, 5.0));
    }

    /// Says one word for each second of sound, and takes a set time over it.
    struct Pretend {
        word: &'static str,
        takes: f64,
        heard: usize,
        phrase: u64,
    }

    impl Engine for Pretend {
        fn accept(&mut self, samples: &[f32]) -> Result<Vec<Update>> {
            std::thread::sleep(std::time::Duration::from_secs_f64(self.takes));
            let at = seconds(self.heard);
            self.heard += samples.len();
            self.phrase += 1;
            Ok(vec![Update::Final(Phrase {
                id: self.phrase - 1,
                words: vec![word(self.word, at)],
                settled: 1,
            })])
        }
        fn finish(&mut self) -> Result<Vec<Update>> {
            Ok(Vec::new())
        }
    }

    fn pretend(word: &'static str, takes: f64) -> Box<dyn Engine> {
        Box::new(Pretend {
            word,
            takes,
            heard: 0,
            phrase: 0,
        })
    }

    fn plan(fallback: Option<EngineKind>) -> Plan {
        Plan {
            engine: EngineKind::Nemotron,
            threads: 1,
            reason: String::new(),
            fallback,
        }
    }

    /// Twenty seconds of a speaker, with the first engine far behind from the start.
    fn slow(fallback: Option<EngineKind>) -> Vec<What> {
        let queue = Queue::new(true);
        queue.push(vec![0.0; SAMPLE_RATE]);
        let mut watch_from = Vec::new();
        let mut loaded = 0;
        std::thread::scope(|s| {
            s.spawn(|| {
                for _ in 0..140 {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                    queue.push(vec![0.0; SAMPLE_RATE / 10]);
                }
                queue.end(None);
            });
            run(
                plan(fallback),
                pretend("slow", 0.35),
                &mut |kind| {
                    assert_eq!(kind, EngineKind::Zipformer);
                    loaded += 1;
                    Ok(pretend("quick", 0.0))
                },
                &queue,
                "test".into(),
                &AtomicBool::new(false),
                &mut |e| watch_from.push(e.what),
            )
            .unwrap();
        });
        assert_eq!(loaded, usize::from(fallback.is_some()));
        watch_from
    }

    #[test]
    fn an_engine_that_falls_behind_is_replaced() {
        let events = slow(Some(EngineKind::Zipformer));
        let changed: Vec<usize> = events
            .iter()
            .enumerate()
            .filter(|(_, e)| matches!(e, What::Notice(n) if n.code == NoticeCode::EngineChanged))
            .map(|(i, _)| i)
            .collect();
        assert_eq!(changed.len(), 1);
        let words: Vec<(u64, f64, &str)> = events
            .iter()
            .filter_map(|e| match e {
                What::Final(s) => Some((s.phrase, s.start, s.text.as_str())),
                _ => None,
            })
            .collect();
        assert!(words.first().unwrap().2 == "slow" && words.last().unwrap().2 == "quick");
        // One phrase after another, and time goes on, across the change.
        assert!(words
            .windows(2)
            .all(|w| w[1].0 == w[0].0 + 1 && w[1].1 > w[0].1));
        assert!(matches!(events.last(), Some(What::Stopped)));
        // The meter moves all the while, though the engine is slow.
        let levels = events.iter().filter(|e| matches!(e, What::Level { .. }));
        assert!(levels.count() >= 30);
    }

    #[test]
    fn an_engine_a_person_named_is_kept() {
        let events = slow(None);
        let codes: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                What::Notice(n) => Some(n.code),
                _ => None,
            })
            .collect();
        assert_eq!(codes, [NoticeCode::Behind]);
    }

    #[test]
    fn events_as_json() {
        let got = Follower::default().update(Update::Final(line(0, 0.0, "John three sixteen.", 3)));
        let spoken = serde_json::to_value(Event {
            elapsed: 1.5,
            heard: 1.25,
            what: got.into_iter().next().unwrap(),
        })
        .unwrap();
        assert_eq!(spoken["type"], "final");
        assert_eq!(spoken["elapsed"], 1.5);
        assert_eq!(spoken["text"], "John three sixteen.");
        assert_eq!(spoken["words"][0]["text"], "John");
    }
}
