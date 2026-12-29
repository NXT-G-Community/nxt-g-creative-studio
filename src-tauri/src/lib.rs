//! NXT-G Creative Studio.
mod brand;
mod commands;
mod designs;
mod discovery;
mod error;
mod fig_importer;
mod fonts;
mod host;
mod local_guard;
mod mcp;
mod offline_server;
mod proxy;
mod settings;
mod setup;
mod state;
mod updates;
mod windows;
mod workspaces;

use std::{
    ffi::OsString,
    fs::File,
    path::{Path, PathBuf},
    process::ExitCode,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use tauri::{
    AppHandle, Manager, RunEvent, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent,
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
use tracing_subscriber::fmt::writer::{BoxMakeWriter, MakeWriterExt};

use commands::receive_files;
use fonts::FontRegistry;
use mcp::bridge::CanvasBridge;
use state::AppState;

/// Started with Windows: only the icon next to the clock appears.
const BACKGROUND: &str = "--background";
/// Asks the running application to end. The setup uses it.
const QUIT: &str = "--quit";

/// The mark needs this long to come together once, counted from when its page is there.
const SPLASH_TIME: Duration = Duration::from_millis(1900);
/// Nobody waits longer than this for the mark.
const SPLASH_LIMIT: Duration = Duration::from_secs(5);
/// A launcher that has not reported by then is shown as it is.
const LAUNCHER_PATIENCE: Duration = Duration::from_secs(6);
static LAUNCHER_READY: tokio::sync::Notify = tokio::sync::Notify::const_new();
static SPLASH_SHOWN: tokio::sync::Notify = tokio::sync::Notify::const_new();

/// The dialog plugin replaces `confirm` and `alert` in every page with versions that need a
/// permission workspace pages do not have; `confirm()` would then always count as "yes".
const KEEP_NATIVE_DIALOGS: &str = "for (const name of ['alert', 'confirm']) {
  const native = window[name];
  Object.defineProperty(window, name, { configurable: true, get: () => native, set() {} });
}";

// ---------- start ----------

/// The page of the launcher has everything in place.
#[tauri::command]
fn launcher_ready() {
    LAUNCHER_READY.notify_one();
}

fn open_splash(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    WebviewWindowBuilder::new(app, "splash", WebviewUrl::App("splash.html".into()))
        .title(brand::NAME)
        .inner_size(720.0, 440.0)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .decorations(false)
        .shadow(true)
        .center()
        .background_color(tauri::window::Color(0x17, 0x17, 0x1B, 0xFF))
        .on_page_load(|_, page| {
            if matches!(page.event(), tauri::webview::PageLoadEvent::Finished) {
                SPLASH_SHOWN.notify_one();
            }
        })
        .build()
}

/// Shows the launcher, and creates it at the start or after it was closed. The work is done in a task
/// because the main thread must never wait here: it is the one that creates the window.
fn show_launcher(app: &AppHandle, with_splash: bool) {
    static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let _building = ONE_AT_A_TIME.lock().await;
        if let Some(window) = app.get_webview_window("launcher") {
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_focus();
            return;
        }
        if app.try_state::<AppState>().is_none() {
            return; // A second process was faster than our own start, which opens the launcher itself.
        }
        let Some(config) = app.config().app.windows.iter().find(|w| w.label == "launcher") else { return };
        let started = Instant::now();
        let splash = with_splash.then(|| open_splash(&app)).and_then(|splash| splash.inspect_err(|error| tracing::warn!(%error, "no splash screen")).ok());
        let mark = splash.is_some().then(|| {
            tauri::async_runtime::spawn(async {
                SPLASH_SHOWN.notified().await;
                tokio::time::sleep(SPLASH_TIME).await;
            })
        });
        // An answer from a launcher that was closed in the meantime does not count.
        let _ = tokio::time::timeout(Duration::ZERO, LAUNCHER_READY.notified()).await;
        let window = match WebviewWindowBuilder::from_config(&app, config).and_then(|b| b.build()) {
            Ok(window) => window,
            Err(error) => {
                tracing::error!(%error, "could not open the launcher");
                return report_and_exit(&app, &error.to_string());
            }
        };
        if tokio::time::timeout(LAUNCHER_PATIENCE, LAUNCHER_READY.notified()).await.is_err() {
            tracing::warn!("the launcher did not report that it is ready");
        }
        if let Some(mark) = mark {
            // Usually the page of the splash came long before the launcher; its time is then already running.
            tokio::select! {
                _ = mark => {}
                () = tokio::time::sleep(SPLASH_LIMIT.saturating_sub(started.elapsed())) => {}
            }
        }
        let _ = window.show();
        let _ = window.set_focus();
        if let Some(splash) = splash {
            let _ = splash.destroy();
        }
    });
}

/// A program without a console has no other way to say why it does not start.
fn report_and_exit(app: &AppHandle, reason: &str) {
    let handle = app.clone();
    app.dialog()
        .message(format!("{} could not start.\n\n{reason}", brand::NAME))
        .title(brand::NAME)
        .kind(MessageDialogKind::Error)
        .show(move |_| handle.exit(1));
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let menu = Menu::with_items(
        app,
        &[
            &MenuItem::with_id(app, "launcher", "Open the studio", true, None::<&str>)?,
            &MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?,
        ],
    )?;
    let mut tray = TrayIconBuilder::with_id("main").tooltip(brand::NAME).menu(&menu).on_menu_event(|app, event| match event.id().as_ref() {
        "launcher" => show_launcher(app, false),
        "quit" => app.exit(0),
        _ => {}
    });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app).map(drop)
}

/// Creates the data folder readable for its owner only: it holds login cookies and offline designs.
fn prepare_data_folder(app: &AppHandle) -> error::Result<()> {
    let root = state::data_root(app)?;
    std::fs::create_dir_all(&root)?;
    #[cfg(unix)]
    std::fs::set_permissions(&root, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    Ok(())
}

fn start(app: &AppHandle) -> error::Result<()> {
    prepare_data_folder(app)?;
    let store = workspaces::WorkspaceStore::load(app.path().app_config_dir()?.join("workspaces.json"))?;
    let bridge = Arc::new(CanvasBridge::new(Arc::new(host::TauriGateway(app.clone()))));
    let settings = settings::SettingsStore::load(app.path().app_config_dir()?.join("settings.json"));
    app.manage(AppState::new(store, settings, bridge));

    designs::clear_leftovers(app);

    // Scanning takes up to a second with many fonts; the launcher does not wait for it.
    let fonts_app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let registry = FontRegistry::scan();
        tracing::info!(fonts = registry.list().len(), "local fonts scanned");
        *fonts_app.state::<AppState>().fonts.lock().unwrap_or_else(PoisonError::into_inner) = Arc::new(registry);
    });
    commands::start_mcp(app);

    // Some Linux desktops have no tray; the application works without it.
    if let Err(error) = build_tray(app) {
        tracing::warn!(%error, "no system tray");
    }
    let cwd = std::env::current_dir().unwrap_or_default();
    receive_files(app, std::env::args().skip(1), &cwd);
    let reopen = updates::take_reopen(app);
    if !std::env::args().any(|a| a == BACKGROUND) || app.tray_by_id("main").is_none() {
        show_launcher(app, true);
    }
    if !reopen.is_empty() {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            for id in reopen {
                if let Err(error) = windows::open(&app, id).await {
                    tracing::warn!(%error, "a workspace could not be opened again after the update");
                }
            }
        });
    }
    setup::report_started();
    updates::start(app);
    Ok(())
}

/// `%LOCALAPPDATA%\dev.nxt-g.creative-studio\logs\studio.log` on Windows.
fn log_path() -> Option<PathBuf> {
    Some(dirs::data_local_dir()?.join(brand::IDENTIFIER).join("logs").join("studio.log"))
}

/// One older file is kept.
fn log_file(path: &Path) -> Option<File> {
    const MAX_SIZE: u64 = 4 << 20;
    std::fs::create_dir_all(path.parent()?).ok()?;
    if std::fs::metadata(path).is_ok_and(|m| m.len() > MAX_SIZE) {
        let _ = std::fs::rename(path, path.with_extension("old.log"));
    }
    File::options().create(true).append(true).open(path).ok()
}

fn start_logging(path: Option<PathBuf>) {
    let writer = match path.and_then(|path| log_file(&path)) {
        Some(file) => BoxMakeWriter::new(std::io::stderr.and(Mutex::new(file))),
        None => BoxMakeWriter::new(std::io::stderr),
    };
    let filter = tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into());
    tracing_subscriber::fmt().with_env_filter(filter).with_ansi(false).with_writer(writer).init();
}

fn on_window_event(window: &tauri::Window, event: &WindowEvent) {
    let Some(id) = windows::workspace_of_label(window.label()) else { return };
    let state = window.state::<AppState>();
    match event {
        WindowEvent::Focused(true) => {
            state.bridge.focused(window.label());
            if let Err(error) = state.workspaces.set_active(id) {
                tracing::warn!(%error, "could not store the active workspace");
            }
        }
        WindowEvent::Destroyed => {
            state.windows.closed(window.label());
            state.channels.lock().unwrap_or_else(PoisonError::into_inner).remove(window.label());
            state.bridge.window_closed(window.label());
            designs::window_closed(window.app_handle(), window.label());
        }
        _ => return,
    }
    windows::notify_launcher(window.app_handle());
}

fn context() -> tauri::Context {
    tauri::generate_context!()
}

pub fn run() -> ExitCode {
    let arguments: Vec<OsString> = std::env::args_os().skip(1).collect();
    let program = std::env::current_exe().unwrap_or_default();
    match setup::task(&arguments, &program) {
        Some((task, silent)) => {
            start_logging(Some(setup::log_path()));
            setup::run(task, silent, context())
        }
        // The setup window is open and starts the application itself. Only its own request to end may pass.
        None if setup::is_working() && !arguments.iter().any(|a| a == QUIT) => ExitCode::SUCCESS,
        None => {
            start_logging(log_path());
            run_studio();
            ExitCode::SUCCESS
        }
    }
}

fn run_studio() {
    let native_dialogs = tauri::plugin::Builder::<tauri::Wry>::new("native-dialogs").js_init_script_on_all_frames(KEEP_NATIVE_DIALOGS).build();

    tauri::Builder::default()
        // Must be the first plugin: a second process passes its arguments on and exits.
        .plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
            if args.iter().any(|a| a == QUIT) {
                return app.exit(0);
            }
            if args.iter().any(|a| a == BACKGROUND) {
                return;
            }
            receive_files(app, args.into_iter().skip(1), Path::new(&cwd));
            show_launcher(app, false);
        }))
        .plugin(native_dialogs) // before the dialog plugin, whose script it blocks
        .plugin(tauri_plugin_dialog::init())
        // Its click handler would swallow target="_blank" links, which `windows.rs` handles.
        .plugin(tauri_plugin_opener::Builder::new().open_js_links_on_click(false).build())
        .setup(|app| {
            if std::env::args().any(|a| a == QUIT) {
                app.handle().exit(0); // There was no running application to pass this on to.
                return Ok(());
            }
            if let Err(error) = start(app.handle()) {
                tracing::error!(%error, "the start failed");
                report_and_exit(app.handle(), &error.to_string());
            }
            Ok(())
        })
        .on_window_event(on_window_event)
        .invoke_handler(tauri::generate_handler![
            workspaces::list_workspaces,
            workspaces::save_workspace,
            workspaces::delete_workspace,
            workspaces::clear_workspace_data,
            workspaces::check_server_health,
            workspaces::open_workspace,
            workspaces::open_offline_studio,
            commands::list_local_fonts,
            commands::read_local_font,
            designs::pick_designs,
            designs::convert_design,
            designs::read_design,
            designs::drop_design,
            commands::analyze_fig_libraries,
            commands::import_fig_file,
            commands::take_opened_files,
            commands::import_penpot_offline,
            commands::mcp_canvas_subscribe,
            commands::mcp_command_response,
            commands::mcp_canvas_status,
            commands::mcp_status,
            commands::mcp_client_config,
            settings::app_info,
            settings::change_settings,
            settings::claude_seen,
            updates::update_status,
            updates::check_for_update,
            updates::update_later,
            updates::install_update,
            launcher_ready,
        ])
        .build(context())
        .expect("the application could not start")
        .run(|app, event| match event {
            RunEvent::ExitRequested { code: None, api, .. } if commands::stays_in_background(app) => api.prevent_exit(),
            RunEvent::Exit => {
                if let Some(state) = app.try_state::<AppState>() {
                    state.shutdown.cancel();
                }
                fig_importer::remove_unfinished();
            }
            _ => {}
        });
}
