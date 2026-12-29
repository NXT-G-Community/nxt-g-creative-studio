//! Workspace registry, stored in `app_config_dir()/workspaces.json`, and the commands of the launcher.
//! The windows themselves are in `windows.rs`.
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{PoisonError, RwLock},
    time::Duration,
};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Manager, State};
use time::OffsetDateTime;
use url::Url;
use uuid::Uuid;

use crate::{
    discovery::{self, ServerHealth},
    error::{Result, StudioError},
    state::AppState,
    windows,
};

pub const OFFLINE_NAME: &str = "Local Offline Studio";
const DEFAULT_COLOR: &str = "#C08A3E";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Workspace {
    pub id: Uuid,
    pub name: String,
    /// `None` only for the offline studio, whose port is chosen when the local engine starts.
    pub server_url: Option<Url>,
    pub accent_color: String,
    /// Sent with every request to the server. A workspace with headers is opened through the local proxy.
    #[serde(default)]
    pub custom_headers: BTreeMap<String, String>,
    #[serde(default)]
    pub is_local_offline: bool,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub last_opened: Option<OffsetDateTime>,
}

/// What the add/edit form sends. Without `id` a new workspace is created.
#[derive(Debug, Clone, Deserialize)]
pub struct WorkspaceInput {
    #[serde(default)]
    pub id: Option<Uuid>,
    pub name: String,
    pub server_url: String,
    #[serde(default)]
    pub accent_color: Option<String>,
    #[serde(default)]
    pub custom_headers: BTreeMap<String, String>,
}

impl Workspace {
    fn from_input(input: WorkspaceInput, previous: Option<&Workspace>) -> Result<Self> {
        let name = input.name.trim();
        if name.is_empty() || name.chars().count() > 80 {
            return Err(StudioError::InvalidInput("the workspace name must have 1 to 80 characters".into()));
        }
        let offline = previous.is_some_and(|w| w.is_local_offline);
        let server_url = if offline { None } else { Some(discovery::normalize(&input.server_url).map_err(StudioError::InvalidInput)?) };
        let accent_color = input.accent_color.unwrap_or_else(|| DEFAULT_COLOR.into());
        if !is_hex_color(&accent_color) {
            return Err(StudioError::InvalidInput(format!("'{accent_color}' is not a #rrggbb color")));
        }
        Ok(Self {
            id: input.id.unwrap_or_else(Uuid::new_v4),
            name: name.to_owned(),
            server_url,
            accent_color,
            custom_headers: valid_headers(input.custom_headers)?,
            is_local_offline: offline,
            last_opened: previous.and_then(|w| w.last_opened),
        })
    }
}

fn is_hex_color(value: &str) -> bool {
    value.len() == 7 && value.starts_with('#') && value[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

fn valid_headers(headers: BTreeMap<String, String>) -> Result<BTreeMap<String, String>> {
    // Hop-by-hop and connection headers would break the proxy or allow request smuggling.
    const FORBIDDEN: &[&str] = &["host", "connection", "content-length", "transfer-encoding", "upgrade", "te", "trailer", "keep-alive", "cookie"];
    let mut clean = BTreeMap::new();
    for (name, value) in headers {
        let (name, value) = (name.trim().to_owned(), value.trim().to_owned());
        if name.is_empty() && value.is_empty() {
            continue;
        }
        let valid = axum::http::HeaderName::try_from(name.as_str()).is_ok() && axum::http::HeaderValue::try_from(value.as_str()).is_ok();
        if !valid || FORBIDDEN.contains(&name.to_ascii_lowercase().as_str()) {
            return Err(StudioError::InvalidInput(format!("header '{name}' is not allowed")));
        }
        clean.insert(name, value);
    }
    Ok(clean)
}

// ---------- persistence ----------

#[derive(Debug, Default, Serialize, Deserialize)]
struct Registry {
    #[serde(default)]
    schema_version: u32,
    #[serde(default)]
    active_workspace_id: Option<Uuid>,
    #[serde(default)]
    workspaces: Vec<Workspace>,
}

impl Registry {
    fn find(&mut self, id: Uuid) -> Result<&mut Workspace> {
        self.workspaces.iter_mut().find(|w| w.id == id).ok_or_else(|| StudioError::WorkspaceNotFound(id.to_string()))
    }
}

/// `app_config_dir()/workspaces.json`, held in memory and rewritten on every change.
pub struct WorkspaceStore {
    path: PathBuf,
    registry: RwLock<Registry>,
    /// Copy of a file that could not be read completely, so the launcher can tell the user.
    damaged_copy: Option<PathBuf>,
}

/// Keeps every entry that can be read. The second value is false when something was lost.
fn parse_registry(bytes: &[u8]) -> (Registry, bool) {
    // Some Windows editors add a byte order mark.
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    if let Ok(registry) = serde_json::from_slice(bytes) {
        return (registry, true);
    }
    let Ok(value) = serde_json::from_slice::<Value>(bytes) else { return (Registry::default(), false) };
    let workspaces = value["workspaces"].as_array().into_iter().flatten().filter_map(|w| Workspace::deserialize(w).ok()).collect();
    let active_workspace_id = value["active_workspace_id"].as_str().and_then(|id| id.parse().ok());
    (Registry { schema_version: 1, active_workspace_id, workspaces }, false)
}

/// Backup programs and virus scanners can hold the file for a moment. Starting with an empty list
/// instead would overwrite the good one at the next change.
fn read_patiently(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut attempt = 0;
    loop {
        match std::fs::read(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound && attempt < 10 => {
                attempt += 1;
                std::thread::sleep(Duration::from_millis(100));
            }
            result => return result,
        }
    }
}

impl WorkspaceStore {
    pub fn load(path: PathBuf) -> Result<Self> {
        let (registry, complete) = match read_patiently(&path) {
            Ok(bytes) => parse_registry(&bytes),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Registry::default(), true),
            Err(e) => return Err(e.into()),
        };
        let mut damaged_copy = None;
        if !complete {
            let copy = path.with_extension(format!("broken-{}.json", OffsetDateTime::now_utc().unix_timestamp()));
            std::fs::copy(&path, &copy)?;
            tracing::error!(copy = %copy.display(), kept = registry.workspaces.len(), "workspaces.json is damaged");
            damaged_copy = Some(copy);
            write_private_json(&path, &registry)?;
        }
        Ok(Self { path, registry: RwLock::new(registry), damaged_copy })
    }

    fn read(&self) -> std::sync::RwLockReadGuard<'_, Registry> {
        self.registry.read().unwrap_or_else(PoisonError::into_inner)
    }

    /// Applies `change`, and only keeps it in memory when it was also written to disk.
    fn update<T>(&self, change: impl FnOnce(&mut Registry) -> Result<T>) -> Result<T> {
        let mut registry = self.registry.write().unwrap_or_else(PoisonError::into_inner);
        let mut next = Registry { schema_version: 1, active_workspace_id: registry.active_workspace_id, workspaces: registry.workspaces.clone() };
        let output = change(&mut next)?;
        write_private_json(&self.path, &next)?;
        *registry = next;
        Ok(output)
    }

    pub fn list(&self) -> Vec<Workspace> {
        self.read().workspaces.clone()
    }

    pub fn get(&self, id: Uuid) -> Result<Workspace> {
        self.read().workspaces.iter().find(|w| w.id == id).cloned().ok_or_else(|| StudioError::WorkspaceNotFound(id.to_string()))
    }

    pub fn active(&self) -> Option<Uuid> {
        self.read().active_workspace_id
    }

    pub fn set_active(&self, id: Uuid) -> Result<()> {
        if self.active() == Some(id) {
            return Ok(());
        }
        self.update(|r| {
            r.find(id)?;
            r.active_workspace_id = Some(id);
            Ok(())
        })
    }

    pub fn save(&self, input: WorkspaceInput) -> Result<Workspace> {
        self.update(|r| {
            let slot = input.id.map(|id| r.workspaces.iter().position(|w| w.id == id).ok_or_else(|| StudioError::WorkspaceNotFound(id.to_string()))).transpose()?;
            let workspace = Workspace::from_input(input, slot.map(|i| &r.workspaces[i]))?;
            match slot {
                Some(i) => r.workspaces[i] = workspace.clone(),
                None => r.workspaces.push(workspace.clone()),
            }
            Ok(workspace)
        })
    }

    pub fn remove(&self, id: Uuid) -> Result<()> {
        self.update(|r| {
            r.workspaces.retain(|w| w.id != id);
            if r.active_workspace_id == Some(id) {
                r.active_workspace_id = None;
            }
            Ok(())
        })
    }

    pub fn mark_opened(&self, id: Uuid) -> Result<()> {
        self.update(|r| {
            r.find(id)?.last_opened = Some(OffsetDateTime::now_utc());
            r.active_workspace_id = Some(id);
            Ok(())
        })
    }

    /// The single built-in offline workspace, created the first time it is needed.
    pub fn offline_studio(&self) -> Result<Workspace> {
        if let Some(existing) = self.read().workspaces.iter().find(|w| w.is_local_offline) {
            return Ok(existing.clone());
        }
        self.update(|r| {
            let workspace = Workspace {
                id: Uuid::new_v4(),
                name: OFFLINE_NAME.into(),
                server_url: None,
                accent_color: "#0f9d76".into(),
                custom_headers: BTreeMap::new(),
                is_local_offline: true,
                last_opened: None,
            };
            r.workspaces.push(workspace.clone());
            Ok(workspace)
        })
    }
}

/// Writes to a temporary file and renames it, so a crash never leaves half a file.
/// Temporary files are created with owner-only permissions, which the rename keeps.
pub fn write_private_json(path: &Path, value: &impl Serialize) -> Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer_pretty(&mut file, value)?;
    file.as_file().sync_all()?;
    // Windows refuses to replace a file while a virus scanner or indexer reads it.
    for _ in 0..8 {
        match file.persist(path) {
            Ok(_) => return Ok(()),
            Err(e) if e.error.kind() == std::io::ErrorKind::PermissionDenied || e.error.raw_os_error() == Some(32) => file = e.file,
            Err(e) => return Err(e.error.into()),
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    file.persist(path).map_err(|e| e.error)?;
    Ok(())
}

// ---------- commands ----------

#[derive(Debug, Serialize)]
pub struct WorkspaceList {
    pub workspaces: Vec<Workspace>,
    pub active_workspace_id: Option<Uuid>,
    /// How many windows a workspace has. Those without one are left out.
    pub open_windows: BTreeMap<Uuid, usize>,
    /// Set when workspaces.json was damaged at start: where the original was copied to.
    pub damaged_copy: Option<PathBuf>,
}

#[tauri::command]
pub fn list_workspaces(app: AppHandle, state: State<'_, AppState>) -> WorkspaceList {
    let mut open_windows = BTreeMap::new();
    for id in app.webview_windows().keys().filter_map(|label| windows::workspace_of_label(label)) {
        *open_windows.entry(id).or_default() += 1;
    }
    let store = &state.workspaces;
    WorkspaceList { workspaces: store.list(), active_workspace_id: store.active(), open_windows, damaged_copy: store.damaged_copy.clone() }
}

#[tauri::command]
pub async fn save_workspace(app: AppHandle, state: State<'_, AppState>, workspace: WorkspaceInput) -> Result<Workspace> {
    let Some(id) = workspace.id else { return state.workspaces.save(workspace) };
    let lock = state.windows.exclusive(id);
    let _exclusive = lock.lock().await;
    let before = state.workspaces.get(id)?;
    let saved = state.workspaces.save(workspace)?;
    if before.server_url != saved.server_url || before.custom_headers != saved.custom_headers {
        // An open window still talks to the old server or sends the old headers.
        windows::close(&app, id);
        state.proxies.stop(id);
    } else if before.name != saved.name {
        windows::retitle(&app, &saved);
    }
    Ok(saved)
}

#[tauri::command]
pub async fn delete_workspace(app: AppHandle, state: State<'_, AppState>, workspace_id: Uuid, clear_data: bool) -> Result<()> {
    let lock = state.windows.exclusive(workspace_id);
    let _exclusive = lock.lock().await;
    state.workspaces.get(workspace_id)?;
    if clear_data {
        windows::clear_profile(&app, workspace_id).await?;
        // Only succeeds when nothing else is stored for this workspace.
        let _ = tokio::fs::remove_dir(windows::data_dir(&app, workspace_id)?).await;
    } else {
        windows::close(&app, workspace_id);
    }
    state.proxies.stop(workspace_id);
    state.workspaces.remove(workspace_id)
}

/// Signs the workspace out by deleting its browser profile, and keeps the entry in the list.
#[tauri::command]
pub async fn clear_workspace_data(app: AppHandle, state: State<'_, AppState>, workspace_id: Uuid) -> Result<()> {
    let lock = state.windows.exclusive(workspace_id);
    let _exclusive = lock.lock().await;
    state.workspaces.get(workspace_id)?;
    windows::clear_profile(&app, workspace_id).await
}

#[tauri::command]
pub async fn check_server_health(url: String, custom_headers: Option<BTreeMap<String, String>>) -> Result<ServerHealth> {
    let base = discovery::normalize(&url).map_err(StudioError::InvalidInput)?;
    let headers = valid_headers(custom_headers.unwrap_or_default())?;
    let headers = (&headers.into_iter().collect::<std::collections::HashMap<_, _>>()).try_into().map_err(StudioError::other)?;
    let client = discovery::client(headers, &base).map_err(StudioError::other)?;
    Ok(discovery::probe(&client, &base).await)
}

#[tauri::command]
pub async fn open_workspace(app: AppHandle, workspace_id: String) -> Result<()> {
    let id = workspace_id.parse().map_err(|_| StudioError::WorkspaceNotFound(workspace_id))?;
    windows::open(&app, id).await.map(drop)
}

#[tauri::command]
pub async fn open_offline_studio(app: AppHandle, state: State<'_, AppState>) -> Result<Workspace> {
    let workspace = state.workspaces.offline_studio()?;
    windows::open(&app, workspace.id).await?;
    Ok(workspace)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(name: &str, url: &str) -> WorkspaceInput {
        WorkspaceInput { id: None, name: name.into(), server_url: url.into(), accent_color: Some("#ff8800".into()), custom_headers: BTreeMap::new() }
    }

    #[test]
    fn saves_edits_and_reloads() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config/workspaces.json");
        let store = WorkspaceStore::load(path.clone()).unwrap();
        let a = store.save(input("  Office ", "design.example.com")).unwrap();
        let b = store.save(input("Staging", "http://192.168.1.4:9001")).unwrap();
        assert_eq!((a.name.as_str(), a.server_url.as_ref().unwrap().as_str()), ("Office", "https://design.example.com/"));
        store.mark_opened(b.id).unwrap();
        let edited = store.save(WorkspaceInput { id: Some(b.id), ..input("Staging 2", "https://staging.example.com") }).unwrap();
        assert!(edited.last_opened.is_some(), "editing keeps the history");

        let again = WorkspaceStore::load(path.clone()).unwrap();
        assert_eq!(again.list(), store.list());
        assert_eq!(again.active(), Some(b.id));
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&path).unwrap().permissions()) & 0o777, 0o600);
        again.remove(b.id).unwrap();
        assert_eq!((again.active(), again.list().len()), (None, 1));
    }

    #[test]
    fn rejects_bad_input() {
        let store = WorkspaceStore::load(tempfile::tempdir().unwrap().path().join("w.json")).unwrap();
        assert!(store.save(input(" ", "example.com")).is_err());
        assert!(store.save(input("x", "ftp://example.com")).is_err());
        assert!(store.save(WorkspaceInput { accent_color: Some("red; }".into()), ..input("x", "example.com") }).is_err());
        assert!(store.save(WorkspaceInput { id: Some(Uuid::new_v4()), ..input("x", "example.com") }).is_err());
        for (name, value) in [("Host", "evil"), ("X-A", "a\r\nX-B: b"), ("bad name", "v")] {
            assert!(store.save(WorkspaceInput { custom_headers: [(name.into(), value.into())].into(), ..input("x", "example.com") }).is_err(), "{name}");
        }
        assert!(store.list().is_empty());
    }

    #[test]
    fn a_damaged_file_keeps_its_good_entries_and_a_copy() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspaces.json");
        std::fs::write(&path, "{ not json").unwrap();
        let store = WorkspaceStore::load(path.clone()).unwrap();
        assert!(store.list().is_empty());
        assert_eq!(std::fs::read_to_string(store.damaged_copy.unwrap()).unwrap(), "{ not json");

        std::fs::remove_file(&path).unwrap();
        let store = WorkspaceStore::load(path.clone()).unwrap();
        assert!(store.damaged_copy.is_none());
        let good = store.save(input("Good", "example.com")).unwrap();
        store.save(input("Bad", "example.org")).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, format!("\u{feff}{text}")).unwrap();
        assert_eq!(WorkspaceStore::load(path.clone()).unwrap().list().len(), 2, "a byte order mark is harmless");
        std::fs::write(&path, text.replace("https://example.org/", "not a url")).unwrap();
        let store = WorkspaceStore::load(path).unwrap();
        assert_eq!(store.list(), vec![good]);
        assert!(store.damaged_copy.is_some());
    }

    #[test]
    fn an_unknown_workspace_never_becomes_active() {
        let dir = tempfile::tempdir().unwrap();
        let store = WorkspaceStore::load(dir.path().join("w.json")).unwrap();
        assert!(store.set_active(Uuid::new_v4()).is_err() && store.mark_opened(Uuid::new_v4()).is_err());
        assert_eq!(store.active(), None);
    }

    #[test]
    fn there_is_one_offline_studio() {
        let dir = tempfile::tempdir().unwrap();
        let store = WorkspaceStore::load(dir.path().join("w.json")).unwrap();
        let first = store.offline_studio().unwrap();
        assert!(first.is_local_offline && first.server_url.is_none());
        assert_eq!(store.offline_studio().unwrap().id, first.id);
        let renamed = store.save(WorkspaceInput { id: Some(first.id), ..input("My laptop", "") }).unwrap();
        assert!(renamed.is_local_offline && renamed.server_url.is_none());
    }
}
