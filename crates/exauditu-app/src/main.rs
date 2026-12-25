// No console window on Windows, unless started from a terminal for a command (see below).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::process::Command;

/// Windows: a program with a window has no console. When it is run from a terminal for a
/// command, attach to that terminal so that the answer is seen.
#[cfg(windows)]
fn attach_console() {
    use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

/// On Linux, without a display there is no window or tray to show.
fn no_display() -> bool {
    let unset = |name| std::env::var_os(name).is_none_or(|v| v.is_empty());
    cfg!(target_os = "linux") && unset("DISPLAY") && unset("WAYLAND_DISPLAY")
}

/// Pass what was asked to the `exauditu` program installed beside this one. An AppImage has
/// no other way to it.
fn command_line(args: Vec<String>) -> i32 {
    #[cfg(windows)]
    attach_console();
    let name = format!("exauditu{}", std::env::consts::EXE_SUFFIX);
    let beside = std::env::current_exe().map(|me| me.with_file_name(name));
    match beside.and_then(|program| Command::new(program).args(args).status()) {
        Ok(status) => status.code().unwrap_or(1),
        Err(e) => {
            eprintln!("Error: the exauditu program could not be run: {e}");
            1
        }
    }
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    args.retain(|a| a != exauditu_app_lib::HIDDEN);
    if args.is_empty() && no_display() {
        eprintln!("There is no display for a window, so ExAuditu runs without one.");
        args.push("--headless".into());
    }
    if !args.is_empty() {
        std::process::exit(command_line(args));
    }
    exauditu_app_lib::run()
}
