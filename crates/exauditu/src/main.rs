//! The `exauditu` program.

mod show;

use anyhow::{bail, Context, Result};
use clap::{Args, Parser, Subcommand, ValueEnum};
use exauditu_core::{cli, paths, settings_file, Hub, Piece};
use exauditu_speech::audio::{self, Channel, PcmFormat, PcmSample, Source};
use exauditu_speech::choose::{self, Machine};
use exauditu_speech::live::{self, NoticeCode, Plan, What};
use exauditu_speech::settings::{self, EngineSetting, Settings};
use exauditu_speech::{models, EngineKind};
use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// Listens to live audio, writes down what is said, notices Bible passages and phrases of
/// your own in it, and does what you have set up. Everything happens on this computer.
#[derive(Parser)]
#[command(
    name = "exauditu",
    version,
    arg_required_else_help = true,
    args_conflicts_with_subcommands = true
)]
struct Cli {
    /// Run without a window: listen to what the settings file says, as the window would
    #[arg(long)]
    headless: bool,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Listen: show the words and what the plugins notice, and fire the actions set up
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
    /// List the plugins, the details each gives, and the actions set up
    Plugins {
        /// Write JSON
        #[arg(long)]
        json: bool,
    },
    /// Try a plugin
    Plugin {
        #[command(subcommand)]
        what: PluginCommand,
    },
    /// Try an action
    Action {
        #[command(subcommand)]
        what: ActionCommand,
    },
    /// Make the settings file if there is none, and say where it is
    Settings,
}

#[derive(Subcommand)]
enum PluginCommand {
    /// Show what a plugin notices in a transcript. No action is fired
    Test {
        /// The plugin: bible or phrases
        plugin: String,
        /// A text file, what "exauditu listen --json" wrote, or a ChurchKit transcript
        transcript: PathBuf,
        /// Write JSON, one detection to a line
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum ActionCommand {
    /// Fire an action once, with the plugin's example
    Test {
        /// The plugin the action belongs to: bible or phrases
        plugin: String,
        /// The action's name
        action: String,
        /// Write JSON
        #[arg(long)]
        json: bool,
    },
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

#[derive(Args, Default)]
struct Threads {
    /// Processor threads for the engine. Usually half the computer's cores
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u8).range(1..=64))]
    threads: Option<u8>,
}

#[derive(Args, Default)]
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

#[derive(Clone, Copy, Default, ValueEnum)]
enum Format {
    /// 16-bit whole numbers, little-endian
    #[default]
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
    let Some(command) = cli.command else {
        // The window hears a file at the pace it was spoken.
        return listen(Listen {
            real_time: true,
            ..Listen::default()
        });
    };
    match command {
        Command::Listen(args) => listen(args),
        Command::Plugins { json } => print(&cli::plugins(&hub()?, json)),
        Command::Plugin {
            what:
                PluginCommand::Test {
                    plugin,
                    transcript,
                    json,
                },
        } => print(
            &cli::plugin_test(&hub()?, &plugin, &transcript, json).map_err(anyhow::Error::msg)?,
        ),
        Command::Action {
            what:
                ActionCommand::Test {
                    plugin,
                    action,
                    json,
                },
        } => {
            let (ok, text) =
                cli::action_test(&hub()?, &plugin, &action, json).map_err(anyhow::Error::msg)?;
            print(&text)?;
            if !ok {
                std::process::exit(1);
            }
            Ok(())
        }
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
            let path = settings::path()?;
            settings_file::create(&path).map_err(anyhow::Error::msg)?;
            writeln!(std::io::stdout(), "{}", path.display())?;
            Ok(())
        }
    }
}

fn print(text: &str) -> Result<()> {
    Ok(std::io::stdout().write_all(text.as_bytes())?)
}

/// The plugins and actions as they are set up, for looking at or trying.
fn hub() -> Result<Hub> {
    let file = paths::settings_file().map_err(anyhow::Error::msg)?;
    Hub::open(file, None, |_| {}).map_err(anyhow::Error::msg)
}

/// Words from the engine, for the plugins.
fn piece(p: &live::Piece) -> Piece {
    Piece {
        text: p.text.clone(),
        start: p.start,
        end: p.end,
    }
}

/// How long to wait, once listening is over, for actions that are still running.
const LAST_ACTIONS: Duration = Duration::from_secs(60);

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
    let channel = match args.channel {
        Some(c) => Channel::Only(c),
        // The channel in the settings is one of the sound input's.
        None if matches!(source, Source::Device(_)) => {
            settings.audio.channel.map_or(Channel::Mix, Channel::Only)
        }
        None => Channel::Mix,
    };
    let threads = args
        .with
        .threads
        .map(usize::from)
        .or(settings.speech.threads);
    let stop = Arc::new(AtomicBool::new(false));
    let show = Arc::new(show::Screen::new(args.json, stop.clone()));
    let to = show.clone();
    // Opened before the engine, so that a mistake in an action is seen at once.
    let hub = Hub::open(
        paths::settings_file().map_err(anyhow::Error::msg)?,
        Some(paths::data_dir().map_err(anyhow::Error::msg)?),
        move |event| to.noticed(event),
    )
    .map_err(anyhow::Error::msg)?;
    let plan = plan(args.engine, &settings, threads)?;
    let auto = plan.fallback.is_some();

    let asked = stop.clone();
    ctrlc::set_handler(move || {
        // Asked twice: do not wait for the last words.
        if asked.swap(true, Ordering::Relaxed) {
            std::process::exit(130);
        }
    })?;

    let mut fault = false;
    let stopped = OnceLock::new();
    let result = live::listen(plan, source, channel, stop, &mut |event| {
        match &event.what {
            What::Started { .. } => {
                if let Err(e) = hub.start_session() {
                    eprintln!("There will be no log this time: {e}");
                }
            }
            What::Notice(n) => {
                if auto && n.code == NoticeCode::EngineChanged {
                    let _ = choose::remember_fell_behind();
                }
                fault |= n.code == NoticeCode::SourceFailed;
            }
            What::Settled(p) => hub.on_text(&piece(p)),
            What::Next(begun) => hub.on_next(begun.as_ref().map(piece).as_ref()),
            What::ShortPause => hub.on_short_pause(),
            What::Pause => hub.flush(),
            // Told when the last action is over too.
            What::Stopped => {
                let _ = stopped.set(event);
                return;
            }
            _ => (),
        }
        show.event(&event);
    });
    hub.end_session();
    // There is nobody here to click.
    hub.lapse_all();
    if !hub.wait_idle(LAST_ACTIONS) {
        eprintln!("Some actions were still running, and were left.");
    }
    if let Some(event) = stopped.get() {
        show.event(event);
    }
    result?;
    show.result()?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    /// Each command, and each of its options, is in the guide.
    #[test]
    fn the_guide_has_every_command() {
        let guide = include_str!("../../../docs/command-line.md");
        fn look(command: &clap::Command, path: &str, guide: &str) {
            for a in command.get_arguments() {
                if let Some(long) = a.get_long() {
                    assert!(
                        guide.contains(&format!("--{long}")),
                        "{path} --{long} is not in docs/command-line.md"
                    );
                }
            }
            for c in command.get_subcommands() {
                let path = format!("{path} {}", c.get_name());
                if !c.has_subcommands() {
                    // `models list` is written without the program's name.
                    assert!(
                        guide.contains(path.trim_start_matches("exauditu ")),
                        "{path} is not in docs/command-line.md"
                    );
                }
                look(c, &path, guide);
            }
        }
        let command = Cli::command();
        command.clone().debug_assert();
        look(&command, "exauditu", guide);
    }

    #[test]
    fn without_a_window_nothing_more_is_needed() {
        let cli = Cli::try_parse_from(["exauditu", "--headless"]).unwrap();
        assert!(cli.headless && cli.command.is_none());
        assert!(Cli::try_parse_from(["exauditu"]).is_err());
        let Some(Command::Action {
            what:
                ActionCommand::Test {
                    plugin,
                    action,
                    json,
                },
        }) = Cli::try_parse_from(["exauditu", "action", "test", "bible", "Tell the slides"])
            .unwrap()
            .command
        else {
            panic!()
        };
        assert_eq!(
            (plugin.as_str(), action.as_str(), json),
            ("bible", "Tell the slides", false)
        );
    }
}
