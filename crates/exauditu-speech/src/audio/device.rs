//! A sound input of the computer, kept open whatever happens to it.

use super::{Channel, Converter, Queue};
use crate::engine::SAMPLE_RATE;
use crate::live::{Notice, NoticeCode};
use anyhow::{anyhow, bail, Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{ErrorKind, SampleFormat};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::Arc;
use std::time::Duration;

/// A sound input, for a person to choose from.
#[derive(Debug, Clone, Serialize)]
pub struct Device {
    pub name: String,
    /// The one used when none is named.
    pub default: bool,
    pub channels: u16,
    pub rate: u32,
}

/// On Linux the sound library writes to the terminal about every input it cannot open.
/// After this it does not, on this thread.
fn quieten() {
    #[cfg(target_os = "linux")]
    let _ = alsa::Output::local_error_handler();
}

/// The sound inputs of this computer.
pub fn devices() -> Result<Vec<Device>> {
    quieten();
    let host = cpal::default_host();
    let default = host.default_input_device().and_then(|d| d.id().ok());
    let mut out: Vec<Device> = Vec::new();
    for d in host
        .input_devices()
        .context("could not list the sound inputs")?
    {
        let (Some(name), Ok(config)) = (name_of(&d), d.default_input_config()) else {
            continue;
        };
        // Linux also lists one that hears nothing.
        if name.starts_with("Discard all samples") || out.iter().any(|o| o.name == name) {
            continue;
        }
        out.push(Device {
            name,
            default: default.is_some() && d.id().ok() == default,
            channels: config.channels(),
            rate: config.sample_rate(),
        });
    }
    Ok(out)
}

fn name_of(d: &cpal::Device) -> Option<String> {
    Some(d.description().ok()?.name().trim().to_string())
}

/// The input meant by a name: the one called that, or else the first with it in its name.
fn find(wanted: Option<&str>) -> Result<cpal::Device> {
    quieten();
    let host = cpal::default_host();
    let Some(wanted) = wanted else {
        return host
            .default_input_device()
            .ok_or_else(|| anyhow!("this computer has no sound input"));
    };
    let all: Vec<(String, cpal::Device)> = host
        .input_devices()
        .context("could not list the sound inputs")?
        .filter_map(|d| Some((name_of(&d)?, d)))
        .collect();
    let names: Vec<&str> = all.iter().map(|(n, _)| n.as_str()).collect();
    match pick(&names, wanted) {
        Some(i) => Ok(all.into_iter().nth(i).expect("picked from these").1),
        None => bail!("there is no sound input called \"{wanted}\". To see them: exauditu devices"),
    }
}

fn pick(names: &[&str], wanted: &str) -> Option<usize> {
    let wanted = wanted.trim().to_lowercase();
    let is = |same: &dyn Fn(&str) -> bool| names.iter().position(|n| same(&n.to_lowercase()));
    is(&|n| n == wanted).or_else(|| is(&|n| n.contains(&wanted)))
}

/// No sound at all for this long, not even silence, means the device has gone.
const GONE: Duration = Duration::from_secs(4);
/// How often to look for it again.
const RETRY: Duration = Duration::from_secs(2);

pub(super) fn start(
    wanted: Option<String>,
    channel: Channel,
    stop: Arc<AtomicBool>,
) -> Result<(Arc<Queue>, String)> {
    let queue = Arc::new(Queue::new(true));
    let to = queue.clone();
    let (opened, first) = mpsc::channel();
    // The stream may not be moved between threads, so it lives and dies on this one.
    std::thread::spawn(move || keep_open(wanted, channel, &to, &stop, opened));
    let name = first.recv().context("the sound input did not start")??;
    Ok((queue, name))
}

fn keep_open(
    mut wanted: Option<String>,
    channel: Channel,
    to: &Arc<Queue>,
    stop: &AtomicBool,
    opened: mpsc::Sender<Result<String>>,
) {
    let mut lost = false;
    while !stop.load(Ordering::Relaxed) {
        let (alive, signs) = mpsc::channel();
        match open(wanted.as_deref(), channel, to.clone(), alive) {
            Ok((stream, name)) => {
                if lost {
                    to.notice(Notice::new(
                        NoticeCode::DeviceBack,
                        format!("The sound input is back: {name}"),
                    ));
                } else {
                    let _ = opened.send(Ok(name.clone()));
                }
                let why = watch(&signs, stop);
                drop(stream);
                let Some(why) = why else { break };
                lost = true;
                // Wait for the same one, not whichever becomes the default without it.
                wanted.get_or_insert_with(|| name.clone());
                to.notice(Notice::new(
                    NoticeCode::DeviceLost,
                    format!(
                        "The sound input has stopped ({name}: {why}). Waiting for it to come back"
                    ),
                ));
                // So that the words before and after are not run together.
                to.push(vec![0.0; 2 * SAMPLE_RATE]);
            }
            Err(e) if !lost => {
                let _ = opened.send(Err(e));
                return;
            }
            Err(_) => (),
        }
        std::thread::sleep(RETRY);
    }
    to.end(None);
}

/// A sign of life from the device, or what went wrong with it.
type Sign = std::result::Result<(), String>;

/// Wait until the device fails, and say how. None when told to stop.
fn watch(signs: &mpsc::Receiver<Sign>, stop: &AtomicBool) -> Option<String> {
    let mut quiet = Duration::ZERO;
    let tick = Duration::from_millis(200);
    loop {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        match signs.recv_timeout(tick) {
            Ok(Ok(())) => quiet = Duration::ZERO,
            Ok(Err(why)) => return Some(why),
            Err(RecvTimeoutError::Timeout) => quiet += tick,
            Err(RecvTimeoutError::Disconnected) => return Some("it closed".to_string()),
        }
        if quiet >= GONE {
            return Some("nothing comes from it".to_string());
        }
    }
}

fn open(
    wanted: Option<&str>,
    channel: Channel,
    to: Arc<Queue>,
    alive: mpsc::Sender<Sign>,
) -> Result<(cpal::Stream, String)> {
    let device = find(wanted)?;
    let name = name_of(&device).unwrap_or_else(|| "sound input".to_string());
    let config = device
        .default_input_config()
        .with_context(|| format!("could not use {name}"))?;
    let mut convert = Converter::new(config.sample_rate(), config.channels(), channel);
    let failed = alive.clone();
    let on_error = move |e: cpal::Error| {
        // These pass by themselves.
        if !matches!(
            e.kind(),
            ErrorKind::Xrun | ErrorKind::DeviceChanged | ErrorKind::RealtimeDenied
        ) {
            let _ = failed.send(Err(e.to_string()));
        }
    };
    macro_rules! stream {
        ($t:ty) => {
            device.build_input_stream(
                config.config(),
                move |data: &[$t], _: &_| {
                    let samples: Vec<f32> =
                        data.iter().map(|&s| cpal::Sample::to_sample(s)).collect();
                    to.push(convert.push(&samples));
                    let _ = alive.send(Ok(()));
                },
                on_error,
                Some(Duration::from_secs(10)),
            )
        };
    }
    let stream = match config.sample_format() {
        SampleFormat::F32 => stream!(f32),
        SampleFormat::F64 => stream!(f64),
        SampleFormat::I8 => stream!(i8),
        SampleFormat::I16 => stream!(i16),
        SampleFormat::I24 => stream!(cpal::I24),
        SampleFormat::I32 => stream!(i32),
        SampleFormat::U8 => stream!(u8),
        SampleFormat::U16 => stream!(u16),
        SampleFormat::U32 => stream!(u32),
        other => bail!("{name} gives sound in a form ExAuditu cannot use ({other})"),
    }
    .with_context(|| format!("could not open {name}"))?;
    stream
        .play()
        .with_context(|| format!("could not start {name}"))?;
    Ok((stream, name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_by_name_or_part_of_it() {
        let names = ["Microphone (USB Audio)", "Line In (Sound Card)", "Line"];
        assert_eq!(pick(&names, "line"), Some(2));
        assert_eq!(pick(&names, "line in"), Some(1));
        assert_eq!(pick(&names, "usb"), Some(0));
        assert_eq!(pick(&names, "desk"), None);
    }

    #[test]
    fn a_device_that_fails_is_noticed() {
        let (say, signs) = mpsc::channel();
        say.send(Ok(())).unwrap();
        say.send(Err("unplugged".to_string())).unwrap();
        let go = AtomicBool::new(false);
        assert_eq!(watch(&signs, &go).as_deref(), Some("unplugged"));
        drop(say);
        assert!(watch(&signs, &go).is_some());
        assert!(watch(&signs, &AtomicBool::new(true)).is_none());
    }
}
