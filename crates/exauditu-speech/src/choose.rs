//! Which engine suits this computer.
//!
//! It is found by trying, not from a list of processors: the engine is given some seconds
//! of sound, on part of the computer only, and must finish them in half the time or less.
//! The rest is left for the presentation software running beside it. The answer is kept,
//! so the trial runs once.

use crate::engine::{Engine, EngineKind, SAMPLE_RATE};
use crate::settings;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

/// What matters about a computer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Machine {
    pub processor: String,
    pub cores: usize,
    /// Processor threads; with two to a core, twice the cores.
    pub logical: usize,
    pub memory_mb: u64,
    pub free_memory_mb: u64,
}

impl Machine {
    pub fn this() -> Result<Self> {
        use sysinfo::{CpuRefreshKind, MemoryRefreshKind, RefreshKind, System};
        let what = RefreshKind::nothing()
            .with_cpu(CpuRefreshKind::nothing())
            .with_memory(MemoryRefreshKind::nothing().with_ram());
        let system = System::new_with_specifics(what)
            .context("could not find out about this computer's processor and memory")?;
        let logical = std::thread::available_parallelism().map_or(1, |n| n.get());
        Ok(Machine {
            processor: system
                .cpus()
                .first()
                .map_or("unknown processor", |c| c.brand().trim())
                .to_string(),
            cores: System::physical_core_count().map_or(logical, |n| n.clamp(1, logical)),
            logical,
            memory_mb: system.total_memory() >> 20,
            free_memory_mb: system.available_memory() >> 20,
        })
    }

    /// Threads for the engine: half the cores and at most four, because more gain little.
    pub fn threads(&self) -> usize {
        (self.cores / 2).clamp(1, 4)
    }

    /// Whether a check made on the other holds here.
    fn same(&self, other: &Machine) -> bool {
        self.processor == other.processor
            && self.logical == other.logical
            && self.memory_mb.abs_diff(other.memory_mb) < 1024
    }
}

/// How an engine did when tried.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Trial {
    /// Seconds of sound it was given.
    pub audio: f64,
    /// Seconds it took.
    pub took: f64,
    /// The longest it held anything up, in seconds.
    pub longest: f64,
}

/// The most of real time an engine may need, so that there is room to spare.
const SHARE: f64 = 0.5;
/// The longest hold-up allowed: less than the 0.56 s of sound Nemotron takes at a time.
const LONGEST: f64 = 0.45;

impl Trial {
    pub fn keeps_up(&self) -> bool {
        self.took <= SHARE * self.audio && self.longest <= LONGEST
    }
}

/// Memory that must be free before loading an engine, in MB: about what it uses, and as
/// much again for everything else.
fn needs_memory(engine: EngineKind) -> u64 {
    match engine {
        EngineKind::Nemotron => 2200,
        _ => 800,
    }
}

/// The engine chosen, and why.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    pub engine: EngineKind,
    pub threads: usize,
    /// One plain line.
    pub reason: String,
    /// False when even the lighter engine may not keep up.
    pub keeps_up: bool,
    pub trials: Vec<(EngineKind, Trial)>,
    /// The answer would be the same tomorrow. Not so when memory happened to be short or
    /// an engine could not be tried.
    pub lasting: bool,
}

/// Choose between the engines that run on the processor. `trial` fetches, loads and times
/// one. Whisper is never chosen here: it answers late, so it is for a person to pick.
pub fn choose(
    machine: &Machine,
    threads: Option<usize>,
    trial: &mut dyn FnMut(EngineKind, usize) -> Result<Trial>,
) -> Choice {
    let threads = threads.unwrap_or_else(|| machine.threads()).max(1);
    let using = format!(
        "{threads} of this computer's {} cores",
        machine.cores.max(threads)
    );
    let mut trials = Vec::new();
    let mut lasting = true;
    let short = if machine.memory_mb < 2 * needs_memory(EngineKind::Nemotron) {
        Some(format!(
            "this computer has {} of memory and Nemotron needs more",
            gb(machine.memory_mb)
        ))
    } else if machine.free_memory_mb < needs_memory(EngineKind::Nemotron) {
        lasting = false;
        Some(format!(
            "only {} of memory is free just now and Nemotron needs {}",
            gb(machine.free_memory_mb),
            gb(needs_memory(EngineKind::Nemotron))
        ))
    } else {
        None
    };
    let why_not = match short {
        Some(why) => why,
        None => match trial(EngineKind::Nemotron, threads) {
            Ok(t) => {
                trials.push((EngineKind::Nemotron, t));
                if t.keeps_up() {
                    return Choice {
                        engine: EngineKind::Nemotron,
                        threads,
                        reason: format!(
                            "Nemotron, the most accurate of the quick engines: it took {:.1} seconds \
                             over {:.0} seconds of sound using {using}, so it keeps up with room to spare",
                            t.took, t.audio
                        ),
                        keeps_up: true,
                        trials,
                        lasting,
                    };
                }
                format!(
                    "Nemotron took {:.1} seconds over {:.0} seconds of sound using {using}, \
                     which is too close",
                    t.took, t.audio
                )
            }
            Err(e) => {
                lasting = false;
                format!("Nemotron could not be tried ({e:#})")
            }
        },
    };
    let (keeps_up, how) = match trial(EngineKind::Zipformer, threads) {
        Ok(t) => {
            trials.push((EngineKind::Zipformer, t));
            let how = if t.keeps_up() {
                format!("this one took {:.1}", t.took)
            } else {
                format!("this one took {:.1}, so it may fall behind too", t.took)
            };
            (t.keeps_up(), how)
        }
        Err(e) => {
            lasting = false;
            (false, format!("it could not be tried either ({e:#})"))
        }
    };
    Choice {
        engine: EngineKind::Zipformer,
        threads,
        reason: format!("Zipformer, the lighter engine: {why_not}; {how}"),
        keeps_up,
        trials,
        lasting,
    }
}

fn gb(mb: u64) -> String {
    format!("{:.1} GB", mb as f64 / 1024.0)
}

/// Time an engine on made-up sound. Fresh engine only: it is finished afterwards.
pub fn time(engine: &mut dyn Engine) -> Result<Trial> {
    let sound = speech_like(14 * SAMPLE_RATE);
    // The first pieces are slow while memory is laid out, which happens once.
    let (warm, timed) = sound.split_at(2 * SAMPLE_RATE);
    engine.accept(warm)?;
    let begun = Instant::now();
    let mut longest: f64 = 0.0;
    for piece in timed.chunks(SAMPLE_RATE / 10) {
        let t = Instant::now();
        engine.accept(piece)?;
        longest = longest.max(t.elapsed().as_secs_f64());
    }
    Ok(Trial {
        audio: timed.len() as f64 / SAMPLE_RATE as f64,
        took: begun.elapsed().as_secs_f64(),
        longest,
    })
}

/// Sound with the pitch, loudness and rhythm of a voice. The engines do nearly the same
/// work whatever is said, so no recording is needed.
fn speech_like(samples: usize) -> Vec<f32> {
    let mut noise: u32 = 0x2545_f491;
    let mut out = Vec::with_capacity(samples);
    let mut phase = 0.0_f32;
    for i in 0..samples {
        let t = i as f32 / SAMPLE_RATE as f32;
        let tau = std::f32::consts::TAU;
        phase += (120.0 + 25.0 * (tau * 0.4 * t).sin()) / SAMPLE_RATE as f32;
        let mut voice = 0.0;
        for h in 1..20 {
            let f = 120.0 * h as f32;
            // Two resonances that wander, as vowels do.
            let a = 500.0 + 200.0 * (tau * 1.3 * t).sin();
            let b = 1500.0 + 500.0 * (tau * 0.9 * t).cos();
            let near = |c: f32, w: f32| 1.0 / (1.0 + ((f - c) / w).powi(2));
            voice += (near(a, 120.0) + 0.5 * near(b, 200.0)) * (tau * phase * h as f32).sin();
        }
        noise ^= noise << 13;
        noise ^= noise >> 17;
        noise ^= noise << 5;
        let hiss = noise as f32 / u32::MAX as f32 - 0.5;
        let syllable = (tau * 2.2 * t).sin().max(0.0);
        out.push(0.15 * syllable * voice + 0.01 * hiss);
    }
    out
}

/// A choice as kept on the computer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    machine: Machine,
    pub choice: Choice,
    /// The engine chosen has since fallen behind while listening.
    #[serde(default)]
    pub fell_behind: bool,
}

impl Saved {
    /// What to use now, on this computer, or None if it must be checked again.
    fn now(&self, machine: &Machine) -> Option<Choice> {
        if !self.machine.same(machine) {
            return None;
        }
        let mut c = self.choice.clone();
        if c.engine != EngineKind::Nemotron {
            return Some(c);
        }
        if self.fell_behind {
            c.engine = EngineKind::Zipformer;
            c.reason = "Zipformer, the lighter engine: Nemotron fell behind here while listening. \
                        To try Nemotron again: exauditu check --again"
                .to_string();
        } else if machine.free_memory_mb < needs_memory(EngineKind::Nemotron) {
            c.engine = EngineKind::Zipformer;
            c.reason = format!(
                "Zipformer, the lighter engine, for now: only {} of memory is free and Nemotron needs {}",
                gb(machine.free_memory_mb),
                gb(needs_memory(EngineKind::Nemotron))
            );
        }
        Some(c)
    }
}

fn saved_path() -> Result<PathBuf> {
    Ok(settings::data_dir()?.join("engine-check.json"))
}

fn read_saved() -> Option<Saved> {
    serde_json::from_str(&fs::read_to_string(saved_path().ok()?).ok()?).ok()
}

fn write_saved(saved: &Saved) -> Result<()> {
    let path = saved_path()?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(&path, serde_json::to_string_pretty(saved)?)
        .with_context(|| format!("could not write {}", path.display()))
}

/// The choice kept from before, if it still holds.
pub fn remembered(machine: &Machine) -> Option<Choice> {
    read_saved()?.now(machine)
}

/// Keep a choice, if it is one that lasts.
pub fn remember(machine: &Machine, choice: &Choice) -> Result<()> {
    if !choice.lasting {
        return Ok(());
    }
    write_saved(&Saved {
        machine: machine.clone(),
        choice: choice.clone(),
        fell_behind: false,
    })
}

/// Remember that the engine chosen fell behind, so that the next start is not the same.
pub fn remember_fell_behind() -> Result<()> {
    match read_saved() {
        Some(mut saved) => {
            saved.fell_behind = true;
            write_saved(&saved)
        }
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Update;

    fn machine(cores: usize, memory_mb: u64, free_memory_mb: u64) -> Machine {
        Machine {
            processor: "A processor".into(),
            cores,
            logical: 2 * cores,
            memory_mb,
            free_memory_mb,
        }
    }

    fn took(seconds: f64) -> Trial {
        Trial {
            audio: 12.0,
            took: seconds,
            longest: seconds / 20.0,
        }
    }

    /// Choose on a computer where the engines take these times over 12 seconds of sound.
    fn on(m: &Machine, nemotron: f64, zipformer: f64) -> (Choice, Vec<EngineKind>) {
        let mut tried = Vec::new();
        let c = choose(m, None, &mut |kind, _| {
            tried.push(kind);
            Ok(took(match kind {
                EngineKind::Nemotron => nemotron,
                _ => zipformer,
            }))
        });
        (c, tried)
    }

    #[test]
    fn a_fast_computer_gets_nemotron() {
        let (c, tried) = on(&machine(6, 16000, 9000), 3.0, 1.0);
        assert_eq!(
            (c.engine, c.threads, c.keeps_up),
            (EngineKind::Nemotron, 3, true)
        );
        assert_eq!(tried, [EngineKind::Nemotron]);
        assert!(
            c.lasting && c.reason.contains("3.0 seconds over 12 seconds"),
            "{}",
            c.reason
        );
    }

    #[test]
    fn a_slow_computer_gets_zipformer() {
        // Quicker than real time, but without room to spare.
        let (c, _) = on(&machine(4, 16000, 9000), 8.0, 2.5);
        assert_eq!(
            (c.engine, c.threads, c.keeps_up),
            (EngineKind::Zipformer, 2, true)
        );
        assert!(c.lasting && c.reason.contains("too close"), "{}", c.reason);
    }

    #[test]
    fn hold_ups_count_as_well_as_the_whole() {
        let t = Trial {
            audio: 12.0,
            took: 5.0,
            longest: 0.7,
        };
        assert!(!t.keeps_up());
    }

    #[test]
    fn a_very_slow_computer_is_warned() {
        let (c, _) = on(&machine(2, 8000, 5000), 30.0, 11.0);
        assert_eq!((c.engine, c.keeps_up), (EngineKind::Zipformer, false));
        assert!(c.reason.contains("may fall behind too"), "{}", c.reason);
    }

    #[test]
    fn little_memory_means_zipformer_without_a_trial_of_the_other() {
        let (c, tried) = on(&machine(8, 4000, 3000), 1.0, 1.0);
        assert_eq!((c.engine, c.lasting), (EngineKind::Zipformer, true));
        assert_eq!(tried, [EngineKind::Zipformer]);
        // Plenty of memory, but in use just now: that is not kept.
        let (c, tried) = on(&machine(8, 16000, 1500), 1.0, 1.0);
        assert_eq!((c.engine, c.lasting), (EngineKind::Zipformer, false));
        assert_eq!(tried, [EngineKind::Zipformer]);
    }

    #[test]
    fn an_engine_that_cannot_be_tried_is_passed_over() {
        let c = choose(&machine(8, 16000, 9000), None, &mut |kind, _| match kind {
            EngineKind::Nemotron => anyhow::bail!("no internet"),
            _ => Ok(took(1.0)),
        });
        assert_eq!((c.engine, c.lasting), (EngineKind::Zipformer, false));
        assert!(c.reason.contains("no internet"));
    }

    #[test]
    fn part_of_the_computer_is_used() {
        let threads: Vec<_> = [1, 2, 4, 6, 8, 32]
            .map(|cores| machine(cores, 16000, 9000).threads())
            .into();
        assert_eq!(threads, [1, 1, 2, 3, 4, 4]);
        let c = choose(&machine(4, 16000, 9000), Some(3), &mut |_, n| {
            assert_eq!(n, 3);
            Ok(took(1.0))
        });
        assert_eq!(c.threads, 3);
    }

    #[test]
    fn a_choice_is_kept_for_the_same_computer() {
        let m = machine(6, 16000, 9000);
        let mut saved = Saved {
            machine: m.clone(),
            choice: on(&m, 3.0, 1.0).0,
            fell_behind: false,
        };
        let again: Saved = serde_json::from_str(&serde_json::to_string(&saved).unwrap()).unwrap();
        assert_eq!(again, saved);
        assert_eq!(saved.now(&m).unwrap().engine, EngineKind::Nemotron);
        assert!(saved.now(&machine(8, 16000, 9000)).is_none());
        let short = saved.now(&machine(6, 16000, 1000)).unwrap();
        assert_eq!(short.engine, EngineKind::Zipformer);
        saved.fell_behind = true;
        let behind = saved.now(&m).unwrap();
        assert_eq!(behind.engine, EngineKind::Zipformer);
        assert!(behind.reason.contains("check --again"));
    }

    #[test]
    fn timing_measures_the_engine() {
        struct Slow;
        impl Engine for Slow {
            fn accept(&mut self, samples: &[f32]) -> Result<Vec<Update>> {
                if samples.len() <= 1600 {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
                Ok(Vec::new())
            }
            fn finish(&mut self) -> Result<Vec<Update>> {
                Ok(Vec::new())
            }
        }
        let t = time(&mut Slow).unwrap();
        assert_eq!(t.audio, 12.0);
        assert!(t.took >= 0.12 && t.longest >= 0.001, "{t:?}");
    }
}
