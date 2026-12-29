//! New versions, without another installer: a signed list on the update server names the newest package. It is
//! downloaded in the background and checked. When the user agrees, the program is replaced and started again
//! (`setup::Task::Apply`).
use std::{
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use aws_lc_rs::signature::{ED25519, UnparsedPublicKey};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter, Manager, State};
use time::OffsetDateTime;
use tokio::io::AsyncWriteExt;
use url::Url;
use uuid::Uuid;

use crate::{
    brand,
    error::{Result, StudioError},
    setup::{self, install, package},
    state::{self, AppState},
    windows,
    workspaces::write_private_json,
};

/// The address of the signed list. The file is empty in the source, and a copy without an address never looks for new
/// versions. Whoever gives out a setup puts an own address there, and an own key next to it.
const FEED: &str = include_str!("../update-address.txt");
/// Another list, for tests. It needs the same signature.
const FEED_VARIABLE: &str = "NXT_G_UPDATE_FEED";
/// Belongs to the private key that signs the list (`examples/release.rs`).
const PUBLIC_KEY: &str = include_str!("../update-key.pub");

const FIRST_CHECK: Duration = Duration::from_secs(25);
const PAUSE: Duration = Duration::from_secs(6 * 60 * 60);
const MAX_LIST: usize = 256 * 1024;
const MAX_PACKAGE: u64 = 2 << 30;
/// Workspaces are opened again only right after an update.
const REOPEN_WITHIN: i64 = 15 * 60;

/// The outer file. The signature covers the exact text of the list.
#[derive(Deserialize)]
struct Signed {
    manifest: String,
    signature: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
struct Release {
    version: String,
    #[serde(default)]
    notes: Vec<String>,
    /// Relative to the list, so both can move together.
    url: String,
    size: u64,
    sha256: String,
}

/// A release that is newer than `current`, `None` when there is none.
fn read_feed(bytes: &[u8], key: &str, current: &str) -> Result<Option<Release>> {
    let signed: Signed = serde_json::from_slice(bytes)?;
    let decode = |text: &str| STANDARD.decode(text.trim()).map_err(|_| StudioError::other("the update list is damaged"));
    let key = UnparsedPublicKey::new(&ED25519, decode(key)?);
    key.verify(signed.manifest.as_bytes(), &decode(&signed.signature)?).map_err(|_| StudioError::other("the update list has no valid signature"))?;
    let release: Release = serde_json::from_str(&signed.manifest)?;
    // The version becomes a file name.
    let plain = !release.version.is_empty() && release.version.len() < 32 && release.version.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
    if !plain || release.size > MAX_PACKAGE {
        return Err(StudioError::other("the update list is not valid"));
    }
    Ok((install::version_key(&release.version) > install::version_key(current)).then_some(release))
}

// ---------- state ----------

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
enum Phase {
    #[default]
    Idle,
    Checking,
    Downloading,
    Ready,
    Failed,
    Current,
}

#[derive(Default)]
struct Inner {
    phase: Phase,
    release: Option<Release>,
    done: u64,
    error: Option<String>,
    checked_at: Option<OffsetDateTime>,
    /// The version the user wants to think about.
    postponed: Option<String>,
}

#[derive(Default)]
pub struct Updates {
    inner: Mutex<Inner>,
    /// One check at a time.
    working: tokio::sync::Mutex<()>,
    wake: tokio::sync::Notify,
}

impl Inner {
    /// After a check that did not work. `phase` and `release` are what there was before it; by now `self.release` is
    /// the newer version that the server named, if it got that far.
    fn failed(&mut self, phase: Phase, release: Option<Release>, asked: bool, error: String) {
        self.phase = match phase {
            // Its package is still there: it goes only when a newer one is complete.
            Phase::Ready => {
                self.release = release;
                Phase::Ready
            }
            // Without a network a check fails, and nobody has asked for this one.
            _ if !asked && self.release.is_none() => {
                if phase == Phase::Current { phase } else { Phase::Idle }
            }
            _ => {
                self.error = Some(error);
                Phase::Failed
            }
        };
    }
}

impl Updates {
    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[derive(Serialize)]
pub struct UpdateStatus {
    state: Phase,
    version: Option<String>,
    notes: Vec<String>,
    fraction: f64,
    error: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    checked_at: Option<OffsetDateTime>,
    /// The launcher asks once for each version.
    announce: bool,
    /// Workspaces that would open again.
    windows: usize,
}

fn open_workspaces(app: &AppHandle) -> Vec<Uuid> {
    let mut open: Vec<Uuid> = app.webview_windows().keys().filter_map(|label| windows::workspace_of_label(label)).collect();
    open.sort();
    open.dedup();
    open
}

fn notify(app: &AppHandle) {
    let _ = app.emit_to("launcher", "launcher://update-changed", ());
}

fn address() -> Option<String> {
    let built_in = || Some(FEED.trim()).filter(|feed| !feed.is_empty()).map(Into::into);
    std::env::var(FEED_VARIABLE).ok().or_else(built_in)
}

/// Whether this copy can find and install new versions.
pub fn available() -> bool {
    address().is_some() && folder().is_some()
}

/// The folder of this program, when the setup put it there.
pub fn folder() -> Option<PathBuf> {
    let folder = std::env::current_exe().ok()?.parent()?.to_owned();
    install::read_record(&folder).map(|_| folder)
}

fn downloads(app: &AppHandle) -> Result<PathBuf> {
    Ok(state::data_root(app)?.join("updates"))
}

// ---------- checking and downloading ----------

pub fn start(app: &AppHandle) {
    let Some(folder) = folder() else { return };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        // What an update that was cut off left behind, and what was still running during the last one.
        let clean = move || {
            if let Err(error) = install::recover(&folder) {
                tracing::error!(%error, "the update that was cut off could not be finished");
            }
            install::sweep(&folder);
        };
        let _ = tauri::async_runtime::spawn_blocking(clean).await;
        let state = app.state::<AppState>();
        // The setup has just brought this version back. Nobody is asked again to try the one that did not start.
        state.updates.inner().postponed = downloads(&app).ok().and_then(|folder| std::fs::read_to_string(folder.join(setup::FAILED)).ok());
        tokio::time::sleep(FIRST_CHECK).await;
        loop {
            if address().is_some() && state.settings.get().check_updates {
                // Without a network this fails, and nobody has asked for it.
                if let Err(error) = check(&app, false).await {
                    tracing::info!(%error, "no new version could be looked for");
                }
            }
            tokio::select! {
                () = tokio::time::sleep(PAUSE) => {}
                () = state.updates.wake.notified() => {}
                () = state.shutdown.cancelled() => return,
            }
        }
    });
}

pub fn check_soon(app: &AppHandle) {
    app.state::<AppState>().updates.wake.notify_one();
}

async fn check(app: &AppHandle, asked: bool) -> Result<()> {
    let state = app.state::<AppState>();
    let _one_at_a_time = state.updates.working.lock().await;
    let (phase, release) = {
        let mut inner = state.updates.inner();
        inner.error = None;
        (std::mem::replace(&mut inner.phase, Phase::Checking), inner.release.take())
    };
    notify(app);
    let result = fetch(app).await;
    {
        let mut inner = state.updates.inner();
        match &result {
            Ok(release) => {
                inner.checked_at = Some(OffsetDateTime::now_utc());
                inner.phase = if release.is_some() { Phase::Ready } else { Phase::Current };
                inner.release.clone_from(release);
            }
            Err(error) => inner.failed(phase, release, asked, error.to_string()),
        }
    }
    notify(app);
    result.map(drop)
}

/// The newest version, downloaded and checked. `None`: this one is it.
async fn fetch(app: &AppHandle) -> Result<Option<Release>> {
    let Some(feed) = address() else {
        return Err(StudioError::other("This copy was built without an address for new versions."));
    };
    let feed = Url::parse(&feed).map_err(StudioError::other)?;
    let client = reqwest::Client::builder()
        .user_agent(concat!("nxt-g-creative-studio/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(60))
        .build()
        .map_err(StudioError::other)?;
    let no_answer = |error: reqwest::Error| {
        tracing::info!(%error, "the update server did not answer");
        StudioError::other("The update server did not answer. Check the internet connection and try again.")
    };
    let answer = client.get(feed.clone()).send().await.and_then(reqwest::Response::error_for_status).map_err(no_answer)?;
    let mut body = Vec::new();
    let mut stream = answer.bytes_stream();
    while let Some(part) = stream.next().await {
        body.extend_from_slice(&part.map_err(no_answer)?);
        if body.len() > MAX_LIST {
            return Err(StudioError::other("the update list is too long"));
        }
    }
    let folder = downloads(app)?;
    let Some(release) = read_feed(&body, PUBLIC_KEY, brand::VERSION)? else {
        let _ = tokio::fs::remove_dir_all(&folder).await;
        return Ok(None);
    };
    let target = package_path(&folder, &release);
    if !is_complete(&target, &release).await {
        app.state::<AppState>().updates.inner().release = Some(release.clone());
        tokio::fs::create_dir_all(&folder).await?;
        let source = feed.join(&release.url).map_err(StudioError::other)?;
        let part = target.with_extension("part");
        let answer = client.get(source).send().await.and_then(reqwest::Response::error_for_status).map_err(no_answer)?;
        download(app, answer, &part, &release).await?;
        tokio::fs::rename(part, &target).await?;
        remove_others(&folder, &target).await;
        tracing::info!(version = release.version, "a new version is ready");
    }
    Ok(Some(release))
}

/// Older packages, and what is left of downloads that stopped.
async fn remove_others(folder: &Path, keep: &Path) {
    let Ok(mut entries) = tokio::fs::read_dir(folder).await else { return };
    while let Ok(Some(entry)) = entries.next_entry().await {
        let path = entry.path();
        if path != keep && path.extension().is_some_and(|e| e == "nxp" || e == "part") {
            let _ = tokio::fs::remove_file(path).await;
        }
    }
}

fn package_path(folder: &Path, release: &Release) -> PathBuf {
    folder.join(format!("{}.nxp", release.version))
}

async fn download(app: &AppHandle, answer: reqwest::Response, part: &Path, release: &Release) -> Result<()> {
    let state = app.state::<AppState>();
    let percent = |done: u64| done * 100 / release.size.max(1);
    let set = |done: u64| {
        let mut inner = state.updates.inner();
        (inner.phase, inner.done) = (Phase::Downloading, done);
        inner.release = Some(release.clone());
        drop(inner);
        notify(app);
    };
    set(0);
    let mut file = tokio::fs::File::create(part).await?;
    let (mut done, mut hash) = (0u64, Sha256::new());
    let mut stream = answer.bytes_stream();
    while let Some(bytes) = stream.next().await {
        let bytes = bytes.map_err(|_| StudioError::other("The download stopped. It starts again at the next check."))?;
        let before = percent(done);
        done += bytes.len() as u64;
        if done > release.size {
            break;
        }
        hash.update(&bytes);
        file.write_all(&bytes).await?;
        if percent(done) != before {
            set(done);
        }
    }
    file.sync_all().await?;
    if done != release.size || package::hex(&hash.finalize()) != release.sha256 {
        return Err(StudioError::other("The download is damaged. It starts again at the next check."));
    }
    Ok(())
}

async fn is_complete(path: &Path, release: &Release) -> bool {
    let (path, release) = (path.to_owned(), release.clone());
    let check = move || -> std::io::Result<bool> { Ok(package::digest(std::fs::File::open(path)?)? == (release.size, release.sha256)) };
    matches!(tauri::async_runtime::spawn_blocking(check).await, Ok(Ok(true)))
}

// ---------- commands ----------

#[tauri::command]
pub fn update_status(app: AppHandle, state: State<'_, AppState>) -> UpdateStatus {
    let inner = state.updates.inner();
    let release = inner.release.as_ref();
    UpdateStatus {
        state: inner.phase,
        version: release.map(|r| r.version.clone()),
        notes: release.map(|r| r.notes.clone()).unwrap_or_default(),
        fraction: release.map_or(0.0, |r| inner.done as f64 / r.size.max(1) as f64),
        error: inner.error.clone(),
        checked_at: inner.checked_at,
        announce: release.is_some_and(|r| inner.postponed.as_ref() != Some(&r.version)),
        windows: open_workspaces(&app).len(),
    }
}

#[tauri::command]
pub async fn check_for_update(app: AppHandle) -> Result<()> {
    if folder().is_none() {
        return Err(StudioError::InvalidInput("this copy was not installed with the setup, so it cannot update itself".into()));
    }
    check(&app, true).await
}

#[tauri::command]
pub fn update_later(state: State<'_, AppState>) {
    let mut inner = state.updates.inner();
    inner.postponed = inner.release.as_ref().map(|r| r.version.clone());
}

/// Hands over to the new version: its program replaces this one as soon as this one has ended.
#[tauri::command]
pub async fn install_update(app: AppHandle, state: State<'_, AppState>) -> Result<()> {
    let _no_check_now = state.updates.working.lock().await;
    let release = {
        let inner = state.updates.inner();
        inner.release.clone().filter(|_| inner.phase == Phase::Ready)
    };
    let (Some(release), Some(program_folder)) = (release, folder()) else { return Err(StudioError::other("there is no new version to install")) };
    let folder = downloads(&app)?;
    let path = package_path(&folder, &release);
    if !is_complete(&path, &release).await {
        {
            let mut inner = state.updates.inner();
            (inner.phase, inner.release) = (Phase::Idle, None);
        }
        // It waits until this function has returned.
        let app = app.clone();
        tauri::async_runtime::spawn(async move { check(&app, true).await });
        return Err(StudioError::other("The downloaded version is damaged. It is being downloaded again."));
    }
    let run = folder.join("run");
    let (source, target) = (path.clone(), run.clone());
    let unpack = move || {
        let _ = std::fs::remove_dir_all(&target);
        package::Package::open(&source)?.unpack(&target, |entry| entry.part == 0 && !entry.path.contains('/'), |_, _| Ok(()))
    };
    tauri::async_runtime::spawn_blocking(unpack).await.map_err(StudioError::other)??;

    let reopen = Reopen { at: OffsetDateTime::now_utc().unix_timestamp(), workspaces: open_workspaces(&app) };
    write_private_json(&reopen_path(&app)?, &reopen)?;
    let text = |path: &Path| path.to_str().map(str::to_owned).ok_or_else(|| StudioError::other("the folder has a name that cannot be used"));
    let (package, target, process) = (text(&path)?, text(&program_folder)?, std::process::id().to_string());
    crate::setup::launch(&run.join(brand::APP_EXE), &["--apply-update", &package, &target, &process])?;
    app.exit(0);
    Ok(())
}

// ---------- after an update ----------

#[derive(Serialize, Deserialize)]
struct Reopen {
    at: i64,
    workspaces: Vec<Uuid>,
}

fn reopen_path(app: &AppHandle) -> Result<PathBuf> {
    Ok(downloads(app)?.join("reopen.json"))
}

/// The workspaces that were open when the update began. Asked once.
pub fn take_reopen(app: &AppHandle) -> Vec<Uuid> {
    let Ok(path) = reopen_path(app) else { return Vec::new() };
    let Some(reopen) = std::fs::read(&path).ok().and_then(|bytes| serde_json::from_slice::<Reopen>(&bytes).ok()) else { return Vec::new() };
    let _ = std::fs::remove_file(path);
    let age = OffsetDateTime::now_utc().unix_timestamp() - reopen.at;
    if (0..REOPEN_WITHIN).contains(&age) { reopen.workspaces } else { Vec::new() }
}

#[cfg(test)]
mod tests {
    use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};

    use super::*;

    #[test]
    fn only_signed_and_newer_versions_count() {
        let pair = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
        let key = STANDARD.encode(pair.public_key().as_ref());
        let feed = |version: &str| {
            let manifest = serde_json::json!({ "version": version, "url": "a.nxp", "size": 5, "sha256": "00", "notes": ["New"] }).to_string();
            let signature = STANDARD.encode(pair.sign(manifest.as_bytes()).as_ref());
            serde_json::json!({ "manifest": manifest, "signature": signature })
        };
        let read = |value: &serde_json::Value| read_feed(value.to_string().as_bytes(), &key, "2.0.0");
        assert_eq!(read(&feed("2.0.1")).unwrap().unwrap().notes, ["New"]);
        assert_eq!(read(&feed("2.0.0")).unwrap(), None);
        assert_eq!(read(&feed("1.9.9")).unwrap(), None);
        assert!(read(&feed("2.1/../../x")).is_err());

        let mut changed = feed("2.0.1");
        changed["manifest"] = changed["manifest"].as_str().unwrap().replace("a.nxp", "b.nxp").into();
        assert!(read(&changed).unwrap_err().to_string().contains("signature"));
        assert!(read_feed(feed("2.0.1").to_string().as_bytes(), PUBLIC_KEY, "2.0.0").is_err(), "another key");
        assert!(read_feed(b"<html>", &key, "2.0.0").is_err());
    }

    #[test]
    fn a_check_that_fails_says_only_what_is_true() {
        let release = |version: &str| Some(Release { version: version.into(), notes: Vec::new(), url: "a".into(), size: 1, sha256: String::new() });
        let after = |phase, before: Option<Release>, named: Option<Release>, asked| {
            let mut inner = Inner { phase: Phase::Checking, release: named, ..Inner::default() };
            inner.failed(phase, before, asked, "no".into());
            (inner.phase, inner.release.map(|r| r.version), inner.error.is_some())
        };
        // Ready stays ready with its own package, not with the one that did not arrive.
        assert_eq!(after(Phase::Ready, release("2.0.1"), release("2.0.2"), false), (Phase::Ready, Some("2.0.1".into()), false));
        // Without a network nothing changes, unless somebody asked.
        assert_eq!(after(Phase::Current, None, None, false), (Phase::Current, None, false));
        assert_eq!(after(Phase::Idle, None, None, false), (Phase::Idle, None, false));
        assert_eq!(after(Phase::Current, None, None, true), (Phase::Failed, None, true));
        // There is a newer one, so "this is the newest" would be wrong.
        assert_eq!(after(Phase::Current, None, release("2.0.1"), false), (Phase::Failed, Some("2.0.1".into()), true));
    }

    #[test]
    fn the_built_in_address_is_empty_or_encrypted() {
        let feed = FEED.trim();
        assert!(feed.is_empty() || Url::parse(feed).unwrap().scheme() == "https");
    }

    #[test]
    fn the_built_in_key_is_a_key() {
        assert_eq!(STANDARD.decode(PUBLIC_KEY.trim()).unwrap().len(), 32);
    }
}
