//! The setup window: this program started with a package installs, updates and removes itself.
//!
//! - `--setup <package> [/S]`: what the installer starts. `/S` works without a window.
//! - `--apply-update <package> <folder> <process>`: what the running application starts to replace itself.
//! - `--uninstall [/S]`: what Windows starts. A program cannot delete itself, so a copy goes on with
//!   `--uninstall-from <folder> [/S]`.
pub mod claude;
pub mod install;
pub mod package;
pub mod system;

use std::{
    ffi::OsString,
    fs::{File, TryLockError},
    path::{Path, PathBuf},
    process::ExitCode,
    sync::{
        Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder, WindowEvent};

use self::{
    install::{Job, Older, Options, Places, Progress},
    package::Package,
};
use crate::{
    brand,
    error::{Result, StudioError},
};

const WINDOW: &str = "setup";
const WEBVIEW_DOWNLOAD: &str = "https://go.microsoft.com/fwlink/p/?LinkId=2124703";
/// Temporary folders of this program start with this.
const TEMPORARY: &str = "nxt-g-setup-";
/// The setup names a file here, and the program it starts creates that file when it is ready.
const STARTED: &str = "NXT_G_STARTED";
/// Nobody waits longer than this for a new version to start.
const START_LIMIT: Duration = Duration::from_secs(90);
/// Next to the package: the version that did not start.
pub const FAILED: &str = "did-not-start";

#[derive(Debug, Clone, PartialEq)]
pub enum Task {
    Install { package: PathBuf },
    Apply { package: PathBuf, folder: PathBuf, process: u32 },
    /// Started from inside the folder, which has to go.
    LeaveFolder { folder: PathBuf },
    Remove { folder: PathBuf },
}

/// `None`: these are not the arguments of a setup. The flag is `/S`.
pub fn task(arguments: &[OsString], program: &Path) -> Option<(Task, bool)> {
    let silent = arguments.iter().any(|a| a.eq_ignore_ascii_case("/S"));
    let path = |index: usize| arguments.get(index).map(PathBuf::from);
    let task = match arguments.first()?.to_str()? {
        "--setup" => Task::Install { package: path(1)? },
        "--apply-update" => Task::Apply { package: path(1)?, folder: path(2)?, process: arguments.get(3)?.to_str()?.parse().ok()? },
        "--uninstall" => Task::LeaveFolder { folder: program.parent()?.to_owned() },
        "--uninstall-from" => Task::Remove { folder: path(1)? },
        _ => return None,
    };
    Some((task, silent))
}

// ---------- one at a time ----------

fn lock_file() -> std::io::Result<File> {
    File::options().read(true).write(true).create(true).truncate(false).open(std::env::temp_dir().join("nxt-g-setup.lock"))
}

/// The files of the application are being exchanged. It must not start now: it would clean up what the setup needs.
pub fn is_working() -> bool {
    lock_file().is_ok_and(|file| matches!(file.try_lock_shared(), Err(TryLockError::WouldBlock)))
}

/// Windows takes the lock away when its process ends, however it ends.
fn lock() -> Result<File> {
    let (file, start) = (lock_file()?, Instant::now());
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::Error(error)) => return Err(error.into()),
            // An application that starts looks at the lock for a moment.
            Err(TryLockError::WouldBlock) if start.elapsed() < Duration::from_secs(2) => std::thread::sleep(Duration::from_millis(50)),
            Err(TryLockError::WouldBlock) => return Err(StudioError::other("another setup is at work. Wait until it has finished, then try again")),
        }
    }
}

/// While this lives, the window stays open and no other setup and no application starts.
struct Work<'a>(&'a Setup);

impl Drop for Work<'_> {
    fn drop(&mut self) {
        self.0.unlock();
        self.0.working.store(false, Ordering::SeqCst);
    }
}

pub struct Setup {
    task: Task,
    places: Places,
    older: Option<Older>,
    stop: AtomicBool,
    working: AtomicBool,
    lock: Mutex<Option<File>>,
    /// Where the program is after the work.
    folder: Mutex<Option<PathBuf>>,
}

impl Setup {
    fn new(task: Task) -> Result<Self> {
        let mut early = None;
        let older = match &task {
            Task::Apply { folder, .. } => {
                // At once, so that nobody starts the old version again while this window is still being made.
                early = Some(lock()?);
                let version = install::read_record(folder).map(|r| r.version).unwrap_or_default();
                Some(Older { version, newer: false, folder: folder.clone() })
            }
            Task::Remove { folder } | Task::LeaveFolder { folder } => {
                install::read_record(folder).map(|r| Older { version: r.version, newer: false, folder: folder.clone() })
            }
            Task::Install { package } => install::find_older(&Package::open(package)?.index.version),
        };
        let (stop, working) = (AtomicBool::new(false), AtomicBool::new(false));
        Ok(Self { places: Places::of_this_user()?, older, stop, working, lock: Mutex::new(early), folder: Mutex::default(), task })
    }

    fn held(&self) -> MutexGuard<'_, Option<File>> {
        self.lock.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn unlock(&self) {
        *self.held() = None;
    }

    fn begin(&self) -> Result<Work<'_>> {
        if self.working.swap(true, Ordering::SeqCst) {
            return Err(StudioError::other("the setup is already at work"));
        }
        let work = Work(self);
        self.stop.store(false, Ordering::SeqCst);
        let mut held = self.held();
        if held.is_none() {
            *held = Some(lock()?);
        }
        drop(held);
        Ok(work)
    }

    /// The choices of the last time, or the ones that suit most people.
    fn options(&self) -> Options {
        let Some(older) = &self.older else { return Options::default() };
        let known = install::read_record(&older.folder).map(|r| r.options).unwrap_or_default();
        // This one can be changed in the application, which leaves the record alone.
        Options { folder: None, autostart: install::autostart(&older.program()), ..known }
    }

    fn package(&self) -> Result<&Path> {
        match &self.task {
            Task::Install { package } | Task::Apply { package, .. } => Ok(package),
            _ => Err(StudioError::other("there is nothing to install")),
        }
    }

    /// Call it with a `Work` in hand. `keep_old`: the caller finds out whether the new version starts.
    fn install(&self, options: Options, keep_old: bool, report: &mut dyn FnMut(Progress)) -> Result<Vec<String>> {
        if self.older.is_some() {
            self.wait_for_starter();
            self.close_app()?;
        }
        let job = Job { places: &self.places, options, replaces: self.older.clone(), keep_old, stop: &self.stop };
        let (folder, notes) = install::install(Package::open(self.package()?)?, &job, report)?;
        tracing::info!(folder = %folder.display(), ?notes, "installed");
        *self.folder.lock().unwrap_or_else(PoisonError::into_inner) = Some(folder);
        Ok(notes)
    }

    fn installed(&self) -> Option<PathBuf> {
        let done = self.folder.lock().unwrap_or_else(PoisonError::into_inner).clone();
        done.or_else(|| self.older.as_ref().map(|o| o.folder.clone()))
    }

    /// The running application, without the bridges that Claude started.
    fn running(&self) -> Vec<system::Process> {
        let Some(older) = &self.older else { return Vec::new() };
        system::processes_in(&[&older.folder]).into_iter().filter(|p| system::same_path(&p.path, &older.program())).collect()
    }

    /// Asks the application to end, and ends it when it does not.
    fn close_app(&self) -> Result<()> {
        let (Some(older), running) = (&self.older, self.running()) else { return Ok(()) };
        if running.is_empty() {
            return Ok(());
        }
        let pids: Vec<u32> = running.iter().map(|p| p.pid).collect();
        launch(&older.program(), &["--quit"])?;
        for pid in pids {
            if !system::wait_for_exit(pid, Duration::from_secs(12)) {
                system::terminate(pid);
            }
        }
        if self.running().is_empty() { Ok(()) } else { Err(StudioError::other("the studio could not be closed. Choose Quit in its menu next to the clock, then try again")) }
    }

    /// The process that started an update ends by itself, because it asked for it.
    fn wait_for_starter(&self) {
        if let Task::Apply { process, .. } = &self.task
            && !system::wait_for_exit(*process, Duration::from_secs(20))
            && self.running().iter().any(|p| p.pid == *process)
        {
            system::terminate(*process);
        }
    }
}

fn spawn(program: &Path, arguments: &[&str], sign: Option<&Path>) -> Result<std::process::Child> {
    let mut command = std::process::Command::new(program);
    command.args(arguments).current_dir(program.parent().unwrap_or(Path::new(".")));
    command.envs(sign.map(|path| (STARTED, path)));
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0000_0200); // CREATE_NEW_PROCESS_GROUP
    command.spawn().map_err(|e| StudioError::other(format!("{} could not be started ({e})", program.display())))
}

/// Starts a program that lives on after this one.
pub fn launch(program: &Path, arguments: &[&str]) -> Result<()> {
    spawn(program, arguments, None).map(drop)
}

/// The application calls this when it is ready.
pub fn report_started() {
    if let Some(path) = std::env::var_os(STARTED) {
        let _ = File::create_new(path);
    }
}

/// Starts the new version and waits until it is ready. An error: it could not start, or gave up before that.
fn try_new_version(program: &Path) -> Result<()> {
    let folder = tempfile::Builder::new().prefix(TEMPORARY).tempdir()?;
    let sign = folder.path().join("started");
    let mut child = spawn(program, &[], Some(&sign))?;
    let start = Instant::now();
    while start.elapsed() < START_LIMIT && !sign.exists() {
        match child.try_wait()? {
            // It passed on to one that was faster.
            Some(status) if status.success() => return Ok(()),
            Some(status) => return Err(StudioError::other(format!("it ended at once, {status}"))),
            None => std::thread::sleep(Duration::from_millis(100)),
        }
    }
    Ok(())
}

/// Puts this program where it can replace the installed one, and starts it there.
fn leave_folder(folder: &Path, silent: bool) -> Result<()> {
    let away = tempfile::Builder::new().prefix(TEMPORARY).tempdir()?.keep();
    for name in [brand::APP_EXE, install::LOADER] {
        if folder.join(name).exists() {
            std::fs::copy(folder.join(name), away.join(name))?;
        }
    }
    let folder = folder.display().to_string();
    let mut arguments = vec!["--uninstall-from", &folder];
    arguments.extend(silent.then_some("/S"));
    launch(&away.join(brand::APP_EXE), &arguments)
}

/// Copies of earlier setups that were still in use when they ended.
fn sweep_temporary() {
    let own = std::env::current_exe().unwrap_or_default();
    for entry in std::fs::read_dir(std::env::temp_dir()).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with(TEMPORARY) && !own.starts_with(entry.path()) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

// ---------- without a window ----------

fn work_silently(setup: &Setup) -> Result<()> {
    match &setup.task {
        Task::Install { .. } if setup.older.as_ref().is_some_and(|older| older.newer) => {
            tracing::info!(older = ?setup.older, "a newer version is installed, so there is nothing to do");
        }
        Task::Install { .. } | Task::Apply { .. } => {
            let _work = setup.begin()?;
            setup.install(setup.options(), false, &mut |_| {})?;
        }
        Task::Remove { folder } => {
            let _work = setup.begin()?;
            setup.close_app()?;
            install::uninstall(&setup.places, folder, false, &mut |_| {})?;
        }
        Task::LeaveFolder { folder } => leave_folder(folder, true)?,
    }
    Ok(())
}

// ---------- commands ----------

async fn blocking<T: Send + 'static>(app: &AppHandle, work: impl FnOnce(&AppHandle, &Setup) -> Result<T> + Send + 'static) -> Result<T> {
    let app = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || work(&app, &app.state::<Setup>())).await.map_err(StudioError::other)?;
    result.inspect_err(|error| tracing::error!(%error, "a step of the setup failed"))
}

#[derive(Serialize)]
pub struct Info {
    mode: &'static str,
    version: String,
    size_mb: u64,
    folder: PathBuf,
    older: Option<Older>,
    options: Options,
}

#[tauri::command]
pub async fn setup_info(app: AppHandle) -> Result<Info> {
    blocking(&app, |_, setup| {
        let index = setup.package().ok().map(|p| Package::open(p).map(|p| p.index)).transpose()?;
        let mode = match setup.task {
            Task::Install { .. } => "install",
            Task::Apply { .. } => "apply",
            Task::Remove { .. } | Task::LeaveFolder { .. } => "uninstall",
        };
        Ok(Info {
            mode,
            size_mb: index.as_ref().map_or(0, |i| i.total().div_ceil(1 << 20)),
            version: index.map_or_else(|| brand::VERSION.to_owned(), |i| i.version),
            folder: setup.installed().unwrap_or_else(|| setup.places.default_folder()),
            older: setup.older.clone().filter(|_| mode == "install"),
            options: setup.options(),
        })
    })
    .await
}

#[tauri::command]
pub fn setup_folder(path: PathBuf) -> PathBuf {
    install::folder_below(&path)
}

/// `null` when the application is not running, else the number of its windows.
#[tauri::command]
pub async fn setup_running(app: AppHandle) -> Result<Option<usize>> {
    blocking(&app, |_, setup| {
        let pids: Vec<u32> = setup.running().iter().map(|p| p.pid).collect();
        Ok((!pids.is_empty()).then(|| system::count_windows(&pids)))
    })
    .await
}

#[tauri::command]
pub async fn setup_close_app(app: AppHandle) -> Result<()> {
    blocking(&app, |_, setup| setup.close_app()).await
}

#[derive(Serialize)]
pub struct Installed {
    notes: Vec<String>,
}

fn emit(app: &AppHandle, progress: Progress) {
    let _ = app.emit_to(WINDOW, "setup://progress", progress);
}

#[tauri::command]
pub async fn setup_install(app: AppHandle, options: Options) -> Result<Installed> {
    let install = move |app: &AppHandle, setup: &Setup| {
        let _work = setup.begin()?;
        Ok(Installed { notes: setup.install(options, false, &mut |p| emit(app, p))? })
    };
    blocking(&app, install).await
}

/// Replaces the program and starts the new one. When that one does not start, the version before comes back.
#[tauri::command]
pub async fn setup_apply(app: AppHandle) -> Result<()> {
    blocking(&app, |app, setup| {
        let _work = setup.begin()?;
        setup.install(setup.options(), true, &mut |p| emit(app, p))?;
        setup.unlock();
        let folder = setup.installed().ok_or_else(|| StudioError::other("the studio is not installed"))?;
        let Err(problem) = try_new_version(&folder.join(brand::APP_EXE)) else { return Ok(app.exit(0)) };
        tracing::error!(%problem, "the new version does not start");
        let not_opened = |error: StudioError| StudioError::other(format!("{NOT_OPENED}: The new version could not be started ({problem}), and the version before could not be brought back ({error})"));
        *setup.held() = Some(lock().map_err(not_opened)?);
        let version = install::go_back(&folder).map_err(not_opened)?;
        if let Ok(package) = setup.package() {
            let _ = std::fs::write(package.with_file_name(FAILED), Package::open(package)?.index.version);
        }
        Err(StudioError::other(format!("The new version could not be started ({problem}). Version {version} is back")))
    })
    .await
}

/// The page tells these errors apart: the program is installed, only its start failed.
const NOT_OPENED: &str = "NOT_OPENED";

fn open_studio(app: &AppHandle, setup: &Setup) -> Result<()> {
    let folder = setup.installed().ok_or_else(|| StudioError::other("the studio is not installed"))?;
    launch(&folder.join(brand::APP_EXE), &[]).map_err(|error| StudioError::other(format!("{NOT_OPENED}: {error}")))?;
    app.exit(0);
    Ok(())
}

#[tauri::command]
pub async fn setup_finish(app: AppHandle, shortcut: bool, open: bool) -> Result<()> {
    blocking(&app, move |app, setup| {
        if shortcut
            && let Some(folder) = setup.installed()
            && let Err(error) = install::desktop_shortcut(&setup.places, &folder)
        {
            tracing::warn!(%error, "the shortcut on the desktop could not be made");
        }
        if open { open_studio(app, setup) } else { Ok(app.exit(0)) }
    })
    .await
}

#[tauri::command]
pub async fn setup_uninstall(app: AppHandle, everything: bool) -> Result<()> {
    blocking(&app, move |app, setup| {
        let Task::Remove { folder } = &setup.task else { return Err(StudioError::other("there is nothing to remove")) };
        let _work = setup.begin()?;
        setup.close_app()?;
        let mut report = |total: f64| emit(app, Progress { part: (total * 6.0) as u8, share: total, total });
        install::uninstall(&setup.places, folder, everything, &mut report)
    })
    .await
}

#[tauri::command]
pub fn setup_cancel(setup: State<'_, Setup>) {
    setup.stop.store(true, Ordering::SeqCst);
}

/// For a message to whoever helps. The name of the user is left out.
#[tauri::command]
pub fn setup_details(setup: State<'_, Setup>, error: String) -> String {
    let log = std::fs::read_to_string(log_path()).unwrap_or_default();
    let lines: Vec<&str> = log.lines().rev().take(30).collect();
    let details = format!(
        "{} {}\n{}\n{:?}\nOlder: {:?}\nWebView2: {}\n\n{}",
        brand::NAME,
        brand::VERSION,
        error,
        setup.task,
        setup.older,
        tauri::webview_version().unwrap_or_default(),
        lines.into_iter().rev().collect::<Vec<_>>().join("\n")
    );
    let home = dirs::home_dir().map(|h| h.display().to_string()).filter(|h| h.len() > 3).unwrap_or_else(|| "\0".into());
    details.replace(&home, "~").replace(&home.replace('\\', "\\\\"), "~")
}

#[tauri::command]
pub fn setup_license() -> &'static str {
    include_str!("../../../LICENSE")
}

#[tauri::command]
pub fn setup_ready(app: AppHandle) {
    show(&app);
}

#[tauri::command]
pub fn setup_quit(app: AppHandle) {
    app.exit(0);
}

// ---------- the window ----------

fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(WINDOW) {
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Not in the data folder: a removal may delete that one.
pub fn log_path() -> PathBuf {
    std::env::temp_dir().join("nxt-g-setup.log")
}

fn open_window(app: &AppHandle, browser_data: PathBuf) -> tauri::Result<()> {
    let (width, height) = if matches!(app.state::<Setup>().task, Task::Apply { .. }) { (720.0, 440.0) } else { (920.0, 600.0) };
    WebviewWindowBuilder::new(app, WINDOW, WebviewUrl::App("setup.html".into()))
        .title(brand::NAME)
        .inner_size(width, height)
        .resizable(false)
        .maximizable(false)
        .decorations(false)
        .shadow(true)
        .center()
        .visible(false)
        .background_color(tauri::window::Color(0x17, 0x17, 0x1B, 0xFF))
        .data_directory(browser_data)
        .build()?;
    let app = app.clone();
    // The page says when it is ready. Should it never do that, a visible problem is better than an invisible one.
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(5)).await;
        show(&app);
    });
    Ok(())
}

pub fn run(task: Task, silent: bool, context: tauri::Context) -> ExitCode {
    sweep_temporary();
    let problem = |error: &dyn std::fmt::Display| format!("The setup could not go on. Nothing was changed.\n\n{error}\n\nDetails are in {}", log_path().display());
    let fail = |error: &dyn std::fmt::Display| {
        tracing::error!(%error, "the setup failed");
        if !silent {
            system::show_error(brand::NAME, &problem(error));
        }
        ExitCode::FAILURE
    };
    if silent {
        return match Setup::new(task).and_then(|setup| work_silently(&setup)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => fail(&error),
        };
    }
    if let Task::LeaveFolder { folder } = &task {
        return leave_folder(folder, false).map_or_else(|error| fail(&error), |()| ExitCode::SUCCESS);
    }
    if tauri::webview_version().is_err() {
        let text = format!(
            "{} needs Microsoft Edge WebView2. It is a part of Windows, but this computer does not have it.\n\nDownload it from Microsoft now? Run the downloaded file, then start this setup again.",
            brand::NAME
        );
        system::offer_download(brand::NAME, &text, WEBVIEW_DOWNLOAD);
        return ExitCode::FAILURE;
    }
    let setup = match Setup::new(task) {
        Ok(setup) => setup,
        Err(error) => return fail(&error),
    };
    let browser_data = match tempfile::Builder::new().prefix(TEMPORARY).tempdir() {
        Ok(folder) => folder.keep(),
        Err(error) => return fail(&error),
    };
    let data = browser_data.clone();
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(move |app| {
            app.manage(setup);
            // An error returned from here would end the program without a word.
            if let Err(error) = open_window(app.handle(), data) {
                tracing::error!(%error, "the window could not be opened");
                system::show_error(brand::NAME, &problem(&error));
                app.handle().exit(1);
            }
            Ok(())
        })
        // Alt+F4 or the taskbar, in the middle of the work: that would leave half a program behind.
        .on_window_event(|window, event| {
            let setup = window.state::<Setup>();
            if let WindowEvent::CloseRequested { api, .. } = event
                && setup.working.load(Ordering::SeqCst)
            {
                api.prevent_close();
                if matches!(setup.task, Task::Install { .. }) {
                    setup.stop.store(true, Ordering::SeqCst);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            setup_info,
            setup_folder,
            setup_running,
            setup_close_app,
            setup_install,
            setup_cancel,
            setup_finish,
            setup_details,
            setup_uninstall,
            setup_apply,
            setup_license,
            setup_ready,
            setup_quit,
        ])
        .build(context);
    match app {
        Ok(app) => {
            let code = app.run_return(|_, _| {});
            // The browser lets go of its files shortly after the window; the rest goes in the next setup.
            std::thread::sleep(Duration::from_millis(500));
            let _ = std::fs::remove_dir_all(browser_data);
            ExitCode::from(u8::try_from(code).unwrap_or(1))
        }
        Err(error) => fail(&error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(arguments: &[&str]) -> Option<(Task, bool)> {
        task(&arguments.iter().map(OsString::from).collect::<Vec<_>>(), Path::new("/p/nxt-g-studio"))
    }

    #[test]
    fn nothing_starts_while_files_are_exchanged() {
        let folder = tempfile::tempdir().unwrap();
        let setup = Setup::new(Task::Remove { folder: folder.path().into() }).unwrap();
        assert!(!is_working());
        let work = setup.begin().unwrap();
        assert!(is_working());
        assert!(setup.begin().is_err(), "a second click");
        assert!(is_working(), "which leaves the first one alone");
        drop(work);
        assert!(!is_working());
        drop(setup.begin().unwrap());

        // An update holds it from the start, before its window is there.
        let update = Setup::new(Task::Apply { package: "/p".into(), folder: folder.path().into(), process: 1 }).unwrap();
        assert!(is_working());
        assert!(setup.begin().is_err(), "another setup");
        drop(update);
        assert!(!is_working());
    }

    #[test]
    #[cfg(unix)]
    fn a_version_that_does_not_start_is_noticed() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().unwrap();
        let program = |name: &str, text: &str| {
            let path = folder.path().join(name);
            std::fs::write(&path, format!("#!/bin/sh\n{text}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            path
        };
        let start = Instant::now();
        try_new_version(&program("good", "touch \"$NXT_G_STARTED\"; sleep 20")).unwrap();
        try_new_version(&program("handed-over", "exit 0")).unwrap();
        assert!(try_new_version(&program("bad", "exit 3")).is_err());
        assert!(try_new_version(&folder.path().join("missing")).is_err());
        assert!(start.elapsed() < Duration::from_secs(15));
    }

    #[test]
    fn arguments_choose_the_task() {
        assert_eq!(parse(&["--setup", "/t/p.nxp"]), Some((Task::Install { package: "/t/p.nxp".into() }, false)));
        assert_eq!(parse(&["--setup", "/t/p.nxp", "/S"]).unwrap().1, true);
        assert_eq!(parse(&["--apply-update", "/p.nxp", "/f", "42"]), Some((Task::Apply { package: "/p.nxp".into(), folder: "/f".into(), process: 42 }, false)));
        assert_eq!(parse(&["--uninstall"]), Some((Task::LeaveFolder { folder: "/p".into() }, false)));
        assert_eq!(parse(&["--uninstall-from", "/f"]), Some((Task::Remove { folder: "/f".into() }, false)));
        // Everything else belongs to the application.
        for other in [&[][..], &["--setup"], &["--apply-update", "/p", "/f", "x"], &["C:/a.fig"], &["--background"]] {
            assert_eq!(parse(other), None, "{other:?}");
        }
    }
}
