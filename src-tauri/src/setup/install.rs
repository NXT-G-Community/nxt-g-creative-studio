//! Installing, updating and removing, step by step. Until every file is in place each step can be taken back, so
//! a failure leaves the computer as it was.
use std::{
    collections::BTreeSet,
    io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};

use super::{
    claude::{self, Outcome},
    package::{Entry, Package},
    system::{self, same_path},
};
use crate::{
    brand,
    error::{Result, StudioError},
};

const RECORD: &str = "install.json";
/// The program does not start without it.
pub const LOADER: &str = "WebView2Loader.dll";
/// Inside the program folder, so that a finished file only has to be renamed.
const STAGING: &str = ".new";
const RETIRED: &str = ".old";
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const CLASSES: &str = r"Software\Classes";
/// Extension, program id, name in the Explorer.
const FIG: (&str, &str, &str) = (".fig", "NXT-G.fig", "Figma design file");
const PENPOT: (&str, &str, &str) = (".penpot", "NXT-G.penpot", "Penpot design file");
/// The part of the mark that stands for shortcuts and file types; all others have files.
const LAST_PART: u8 = 6;
/// Share of the bar that is left for the steps after unpacking.
const LAST_SHARE: f64 = 0.06;

/// The folders of this user.
#[derive(Debug, Clone)]
pub struct Places {
    /// `%LOCALAPPDATA%`
    pub local: PathBuf,
    /// `%APPDATA%`
    pub roaming: PathBuf,
    pub start_menu: PathBuf,
    pub desktop: PathBuf,
}

impl Places {
    pub fn of_this_user() -> Result<Self> {
        let known = |path: Option<PathBuf>, name: &str| path.ok_or_else(|| StudioError::other(format!("Windows does not say where the {name} folder is")));
        Ok(Self {
            local: known(dirs::data_local_dir(), "local data")?,
            roaming: known(dirs::config_dir(), "data")?,
            start_menu: known(system::start_menu(), "Start menu")?,
            desktop: known(system::desktop(), "desktop")?,
        })
    }

    pub fn default_folder(&self) -> PathBuf {
        self.local.join("Programs").join(brand::NAME)
    }

    fn shortcut(&self) -> PathBuf {
        self.start_menu.join(format!("{}.lnk", brand::NAME))
    }

    fn data(&self) -> [PathBuf; 2] {
        [self.local.join(brand::IDENTIFIER), self.roaming.join(brand::IDENTIFIER)]
    }
}

/// The folder that is used when the user picks `chosen`: never the picked one itself, which may hold other things.
pub fn folder_below(chosen: &Path) -> PathBuf {
    let already = chosen.file_name().is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case(brand::NAME));
    if already { chosen.to_owned() } else { chosen.join(brand::NAME) }
}

/// What the user decided. Kept in `install.json`, so an update does not ask again.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Options {
    #[serde(default)]
    pub folder: Option<PathBuf>,
    pub open_files: bool,
    pub claude: bool,
    pub autostart: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self { folder: None, open_files: true, claude: true, autostart: false }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Record {
    pub version: String,
    /// What this program owns in its folder. Nothing else is ever removed there.
    pub entries: BTreeSet<String>,
    #[serde(flatten)]
    pub options: Options,
}

pub fn read_record(folder: &Path) -> Option<Record> {
    serde_json::from_slice(&std::fs::read(folder.join(RECORD)).ok()?).ok()
}

/// An installation that is already there.
#[derive(Debug, Clone, Serialize)]
pub struct Older {
    pub version: String,
    /// It is newer than this package.
    pub newer: bool,
    #[serde(skip)]
    pub folder: PathBuf,
}

impl Older {
    pub fn program(&self) -> PathBuf {
        self.folder.join(brand::APP_EXE)
    }
}

/// `2.10.0` is newer than `2.9.1`. Anything after the numbers does not count.
pub fn version_key(version: &str) -> [u64; 3] {
    let mut numbers = version.split(['.', '-', '+']).map_while(|part| part.parse().ok());
    std::array::from_fn(|_| numbers.next().unwrap_or(0))
}

pub fn find_older(this_version: &str) -> Option<Older> {
    let key = format!(r"{UNINSTALL_KEY}\{}", brand::NAME);
    let folder = PathBuf::from(system::reg_get(&key, "InstallLocation")?.trim_matches('"'));
    let version = read_record(&folder).map(|r| r.version).or_else(|| system::reg_get(&key, "DisplayVersion"))?;
    let older = Older { newer: version_key(&version) > version_key(this_version), version, folder };
    older.program().is_file().then_some(older)
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Progress {
    /// 0 to 6
    pub part: u8,
    /// How much of this part is done.
    pub share: f64,
    /// How much of everything is done.
    pub total: f64,
}

/// Steps to take back, last one first, unless the work gets finished.
#[derive(Default)]
struct Undo(Vec<Box<dyn FnOnce()>>);

impl Undo {
    fn add(&mut self, step: impl FnOnce() + 'static) {
        self.0.push(Box::new(step));
    }
    fn keep(mut self) {
        self.0.clear();
    }
}

impl Drop for Undo {
    fn drop(&mut self) {
        while let Some(step) = self.0.pop() {
            step();
        }
    }
}

/// Virus scanners and programs that are just ending hold on to files for a moment.
fn patiently<T>(wait: Duration, mut work: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let start = Instant::now();
    loop {
        match work() {
            Err(e) if e.kind() != io::ErrorKind::NotFound && start.elapsed() < wait => std::thread::sleep(Duration::from_millis(200)),
            result => return result,
        }
    }
}

fn rename(from: &Path, to: &Path, wait: Duration) -> Result<()> {
    patiently(wait, || std::fs::rename(from, to)).map_err(|e| StudioError::other(format!("{} is in use by another program ({e})", from.display())))
}

fn move_with_undo(from: PathBuf, to: PathBuf, wait: Duration, undo: &mut Undo) -> Result<()> {
    rename(&from, &to, wait)?;
    undo.add(move || {
        if let Err(error) = rename(&to, &from, Duration::from_secs(10)) {
            tracing::error!(%error, "a step could not be taken back");
        }
    });
    Ok(())
}

fn names_in(folder: &Path) -> io::Result<BTreeSet<String>> {
    std::fs::read_dir(folder)?.map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned())).collect()
}

/// Long enough for a virus scanner.
const SHORT: Duration = Duration::from_secs(3);
/// The browser of the application needs a few seconds after its end to let go of its files.
const LONG: Duration = Duration::from_secs(20);

fn remove(path: &Path, wait: Duration) -> io::Result<()> {
    let result = patiently(wait, || match path.symlink_metadata() {
        Ok(data) if data.is_dir() => std::fs::remove_dir_all(path),
        Ok(_) => std::fs::remove_file(path),
        Err(e) => Err(e),
    });
    result.or_else(|e| if e.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
}

/// Its record goes first: without it nobody takes what is left for a version that is complete.
fn discard_staging(folder: &Path) -> io::Result<()> {
    let staging = folder.join(STAGING);
    remove(&staging.join(RECORD), SHORT)?;
    remove(&staging, SHORT)
}

/// What an earlier update could not delete because it was still running.
pub fn sweep(folder: &Path) {
    for result in [remove(&folder.join(RETIRED), SHORT), discard_staging(folder)] {
        if let Err(error) = result {
            tracing::info!(%error, "leftovers of an update stay until the next start");
        }
    }
}

/// Finishes an exchange that was cut off, for example by a power failure. The staging folder gets its record when
/// everything in it is complete, and the record leaves it last.
pub fn recover(folder: &Path) -> Result<()> {
    let staging = folder.join(STAGING);
    let Some(mut next) = read_record(&staging) else { return Ok(()) };
    tracing::warn!(version = next.version, "an update was cut off and is finished now");
    let left = names_in(&staging)?;
    let mut before = read_record(folder);
    if let Some(before) = &mut before {
        // What has left the staging folder is in place already.
        before.entries.retain(|name| left.contains(name) || !next.entries.contains(name));
    }
    next.entries.retain(|name| left.contains(name));
    let mut undo = Undo::default();
    swap(folder, before.as_ref(), &next, &mut undo)?;
    undo.keep();
    Ok(())
}

/// Puts the version before back, which an update left in place until the new one has proved that it starts.
/// Returns its version.
pub fn go_back(folder: &Path) -> Result<String> {
    let retired = folder.join(RETIRED);
    let Some(old) = read_record(&retired) else { return Err(StudioError::other("the version before is not there any more")) };
    let mut undo = Undo::default();
    discard_staging(folder)?;
    move_with_undo(retired, folder.join(STAGING), Duration::from_secs(8), &mut undo)?;
    swap(folder, read_record(folder).as_ref(), &old, &mut undo)?;
    undo.keep();
    let _ = system::reg_set(&format!(r"{UNINSTALL_KEY}\{}", brand::NAME), "DisplayVersion", &old.version);
    sweep(folder);
    Ok(old.version)
}

// ---------- installing ----------

pub struct Job<'a> {
    pub places: &'a Places,
    pub options: Options,
    /// The installation to replace.
    pub replaces: Option<Older>,
    /// Leave the version before in place, for `go_back`. The new one sweeps it away when it starts.
    pub keep_old: bool,
    pub stop: &'a AtomicBool,
}

const CANCELLED: &str = "CANCELLED";

fn check_stop(stop: &AtomicBool) -> Result<()> {
    if stop.load(Ordering::SeqCst) { Err(StudioError::other(format!("{CANCELLED}: nothing was changed"))) } else { Ok(()) }
}

/// Returns the folder and what the user should know.
pub fn install(package: Package, job: &Job, report: &mut dyn FnMut(Progress)) -> Result<(PathBuf, Vec<String>)> {
    let current = job.replaces.as_ref().map(|o| o.folder.clone());
    let known = current.is_some();
    let folder = current.or_else(|| job.options.folder.clone()).unwrap_or_else(|| job.places.default_folder());
    let mut undo = Undo::default();
    if !folder.exists() {
        std::fs::create_dir_all(&folder).map_err(|e| StudioError::other(format!("{} could not be created ({e})", folder.display())))?;
        let created = folder.clone();
        undo.add(move || drop(std::fs::remove_dir(created)));
    }
    // After an exchange that was cut off the record may be in one of the other two.
    let record = [folder.clone(), folder.join(RETIRED), folder.join(STAGING)].iter().find_map(|place| read_record(place));
    let present = names_in(&folder)?;
    // Without a record this is still ours when Windows lists it: a repair writes a new one.
    if !known && record.is_none() && present.iter().any(|name| name != STAGING && name != RETIRED) {
        return Err(StudioError::InvalidInput(format!("{} already holds other files. Choose another folder", folder.display())));
    }
    sweep(&folder);
    let (needed, version, files) = (package.index.total(), package.index.version.clone(), package.index.files.clone());
    if let Some(free) = system::free_space(&folder).filter(|free| *free < needed + (64 << 20)) {
        let mb = |bytes: u64| bytes.div_ceil(1 << 20);
        return Err(StudioError::other(format!("There is not enough space: {} MB are needed and {} MB are free on this drive", mb(needed) + 64, mb(free))));
    }

    let staging = folder.join(STAGING);
    std::fs::create_dir_all(&staging)?;
    undo.add({
        let folder = folder.clone();
        move || drop(discard_staging(&folder))
    });
    unpack(package, &staging, job.stop, report)?;
    check_complete(&staging, &files)?;

    let mut entries: BTreeSet<String> = files.iter().filter_map(|f| f.path.split('/').next()).map(str::to_owned).collect();
    entries.insert(RECORD.into());
    let options = Options { folder: Some(folder.clone()), ..job.options.clone() };
    let next = Record { version, entries, options };
    write_record(&staging, &next)?;

    check_stop(job.stop)?;
    swap(&folder, record.as_ref(), &next, &mut undo)?;
    undo.keep();

    // From here on the program works. What fails now is worth a line to the user, not a way back.
    report(Progress { part: LAST_PART, share: 0.0, total: 1.0 - LAST_SHARE });
    let notes = register(job.places, &folder, &next, needed);
    if !job.keep_old {
        sweep(&folder);
    }
    report(Progress { part: LAST_PART, share: 1.0, total: 1.0 });
    Ok((folder, notes))
}

/// With its contents on the disk and not only on their way there: an empty record would be worse than none.
fn write_record(folder: &Path, record: &Record) -> Result<()> {
    use std::io::Write;
    let mut file = std::fs::File::create(folder.join(RECORD))?;
    file.write_all(&serde_json::to_vec_pretty(record)?)?;
    Ok(file.sync_all()?)
}

/// The hashes were checked on the way to the disk. This is about files that disappeared again.
fn check_complete(staging: &Path, files: &[Entry]) -> Result<()> {
    match files.iter().find(|file| !std::fs::metadata(staging.join(&file.path)).is_ok_and(|m| m.len() == file.size)) {
        Some(missing) => Err(StudioError::other(format!("{} disappeared while it was unpacked. A security program may have removed it", missing.path))),
        None => Ok(()),
    }
}

fn unpack(package: Package, staging: &Path, stop: &AtomicBool, report: &mut dyn FnMut(Progress)) -> Result<()> {
    let all = package.index.total().max(1) as f64;
    let mut sizes = [0u64; 256];
    for file in &package.index.files {
        sizes[usize::from(file.part)] += file.size;
    }
    let (mut part, mut before, mut last) = (None, 0, None);
    let result = package.unpack(staging, |_| true, |entry, done| {
        if stop.load(Ordering::SeqCst) {
            return Err(io::Error::other(CANCELLED));
        }
        if part != Some(entry.part) {
            (part, before) = (Some(entry.part), done);
        }
        let share = (done - before) as f64 / sizes[usize::from(entry.part)].max(1) as f64;
        // A few hundred steps are enough for the eye.
        let step = (entry.part, (share * 60.0) as u32);
        if last != Some(step) {
            last = Some(step);
            report(Progress { part: entry.part, share, total: done as f64 / all * (1.0 - LAST_SHARE) });
        }
        Ok(())
    });
    check_stop(stop)?;
    Ok(result?)
}

/// Exchanges the files, one name after another, so that hardly anything is missing at any moment. Windows allows to
/// rename a program that is running, but not to delete it.
fn swap(folder: &Path, before: Option<&Record>, next: &Record, undo: &mut Undo) -> Result<()> {
    let (staging, retired) = (folder.join(STAGING), folder.join(RETIRED));
    let wait = Duration::from_secs(8);
    std::fs::create_dir_all(&retired)?;
    undo.add({
        let retired = retired.clone();
        move || drop(std::fs::remove_dir(retired))
    });
    if folder.join(RECORD).is_file() {
        let copy = retired.join(RECORD);
        std::fs::copy(folder.join(RECORD), &copy)?;
        undo.add(move || drop(std::fs::remove_file(copy)));
    }
    let old = before.map(|r| r.entries.clone()).unwrap_or_default();
    for name in old.union(&next.entries).filter(|name| *name != RECORD) {
        let (current, place) = (folder.join(name), retired.join(name));
        if current.symlink_metadata().is_ok() {
            // Something with this name may still run from an earlier update.
            let place = if place.exists() { retired.join(format!("{name}.{:08x}", rand::random::<u32>())) } else { place };
            move_with_undo(current, place, wait, undo)?;
        }
        if next.entries.contains(name) {
            move_with_undo(staging.join(name), folder.join(name), wait, undo)?;
        }
    }
    // Last, and over the old one in a single step: there is a readable record at every moment.
    rename(&staging.join(RECORD), &folder.join(RECORD), wait)
}

/// Windows entries of the finished program. Returns what did not work.
fn register(places: &Places, folder: &Path, record: &Record, size: u64) -> Vec<String> {
    let mut notes = Vec::new();
    let program = folder.join(brand::APP_EXE);
    let mut attempt = |what: &str, result: io::Result<()>| {
        if let Err(error) = result {
            tracing::warn!(%error, what, "a Windows entry could not be made");
            notes.push(format!("{what} could not be set up."));
        }
    };
    attempt("The entry in the Windows list of apps", list_program(folder, &program, &record.version, size));
    attempt("The Start menu entry", std::fs::create_dir_all(&places.start_menu).and_then(|()| system::create_shortcut(&places.shortcut(), &program, brand::NAME)));
    let types = open_with(folder, &program, PENPOT, true).and_then(|()| open_with(folder, &program, FIG, record.options.open_files));
    attempt("Opening files with a double-click", types);
    system::file_types_changed();
    attempt("The start with Windows", set_autostart(&program, record.options.autostart));

    if !record.options.claude {
        return notes;
    }
    match claude::connect(places, &folder.join(brand::BRIDGE_EXE)) {
        Ok(Outcome::Connected) => notes.push("Restart Claude Desktop once, so that it finds the studio.".into()),
        Ok(Outcome::NotFound) => {
            notes.push("Claude Desktop was not found on this computer. \u{201c}Connect\u{201d} in the app shows how to add it later.".into());
        }
        Ok(Outcome::Unreadable(path)) => {
            tracing::warn!(path = %path.display(), "the configuration of Claude Desktop could not be read");
            notes.push("The settings file of Claude Desktop could not be read, so it was left alone. \u{201c}Connect\u{201d} in the app shows what to add.".into());
        }
        Ok(Outcome::Unchanged) => {}
        Err(error) => {
            tracing::warn!(%error, "Claude Desktop could not be connected");
            notes.push("Claude Desktop could not be connected. \u{201c}Connect\u{201d} in the app shows how to do it.".into());
        }
    }
    notes
}

fn quoted(path: &Path) -> String {
    format!("\"{}\"", path.display())
}

fn list_program(folder: &Path, program: &Path, version: &str, size: u64) -> io::Result<()> {
    let key = format!(r"{UNINSTALL_KEY}\{}", brand::NAME);
    let (folder, program) = (folder.display().to_string(), quoted(program));
    let texts = [
        ("DisplayName", brand::NAME.to_owned()),
        ("DisplayVersion", version.to_owned()),
        ("Publisher", brand::PUBLISHER.to_owned()),
        ("DisplayIcon", program.clone()),
        ("InstallLocation", folder),
        ("UninstallString", format!("{program} --uninstall")),
        ("QuietUninstallString", format!("{program} --uninstall /S")),
    ];
    texts.iter().try_for_each(|(name, value)| system::reg_set(&key, name, value))?;
    let kilobytes = u32::try_from(size / 1024).unwrap_or(u32::MAX);
    [("EstimatedSize", kilobytes), ("NoModify", 1), ("NoRepair", 1)].iter().try_for_each(|(name, value)| system::reg_set_number(&key, name, *value))
}

fn open_with(folder: &Path, program: &Path, (extension, id, description): (&str, &str, &str), wanted: bool) -> io::Result<()> {
    let (class, file) = (format!(r"{CLASSES}\{id}"), format!(r"{CLASSES}\{extension}"));
    if !wanted {
        forget_type((extension, id, description));
        return Ok(());
    }
    system::reg_set(&class, "", description)?;
    let icon = folder.join("file-types").join(format!("{}.ico", extension.trim_start_matches('.')));
    system::reg_set(&format!(r"{class}\DefaultIcon"), "", &icon.display().to_string())?;
    system::reg_set(&format!(r"{class}\shell\open\command"), "", &format!("{} \"%1\"", quoted(program)))?;
    system::reg_set(&format!(r"{file}\OpenWithProgids"), id, "")?;
    // Kept, so that removing this program gives the files back to the one that opened them before.
    if let Some(before) = system::reg_get(&file, "").filter(|before| !before.is_empty() && before != id) {
        system::reg_set(&class, "Before", &before)?;
    }
    system::reg_set(&file, "", id)
}

fn forget_type((extension, id, _): (&str, &str, &str)) {
    let (class, file) = (format!(r"{CLASSES}\{id}"), format!(r"{CLASSES}\{extension}"));
    if system::reg_get(&file, "").as_deref() == Some(id) {
        let before = system::reg_get(&class, "Before").filter(|before| system::reg_get(&format!(r"{CLASSES}\{before}\shell\open\command"), "").is_some());
        match before {
            Some(before) => drop(system::reg_set(&file, "", &before)),
            None => system::reg_delete_value(&file, ""),
        }
    }
    system::reg_delete_value(&format!(r"{file}\OpenWithProgids"), id);
    system::reg_delete_tree(&class);
}

pub fn autostart(program: &Path) -> bool {
    system::reg_get(RUN_KEY, brand::NAME).is_some_and(|command| command.to_lowercase().starts_with(&quoted(program).to_lowercase()))
}

pub fn set_autostart(program: &Path, on: bool) -> io::Result<()> {
    if on {
        return system::reg_set(RUN_KEY, brand::NAME, &format!("{} --background", quoted(program)));
    }
    system::reg_delete_value(RUN_KEY, brand::NAME);
    Ok(())
}

pub fn desktop_shortcut(places: &Places, folder: &Path) -> Result<()> {
    std::fs::create_dir_all(&places.desktop)?;
    Ok(system::create_shortcut(&places.desktop.join(format!("{}.lnk", brand::NAME)), &folder.join(brand::APP_EXE), brand::NAME)?)
}

// ---------- removing ----------

pub fn uninstall(places: &Places, folder: &Path, everything: bool, report: &mut dyn FnMut(f64)) -> Result<()> {
    let record = read_record(folder).ok_or_else(|| {
        let reason = if folder.join(brand::APP_EXE).is_file() { "The list of its files is damaged. Run the installer again and choose Repair, then remove it" } else { "It is not installed there" };
        StudioError::InvalidInput(format!("{} could not be removed from {}. {reason}", brand::NAME, folder.display()))
    })?;
    let program = folder.join(brand::APP_EXE);
    // Claude keeps the bridge running. It holds no data.
    for process in system::processes_in(&[folder]) {
        system::terminate(process.pid);
    }
    if everything {
        // First of all: when a file is still in use, the program is there to try it again. Both folders get their turn.
        let results = places.data().map(|data| remove(&data, LONG).map_err(|e| StudioError::other(format!("{} could not be deleted ({e})", data.display()))));
        results.into_iter().collect::<Result<()>>()?;
    }
    for link in [places.shortcut(), places.desktop.join(format!("{}.lnk", brand::NAME))] {
        if system::shortcut_target(&link).is_some_and(|target| same_path(&target, &program)) {
            remove(&link, SHORT)?;
        }
    }
    [FIG, PENPOT].into_iter().for_each(forget_type);
    system::file_types_changed();
    if autostart(&program) {
        set_autostart(&program, false)?;
    }
    if let Err(error) = claude::disconnect(places, &folder.join(brand::BRIDGE_EXE)) {
        tracing::warn!(%error, "the entry in Claude Desktop stays");
    }
    report(0.2);

    // A removal that failed half way can be repeated from the Windows settings as long as the program and the record
    // are there, so they go last.
    let program_files = [LOADER, brand::APP_EXE];
    let others = record.entries.iter().map(String::as_str).filter(|name| *name != RECORD && !program_files.contains(name));
    let names: Vec<&str> = [STAGING, RETIRED].into_iter().chain(others).chain(program_files).collect();
    for (index, name) in names.iter().enumerate() {
        remove(&folder.join(name), SHORT).map_err(|e| StudioError::other(format!("{} could not be deleted ({e})", folder.join(name).display())))?;
        report(0.2 + 0.6 * (index + 1) as f64 / names.len() as f64);
    }
    remove(&folder.join(RECORD), SHORT)?;
    let _ = std::fs::remove_dir(folder);
    system::reg_delete_tree(&format!(r"{UNINSTALL_KEY}\{}", brand::NAME));
    report(1.0);
    Ok(())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::setup::package;

    pub fn places(root: &Path) -> Places {
        let folder = |name: &str| {
            std::fs::create_dir_all(root.join(name)).unwrap();
            root.join(name)
        };
        Places { local: folder("local"), roaming: folder("roaming"), start_menu: folder("menu"), desktop: folder("desktop") }
    }

    fn make(root: &Path, version: &str, extra: &str) -> Package {
        let source = root.join(format!("source-{version}"));
        std::fs::create_dir_all(&source).unwrap();
        let files: Vec<_> = [(brand::APP_EXE, 0), ("penpot-frontend/index.html", 1), ("file-types/fig.ico", 3), (extra, 4), (brand::BRIDGE_EXE, 5)]
            .iter()
            .enumerate()
            .map(|(index, (name, part))| {
                let path = source.join(index.to_string());
                std::fs::write(&path, format!("{name} {version}")).unwrap();
                ((*name).to_owned(), *part, path)
            })
            .collect();
        package::write(&source.join("p"), version, &files, 1).unwrap();
        Package::open(&source.join("p")).unwrap()
    }

    fn job<'a>(places: &'a Places, stop: &'a AtomicBool) -> Job<'a> {
        Job { places, options: Options::default(), replaces: None, keep_old: false, stop }
    }

    fn read(path: impl AsRef<Path>) -> String {
        std::fs::read_to_string(path).unwrap()
    }

    #[test]
    fn versions_are_compared_by_number() {
        assert!(version_key("2.10.0") > version_key("2.9.1"));
        assert!(version_key("2.0.0") > version_key("0.1.0-3"));
        assert_eq!(version_key("2.1"), version_key("2.1.0"));
        assert_eq!(version_key("junk"), [0, 0, 0]);
    }

    #[test]
    fn a_chosen_folder_gets_a_folder_of_its_own() {
        assert_eq!(folder_below(Path::new("/games")), Path::new("/games").join(brand::NAME));
        assert_eq!(folder_below(Path::new("/games/nxt-g creative studio")), Path::new("/games/nxt-g creative studio"));
    }

    #[test]
    fn install_update_and_remove() {
        let (dir, stop) = (tempfile::tempdir().unwrap(), AtomicBool::new(false));
        let places = places(dir.path());
        assert!(find_older("2.0.0").is_none());
        let mut steps = Vec::new();
        let (folder, _) = install(make(dir.path(), "2.0.0", "old-only/a.txt"), &job(&places, &stop), &mut |p| steps.push(p)).unwrap();
        assert_eq!(folder, places.default_folder());
        assert!(steps.windows(2).all(|w| w[0].part <= w[1].part && w[0].total <= w[1].total), "{steps:?}");
        assert_eq!(steps.last().unwrap(), &Progress { part: 6, share: 1.0, total: 1.0 });
        assert_eq!(read(folder.join("penpot-frontend/index.html")), "penpot-frontend/index.html 2.0.0");
        assert!(!folder.join(STAGING).exists() && !folder.join(RETIRED).exists());
        assert_eq!(system::shortcut_target(&places.shortcut()).unwrap(), folder.join(brand::APP_EXE));
        assert_eq!(system::reg_get(r"Software\Classes\.fig", "").as_deref(), Some("NXT-G.fig"));
        desktop_shortcut(&places, &folder).unwrap();

        // Something the user put there stays, in an update and in a removal.
        std::fs::write(folder.join("mine.txt"), "mine").unwrap();
        let older = find_older("2.1.0").unwrap();
        assert_eq!((older.version.as_str(), older.newer), ("2.0.0", false));
        assert!(find_older("1.0.0").unwrap().newer);
        let update = Job { replaces: Some(older), options: read_record(&folder).unwrap().options, ..job(&places, &stop) };
        install(make(dir.path(), "2.1.0", "new-only/b.txt"), &update, &mut |_| {}).unwrap();
        assert_eq!(read(folder.join(brand::APP_EXE)), format!("{} 2.1.0", brand::APP_EXE));
        assert!(!folder.join("old-only").exists() && folder.join("new-only/b.txt").exists());
        assert_eq!((read_record(&folder).unwrap().version.as_str(), read(folder.join("mine.txt")).as_str()), ("2.1.0", "mine"));

        for data in places.data() {
            std::fs::create_dir_all(data.join("x")).unwrap();
        }
        uninstall(&places, &folder, false, &mut |_| {}).unwrap();
        assert_eq!(names_in(&folder).unwrap(), BTreeSet::from(["mine.txt".to_owned()]));
        assert!(places.data().iter().all(|d| d.exists()));
        assert!(names_in(&places.start_menu).unwrap().is_empty() && names_in(&places.desktop).unwrap().is_empty());
        assert_eq!((system::reg_get(r"Software\Classes\.fig", ""), find_older("2.0.0").map(|o| o.version)), (None, None));
        assert!(uninstall(&places, &folder, false, &mut |_| {}).is_err(), "a folder without a record is never touched");
    }

    #[test]
    fn a_failed_update_leaves_the_old_version_as_it_was() {
        let (dir, stop) = (tempfile::tempdir().unwrap(), AtomicBool::new(false));
        let places = places(dir.path());
        let (folder, _) = install(make(dir.path(), "2.0.0", "a/a.txt"), &job(&places, &stop), &mut |_| {}).unwrap();
        let older = || find_older("2.1.0");

        let update = Job { replaces: older(), ..job(&places, &stop) };
        let cancelled = install(make(dir.path(), "2.1.0", "b/b.txt"), &update, &mut |p| stop.store(p.part >= 3, Ordering::SeqCst)).unwrap_err();
        assert!(cancelled.to_string().starts_with("CANCELLED"), "{cancelled}");
        assert_eq!(read_record(&folder).unwrap().version, "2.0.0");
        assert!(!folder.join(STAGING).exists());

        // The exchange itself fails half way.
        let (record, mut undo) = (read_record(&folder).unwrap(), Undo::default());
        let mut next = record.clone();
        next.entries.insert("zz-missing".into());
        std::fs::create_dir_all(folder.join(STAGING).join("a")).unwrap();
        assert!(swap(&folder, Some(&record), &next, &mut undo).is_err());
        drop(undo);
        assert_eq!(read(folder.join("a/a.txt")), "a/a.txt 2.0.0");
        assert_eq!(read(folder.join(brand::APP_EXE)), format!("{} 2.0.0", brand::APP_EXE));
    }

    /// An installation of 2.0.0 and the folder of its files.
    fn installed(root: &Path, places: &Places) -> PathBuf {
        install(make(root, "2.0.0", "a/a.txt"), &job(places, &AtomicBool::new(false)), &mut |_| {}).unwrap().0
    }

    fn update<'a>(places: &'a Places, stop: &'a AtomicBool) -> Job<'a> {
        Job { replaces: find_older("2.1.0"), ..job(places, stop) }
    }

    #[test]
    fn a_lost_record_can_be_repaired() {
        let (dir, stop) = (tempfile::tempdir().unwrap(), AtomicBool::new(false));
        let places = places(dir.path());
        let folder = installed(dir.path(), &places);
        for damaged in [None, Some("")] {
            match damaged {
                None => std::fs::remove_file(folder.join(RECORD)).unwrap(),
                Some(text) => std::fs::write(folder.join(RECORD), text).unwrap(),
            }
            assert!(uninstall(&places, &folder, false, &mut |_| {}).unwrap_err().to_string().contains("Repair"));
            install(make(dir.path(), "2.0.0", "a/a.txt"), &update(&places, &stop), &mut |_| {}).unwrap();
            assert_eq!(read_record(&folder).unwrap().version, "2.0.0");
        }
        assert!(!folder.join(RETIRED).exists());
    }

    #[test]
    fn an_update_that_was_cut_off_is_finished_at_the_next_start() {
        let (dir, stop) = (tempfile::tempdir().unwrap(), AtomicBool::new(false));
        let places = places(dir.path());
        let folder = installed(dir.path(), &places);
        // The state just before the exchange, and then the power fails after `names`.
        let staging = folder.join(STAGING);
        let package = make(dir.path(), "2.1.0", "b/b.txt");
        let entries = package.index.files.iter().map(|f| f.path.split('/').next().unwrap().to_owned()).chain([RECORD.to_owned()]).collect();
        package.unpack(&staging, |_| true, |_, _| Ok(())).unwrap();
        write_record(&staging, &Record { version: "2.1.0".into(), entries, options: Options::default() }).unwrap();
        std::fs::create_dir_all(folder.join(RETIRED)).unwrap();
        for name in ["a", "file-types", brand::BRIDGE_EXE] {
            std::fs::rename(folder.join(name), folder.join(RETIRED).join(name)).unwrap();
            if staging.join(name).exists() && name != brand::BRIDGE_EXE {
                std::fs::rename(staging.join(name), folder.join(name)).unwrap();
            }
        }
        assert_eq!(read_record(&folder).unwrap().version, "2.0.0");

        recover(&folder).unwrap();
        sweep(&folder);
        assert_eq!(read_record(&folder).unwrap().version, "2.1.0");
        for name in [brand::APP_EXE, brand::BRIDGE_EXE, "penpot-frontend/index.html", "file-types/fig.ico", "b/b.txt"] {
            assert_eq!(read(folder.join(name)), format!("{name} 2.1.0"));
        }
        assert_eq!(names_in(&folder).unwrap(), read_record(&folder).unwrap().entries);
        recover(&folder).unwrap();

        // An unpacking that was cut off is no update.
        std::fs::create_dir_all(staging.join("x")).unwrap();
        recover(&folder).unwrap();
        sweep(&folder);
        assert!(!staging.exists());
        install(make(dir.path(), "2.1.0", "b/b.txt"), &update(&places, &stop), &mut |_| {}).unwrap();
    }

    #[test]
    fn the_version_before_comes_back() {
        let (dir, stop) = (tempfile::tempdir().unwrap(), AtomicBool::new(false));
        let places = places(dir.path());
        let folder = installed(dir.path(), &places);
        assert!(go_back(&folder).is_err());
        let before = names_in(&folder).unwrap();
        install(make(dir.path(), "2.1.0", "b/b.txt"), &Job { keep_old: true, ..update(&places, &stop) }, &mut |_| {}).unwrap();
        assert_eq!(read_record(&folder).unwrap().version, "2.1.0");
        assert_eq!(go_back(&folder).unwrap(), "2.0.0");
        assert_eq!(names_in(&folder).unwrap(), before);
        assert_eq!(read(folder.join(brand::APP_EXE)), format!("{} 2.0.0", brand::APP_EXE));
        assert_eq!(find_older("2.1.0").unwrap().version, "2.0.0");
        assert_eq!(system::reg_get(&format!(r"{UNINSTALL_KEY}\{}", brand::NAME), "DisplayVersion").as_deref(), Some("2.0.0"));
    }

    #[test]
    fn files_that_disappear_while_unpacking_are_noticed() {
        let dir = tempfile::tempdir().unwrap();
        let package = make(dir.path(), "2.0.0", "a");
        let (files, target) = (package.index.files.clone(), dir.path().join("t"));
        package.unpack(&target, |_| true, |_, _| Ok(())).unwrap();
        check_complete(&target, &files).unwrap();
        std::fs::write(target.join("a"), "").unwrap();
        assert!(check_complete(&target, &files).is_err());
        std::fs::remove_file(target.join("a")).unwrap();
        assert!(check_complete(&target, &files).unwrap_err().to_string().contains("disappeared"));
    }

    #[test]
    fn everything_goes_only_when_asked() {
        let dir = tempfile::tempdir().unwrap();
        let places = places(dir.path());
        let folder = installed(dir.path(), &places);
        for data in places.data() {
            std::fs::create_dir_all(data.join("x")).unwrap();
        }
        uninstall(&places, &folder, true, &mut |_| {}).unwrap();
        assert!(places.data().iter().all(|d| !d.exists()) && !folder.exists());
    }

    #[test]
    fn a_cancelled_first_installation_leaves_nothing() {
        let (dir, stop) = (tempfile::tempdir().unwrap(), AtomicBool::new(true));
        let places = places(dir.path());
        assert!(install(make(dir.path(), "2.0.0", "a"), &job(&places, &stop), &mut |_| {}).is_err());
        assert!(!places.default_folder().exists());
    }

    #[test]
    fn folders_with_other_files_are_refused() {
        let (dir, stop) = (tempfile::tempdir().unwrap(), AtomicBool::new(false));
        let places = places(dir.path());
        let folder = dir.path().join("photos");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("cat.jpg"), "cat").unwrap();
        let options = Options { folder: Some(folder.clone()), ..Options::default() };
        assert!(install(make(dir.path(), "2.0.0", "a"), &Job { options, ..job(&places, &stop) }, &mut |_| {}).is_err());
        assert_eq!(names_in(&folder).unwrap(), BTreeSet::from(["cat.jpg".to_owned()]));
    }

    #[test]
    fn files_go_back_to_the_program_that_opened_them_before() {
        system::reg_set(r"Software\Classes\.fig", "", "Figma.Document").unwrap();
        system::reg_set(r"Software\Classes\Figma.Document\shell\open\command", "", "figma").unwrap();
        open_with(Path::new("/p"), Path::new("/p/x"), FIG, true).unwrap();
        open_with(Path::new("/p"), Path::new("/p/x"), FIG, true).unwrap();
        assert_eq!(system::reg_get(r"Software\Classes\.fig", "").as_deref(), Some("NXT-G.fig"));
        forget_type(FIG);
        assert_eq!(system::reg_get(r"Software\Classes\.fig", "").as_deref(), Some("Figma.Document"));
    }
}
