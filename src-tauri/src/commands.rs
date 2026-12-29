//! Tauri commands that connect the UI and the workspace pages to the independent modules.
use std::{
    collections::HashMap,
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicUsize, Ordering},
    },
};

use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, State, Webview, ipc::Channel};
use uuid::Uuid;

use crate::{
    error::{Result, StudioError},
    fig_importer::{self, FigAnalysis, ImportReport, SimplifiedNote},
    fonts::LocalFont,
    host::TauriHost,
    mcp::{self, ClientConfig, bridge::CanvasStatus},
    offline_server::ImportedFile,
    state::AppState,
    workspaces::write_private_json,
};

pub async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(StudioError::other)?
}

// ---------- fonts ----------

#[tauri::command]
pub async fn list_local_fonts(state: State<'_, AppState>) -> Result<Vec<LocalFont>> {
    Ok(state.fonts().list().to_vec())
}

/// Raw bytes (an `ArrayBuffer`). HTTPS pages use this because they may not load a custom scheme.
#[tauri::command]
pub async fn read_local_font(state: State<'_, AppState>, font_id: Uuid) -> Result<tauri::ipc::Response> {
    let fonts = state.fonts();
    let file = blocking(move || Ok(fonts.file(font_id))).await?;
    file.map(tauri::ipc::Response::new).ok_or_else(|| StudioError::InvalidInput("unknown font".into()))
}

// ---------- .fig import ----------

fn records_path(app: &AppHandle) -> Result<PathBuf> {
    Ok(app.path().app_data_dir()?.join("fig_orphans.json"))
}

/// Orphaned instance -> component id, from every import on this computer. Penpot's plugin API does
/// not reveal the component of an orphaned instance, so this is the only exact source.
pub fn load_import_records(app: &AppHandle) -> HashMap<Uuid, Uuid> {
    records_path(app).and_then(|path| read_records(&path)).unwrap_or_else(|error| {
        tracing::warn!(%error, "the import records could not be read");
        HashMap::new()
    })
}

fn read_records(path: &Path) -> Result<HashMap<Uuid, Uuid>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(HashMap::new()),
        Err(e) => Err(e.into()),
    }
}

fn add_records(path: &Path, new: impl Iterator<Item = (Uuid, Uuid)>) -> Result<()> {
    // Two imports may finish at the same time.
    static WRITING: Mutex<()> = Mutex::new(());
    let _one_at_a_time = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
    let mut records = match read_records(path) {
        Err(StudioError::Json(error)) => {
            tracing::error!(%error, "the import records are damaged; starting again with an empty list");
            std::fs::rename(path, path.with_extension("damaged.json"))?;
            HashMap::new()
        }
        records => records?,
    };
    records.extend(new);
    write_private_json(path, &records)
}

/// Imports that are running. The application must not end under them when the last window closes.
static IMPORTS: AtomicUsize = AtomicUsize::new(0);

struct ImportRunning(AppHandle);

impl ImportRunning {
    fn start(app: &AppHandle) -> Self {
        IMPORTS.fetch_add(1, Ordering::SeqCst);
        Self(app.clone())
    }
}

impl Drop for ImportRunning {
    fn drop(&mut self) {
        let last = IMPORTS.fetch_sub(1, Ordering::SeqCst) == 1;
        if last && self.0.webview_windows().is_empty() && !stays_in_background(&self.0) {
            self.0.exit(0);
        }
    }
}

/// With a tray icon the application keeps serving MCP clients after its last window was closed.
pub fn stays_in_background(app: &AppHandle) -> bool {
    app.tray_by_id("main").is_some() || IMPORTS.load(Ordering::SeqCst) > 0
}

pub async fn import_and_record(app: &AppHandle, path: PathBuf, output_dir: Option<PathBuf>) -> Result<ImportReport> {
    let (launcher, shown) = (app.clone(), path.clone());
    let progress = move |fraction: f64, step: &str| {
        let _ = launcher.emit_to("launcher", "launcher://import-progress", serde_json::json!({ "path": shown, "fraction": fraction, "step": step }));
    };
    import_with(app, path, output_dir, progress).await
}

/// Converts a `.fig` file and stores the links that are missing in it. `progress` gets the share that is done and what
/// happens now.
pub async fn import_with(app: &AppHandle, path: PathBuf, output_dir: Option<PathBuf>, progress: impl Fn(f64, &str) + Send + Sync + 'static) -> Result<ImportReport> {
    let _running = ImportRunning::start(app);
    let records = records_path(app)?;
    blocking(move || {
        let mut report = fig_importer::import(&path, output_dir.as_deref(), &progress)?;
        if !report.orphans.is_empty()
            && let Err(error) = add_records(&records, report.orphans.iter().map(|o| (o.node_id, o.component_id)))
        {
            tracing::warn!(%error, "could not store the import records");
            let detail = format!("The links of orphaned components could not be stored for relinking ({error}). Convert the file again to store them");
            report.simplified.push(SimplifiedNote { kind: "import-records".into(), count: report.orphans.len(), detail });
        }
        Ok(report)
    })
    .await
}

#[tauri::command]
pub async fn analyze_fig_libraries(fig_path: String) -> Result<FigAnalysis> {
    blocking(move || fig_importer::analyze(Path::new(&fig_path))).await
}

#[tauri::command]
pub async fn import_fig_file(app: AppHandle, fig_path: String, output_dir: Option<String>) -> Result<ImportReport> {
    import_and_record(&app, fig_path.into(), output_dir.map(Into::into)).await
}

#[tauri::command]
pub async fn import_penpot_offline(app: AppHandle, state: State<'_, AppState>, path: PathBuf) -> Result<Vec<ImportedFile>> {
    state.offline(&app).await?.import_penpot(&path).await
}

// ---------- files opened from the operating system ----------

fn importable(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("fig") || e.eq_ignore_ascii_case("penpot")) && path.is_file()
}

/// Not part of `AppState`: a second process can hand over files before the state exists.
static OPENED_FILES: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

pub fn receive_files(app: &AppHandle, args: impl IntoIterator<Item = String>, cwd: &Path) {
    let files: Vec<PathBuf> = args.into_iter().map(|a| cwd.join(a)).filter(|p| importable(p)).collect();
    if files.is_empty() {
        return;
    }
    OPENED_FILES.lock().unwrap_or_else(PoisonError::into_inner).extend(files);
    let _ = app.emit_to("launcher", "launcher://files-opened", ());
}

/// Returns each file once. The launcher calls this at start and on `launcher://files-opened`.
#[tauri::command]
pub fn take_opened_files() -> Vec<PathBuf> {
    std::mem::take(&mut *OPENED_FILES.lock().unwrap_or_else(PoisonError::into_inner))
}

// ---------- MCP ----------

/// Result of starting the server, for the status line in the launcher.
#[derive(Default)]
pub struct McpRuntime {
    result: Mutex<(Option<SocketAddr>, Option<String>)>,
    /// Sessions that clients opened since the start.
    clients: AtomicUsize,
}

impl McpRuntime {
    fn set(&self, address: Option<SocketAddr>, error: Option<String>) {
        *self.result.lock().unwrap_or_else(PoisonError::into_inner) = (address, error);
    }
    fn get(&self) -> (Option<SocketAddr>, Option<String>) {
        self.result.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

pub fn client_connected(app: &AppHandle) {
    // Some clients open one session after another; the launcher only cares about the first.
    if app.state::<AppState>().mcp.clients.fetch_add(1, Ordering::SeqCst) == 0 {
        let _ = app.emit_to("launcher", "launcher://mcp-changed", ());
    }
}

pub fn start_mcp(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let ctx = Arc::new(mcp::Context { host: Arc::new(TauriHost(app.clone())), bridge: state.bridge.clone() });
        let result = async {
            let endpoint = mcp::server::endpoint_path()?;
            let token = mcp::server::load_or_create_token(&endpoint)?;
            let running = mcp::server::start(ctx, token, mcp::DEFAULT_PORT, state.shutdown.clone()).await?;
            write_private_json(&endpoint, &running.endpoint())?;
            Ok::<_, StudioError>(running.address)
        }
        .await;
        match result {
            Ok(address) => {
                tracing::info!(%address, "MCP server is active");
                state.mcp.set(Some(address), None);
            }
            Err(error) => {
                tracing::error!(%error, "MCP server did not start");
                state.mcp.set(None, Some(error.to_string()));
            }
        }
        let _ = app.emit_to("launcher", "launcher://mcp-changed", ());
    });
}

/// The page opens its private channel for `mcp://command`. A reload replaces the old one.
#[tauri::command]
pub fn mcp_canvas_subscribe(webview: Webview, state: State<'_, AppState>, channel: Channel<Value>) {
    state.channels.lock().unwrap_or_else(PoisonError::into_inner).insert(webview.label().to_owned(), channel);
}

/// Answer of a workspace page to one `mcp://command`. `webview` is filled in by Tauri, so a page
/// cannot answer for another window.
#[tauri::command]
pub fn mcp_command_response(webview: Webview, state: State<'_, AppState>, request_id: String, result: Value) -> Result<()> {
    state.bridge.receive(webview.label(), &request_id, result)
}

/// Reported by the page whenever a design file opens, closes or its canvas connects.
#[tauri::command]
pub fn mcp_canvas_status(webview: Webview, state: State<'_, AppState>, status: Option<CanvasStatus>) {
    state.bridge.set_status(webview.label(), status);
    let _ = webview.emit_to("launcher", "launcher://mcp-changed", ());
}

#[derive(Debug, Serialize)]
pub struct McpStatus {
    pub active: bool,
    /// `127.0.0.1:3450`
    pub address: Option<String>,
    pub error: Option<String>,
    /// Windows with a design file that is ready for commands.
    pub connected_canvases: usize,
    /// Whether a client has used the server since the start: its number of sessions.
    pub clients: usize,
    /// Claude is here for the first time ever, and the launcher has not shown it yet.
    pub first_client: bool,
}

#[tauri::command]
pub fn mcp_status(state: State<'_, AppState>) -> McpStatus {
    let (address, error) = state.mcp.get();
    let clients = state.mcp.clients.load(Ordering::SeqCst);
    McpStatus {
        active: address.is_some(),
        address: address.map(|a| a.to_string()),
        error,
        connected_canvases: state.bridge.connected(),
        clients,
        first_client: clients > 0 && !state.settings.get().claude_welcomed,
    }
}

/// Ready-to-paste configuration. It contains no secret: the bridge reads the token from disk.
#[tauri::command]
pub fn mcp_client_config() -> Result<ClientConfig> {
    mcp::server::client_config()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn import_records_add_up_and_survive_damage() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fig_orphans.json");
        let pairs: Vec<_> = (0..40).map(|_| (Uuid::new_v4(), Uuid::new_v4())).collect();
        std::thread::scope(|scope| {
            for pair in &pairs {
                scope.spawn(|| add_records(&path, std::iter::once(*pair)).unwrap());
            }
        });
        assert_eq!(read_records(&path).unwrap(), pairs.iter().copied().collect());

        std::fs::write(&path, "{ damaged").unwrap();
        assert!(read_records(&path).is_err());
        add_records(&path, pairs.iter().copied().take(1)).unwrap();
        assert_eq!(read_records(&path).unwrap().len(), 1);
        assert!(path.with_extension("damaged.json").exists());
    }
}
