//! The `exauditu` program.

mod show;

use anyhow::{bail, Context, Result};
use clap::{Args, Parser, Subcommand, ValueEnum};
use exauditu_speech::audio::{self, Channel, PcmFormat, PcmSample, Source};
use exauditu_speech::choose::{self, Machine};
use exauditu_speech::live::{self, NoticeCode, Plan, What};
use exauditu_speech::settings::{self, EngineSetting, Settings};
use exauditu_speech::{models, EngineKind};
use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

/// Listens to live audio, writes down what is said, and finds the Bible references in it.
/// Everything happens on this computer.
#[derive(Parser)]
#[command(name = "exauditu", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Listen, and show the words and Bible references as they are spoken
    Listen(Listen),
    /// List the sound inputs of this computer
    Devices {
        /// Write JSON
        #[arg(long)]
        json: bool,
    },
    /// Check this computer and say which engine suits it
    Check {
        /// Check again, though the answer is known
        #[arg(long)]
        again: bool,
        #[command(flatten)]
        with: Threads,
        /// Write JSON
        #[arg(long)]
        json: bool,
    },
    /// Show the speech models, or fetch them
    Models {
        #[command(subcommand)]
        what: Option<ModelsCommand>,
    },
    /// Make the settings file if there is none, and say where it is
    Settings,
}

#[derive(Subcommand)]
enum ModelsCommand {
    /// Show the models and whether they are on this computer
    List,
    /// Download models, to work without the internet afterwards
    Fetch {
        /// nemotron, zipformer or whisper. With none named, the two that "auto" chooses from
        engines: Vec<EngineKind>,
    },
}

#[derive(Args)]
struct Threads {
    /// Processor threads for the engine. Usually half the computer's cores
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u8).range(1..=64))]
    threads: Option<u8>,
}

#[derive(Args)]
struct Listen {
    /// The sound input: its name, or part of it. Usually the computer's default
    #[arg(long, value_name = "NAME", conflicts_with_all = ["file", "stream", "stdin"])]
    device: Option<String>,

    /// Listen to a sound file instead
    #[arg(long, value_name = "PATH", conflicts_with_all = ["stream", "stdin"])]
    file: Option<PathBuf>,

    /// Listen to a stream instead: its address, starting with http, rtmp, rtsp or srt
    #[arg(long, value_name = "ADDRESS", conflicts_with = "stdin")]
    stream: Option<String>,

    /// Take the file at the pace it was spoken, instead of as fast as possible
    #[arg(long, conflicts_with_all = ["device", "stream", "stdin"])]
    real_time: bool,

    /// Listen to plain samples (PCM, no header) from another program on standard input
    #[arg(long)]
    stdin: bool,

    /// Samples a second on standard input
    #[arg(long, value_name = "HZ", default_value_t = 16_000, requires = "stdin")]
    rate: u32,

    /// Channels on standard input
    #[arg(long, value_name = "N", default_value_t = 1, requires = "stdin")]
    channels: u16,

    /// How the samples on standard input are written
    #[arg(long, value_enum, default_value_t = Format::S16le, requires = "stdin")]
    format: Format,

    /// Listen to one channel only, counted from 1. Usually all are mixed
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u16).range(1..))]
    channel: Option<u16>,

    /// auto, nemotron, zipformer or whisper. Goes before the settings file
    #[arg(long, value_name = "NAME")]
    engine: Option<EngineSetting>,

    #[command(flatten)]
    with: Threads,

    /// Write what happens as JSON, one event to a line
    #[arg(long)]
    json: bool,
}

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    /// 16-bit whole numbers, little-endian
    S16le,
    /// 32-bit decimals, little-endian
    F32le,
}

fn main() {
    if let Err(e) = run(Cli::parse()) {
        // The reader of our output has gone: nobody to tell.
        if !broken_pipe(&e) {
            eprintln!("Error: {e:#}");
        }
        std::process::exit(1);
    }
}

fn broken_pipe(e: &anyhow::Error) -> bool {
    e.downcast_ref::<std::io::Error>()
        .is_some_and(|e| e.kind() == std::io::ErrorKind::BrokenPipe)
}

fn run(cli: Cli) -> Result<()> {
    match cli.command {
        Command::Listen(args) => listen(args),
        Command::Devices { json } => devices(json),
        Command::Check { again, with, json } => check(again, with, json),
        Command::Models { what } => match what.unwrap_or(ModelsCommand::List) {
            ModelsCommand::List => list_models(),
            ModelsCommand::Fetch { mut engines } => {
                if engines.is_empty() {
                    engines = vec![EngineKind::Nemotron, EngineKind::Zipformer];
                }
                engines.into_iter().try_for_each(fetch)
            }
        },
        Command::Settings => {
            let path = settings::create()?;
            writeln!(std::io::stdout(), "{}", path.display())?;
            Ok(())
        }
    }
}

fn listen(args: Listen) -> Result<()> {
    let settings = settings::load()?;
    let source = if let Some(path) = args.file {
        Source::File {
            path,
            real_time: args.real_time,
        }
    } else if let Some(address) = args.stream {
        Source::Stream(address)
    } else if args.stdin {
        if std::io::stdin().is_terminal() {
            bail!("--stdin needs another program to send it sound, for example: ffmpeg ... | exauditu listen --stdin");
        }
        Source::Pcm(PcmFormat {
            rate: args.rate,
            channels: args.channels,
            sample: match args.format {
                Format::S16le => PcmSample::S16,
                Format::F32le => PcmSample::F32,
            },
        })
    } else if args.device.is_some() {
        Source::Device(args.device)
    } else {
        settings.audio.source(args.real_time)?
    };
    let channel = args.channel.map_or(settings.audio.channel(), Channel::Only);
    let threads = args
        .with
        .threads
        .map(usize::from)
        .or(settings.speech.threads);
    let plan = plan(args.engine, &settings, threads)?;
    let auto = plan.fallback.is_some();

    let stop = Arc::new(AtomicBool::new(false));
    let asked = stop.clone();
    ctrlc::set_handler(move || {
        // Asked twice: do not wait for the last words.
        if asked.swap(true, Ordering::Relaxed) {
            std::process::exit(130);
        }
    })?;

    let mut show = show::Show::new(args.json);
    let mut failed = None;
    let mut fault = false;
    live::listen(plan, source, channel, stop.clone(), &mut |event| {
        if let What::Notice(n) = &event.what {
            if auto && n.code == NoticeCode::EngineChanged {
                let _ = choose::remember_fell_behind();
            }
            fault |= n.code == NoticeCode::SourceFailed;
        }
        if failed.is_none() {
            if let Err(e) = show.event(&event) {
                failed = Some(e);
                stop.store(true, Ordering::Relaxed);
            }
        }
    })?;
    if let Some(e) = failed {
        return Err(e.into());
    }
    if fault {
        bail!("the sound stopped before its end");
    }
    Ok(())
}

/// Decide what to listen with, and have its model here.
fn plan(flag: Option<EngineSetting>, settings: &Settings, threads: Option<usize>) -> Result<Plan> {
    let (setting, whose) = match flag {
        Some(e) => (e, "it was asked for with --engine"),
        None => (settings.speech.engine, "it is named in the settings file"),
    };
    let machine = Machine::this()?;
    if let EngineSetting::Named(engine) = setting {
        have(engine)?;
        return Ok(Plan {
            engine,
            threads: threads.unwrap_or_else(|| machine.threads()),
            reason: format!("{engine}: {whose}"),
            fallback: None,
        });
    }
    let choice = match choose::remembered(&machine) {
        Some(c) => c,
        None => check_now(&machine, threads)?,
    };
    have(choice.engine)?;
    // Fetched now, because the middle of a service is no time for a download.
    let mut fallback = None;
    if choice.engine == EngineKind::Nemotron {
        match have(EngineKind::Zipformer) {
            Ok(()) => fallback = Some(EngineKind::Zipformer),
            Err(e) => eprintln!("There is no lighter engine to fall back on: {e:#}"),
        }
    }
    Ok(Plan {
        engine: choice.engine,
        threads: threads.unwrap_or(choice.threads),
        reason: choice.reason,
        fallback,
    })
}

fn check_now(machine: &Machine, threads: Option<usize>) -> Result<choose::Choice> {
    eprintln!("Checking which engine suits this computer. This is done once.");
    let choice = choose::choose(machine, threads, &mut |engine, threads| {
        have(engine)?;
        eprintln!("Trying {engine} for a few seconds ...");
        choose::time(exauditu_speech::load(engine, threads)?.as_mut())
    });
    if let Err(e) = choose::remember(machine, &choice) {
        eprintln!("The answer could not be kept, so the check will be made again: {e:#}");
    }
    Ok(choice)
}

fn check(again: bool, with: Threads, json: bool) -> Result<()> {
    let settings = settings::load()?;
    let threads = with.threads.map(usize::from).or(settings.speech.threads);
    let machine = Machine::this()?;
    let known = if again || with.threads.is_some() {
        None
    } else {
        choose::remembered(&machine)
    };
    let choice = match known {
        Some(c) => c,
        None => check_now(&machine, threads)?,
    };
    let mut out = std::io::stdout();
    if json {
        let all = serde_json::json!({ "machine": machine, "choice": choice, "settings": settings::path()? });
        writeln!(out, "{all}")?;
        return Ok(());
    }
    writeln!(
        out,
        "This computer: {}, {} cores, {:.1} GB of memory ({:.1} GB free)",
        machine.processor,
        machine.cores,
        machine.memory_mb as f64 / 1024.0,
        machine.free_memory_mb as f64 / 1024.0
    )?;
    writeln!(out, "Automatic choice: {}", choice.reason)?;
    if !choice.keeps_up {
        writeln!(
            out,
            "Warning: a faster computer is needed to be sure of keeping up"
        )?;
    }
    if let EngineSetting::Named(engine) = settings.speech.engine {
        writeln!(out, "In use: {engine}, because the settings file names it")?;
    }
    writeln!(out, "Settings file: {}", settings::path()?.display())?;
    Ok(())
}

fn devices(json: bool) -> Result<()> {
    let found = audio::devices()?;
    let mut out = std::io::stdout();
    if json {
        writeln!(out, "{}", serde_json::to_string(&found)?)?;
        return Ok(());
    }
    if found.is_empty() {
        writeln!(out, "This computer has no sound input.")?;
    }
    for d in found {
        let usual = if d.default { "  (default)" } else { "" };
        let channels = if d.channels == 1 {
            "channel"
        } else {
            "channels"
        };
        writeln!(
            out,
            "{}{usual}  {} {channels}, {} Hz",
            d.name, d.channels, d.rate
        )?;
    }
    Ok(())
}

fn list_models() -> Result<()> {
    let mut out = std::io::stdout();
    for engine in EngineKind::ALL {
        let m = models::model(engine);
        let here = if models::present(engine) {
            "on this computer"
        } else {
            "not downloaded"
        };
        writeln!(out, "{}: {} MB, {here}", engine.id(), m.size() / 1_000_000)?;
        writeln!(out, "    {}", m.title)?;
        writeln!(out, "    {} ({})", m.licence, m.source)?;
        writeln!(out, "    {}", m.notice)?;
        if models::present(engine) {
            writeln!(out, "    {}", models::folder(engine)?.display())?;
        }
        if !engine.built_in() {
            writeln!(
                out,
                "    This copy of ExAuditu was built without this engine"
            )?;
        }
    }
    Ok(())
}

/// Make sure an engine can be used: built in, and its model here.
fn have(engine: EngineKind) -> Result<()> {
    if !engine.built_in() {
        bail!(
            "this copy of ExAuditu was built without {engine}. Choose nemotron, zipformer or auto"
        );
    }
    if models::present(engine) {
        return Ok(());
    }
    fetch(engine)
}

fn fetch(engine: EngineKind) -> Result<()> {
    let m = models::model(engine);
    if models::present(engine) {
        eprintln!(
            "The {engine} model is here: {}",
            models::folder(engine)?.display()
        );
        return Ok(());
    }
    eprintln!(
        "Downloading the {engine} model, {} MB, once.",
        m.size() / 1_000_000
    );
    eprintln!("  {}", m.title);
    eprintln!("  From: {}", m.source);
    eprintln!("  {}", m.notice);
    eprintln!(
        "  The licence is kept beside it: {}",
        models::folder(engine)?.join("LICENSE.txt").display()
    );
    let live = std::io::stderr().is_terminal();
    let mut last = (Instant::now(), 0);
    models::fetch(engine, &mut |have, all| {
        let percent = have * 100 / all.max(1);
        let due = if live {
            last.0.elapsed().as_millis() > 250
        } else {
            percent >= last.1 + 10
        };
        if due || have == all {
            last = (Instant::now(), percent);
            let line = format!(
                "  {} of {} MB ({percent}%)",
                have / 1_000_000,
                all / 1_000_000
            );
            if live {
                eprint!("\r{line} ");
            } else {
                eprintln!("{line}");
            }
        }
    })
    .with_context(|| format!("the {engine} model could not be fetched"))?;
    if live {
        eprintln!();
    }
    Ok(())
}
