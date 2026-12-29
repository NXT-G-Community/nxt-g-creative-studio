//! Design files for the import on the Home page of a workspace. The person picks them in the system's own dialog, so a
//! page can never name a path: it gets an id, and only the window the dialog belonged to can use it. A `.fig` file is
//! converted here first, and the page only ever reads the result.
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use serde::Serialize;
use serde_json::{Value, json};
use tauri::{AppHandle, Manager, State, WebviewWindow, ipc::Channel};
use tauri_plugin_dialog::DialogExt;
use uuid::Uuid;

use crate::{
    commands,
    error::{Result, StudioError},
    state::{self, AppState},
};

/// How many files a window can hold at a time, and how much of one it gets with one call.
const MOST_FILES: usize = 100;
const MOST_BYTES: u32 = 8 * 1024 * 1024;
/// A page that opens the dialog again and again must not keep the person from getting back to the window.
const MOST_DIALOGS: usize = 5;
const DIALOGS_IN: Duration = Duration::from_secs(30);

/// A conversion can take a gigabyte of memory, so all windows take turns.
static TURN: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);

#[derive(Default)]
pub struct Designs(Mutex<Inner>);

#[derive(Default)]
struct Inner {
    picked: HashMap<Uuid, Design>,
    /// Windows whose dialog is open.
    asking: HashSet<String>,
    /// When a window opened its last dialogs.
    asked: HashMap<String, Vec<Instant>>,
}

#[derive(Clone)]
struct Design {
    window: String,
    picked: PathBuf,
    /// What the page may read: the file itself, or for a `.fig` file what was made of it.
    readable: Option<PathBuf>,
    converting: bool,
}

#[derive(Debug, Serialize)]
pub struct PickedDesign {
    id: Uuid,
    name: String,
    size: u64,
    kind: &'static str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConvertedDesign {
    size: u64,
    missing_fonts: Vec<String>,
    /// Instances whose component is in a library that was not converted before this file.
    orphans: usize,
}

fn unknown() -> StudioError {
    StudioError::InvalidInput("this file is no longer in the list".into())
}

fn is_kind(path: &Path, kind: &str) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(kind))
}

impl Designs {
    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn add(&self, window: &str, paths: Vec<PathBuf>) -> Result<Vec<PickedDesign>> {
        let mut inner = self.inner();
        if inner.picked.values().filter(|d| d.window == window).count() + paths.len() > MOST_FILES {
            return Err(StudioError::InvalidInput(format!("choose at most {MOST_FILES} files at a time")));
        }
        let mut added = Vec::new();
        for path in paths {
            // The filter of the dialog can be switched off.
            let kind = if is_kind(&path, "fig") { "fig" } else if is_kind(&path, "penpot") { "penpot" } else { continue };
            let Ok(about) = std::fs::metadata(&path) else { continue };
            if !about.is_file() {
                continue;
            }
            let id = Uuid::new_v4();
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let readable = (kind == "penpot").then(|| path.clone());
            inner.picked.insert(id, Design { window: window.to_owned(), picked: path, readable, converting: false });
            added.push(PickedDesign { id, name, size: about.len(), kind });
        }
        Ok(added)
    }

    fn get(&self, window: &str, id: Uuid) -> Result<Design> {
        self.inner().picked.get(&id).filter(|d| d.window == window).cloned().ok_or_else(unknown)
    }

    /// Every file is converted once, however often a page asks. Returns where the `.fig` file is.
    fn start(&self, window: &str, id: Uuid) -> Result<PathBuf> {
        let mut inner = self.inner();
        let design = inner.picked.get_mut(&id).filter(|d| d.window == window).ok_or_else(unknown)?;
        if !is_kind(&design.picked, "fig") {
            return Err(StudioError::InvalidInput("only .fig files are converted".into()));
        }
        if design.converting || design.readable.is_some() {
            return Err(StudioError::InvalidInput("this file is converted already".into()));
        }
        design.converting = true;
        Ok(design.picked.clone())
    }

    /// `made` is the result of a conversion, or `None` when there is none. False when the file left the list meanwhile.
    fn finish(&self, window: &str, id: Uuid, made: Option<PathBuf>) -> bool {
        let mut inner = self.inner();
        let Some(design) = inner.picked.get_mut(&id).filter(|d| d.window == window) else { return false };
        design.converting = false;
        design.readable = made;
        true
    }

    /// Returns the converted file, which nobody needs any more. What the person picked is theirs and stays.
    fn remove(&self, window: &str, id: Uuid) -> Option<PathBuf> {
        let mut inner = self.inner();
        inner.picked.get(&id).filter(|d| d.window == window)?;
        inner.picked.remove(&id).filter(|d| is_kind(&d.picked, "fig")).and_then(|d| d.readable)
    }

    fn remove_files(&self, window: &str) {
        self.inner().picked.retain(|_, d| d.window != window);
    }

    fn remove_window(&self, window: &str) {
        self.remove_files(window);
        let mut inner = self.inner();
        inner.asking.remove(window);
        inner.asked.remove(window);
    }

    fn may_ask(&self, window: &str, now: Instant) -> bool {
        let mut inner = self.inner();
        let asked = inner.asked.entry(window.to_owned()).or_default();
        asked.retain(|at| now.duration_since(*at) < DIALOGS_IN);
        let allowed = asked.len() < MOST_DIALOGS;
        if allowed {
            asked.push(now);
        }
        allowed
    }
}

/// Where converted files wait until the page has read them. Those of one window share a folder, because that is where the
/// importer looks for the libraries of a file.
fn waiting_room(app: &AppHandle) -> Result<PathBuf> {
    Ok(state::data_root(app)?.join("incoming"))
}

fn read_part(path: &Path, from: u64, size: u32) -> Result<Vec<u8>> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(from))?;
    let mut part = Vec::new();
    file.take(size.min(MOST_BYTES).into()).read_to_end(&mut part)?;
    Ok(part)
}

/// What an earlier run could not remove, for example because the computer was switched off.
pub fn clear_leftovers(app: &AppHandle) {
    if let Ok(room) = waiting_room(app) {
        let _ = std::fs::remove_dir_all(room);
    }
}

pub fn window_closed(app: &AppHandle, window: &str) {
    page_left(app, window);
    app.state::<AppState>().designs.remove_window(window);
}

/// Another page has none of the ids of the last one.
pub fn page_left(app: &AppHandle, window: &str) {
    app.state::<AppState>().designs.remove_files(window);
    if let Ok(room) = waiting_room(app) {
        let _ = std::fs::remove_dir_all(room.join(window));
    }
}

#[tauri::command]
pub async fn pick_designs(app: AppHandle, window: WebviewWindow, state: State<'_, AppState>) -> Result<Vec<PickedDesign>> {
    let label = window.label().to_owned();
    if !state.designs.inner().asking.insert(label.clone()) {
        return Ok(vec![]); // the dialog is open already
    }
    if !state.designs.may_ask(&label, Instant::now()) {
        state.designs.inner().asking.remove(&label);
        return Err(StudioError::InvalidInput("this window was opened too often; wait half a minute".into()));
    }
    let (send, answer) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_parent(&window)
        .set_title("Choose designs")
        .add_filter("Designs", &["fig", "penpot"])
        .pick_files(move |paths| drop(send.send(paths)));
    let answer = answer.await;
    state.designs.inner().asking.remove(&label);
    let paths = answer.ok().flatten().unwrap_or_default().into_iter().filter_map(|p| p.into_path().ok()).collect();
    state.designs.add(&label, paths)
}

/// Makes a Penpot file of a `.fig` file. `channel` gets `{share, step}` on the way.
#[tauri::command]
pub async fn convert_design(app: AppHandle, window: WebviewWindow, state: State<'_, AppState>, id: Uuid, channel: Channel<Value>) -> Result<ConvertedDesign> {
    let label = window.label();
    let fig = state.designs.start(label, id)?;
    let made = convert(&app, fig, waiting_room(&app)?.join(label), channel).await;
    let path = made.as_ref().ok().map(|(path, _)| path.clone());
    if !state.designs.finish(label, id, path.clone()) {
        if let Some(path) = path {
            let _ = std::fs::remove_file(path);
        }
        return Err(unknown());
    }
    made.map(|(_, about)| about)
}

async fn convert(app: &AppHandle, fig: PathBuf, folder: PathBuf, channel: Channel<Value>) -> Result<(PathBuf, ConvertedDesign)> {
    let _turn = TURN.acquire().await;
    std::fs::create_dir_all(&folder)?;
    let progress = move |share: f64, step: &str| {
        let _ = channel.send(json!({ "share": share, "step": step }));
    };
    let report = commands::import_with(app, fig, Some(folder), progress).await?;
    let size = std::fs::metadata(&report.output_path)?.len();
    Ok((report.output_path, ConvertedDesign { size, missing_fonts: report.missing_fonts, orphans: report.orphans.len() }))
}

#[tauri::command]
pub async fn read_design(window: WebviewWindow, state: State<'_, AppState>, id: Uuid, from: u64, size: u32) -> Result<tauri::ipc::Response> {
    let path = state.designs.get(window.label(), id)?.readable.ok_or_else(|| StudioError::InvalidInput("this file is not converted yet".into()))?;
    commands::blocking(move || read_part(&path, from, size)).await.map(tauri::ipc::Response::new)
}

#[tauri::command]
pub async fn drop_design(window: WebviewWindow, state: State<'_, AppState>, id: Uuid) -> Result<()> {
    if let Some(made) = state.designs.remove(window.label(), id) {
        let _ = std::fs::remove_file(made);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_reads_only_what_was_picked_in_its_own_window() {
        let folder = tempfile::tempdir().unwrap();
        let write = |name: &str| {
            let path = folder.path().join(name);
            std::fs::write(&path, b"0123456789").unwrap();
            path
        };
        let designs = Designs::default();
        let added = designs.add("ws-a", vec![write("One.fig"), write("Two.PENPOT"), write("notes.txt"), folder.path().join("gone.fig")]).unwrap();
        assert_eq!(added.iter().map(|d| (d.name.as_str(), d.kind, d.size)).collect::<Vec<_>>(), [("One.fig", "fig", 10), ("Two.PENPOT", "penpot", 10)]);
        let (fig, penpot) = (added[0].id, added[1].id);

        assert!(designs.get("ws-b", penpot).is_err() && designs.get("ws-a", Uuid::new_v4()).is_err());
        // The Figma file itself is never handed out, only what was made of it.
        assert!(designs.get("ws-a", fig).unwrap().readable.is_none());
        assert!(designs.start("ws-b", fig).is_err() && designs.start("ws-a", penpot).is_err());
        assert!(designs.start("ws-a", fig).unwrap().ends_with("One.fig"));
        assert!(!designs.finish("ws-b", fig, Some(write("made.penpot"))) && designs.finish("ws-a", fig, Some(write("made.penpot"))));
        assert!(designs.get("ws-a", fig).unwrap().readable.unwrap().ends_with("made.penpot"));

        let path = designs.get("ws-a", penpot).unwrap().readable.unwrap();
        assert_eq!((read_part(&path, 0, 4).unwrap(), read_part(&path, 8, 4).unwrap(), read_part(&path, 99, 4).unwrap()), (b"0123".to_vec(), b"89".to_vec(), vec![]));

        assert_eq!((designs.remove("ws-b", penpot), designs.remove("ws-b", fig)), (None, None));
        assert!(designs.get("ws-a", penpot).is_ok() && designs.get("ws-a", fig).is_ok());
        designs.remove_window("ws-a");
        assert!(designs.get("ws-a", penpot).is_err() && designs.get("ws-a", fig).is_err());
    }

    #[test]
    fn a_file_is_converted_once_and_only_the_result_is_removed() {
        let folder = tempfile::tempdir().unwrap();
        let write = |name: &str| {
            let path = folder.path().join(name);
            std::fs::write(&path, b"x").unwrap();
            path
        };
        let designs = Designs::default();
        let ids: Vec<_> = designs.add("ws-a", vec![write("One.fig"), write("Two.penpot")]).unwrap().iter().map(|d| d.id).collect();
        designs.start("ws-a", ids[0]).unwrap();
        assert!(designs.start("ws-a", ids[0]).is_err(), "it runs already");
        assert!(designs.finish("ws-a", ids[0], None));
        designs.start("ws-a", ids[0]).expect("after a failure it can be tried again");
        let made = write("One.penpot");
        assert!(designs.finish("ws-a", ids[0], Some(made.clone())));
        assert!(designs.start("ws-a", ids[0]).is_err(), "the result is there");
        // What the person picked themself is never deleted.
        assert_eq!((designs.remove("ws-a", ids[0]), designs.remove("ws-a", ids[1])), (Some(made.clone()), None));
        assert!(!designs.finish("ws-a", ids[0], Some(made)), "it left the list while it was converted");
    }

    #[test]
    fn a_window_cannot_keep_the_dialog_open() {
        let (designs, start) = (Designs::default(), Instant::now());
        assert_eq!((0..50).filter(|_| designs.may_ask("ws-a", start)).count(), MOST_DIALOGS);
        designs.remove_files("ws-a"); // a reload does not help
        assert!(!designs.may_ask("ws-a", start + DIALOGS_IN / 2) && designs.may_ask("ws-b", start));
        assert!(designs.may_ask("ws-a", start + DIALOGS_IN));
    }

    #[test]
    fn a_window_holds_a_limited_number_of_files() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.fig");
        std::fs::write(&path, b"x").unwrap();
        let designs = Designs::default();
        assert_eq!(designs.add("ws-a", vec![path.clone(); MOST_FILES]).unwrap().len(), MOST_FILES);
        assert!(designs.add("ws-a", vec![path.clone()]).is_err());
        assert_eq!(designs.add("ws-b", vec![path]).unwrap().len(), 1);
    }
}
