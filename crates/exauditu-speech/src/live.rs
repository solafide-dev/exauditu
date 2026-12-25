//! Listening: sound in, events out.

use crate::audio::{self, Channel, Heard, Queue, Source};
use crate::engine::{Engine, EngineKind, Phrase, Update, Word, SAMPLE_RATE};
use anyhow::Result;
use exauditu_scripture::{BibleText, Detector, Kind, Point, Reference, Session, TimedSegment};
use serde::Serialize;
use std::collections::VecDeque;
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
    /// A Bible reference. The same `id` again is a correction of it.
    Reference(Found),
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

/// How sure it is that a reference has been heard to its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Right if nothing more is said: "John 3" may yet be "John 3:16".
    Early,
    /// The phrase went on to something else, so this is the reference.
    Certain,
    /// The words that followed showed it was none.
    Withdrawn,
}

#[derive(Debug, Clone, Serialize)]
pub struct Found {
    pub id: u64,
    pub state: State,
    /// As it is written: "John 3:16-18".
    pub reference: String,
    pub book: String,
    /// 1 is Genesis, 66 Revelation.
    pub book_number: usize,
    pub from: Point,
    pub to: Point,
    /// More verses, when a list was named: the 18 of "John 3:16, 18".
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub also: Vec<Point>,
    pub kind: Kind,
    pub confidence: f32,
    /// The words it was found in.
    pub text: String,
    pub start: f64,
    pub end: f64,
    /// Other passages a bare "verse 17" may mean, the likeliest first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub alternatives: Vec<String>,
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
    let mut follow = Follower::new();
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
            Heard::Nothing => continue,
        };
        for u in updates {
            for what in follow.update(places.put(u), seconds(samples)) {
                say(samples, what);
            }
        }
        for what in follow.quiet(seconds(samples)) {
            say(samples, what);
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
                    for what in follow.update(places.put(u), seconds(samples)) {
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
        for what in follow.update(places.put(u), seconds(samples)) {
            say(samples, what);
        }
    }
    for what in follow.finish() {
        say(samples, what);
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

/// With no new word for this long, a reference is taken to be over.
const QUIET: f64 = 2.5;
/// A word the engine may still add to is used for an early answer once this old, by when
/// it rarely does ("six" that becomes "sixteen").
const LIKELY_WHOLE: f64 = 0.3;

/// "Twenty" is as likely as not the start of "twenty four", which would show a wrong verse
/// for a moment. An answer that ends with such a word waits this long for the rest.
const MORE_TO_COME: f64 = 0.9;

fn may_go_on(word: &str, book: usize) -> bool {
    const PSALMS: usize = 19;
    let word = word
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase();
    match word.as_str() {
        "twenty" | "thirty" | "forty" | "fifty" | "sixty" | "seventy" | "eighty" | "ninety"
        | "hundred" => true,
        // "Psalm one", "nineteen".
        "one" => book == PSALMS,
        _ => false,
    }
}

/// Whisper writes "Proverbs..." when the speaker stops for a moment before "28:13". The
/// dots are not the end of anything.
fn for_detector(word: &str) -> &str {
    word.trim_end_matches("...").trim_end_matches('\u{2026}')
}

/// Follows the transcript with the reference detector.
struct Follower {
    session: Session,
    /// The phrase being spoken, and how many of its words the detector has.
    phrase: u64,
    given: usize,
    next_phrase: u64,
    /// The last words given: where each is in the session's text, and when it was said.
    places: VecDeque<(usize, usize, f64, f64)>,
    length: usize,
    /// When the last word given ended, until a silence after it has been dealt with.
    last: Option<f64>,
    /// An early answer is waiting to see whether its last number goes on.
    waiting: bool,
    /// References given early and not yet certain.
    early: Vec<Found>,
    early_places: Vec<(usize, usize)>,
    next_id: u64,
}

impl Follower {
    fn new() -> Self {
        Follower {
            session: Detector::default().with_bible(BibleText::bsb()).session(),
            phrase: 0,
            given: 0,
            next_phrase: 0,
            places: VecDeque::new(),
            length: 0,
            last: None,
            waiting: false,
            early: Vec::new(),
            early_places: Vec::new(),
            next_id: 0,
        }
    }

    fn update(&mut self, u: Update, heard: f64) -> Vec<What> {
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
            phrase.settled
        };
        let mut out = Vec::new();
        let mut certain = Vec::new();
        for w in phrase.words.iter().take(settled).skip(self.given) {
            let piece = self.place(w);
            certain.extend(self.session.push(&piece));
            self.last = Some(w.end);
        }
        self.given = self.given.max(settled);
        let tail = phrase
            .words
            .get(settled)
            .filter(|w| heard - w.end >= LIKELY_WHOLE)
            .cloned();
        let spoken = spoken(phrase, settled);
        out.push(if over {
            What::Final(spoken)
        } else {
            What::Partial(spoken)
        });
        self.report(certain, tail.as_ref(), heard, &mut out);
        out
    }

    /// Nothing new was said. After a while, what is held is settled.
    fn quiet(&mut self, heard: f64) -> Vec<What> {
        let mut out = Vec::new();
        if self.last.is_some_and(|end| heard - end >= QUIET) {
            self.last = None;
            let certain = self.session.flush();
            self.report(certain, None, heard, &mut out);
        } else if self.waiting {
            self.report(Vec::new(), None, heard, &mut out);
        }
        out
    }

    fn finish(&mut self) -> Vec<What> {
        self.quiet(f64::INFINITY)
    }

    /// Remember where a word goes in the session's text.
    fn place(&mut self, w: &Word) -> TimedSegment {
        let text = for_detector(&w.text);
        let start = if self.length == 0 { 0 } else { self.length + 1 };
        self.length = start + text.len();
        self.places.push_back((start, self.length, w.start, w.end));
        if self.places.len() > 400 {
            self.places.pop_front();
        }
        TimedSegment {
            start: w.start,
            text: text.to_string(),
        }
    }

    fn report(
        &mut self,
        certain: Vec<Reference>,
        tail: Option<&Word>,
        heard: f64,
        out: &mut Vec<What>,
    ) {
        self.waiting = false;
        let segment = tail.map(|w| TimedSegment {
            start: w.start,
            text: for_detector(&w.text).to_string(),
        });
        let early = self.session.preview(segment.as_ref());
        let mut old: Vec<_> = std::mem::take(&mut self.early)
            .into_iter()
            .zip(std::mem::take(&mut self.early_places))
            .collect();
        let certain = certain.into_iter().map(|r| (r, State::Certain));
        for (r, state) in certain.chain(early.into_iter().map(|r| (r, State::Early))) {
            let place = (r.start, r.end);
            let before = old
                .iter()
                .position(|(_, (start, end))| r.start < *end && *start < r.end)
                .map(|i| old.remove(i).0);
            let id = before.as_ref().map_or(self.next_id, |b| b.id);
            let found = self.found(r, id, state, tail);
            let last_word = found.text.rsplit(' ').next().unwrap_or_default();
            if state == State::Early
                && heard - found.end < MORE_TO_COME
                && may_go_on(last_word, found.book_number)
            {
                // Leave what was shown as it is.
                self.waiting = true;
                if let Some(b) = before {
                    self.early.push(b);
                    self.early_places.push(place);
                }
                continue;
            }
            let news = before.is_none_or(|b| {
                state == State::Certain
                    || b.reference != found.reference
                    || b.alternatives != found.alternatives
            });
            self.next_id = self.next_id.max(id + 1);
            if state == State::Early {
                self.early.push(found.clone());
                self.early_places.push(place);
            }
            if news {
                out.push(What::Reference(found));
            }
        }
        for (mut gone, _) in old {
            gone.state = State::Withdrawn;
            out.push(What::Reference(gone));
        }
    }

    fn found(&self, r: Reference, id: u64, state: State, tail: Option<&Word>) -> Found {
        let within = self.places.iter().filter(|p| r.start < p.1 && p.0 < r.end);
        let end = if r.end > self.length {
            tail.map(|w| w.end)
        } else {
            within.clone().next_back().map(|p| p.3)
        };
        let start = r.time.unwrap_or(0.0);
        Found {
            id,
            state,
            reference: r.reference,
            book: r.book,
            book_number: r.book_number,
            from: r.start_point,
            to: r.end_point,
            also: r.extra,
            kind: r.kind,
            confidence: (r.confidence * 100.0).round() / 100.0,
            text: r.text.replace('\n', " "),
            start,
            end: end.unwrap_or(start),
            alternatives: r.alternatives.into_iter().map(|a| a.reference).collect(),
        }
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

    fn found(events: &[What]) -> Vec<(u64, State, &str)> {
        events
            .iter()
            .filter_map(|e| match e {
                What::Reference(f) => Some((f.id, f.state, f.reference.as_str())),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_reference_is_given_early_then_corrected_then_certain() {
        let mut f = Follower::new();
        let got = f.update(Update::Partial(line(0, 0.0, "turn to John three", 4)), 1.6);
        assert_eq!(found(&got), [(0, State::Early, "John 3")]);
        let got = f.update(
            Update::Partial(line(0, 0.0, "turn to John three sixteen", 5)),
            2.2,
        );
        assert_eq!(found(&got), [(0, State::Early, "John 3:16")]);
        // Nothing changed, so nothing is said again.
        let got = f.update(
            Update::Partial(line(0, 0.0, "turn to John three sixteen", 5)),
            2.4,
        );
        assert_eq!(found(&got), []);
        let got = f.update(
            Update::Partial(line(0, 0.0, "turn to John three sixteen it says", 7)),
            3.0,
        );
        assert_eq!(found(&got), [(0, State::Certain, "John 3:16")]);
        let Some(What::Reference(r)) = got.last() else {
            panic!()
        };
        assert_eq!((r.text.as_str(), r.start), ("John three sixteen", 0.8));
        assert!((r.end - 1.9).abs() < 1e-9);
    }

    #[test]
    fn a_silence_settles_what_is_held() {
        let mut f = Follower::new();
        f.update(Update::Partial(line(0, 0.0, "read Romans eight", 3)), 1.2);
        assert!(f.quiet(2.0).is_empty());
        let got = f.quiet(4.0);
        assert_eq!(found(&got), [(0, State::Certain, "Romans 8")]);
        assert!(f.quiet(9.0).is_empty());
        let got = f.update(Update::Final(line(1, 9.0, "verse twenty eight.", 3)), 10.5);
        assert_eq!(found(&got), [(1, State::Certain, "Romans 8:28")]);
    }

    #[test]
    fn a_pause_written_as_dots() {
        let mut f = Follower::new();
        f.update(Update::Final(line(0, 0.0, "So Proverbs...", 2)), 1.2);
        let got = f.update(Update::Final(line(1, 2.0, "2813 says", 2)), 3.2);
        assert_eq!(found(&got), [(0, State::Certain, "Proverbs 28:13")]);
        let mut f = Follower::new();
        let first = f.update(Update::Final(line(0, 0.0, "a distant mark...", 3)), 1.6);
        let then = f.update(Update::Final(line(1, 2.0, "One arrow flew.", 3)), 3.6);
        assert_eq!(
            (found(&first), found(&then), found(&f.finish())),
            Default::default()
        );
    }

    #[test]
    fn a_wrong_early_answer_is_withdrawn() {
        let mut f = Follower::new();
        let got = f.update(Update::Partial(line(0, 0.0, "John three", 2)), 1.0);
        assert_eq!(found(&got), [(0, State::Early, "John 3")]);
        let got = f.update(
            Update::Partial(line(0, 0.0, "John three verse ninety nine is not", 7)),
            3.0,
        );
        assert_eq!(found(&got), [(0, State::Withdrawn, "John 3")]);
    }

    #[test]
    fn a_word_that_may_grow_is_used_only_when_old_enough() {
        let mut f = Follower::new();
        // "sixteen" ends at 1.1.
        let got = f.update(Update::Partial(line(0, 0.0, "John three sixteen", 2)), 1.2);
        assert_eq!(found(&got), [(0, State::Early, "John 3")]);
        let got = f.update(Update::Partial(line(0, 0.0, "John three sixteen", 2)), 1.5);
        assert_eq!(found(&got), [(0, State::Early, "John 3:16")]);
    }

    #[test]
    fn a_number_that_may_go_on_is_waited_for() {
        let mut f = Follower::new();
        let got = f.update(Update::Partial(line(0, 0.0, "John three", 2)), 0.8);
        assert_eq!(found(&got), [(0, State::Early, "John 3")]);
        // "twenty" ends at 1.1.
        let got = f.update(Update::Partial(line(0, 0.0, "John three twenty", 3)), 1.5);
        assert_eq!(found(&got), []);
        assert_eq!(found(&f.quiet(1.6)), []);
        let mut g = Follower::new();
        g.update(Update::Partial(line(0, 0.0, "John three twenty", 3)), 1.5);
        let got = g.update(
            Update::Partial(line(0, 0.0, "John three twenty one", 4)),
            2.0,
        );
        assert_eq!(found(&got), [(0, State::Early, "John 3:21")]);
        // Nothing followed, so it was twenty.
        assert_eq!(found(&f.quiet(2.1)), [(0, State::Early, "John 3:20")]);
        assert_eq!(found(&f.quiet(2.2)), []);
        assert_eq!(found(&f.quiet(4.0)), [(0, State::Certain, "John 3:20")]);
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
        let mut f = Follower::new();
        let mut got = f.update(Update::Final(line(0, 0.0, "John three sixteen.", 3)), 1.6);
        let json = |what| {
            serde_json::to_value(Event {
                elapsed: 1.5,
                heard: 1.25,
                what,
            })
            .unwrap()
        };
        let reference = json(got.pop().unwrap());
        assert_eq!(reference["type"], "reference");
        assert_eq!(reference["state"], "certain");
        assert_eq!(
            reference["from"],
            serde_json::json!({"chapter": 3, "verse": 16})
        );
        assert_eq!(reference["elapsed"], 1.5);
        let spoken = json(got.pop().unwrap());
        assert_eq!(spoken["type"], "final");
        assert_eq!(spoken["text"], "John three sixteen.");
        assert_eq!(spoken["words"][0]["text"], "John");
    }
}
