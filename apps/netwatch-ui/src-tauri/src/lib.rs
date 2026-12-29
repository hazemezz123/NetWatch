//! NetWatch desktop backend: Tauri v2 shell around `monitor-core`.
//!
//! The window is disposable: closing it destroys the WebView2 instance so RAM
//! is released, while the tray icon and background capture stay alive. Quit is
//! the only path that stops ETW capture, flushes SQLite, and exits.
//!
//! Phase 4 additions: `--minimized` boots straight to the tray without ever
//! creating a WebView2 window, `--wait-for-pid` lets an elevated restart wait
//! for its predecessor to release the single-instance lock, and the tray
//! tooltip/menu reflect live versus History Only mode.

mod autostart;
mod commands;
mod dto;
mod elevate;
mod flags;
mod state;
mod tray;

use crate::dto::{AppTrafficSnapshotDto, TrafficTickPayload, friendly_live_error};
use crate::flags::{WAIT_FOR_PID_TIMEOUT_MS, parse_launch_flags};
use crate::state::{AppState, TickAccumulator, TickerHandle, lock};
use crate::tray::{
    TRAY_ELEVATE_ID, TRAY_ID, TRAY_OPEN_ID, TRAY_QUIT_ID, tray_shows_elevate, tray_tooltip,
    update_tooltip,
};
use chrono::Utc;
use monitor_core::{HistoryStore, NetworkMonitor};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, RunEvent, WebviewWindowBuilder};

const MAIN_WINDOW_LABEL: &str = "main";
const TRAFFIC_TICK_EVENT: &str = "traffic-tick";
const TICK_INTERVAL: Duration = Duration::from_secs(1);

/// Entry point called from `main.rs` and the Tauri mobile entry point.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let flags = parse_launch_flags(args);

    // An elevated restart passes `--wait-for-pid <old pid>`: wait for the old
    // instance to exit (releasing the single-instance mutex) before the plugin
    // below registers the new lock.
    if let Some(pid) = flags.wait_for_pid {
        elevate::wait_for_process_exit(pid, WAIT_FOR_PID_TIMEOUT_MS);
    }
    let start_minimized = flags.minimized;

    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            // A second launch (or shortcut/installer launch) surfaces the
            // running instance instead of starting another one.
            open_main_window(app);
        }))
        .setup(move |app| {
            let (monitor, live_error) = match NetworkMonitor::start() {
                Ok(monitor) => (Some(monitor), None),
                Err(err) => {
                    let reason = friendly_live_error(&err);
                    eprintln!("netwatch-ui: {reason}");
                    (None, Some(reason))
                }
            };
            let live_started = monitor.is_some();

            let history = match HistoryStore::open_default() {
                Ok(store) => store,
                Err(err) => {
                    eprintln!(
                        "netwatch-ui: failed to open default history database ({err}); \
                         falling back to an in-memory store"
                    );
                    HistoryStore::open(":memory:").expect("in-memory history store must open")
                }
            };

            app.manage(AppState::new(history, monitor, live_error));

            if live_started {
                let ticker = spawn_ticker(app.handle().clone());
                app.state::<AppState>().set_ticker(ticker);
            }

            build_tray(app, live_started, elevate::is_admin())?;

            // `tauri.conf.json` sets `create: false` for the main window so a
            // `--minimized` autostart launches straight to the tray without
            // spawning WebView2. Normal launches create it here; later opens
            // recreate it on demand through `open_main_window`.
            if !start_minimized {
                open_main_window(app.handle());
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_app_status,
            commands::get_live_snapshot,
            commands::get_history_apps,
            commands::get_history_timeline,
            commands::get_app_icon,
            commands::restart_as_admin,
            commands::get_settings,
            commands::set_autostart,
            commands::open_data_folder,
            commands::clear_history,
            commands::get_app_version,
            commands::prepare_for_update,
            commands::abort_update_exit,
        ]);

    builder
        .build(tauri::generate_context!())
        .expect("failed to build NetWatch")
        .run(|app_handle, event| match event {
            // Closing the main window only destroys that window. Keep the tray
            // process alive until the user explicitly chooses Quit.
            RunEvent::ExitRequested { api, .. } => {
                let state = app_handle.state::<AppState>();
                if !state.quitting.load(Ordering::SeqCst) {
                    api.prevent_exit();
                }
            }
            // Safety net for exits that bypass the tray Quit item so ETW and
            // SQLite are always cleaned up. `stop_background` is idempotent.
            RunEvent::Exit => {
                app_handle.state::<AppState>().stop_background();
            }
            _ => {}
        });
}

/// Create the tray icon and its menu.
///
/// Live mode: `Open NetWatch` / separator / `Quit`.
/// History Only (non-admin): adds `Restart as Administrator` above the
/// separator. The tooltip starts from `tray_tooltip` and is refreshed every
/// tick while live.
fn build_tray(app: &tauri::App, is_live: bool, is_admin: bool) -> tauri::Result<()> {
    let open_item = MenuItem::with_id(app, TRAY_OPEN_ID, "Open NetWatch", true, None::<&str>)?;
    let elevate_item = MenuItem::with_id(
        app,
        TRAY_ELEVATE_ID,
        "Restart as Administrator",
        true,
        None::<&str>,
    )?;
    let quit_item = MenuItem::with_id(app, TRAY_QUIT_ID, "Quit", true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;

    let menu = if tray_shows_elevate(is_live, is_admin) {
        Menu::with_items(app, &[&open_item, &elevate_item, &separator, &quit_item])?
    } else {
        Menu::with_items(app, &[&open_item, &separator, &quit_item])?
    };

    let icon = Image::from_bytes(include_bytes!("../icons/32x32.png"))?;

    TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon)
        .tooltip(tray_tooltip(is_live, 0.0, 0.0))
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            TRAY_OPEN_ID => open_main_window(app),
            TRAY_ELEVATE_ID => {
                if let Err(err) = elevate::restart_as_admin(app) {
                    eprintln!("netwatch-ui: {err}");
                }
            }
            TRAY_QUIT_ID => quit_app(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            let should_open = matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } | TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                }
            );
            if should_open {
                open_main_window(tray.app_handle());
            }
        })
        .build(app)?;

    Ok(())
}

/// Show and focus the existing main window, or create it from the config.
///
/// Recreating instead of hiding ensures a closed window's WebView2 instance is
/// fully released; opening again starts a fresh WebView2. On a `--minimized`
/// launch the window does not exist yet, so the first open also creates it.
fn open_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        return;
    }

    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|window| window.label == MAIN_WINDOW_LABEL)
        .cloned();
    let Some(config) = config else {
        eprintln!("netwatch-ui: no window config labelled '{MAIN_WINDOW_LABEL}'");
        return;
    };

    match WebviewWindowBuilder::from_config(app, &config).and_then(|builder| builder.build()) {
        Ok(window) => {
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_focus();
        }
        Err(err) => {
            eprintln!("netwatch-ui: failed to reopen main window: {err}");
        }
    }
}

/// Stop background capture (final SQLite flush + ETW cleanup) and exit.
fn quit_app(app: &AppHandle) {
    let state = app.state::<AppState>();
    state.quitting.store(true, Ordering::SeqCst);
    state.stop_background();
    app.exit(0);
}

/// Restart live capture and its ticker after an update handoff was aborted.
///
/// Used by `abort_update_exit` so a failed `update.install()` leaves NetWatch
/// fully responsive instead of stuck in a stopped state.
pub(crate) fn start_live_capture(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    let monitor = match NetworkMonitor::start() {
        Ok(monitor) => monitor,
        Err(err) => {
            let reason = friendly_live_error(&err);
            eprintln!("netwatch-ui: {reason}");
            *lock(&state.live_error) = Some(reason.clone());
            return Err(reason);
        }
    };
    *lock(&state.monitor) = Some(monitor);
    *lock(&state.live_error) = None;
    let ticker = spawn_ticker(app.clone());
    state.set_ticker(ticker);
    Ok(())
}

/// Spawn the 1-second ticker thread that feeds the live chart, table, and tray tooltip.
fn spawn_ticker(app: AppHandle) -> TickerHandle {
    let (stop_tx, stop_rx) = mpsc::channel::<()>();
    let join = thread::spawn(move || {
        let mut accumulator = TickAccumulator::new();
        loop {
            tick_once(&app, &mut accumulator);
            match stop_rx.recv_timeout(TICK_INTERVAL) {
                Ok(()) | Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    });
    TickerHandle::new(stop_tx, join)
}

/// Snapshot live traffic, record the speed sample, update the tray tooltip, and
/// notify the window if it currently exists. With the window closed the sample
/// is still recorded so the chart is populated the moment it is reopened.
fn tick_once(app: &AppHandle, accumulator: &mut TickAccumulator) {
    let state = app.state::<AppState>();
    let snapshots = state.raw_snapshot();
    let point = accumulator.next_point(&snapshots, Utc::now().timestamp());
    state.record_speed_point(point);

    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        update_tooltip(&tray, true, point.internet_rx_bps, point.internet_tx_bps);
    }

    if app.get_webview_window(MAIN_WINDOW_LABEL).is_none() {
        return;
    }

    let (vpn_active, vpn_adapters) = state.vpn_status();
    let payload = TrafficTickPayload {
        apps: snapshots.iter().map(AppTrafficSnapshotDto::from).collect(),
        point,
        vpn_active,
        vpn_adapters,
    };
    if let Err(err) = app.emit(TRAFFIC_TICK_EVENT, payload) {
        eprintln!("netwatch-ui: failed to emit {TRAFFIC_TICK_EVENT}: {err}");
    }
}
