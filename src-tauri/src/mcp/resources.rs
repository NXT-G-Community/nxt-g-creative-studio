//! MCP resources: the state of the application and of the active workspace, as JSON.
use rmcp::{
    ErrorData,
    model::{ListResourcesResult, ReadResourceResult, Resource, ResourceContents},
};
use serde_json::{Value, json};

use super::{server::StudioMcp, tools};
use crate::error::Result;

pub const WORKSPACES: &str = "penpot://workspaces";
pub const TREE: &str = "penpot://active/tree";
pub const TOKENS: &str = "penpot://active/tokens";
pub const SELECTION: &str = "penpot://active/selection";
pub const ORPHANS: &str = "penpot://active/orphaned-instances";
const JSON: &str = "application/json";

/// URI, name, title, description.
const ALL: [[&str; 4]; 5] = [
    [WORKSPACES, "workspaces", "Workspaces", "All Penpot workspaces, which one is active, and the design file that is open in each."],
    [TREE, "active-tree", "Layer tree", "Pages, frames, layers and components of the page that is open in the active workspace: 4 levels, at most 500 nodes. get_canvas_tree reads more."],
    [TOKENS, "active-tokens", "Design tokens", "Token sets with raw and resolved values (colours, typography, spacing and so on) and the themes of the active file."],
    [SELECTION, "active-selection", "Selection", "The layers that the user has selected on the canvas of the active workspace."],
    [ORPHANS, "active-orphaned-instances", "Orphaned instances", "Component instances on the open page whose main component is missing, usually after a .fig import."],
];

pub fn list() -> ListResourcesResult {
    let resources = ALL.iter().map(|[uri, name, title, description]| {
        Resource::new(*uri, *name).with_title(*title).with_description(*description).with_mime_type(JSON)
    });
    ListResourcesResult::with_all_items(resources.collect())
}

impl StudioMcp {
    pub(super) async fn read(&self, uri: &str) -> std::result::Result<ReadResourceResult, ErrorData> {
        let value = match uri {
            WORKSPACES => Ok(json!({ "workspaces": self.ctx.host.workspaces() })),
            TREE => self.canvas(None, "get_tree", json!({ "depth": 4, "max_nodes": 500 })).await,
            TOKENS => self.tokens().await,
            SELECTION => self.selection().await,
            ORPHANS => self.orphans(None).await,
            _ => return Err(ErrorData::resource_not_found(format!("there is no resource {uri}"), None)),
        };
        let value = value.map_err(|error| ErrorData::internal_error(tools::explain(&error), None))?;
        Ok(ReadResourceResult::new(vec![ResourceContents::text(value.to_string(), uri).with_mime_type(JSON)]))
    }

    pub(super) async fn tokens(&self) -> Result<Value> {
        self.canvas(None, "get_tokens", json!({})).await
    }

    pub(super) async fn selection(&self) -> Result<Value> {
        self.canvas(None, "get_selection", json!({})).await
    }
}
