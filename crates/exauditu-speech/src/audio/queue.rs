//! Sound waiting for the engine.

use crate::engine::SAMPLE_RATE;
use crate::live::Notice;
use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// What comes out of a [`Queue`].
#[derive(Debug)]
pub enum Heard {
    Samples(Vec<f32>),
    /// This many samples were left out here, because the engine was too far behind.
    LeftOut(usize),
    /// Something the listener should know: the device has gone, or is back.
    Notice(Notice),
    /// The sound is over, with the reason if it was a fault.
    End(Option<anyhow::Error>),
    /// Nothing for a while.
    Nothing,
}

/// The most sound kept waiting from a live source, in seconds: words this late are of no
/// use, and memory must not grow. Beyond it all but the newest is left out, so that there
/// is one gap and then the present again, not a word missing here and there for ever.
const MOST_WAITING: usize = 30;
const KEPT: usize = 3;
/// The most kept waiting from a source that can wait.
const READ_AHEAD: usize = 5;

/// Between the thread that takes sound in and the one that runs the engine.
pub struct Queue {
    live: bool,
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    waiting: VecDeque<Heard>,
    /// Samples waiting, and taken in from the start.
    samples: usize,
    taken_in: usize,
    begun: Option<Instant>,
    /// The loudest sample taken in since the level was last asked for.
    peak: f32,
    ended: bool,
}

impl State {
    /// Leave out the oldest sound, to have only a little when `more` is added.
    fn leave_out(&mut self, more: usize) {
        let (mut gone, mut place) = (0, 0);
        while self.samples + more > KEPT * SAMPLE_RATE {
            let oldest = self
                .waiting
                .iter()
                .position(|h| matches!(h, Heard::Samples(_)));
            let Some(i) = oldest else { break };
            if let Some(Heard::Samples(x)) = self.waiting.remove(i) {
                self.samples -= x.len();
                gone += x.len();
                place = i;
            }
        }
        self.waiting.insert(place, Heard::LeftOut(gone));
    }
}

impl Queue {
    /// `live`: the source does not wait, so sound may have to be dropped.
    pub fn new(live: bool) -> Self {
        Queue {
            live,
            state: Mutex::default(),
            changed: Condvar::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn push(&self, samples: Vec<f32>) {
        if samples.is_empty() {
            return;
        }
        let mut s = self.lock();
        s.begun.get_or_insert_with(Instant::now);
        if self.live {
            if s.samples + samples.len() > MOST_WAITING * SAMPLE_RATE {
                s.leave_out(samples.len());
            }
        } else {
            while s.samples > READ_AHEAD * SAMPLE_RATE && !s.ended {
                s = self.changed.wait(s).unwrap_or_else(|e| e.into_inner());
            }
        }
        s.peak = samples.iter().fold(s.peak, |p, x| p.max(x.abs()));
        s.samples += samples.len();
        s.taken_in += samples.len();
        s.waiting.push_back(Heard::Samples(samples));
        self.changed.notify_all();
    }

    pub fn notice(&self, notice: Notice) {
        self.lock().waiting.push_back(Heard::Notice(notice));
        self.changed.notify_all();
    }

    pub fn end(&self, fault: Option<anyhow::Error>) {
        let mut s = self.lock();
        s.ended = true;
        s.waiting.push_back(Heard::End(fault));
        self.changed.notify_all();
    }

    /// The next thing heard, after waiting a little for it.
    pub fn next(&self) -> Heard {
        let mut s = self.lock();
        if s.waiting.is_empty() {
            let wait = Duration::from_millis(200);
            s = self
                .changed
                .wait_timeout(s, wait)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        let next = s.waiting.pop_front().unwrap_or(Heard::Nothing);
        if let Heard::Samples(x) = &next {
            s.samples -= x.len();
        }
        self.changed.notify_all();
        next
    }

    /// How far the engine is behind the speaker, in seconds. A file read faster than it
    /// would be spoken is never behind, however much of it is waiting.
    pub fn behind(&self) -> f64 {
        let s = self.lock();
        let rate = SAMPLE_RATE as f64;
        let taken_in = s.taken_in as f64 / rate;
        let spoken = s
            .begun
            .map_or(0.0, |b| b.elapsed().as_secs_f64())
            .min(taken_in);
        (spoken - (s.taken_in - s.samples) as f64 / rate).max(0.0)
    }

    /// The loudest sound taken in since this was last asked, 0 to 1. It is of what is
    /// being said now, however far behind the engine is.
    pub fn take_peak(&self) -> f32 {
        std::mem::take(&mut self.lock().peak).min(1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_live_source_leaves_out_all_but_the_newest() {
        let q = Queue::new(true);
        for i in 0..31 {
            q.push(vec![i as f32; SAMPLE_RATE]);
        }
        assert!(matches!(q.next(), Heard::LeftOut(n) if n == 28 * SAMPLE_RATE));
        for i in 28..31 {
            assert!(matches!(q.next(), Heard::Samples(x) if x[0] == i as f32));
        }
        assert!(matches!(q.next(), Heard::Nothing));
    }

    #[test]
    fn a_file_waits_for_the_engine() {
        let q = std::sync::Arc::new(Queue::new(false));
        let from = q.clone();
        let reader = std::thread::spawn(move || {
            for i in 0..20 {
                from.push(vec![i as f32; SAMPLE_RATE]);
            }
            from.end(None);
        });
        let mut got = Vec::new();
        loop {
            // Twenty seconds arrive in a moment, but nobody has spoken for that long.
            assert!(q.behind() < 1.0);
            match q.next() {
                Heard::Samples(x) => got.push(x[0]),
                Heard::End(None) => break,
                _ => (),
            }
        }
        assert_eq!(got, (0..20).map(|i| i as f32).collect::<Vec<_>>());
        reader.join().unwrap();
    }
}
