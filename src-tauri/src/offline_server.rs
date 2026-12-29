//! "Local Offline Studio": a subset of the Penpot backend on SQLite, for the original Penpot frontend.
//!
//! The server listens on the loopback interface only, and everything except the entry URL needs the cookie of
//! `local_guard`. Without an extracted frontend it shows its own small file manager.
mod binfile;
pub mod changes;
mod engine;
mod fault;
mod files;
mod gfonts;
mod http;
pub mod media;
mod rpc;
mod schema;
mod store;
mod tokens;
pub mod transit;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Serialize;
use tokio_util::sync::{CancellationToken, DropGuard};
use url::Url;
use uuid::Uuid;

use crate::error::{Result, StudioError};
use crate::local_guard::{Guard, bind_loopback};
use engine::Engine;
pub use gfonts::GoogleFonts;
use store::Store;

pub struct OfflineConfig {
    /// `app_data_dir()/offline_studio.db`
    pub db_path: PathBuf,
    /// Uploaded media, one file per SHA-256.
    pub blob_dir: PathBuf,
    /// Extracted Penpot frontend. Without it the server shows its own small file manager.
    pub frontend_dir: Option<PathBuf>,
    pub google_fonts: GoogleFonts,
    pub preferred_port: u16,
}

#[derive(Debug, Clone, Serialize)]
pub struct ImportedFile {
    pub file_id: Uuid,
    pub name: String,
}

pub struct OfflineServer {
    pub origin: Url,
    pub entry_url: Url,
    engine: Arc<Engine>,
    /// Stops the server when this value is dropped. Requests that are running still finish.
    _shutdown: DropGuard,
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(work).await.map_err(StudioError::other)?
}

impl OfflineServer {
    pub async fn start(config: OfflineConfig) -> Result<Self> {
        let OfflineConfig { db_path, blob_dir, frontend_dir, google_fonts, preferred_port } = config;
        let frontend = frontend_dir.filter(|dir| {
            let complete = dir.join("index.html").is_file();
            if !complete {
                tracing::warn!(dir = %dir.display(), "no Penpot frontend in this folder; showing the built-in page");
            }
            complete
        });
        let install_dir = db_path.with_file_name("penpot-frontend");
        let engine = blocking(move || {
            let store = Store::open(&db_path, &blob_dir)?;
            Ok(Arc::new(Engine::new(store, blob_dir.join("tmp"))?))
        });
        let engine = engine.await?;

        let listener = bind_loopback(preferred_port).await?;
        let address = listener.local_addr()?;
        let origin = Url::parse(&format!("http://{address}")).map_err(StudioError::other)?;
        let guard = Guard::new();
        let entry_url = guard.entry_url(&origin, "/");
        let shutdown = CancellationToken::new();
        let site = http::Site {
            engine: engine.clone(),
            origin: format!("http://{address}"),
            frontend,
            install_dir,
            google_fonts,
            shutdown: shutdown.clone(),
        };
        let service = axum::serve(listener, guard.protect(http::router(site)))
            .with_graceful_shutdown(shutdown.clone().cancelled_owned());
        tokio::spawn(async move {
            if let Err(error) = service.await {
                tracing::error!(%error, "offline server stopped");
            }
        });
        tracing::info!(%origin, "offline server started");
        Ok(Self { origin, entry_url, engine, _shutdown: shutdown.drop_guard() })
    }

    /// Imports a `.penpot` archive into the default project.
    pub async fn import_penpot(&self, path: &Path) -> Result<Vec<ImportedFile>> {
        let (engine, path) = (self.engine.clone(), path.to_path_buf());
        blocking(move || {
            let project_id = engine.store.read(rpc::read_profile)?.default_project_id;
            Ok(binfile::import(&engine, &path, project_id)?)
        })
        .await
    }
}
