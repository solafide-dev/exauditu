//! The ExAuditu desktop app: a window and a tray icon. All it does is done through
//! [`backend`]; this file only passes the window's questions on, and keeps the tray true.

mod backend;

#[cfg(all(feature = "sample", not(debug_assertions)))]
compile_error!("the sample feature is made-up data for working on the window, not for a release");

use backend::{Audio, General, Program, State as Listening};
use serde_json::Value;
use std::sync::Arc;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{
    AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder, WindowEvent, Wry,
};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};
use tauri_plugin_dialog::DialogExt;

/// Given when the system opens ExAuditu by itself: no window, only the tray icon.
pub const HIDDEN: &str = "--hidden";

type Answer<T> = Result<T, String>;
type Prog<'a> = State<'a, Arc<Program>>;

// Each runs off the window's thread, because some of them wait for the disk or the network.

#[tauri::command(async)]
fn snapshot(p: Prog) -> Value {
    p.snapshot()
}
#[tauri::command(async)]
fn start(p: Prog) -> Answer<()> {
    p.start()
}
#[tauri::command(async)]
fn stop(p: Prog) {
    p.stop()
}
#[tauri::command(async)]
fn fire(p: Prog, id: u64, alternative: Option<usize>) -> Answer<()> {
    p.hub().fire(id, alternative)
}
#[tauri::command(async)]
fn dismiss(p: Prog, id: u64) -> Answer<()> {
    p.hub().dismiss(id)
}
#[tauri::command(async)]
fn plugins(p: Prog) -> Value {
    p.plugins()
}
#[tauri::command(async)]
fn enable_plugin(p: Prog, plugin: String, on: bool) -> Answer<()> {
    p.hub().set_enabled(&plugin, on)
}
#[tauri::command(async)]
fn set_plugin(p: Prog, plugin: String, settings: Value) -> Answer<()> {
    p.hub().set_plugin_settings(&plugin, settings)
}
#[tauri::command(async)]
fn save_action(p: Prog, plugin: String, replaces: Option<String>, action: Value) -> Answer<()> {
    p.hub().save_action(&plugin, replaces.as_deref(), action)
}
#[tauri::command(async)]
fn remove_action(p: Prog, plugin: String, name: String) -> Answer<()> {
    p.hub().remove_action(&plugin, &name)
}
#[tauri::command(async)]
fn test_action(p: Prog, plugin: String, action: Value) -> Answer<Value> {
    p.hub().test_draft(&plugin, action)
}
#[tauri::command(async)]
fn devices(p: Prog) -> Answer<Value> {
    serde_json::to_value(p.devices()?).map_err(|e| e.to_string())
}
#[tauri::command(async)]
fn audio(p: Prog) -> Answer<Audio> {
    p.audio()
}
#[tauri::command(async)]
fn set_audio(p: Prog, audio: Audio) -> Answer<()> {
    p.set_audio(&audio)
}
#[tauri::command(async)]
fn meter(p: Prog, on: bool) -> Answer<String> {
    p.meter(on)
}
#[tauri::command(async)]
fn speech(p: Prog) -> Answer<Value> {
    p.speech()
}
#[tauri::command(async)]
fn set_engine(p: Prog, engine: String) -> Answer<()> {
    p.set_engine(&engine)
}
#[tauri::command(async)]
fn check_computer(p: Prog) -> Answer<()> {
    p.check_computer()
}
#[tauri::command(async)]
fn fetch_model(p: Prog, engine: String) -> Answer<()> {
    p.fetch_model(engine.parse()?);
    Ok(())
}
#[tauri::command(async)]
fn general(app: AppHandle, p: Prog) -> Answer<Value> {
    p.general(app.autolaunch().is_enabled().unwrap_or(false))
}
#[tauri::command(async)]
fn set_general(app: AppHandle, p: Prog, general: General) -> Answer<()> {
    let auto = app.autolaunch();
    if general.open_at_login != auto.is_enabled().unwrap_or(false) {
        let done = if general.open_at_login {
            auto.enable()
        } else {
            auto.disable()
        };
        done.map_err(|e| {
            format!("Whether ExAuditu starts with the computer could not be changed: {e}")
        })?;
    }
    p.set_general(&general)
}
#[tauri::command(async)]
fn choose_file(app: AppHandle) -> Option<String> {
    Some(app.dialog().file().blocking_pick_file()?.to_string())
}
#[tauri::command(async)]
fn choose_folder(app: AppHandle) -> Option<String> {
    Some(app.dialog().file().blocking_pick_folder()?.to_string())
}

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// The lines of the tray's menu that change.
struct Tray {
    state: MenuItem<Wry>,
    start: MenuItem<Wry>,
    stop: MenuItem<Wry>,
}

impl Tray {
    fn build(app: &AppHandle) -> tauri::Result<Self> {
        let line = |id, text, on| MenuItem::with_id(app, id, text, on, None::<&str>);
        let tray = Tray {
            state: line("state", "Stopped", false)?,
            start: line("start", "Start", true)?,
            stop: line("stop", "Stop", false)?,
        };
        let menu = Menu::with_items(
            app,
            &[
                &tray.state,
                &PredefinedMenuItem::separator(app)?,
                &tray.start,
                &tray.stop,
                &line("open", "Open", true)?,
                &line("quit", "Quit", true)?,
            ],
        )?;
        let mut icon = TrayIconBuilder::with_id("main")
            .menu(&menu)
            .tooltip("ExAuditu: stopped")
            .show_menu_on_left_click(false)
            .on_menu_event(|app, event| {
                let program = app.state::<Arc<Program>>().inner().clone();
                match event.id.as_ref() {
                    "open" => show_main(app),
                    "start" => {
                        if let Err(e) = program.start() {
                            // Nobody sees it but in the window.
                            show_main(app);
                            let _ = app.emit(
                                "exauditu",
                                serde_json::json!({ "type": "note", "problem": true, "text": e }),
                            );
                        }
                    }
                    "stop" => program.stop(),
                    "quit" => {
                        let app = app.clone();
                        std::thread::spawn(move || {
                            program.stop_and_wait();
                            app.exit(0);
                        });
                    }
                    _ => {}
                }
            })
            .on_tray_icon_event(|tray, event| {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = event
                {
                    show_main(tray.app_handle());
                }
            });
        if let Some(image) = app.default_window_icon() {
            icon = icon.icon(image.clone());
        }
        icon.build(app)?;
        Ok(tray)
    }

    fn update(app: &AppHandle) {
        let (Some(tray), Some(program)) =
            (app.try_state::<Tray>(), app.try_state::<Arc<Program>>())
        else {
            return;
        };
        let s = program.status();
        let words = match s.state {
            Listening::Stopped => "Stopped",
            Listening::Starting => "Getting ready",
            Listening::Listening => "Listening",
            Listening::Stopping => "Stopping",
        };
        let _ = tray.state.set_text(words);
        let _ = tray.start.set_enabled(s.state == Listening::Stopped);
        let _ = tray.stop.set_enabled(matches!(
            s.state,
            Listening::Starting | Listening::Listening
        ));
        if let Some(icon) = app.tray_by_id("main") {
            let _ = icon.set_tooltip(Some(format!("ExAuditu: {}", words.to_lowercase())));
        }
    }
}

pub fn run() {
    let hidden = std::env::args().any(|a| a == HIDDEN);
    tauri::Builder::default()
        // First, so that a second ExAuditu shows the one that is open and ends.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            show_main(app)
        }))
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec![HIDDEN]),
        ))
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            snapshot,
            start,
            stop,
            fire,
            dismiss,
            plugins,
            enable_plugin,
            set_plugin,
            save_action,
            remove_action,
            test_action,
            devices,
            audio,
            set_audio,
            meter,
            speech,
            set_engine,
            check_computer,
            fetch_model,
            general,
            set_general,
            choose_file,
            choose_folder
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            let program = Program::new(move |event| {
                let status = event["type"] == "status";
                let _ = handle.emit("exauditu", event);
                if status {
                    let h = handle.clone();
                    let _ = handle.run_on_main_thread(move || Tray::update(&h));
                }
            });
            app.manage(program.clone());

            // Without a tray there is no way back to a hidden window, so it is not hidden.
            let tray = match Tray::build(app.handle()) {
                Ok(tray) => {
                    app.manage(tray);
                    true
                }
                Err(e) => {
                    eprintln!("There is no tray icon: {e}");
                    false
                }
            };

            let window =
                WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                    .title("ExAuditu")
                    .inner_size(980.0, 720.0)
                    .min_inner_size(420.0, 500.0)
                    .visible(!(hidden && tray));
            #[cfg(feature = "sample")]
            let window = window.theme(match std::env::var("EXAUDITU_THEME").as_deref() {
                Ok("dark") => Some(tauri::Theme::Dark),
                Ok("light") => Some(tauri::Theme::Light),
                _ => None,
            });
            let window = window.build()?;
            // Closing the window hides it; listening carries on. Quit from the tray.
            let w = window.clone();
            window.on_window_event(move |e| {
                if let WindowEvent::CloseRequested { api, .. } = e {
                    if tray {
                        api.prevent_close();
                        let _ = w.hide();
                    } else {
                        w.state::<Arc<Program>>().stop_and_wait();
                    }
                }
            });
            program.opened();
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running ExAuditu");
}
