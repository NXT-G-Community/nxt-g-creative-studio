//! Embedded MCP server, independent of Tauri. The types here are shared by the bridge, the server and the UI.
pub mod bridge;
pub mod prompts;
pub mod resources;
pub mod server;
pub mod tools;

use std::{collections::HashMap, path::PathBuf, sync::Arc};

use serde::Serialize;
use uuid::Uuid;

use crate::{error::Result, fig_importer::ImportReport, fonts::LocalFont};
use bridge::CanvasStatus;

pub const DEFAULT_PORT: u16 = 3450;

#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct WorkspaceInfo {
    pub id: Uuid,
    pub name: String,
    pub server_url: Option<String>,
    pub is_local_offline: bool,
    pub window_open: bool,
    /// The workspace used when a tool call has no `workspace_id`.
    pub active: bool,
    /// Present once a design file is open and its canvas answers.
    pub canvas: Option<CanvasStatus>,
}

/// Everything the MCP server needs from the application. Implemented in `host.rs`, mocked in tests.
#[async_trait::async_trait]
pub trait Host: Send + Sync + 'static {
    fn workspaces(&self) -> Vec<WorkspaceInfo>;
    fn active_workspace(&self) -> Option<Uuid>;
    /// Opens or focuses the window, which also makes the workspace active.
    async fn switch_workspace(&self, id: Uuid) -> Result<()>;
    fn local_fonts(&self) -> Vec<LocalFont>;
    async fn import_fig(&self, path: PathBuf, output_dir: Option<PathBuf>) -> Result<ImportReport>;
    /// Orphaned instance (shape id) -> component id, from earlier `.fig` imports.
    fn import_records(&self) -> HashMap<Uuid, Uuid>;
    /// A client opened a session with a valid token.
    fn client_connected(&self) {}
    /// Native dialog. `false` when the user declines.
    async fn confirm(&self, message: String) -> bool;
}

pub struct Context {
    pub host: Arc<dyn Host>,
    pub bridge: Arc<bridge::CanvasBridge>,
}

#[derive(Debug, Serialize)]
pub struct ClientConfig {
    /// JSON for `claude_desktop_config.json` and `.mcp.json` (both use `mcpServers`).
    pub json: String,
    /// `claude mcp add ...` for Claude Code.
    pub claude_code_command: String,
    pub bridge_path: String,
    /// Whether the bridge executable exists at `bridge_path`.
    pub bridge_found: bool,
}
