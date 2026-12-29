//! Implements `mcp::Host` on top of Tauri, so the MCP server itself never depends on it.
use std::{collections::HashMap, path::PathBuf, sync::PoisonError};

use serde_json::Value;
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind, MessageDialogResult};
use uuid::Uuid;

use crate::{
    commands,
    error::{Result, StudioError},
    fig_importer::ImportReport,
    fonts::LocalFont,
    mcp::{Host, WorkspaceInfo, bridge::{COMMAND_EVENT, WindowGateway}},
    state::AppState,
    windows,
};

pub struct TauriGateway(pub AppHandle);

impl WindowGateway for TauriGateway {
    fn emit(&self, label: &str, payload: &Value) -> Result<()> {
        // A channel belongs to one page. A Tauri event could be read by the pages of other workspaces.
        let state = self.0.state::<AppState>();
        let channel = state.channels.lock().unwrap_or_else(PoisonError::into_inner).get(label).cloned();
        let channel = channel.ok_or_else(|| StudioError::CanvasOffline("the page is still loading; try again in a moment".into()))?;
        Ok(channel.send(serde_json::json!({ "event": COMMAND_EVENT, "payload": payload }))?)
    }
}

pub struct TauriHost(pub AppHandle);

impl TauriHost {
    fn state(&self) -> tauri::State<'_, AppState> {
        self.0.state::<AppState>()
    }
}

#[async_trait::async_trait]
impl Host for TauriHost {
    fn workspaces(&self) -> Vec<WorkspaceInfo> {
        let state = self.state();
        let active = state.workspaces.active();
        state
            .workspaces
            .list()
            .into_iter()
            .map(|w| WorkspaceInfo {
                id: w.id,
                name: w.name.clone(),
                server_url: w.server_url.as_ref().map(ToString::to_string),
                is_local_offline: w.is_local_offline,
                window_open: self.0.webview_windows().keys().any(|l| windows::workspace_of_label(l) == Some(w.id)),
                active: active == Some(w.id),
                canvas: state.bridge.status(w.id),
            })
            .collect()
    }

    fn active_workspace(&self) -> Option<Uuid> {
        self.state().workspaces.active()
    }

    async fn switch_workspace(&self, id: Uuid) -> Result<()> {
        windows::open(&self.0, id).await.map(drop)
    }

    fn local_fonts(&self) -> Vec<LocalFont> {
        self.state().fonts().list().to_vec()
    }

    async fn import_fig(&self, path: PathBuf, output_dir: Option<PathBuf>) -> Result<ImportReport> {
        commands::import_and_record(&self.0, path, output_dir).await
    }

    fn import_records(&self) -> HashMap<Uuid, Uuid> {
        commands::load_import_records(&self.0)
    }

    fn client_connected(&self) {
        commands::client_connected(&self.0);
    }

    async fn confirm(&self, message: String) -> bool {
        const ALLOW: &str = "Allow";
        // The dialog belongs in front of the design it is about, or it may stay hidden. Raising another
        // window of the same workspace would change which design file the tools work on.
        let active = self.active_workspace();
        let windows = self.0.webview_windows();
        let canvas = active.and_then(|id| self.state().bridge.target(id)).and_then(|label| windows.get(&label));
        let workspace = || windows.iter().find(|(label, _)| active.is_some() && windows::workspace_of_label(label) == active).map(|(_, w)| w);
        let owner = canvas.or_else(workspace).or_else(|| windows.get("launcher"));
        // Enter presses the first button and Esc the last one, so neither may approve.
        let buttons = MessageDialogButtons::YesNoCancelCustom("Decline".into(), ALLOW.into(), "Cancel".into());
        let mut dialog = self.0.dialog().message(message).title("Request from an MCP client").kind(MessageDialogKind::Warning).buttons(buttons);
        if let Some(window) = owner {
            let _ = window.unminimize();
            let _ = window.set_focus();
            dialog = dialog.parent(window);
        }
        let (answer, wait) = tokio::sync::oneshot::channel();
        dialog.show_with_result(move |result| {
            let _ = answer.send(matches!(result, MessageDialogResult::Custom(label) if label == ALLOW));
        });
        wait.await.unwrap_or(false)
    }
}
