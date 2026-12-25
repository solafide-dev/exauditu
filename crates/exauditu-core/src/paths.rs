//! Where ExAuditu keeps its files: the same places as `exauditu-speech`.

use std::path::PathBuf;

/// Put everything in one folder of your own with this variable, instead of the usual ones.
pub const HOME_VARIABLE: &str = "EXAUDITU_HOME";

fn place(usual: Option<PathBuf>) -> Result<PathBuf, String> {
    match std::env::var_os(HOME_VARIABLE).filter(|v| !v.is_empty()) {
        Some(home) => Ok(PathBuf::from(home)),
        None => usual
            .map(|p| p.join("exauditu"))
            .ok_or_else(|| "could not work out this user's own folder".into()),
    }
}

/// The settings file.
pub fn settings_file() -> Result<PathBuf, String> {
    Ok(place(dirs::config_dir())?.join("settings.toml"))
}

/// The folder for what belongs to this computer. Logs go in `sessions` inside it.
pub fn data_dir() -> Result<PathBuf, String> {
    place(dirs::data_local_dir())
}
