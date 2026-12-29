//! Shared application state.
use std::{collections::HashMap, path::PathBuf, sync::{Arc, Mutex, PoisonError}};

use serde_json::Value;
use tauri::{AppHandle, Manager, ipc::Channel, path::BaseDirectory};
use tokio::sync::OnceCell;
use tokio_util::sync::CancellationToken;

use crate::{
    commands::McpRuntime,
    designs::Designs,
    error::{Result, StudioError},
    fonts::FontRegistry,
    mcp::bridge::CanvasBridge,
    offline_server::{GoogleFonts, OfflineConfig, OfflineServer},
    proxy::ProxyManager,
    settings::SettingsStore,
    updates::Updates,
    windows::Windows,
    workspaces::WorkspaceStore,
};

pub struct AppState {
    pub workspaces: WorkspaceStore,
    pub settings: SettingsStore,
    pub updates: Updates,
    pub windows: Windows,
    /// Where canvas commands go, by window label. Filled when a page subscribes.
    pub channels: Mutex<HashMap<String, Channel<Value>>>,
    /// Replaced as a whole after a scan, so nobody holds the lock while reading a font file.
    pub fonts: Mutex<Arc<FontRegistry>>,
    pub proxies: ProxyManager,
    /// Files that were picked for the import, by window.
    pub designs: Designs,
    pub bridge: Arc<CanvasBridge>,
    pub mcp: McpRuntime,
    pub shutdown: CancellationToken,
    offline: OnceCell<OfflineServer>,
}

impl AppState {
    pub fn fonts(&self) -> Arc<FontRegistry> {
        self.fonts.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn new(workspaces: WorkspaceStore, settings: SettingsStore, bridge: Arc<CanvasBridge>) -> Self {
        Self {
            workspaces,
            settings,
            updates: Updates::default(),
            windows: Windows::default(),
            channels: Mutex::default(),
            fonts: Mutex::default(),
            proxies: ProxyManager::default(),
            designs: Designs::default(),
            bridge,
            mcp: McpRuntime::default(),
            shutdown: CancellationToken::new(),
            offline: OnceCell::new(),
        }
    }

    /// The offline engine, started on first use.
    pub async fn offline(&self, app: &AppHandle) -> Result<&OfflineServer> {
        self.offline
            .get_or_try_init(|| async {
                let data = data_root(app)?;
                std::fs::create_dir_all(&data)?;
                OfflineServer::start(OfflineConfig {
                    db_path: data.join("offline_studio.db"),
                    blob_dir: data.join("offline_blobs"),
                    frontend_dir: frontend_dir(app),
                    google_fonts: GoogleFonts::new(data.join("offline_google_fonts")),
                    preferred_port: 47830,
                })
                .await
            })
            .await
    }
}

/// Browser profiles, the offline database and its media. `%LOCALAPPDATA%` on Windows: the roaming
/// folder may lie on a network share, where neither WebView2 nor SQLite works reliably.
pub fn data_root(app: &AppHandle) -> Result<PathBuf> {
    Ok(app.path().app_local_data_dir()?)
}

/// The Penpot frontend for the offline studio: bundled with the installer, or placed in the data folder.
fn frontend_dir(app: &AppHandle) -> Option<PathBuf> {
    let candidates = [
        std::env::var_os("NXT_G_STUDIO_FRONTEND").map(PathBuf::from),
        data_root(app).ok().map(|d| d.join("penpot-frontend")),
        app.path().resolve("penpot-frontend", BaseDirectory::Resource).ok(),
    ];
    candidates.into_iter().flatten().find(|dir| dir.join("index.html").is_file())
}

impl From<tauri::Error> for StudioError {
    fn from(error: tauri::Error) -> Self {
        Self::Other(error.to_string())
    }
}
