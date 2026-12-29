//! Error type shared by every module. The leading CODE is stable: the UI and MCP clients match on it.
use serde::{Serialize, Serializer};

#[derive(Debug, thiserror::Error)]
pub enum StudioError {
    #[error("WORKSPACE_NOT_FOUND: {0}")]
    WorkspaceNotFound(String),
    #[error("INVALID_INPUT: {0}")]
    InvalidInput(String),
    #[error("FIG_UNSUPPORTED: {0}")]
    Fig(String),
    #[error("CANVAS_OFFLINE: {0}")]
    CanvasOffline(String),
    #[error("CANVAS_TIMEOUT: no answer from the canvas after {0} seconds")]
    CanvasTimeout(u64),
    #[error("CANVAS_ERROR: {0}")]
    Canvas(String),
    #[error("USER_DECLINED: the user declined this request")]
    Declined,
    #[error("OFFLINE_ENGINE: {0}")]
    Offline(String),
    #[error("PROXY: {0}")]
    Proxy(String),
    #[error("IO: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("DATABASE: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, StudioError>;

impl StudioError {
    pub fn other(error: impl std::fmt::Display) -> Self {
        Self::Other(error.to_string())
    }
}

/// Tauri sends command errors to JavaScript as a plain string.
impl Serialize for StudioError {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}
