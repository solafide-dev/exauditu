//! ExAuditu without its ears: the plugins, the actions they fire, the settings of both and
//! the log of each session. Give a [`Hub`] pieces of settled text and it gives back
//! [`Event`]s. `INTERFACE.md`, beside this crate's source, describes all of it.

mod check;
pub mod cli;
mod event;
mod hub;
mod log;
pub mod paths;
mod plugins;
pub mod reference;
mod run;
mod settings;
pub mod settings_file;
mod template;

pub use event::*;
pub use exauditu_plugin::*;
pub use hub::{Hub, LAPSE};
pub use plugins::built_in;
pub use settings::*;
