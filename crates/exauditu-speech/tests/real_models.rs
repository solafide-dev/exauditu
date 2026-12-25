//! The real engines on a real recording. Marked, because it needs the models (fetch them
//! with `exauditu models fetch`) and a recording of your own with a Bible reference in it:
//!
//!     EXAUDITU_TEST_AUDIO=sermon.wav cargo test -p exauditu-speech --release -- --ignored

use exauditu_speech::audio::{Channel, Source};
use exauditu_speech::live::{self, Plan, State, What};
use exauditu_speech::{choose, EngineKind};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

fn listen(engine: EngineKind, path: &str) -> Vec<What> {
    let plan = Plan {
        engine,
        threads: 2,
        reason: "a test".into(),
        fallback: None,
    };
    let source = Source::File {
        path: path.into(),
        real_time: false,
    };
    let mut events = Vec::new();
    let stop = Arc::new(AtomicBool::new(false));
    live::listen(plan, source, Channel::Mix, stop, &mut |e| {
        events.push(e.what)
    })
    .unwrap();
    events
}

#[test]
#[ignore = "needs the speech models and a recording"]
fn real_engines_hear_words_and_references() {
    let path = std::env::var("EXAUDITU_TEST_AUDIO")
        .expect("set EXAUDITU_TEST_AUDIO to a recording with a Bible reference in it");
    for engine in [EngineKind::Nemotron, EngineKind::Zipformer] {
        let trial = choose::time(exauditu_speech::load(engine, 2).unwrap().as_mut()).unwrap();
        assert!(trial.took > 0.0 && trial.longest <= trial.took);

        let events = listen(engine, &path);
        assert!(matches!(events.first(), Some(What::Started { .. })));
        assert!(matches!(events.last(), Some(What::Stopped)));
        let words: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                What::Final(s) => Some(&s.words),
                _ => None,
            })
            .flatten()
            .collect();
        assert!(words.len() > 10, "{engine} heard {} words", words.len());
        assert!(words.windows(2).all(|w| w[0].start <= w[1].start));
        assert!(
            events
                .iter()
                .any(|e| matches!(e, What::Reference(r) if r.state == State::Certain)),
            "{engine} found no reference"
        );
    }
}
