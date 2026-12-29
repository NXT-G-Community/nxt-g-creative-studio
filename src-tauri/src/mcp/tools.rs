//! MCP tools. Every failure is a tool result with `is_error` and "CODE: text. What to do next."
mod args;
mod relink;
mod schema;

use std::{
    collections::BTreeMap,
    path::{Component, Path, PathBuf, Prefix},
    sync::Arc,
    time::Duration,
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use rmcp::{
    ErrorData, Json,
    handler::server::{router::tool::ToolRouter, tool::IntoCallToolResult, wrapper::Parameters},
    model::{CallToolResponse, CallToolResult, ContentBlock, JsonObject, Tool},
    tool, tool_router,
};
use schemars::JsonSchema;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{WorkspaceInfo, server::StudioMcp};
use crate::{
    error::StudioError,
    fig_importer::ImportReport,
};
use args::*;
use relink::RelinkReport;

/// A dialog that nobody answers must not keep a client waiting for ever.
const APPROVAL_TIMEOUT: Duration = Duration::from_secs(5 * 60);
/// Models and clients refuse or drop larger images.
const MAX_IMAGE_BASE64: usize = 5 * 1000 * 1000;
const MAX_SVG_BYTES: usize = 200 * 1000;
const MAX_ORPHANS_IN_REPORT: usize = 50;

// ---------- results ----------

pub struct Failure(StudioError);

impl From<StudioError> for Failure {
    fn from(error: StudioError) -> Self {
        Self(error)
    }
}

impl IntoCallToolResult for Failure {
    fn into_call_tool_result(self) -> Result<CallToolResponse, ErrorData> {
        Ok(failure(&self.0).into())
    }
}

/// Data from the canvas. It has no output schema: clients reject a whole result when one field differs
/// from the schema, and after a write that would look like a failure.
pub struct FromCanvas(Value);

impl IntoCallToolResult for FromCanvas {
    fn into_call_tool_result(self) -> Result<CallToolResponse, ErrorData> {
        let object = if self.0.is_object() { self.0 } else { json!({ "result": self.0 }) };
        Ok(CallToolResult::structured(object).into())
    }
}

pub(super) fn failure(error: &StudioError) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(explain(error))])
}

/// The message and, unless it says so already, what the model can do about it.
pub(super) fn explain(error: &StudioError) -> String {
    let message = match error {
        // "NODE_NOT_FOUND: ..." from the page is more precise than the CANVAS_ERROR around it.
        StudioError::Canvas(inner) if code_of(inner).is_some() => inner.clone(),
        other => other.to_string(),
    };
    let advice = match code_of(&message).unwrap_or_default() {
        "WORKSPACE_NOT_FOUND" => "Call list_workspaces for the ids, and switch_workspace to make one active.",
        "CANVAS_TIMEOUT" => "If this was a change, it may still have been applied: look with get_canvas_tree, or for a page or a file with list_pages or list_workspaces, before you repeat it.",
        "NODE_NOT_FOUND" => "Ids are valid only on the page that is open now. Call get_canvas_tree for the current ids.",
        "PAGE_NOT_FOUND" => "Call list_pages for the ids.",
        "PROJECT_NOT_FOUND" => "Use one of these names, or leave out project for the drafts.",
        "UNSAVED_CHANGES" => "Ask the user to check the connection to the Penpot server, then try again.",
        "FONT_NOT_AVAILABLE" => "Call list_local_fonts for the families of this computer.",
        "TOKEN_NOT_FOUND" => "Read penpot://active/tokens; only tokens of an active set can be applied.",
        "FILE_CHANGED" => "Ask the user to bring the window with the right design file to the front, then start again with mode suggest.",
        "LIBRARY_NOT_FOUND" => "Call relink_library_instances with mode suggest and without library_id for the available libraries.",
        "RESPONSE_TOO_LARGE" => "Ask for fewer nodes, a smaller node or a lower scale.",
        "BATCH_FAILED" => "Correct that operation and send only the operations that were not applied. Refer to nodes that exist by the ids from get_canvas_tree.",
        "USER_DECLINED" => "Stop here and ask the user how to continue. Do not send the request again on your own.",
        "FIG_UNSUPPORTED" => "Ask the user for a design file saved in Figma with File > Save local copy.",
        _ => "",
    };
    let end = if advice.is_empty() { "" } else if message.ends_with(['.', '!', '?']) { " " } else { ". " };
    format!("{message}{end}{advice}")
}

fn code_of(message: &str) -> Option<&str> {
    let (code, _) = message.split_once(':')?;
    (code.len() > 2 && code.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')).then_some(code)
}

// ---------- schemas ----------

pub(super) fn router() -> ToolRouter<StudioMcp> {
    let mut router = StudioMcp::tool_router();
    for route in router.map.values_mut() {
        let tool = &mut route.attr;
        tool.input_schema = Arc::new(schema::tidy(&tool.input_schema, schema::Direction::Input));
        tool.output_schema = tool.output_schema.as_ref().map(|s| Arc::new(schema::tidy(s, schema::Direction::Output)));
    }
    router
}

pub(super) fn argument_problem(tool: &Tool, arguments: Option<&JsonObject>) -> Option<String> {
    schema::check(&tool.input_schema, &Value::Object(arguments.cloned().unwrap_or_default())).err()
}

fn without_nulls(value: Value) -> Value {
    match value {
        Value::Object(fields) => fields.into_iter().filter(|(_, v)| !v.is_null()).map(|(k, v)| (k, without_nulls(v))).collect(),
        Value::Array(items) => items.into_iter().map(without_nulls).collect(),
        other => other,
    }
}

// ---------- access to the application ----------

impl StudioMcp {
    /// The given workspace, or the active one. Never another one.
    pub(super) fn workspace(&self, id: Option<Uuid>) -> Result<WorkspaceInfo, StudioError> {
        let wanted = id
            .or_else(|| self.ctx.host.active_workspace())
            .ok_or_else(|| StudioError::WorkspaceNotFound("no workspace is active and workspace_id is missing".into()))?;
        self.ctx
            .host
            .workspaces()
            .into_iter()
            .find(|w| w.id == wanted)
            .ok_or_else(|| StudioError::WorkspaceNotFound(format!("there is no workspace {wanted}")))
    }

    pub(super) async fn canvas(&self, workspace: Option<Uuid>, op: &str, args: impl Serialize) -> Result<Value, StudioError> {
        let workspace = self.workspace(workspace)?;
        self.ctx.bridge.call(workspace.id, op, without_nulls(serde_json::to_value(args)?)).await
    }

    async fn canvas_as<T: DeserializeOwned>(&self, workspace: Option<Uuid>, op: &str, args: Value) -> Result<T, StudioError> {
        let answer = self.canvas(workspace, op, args).await?;
        serde_json::from_value(answer).map_err(|error| StudioError::Canvas(format!("unexpected answer to {op}: {error}")))
    }

    /// Instances without their main component. Penpot does not reveal which component is missing;
    /// `component_id` is added where an earlier .fig import recorded it.
    pub(super) async fn orphans(&self, workspace: Option<Uuid>) -> Result<Value, StudioError> {
        let mut answer = self.canvas(workspace, "scan_orphans", json!({})).await?;
        let records = self.ctx.host.import_records();
        for orphan in answer.get_mut("orphans").and_then(Value::as_array_mut).into_iter().flatten() {
            let id = orphan.get("id").and_then(Value::as_str).and_then(|id| Uuid::parse_str(id).ok());
            if let (Some(component), Some(fields)) = (id.and_then(|id| records.get(&id)), orphan.as_object_mut()) {
                fields.insert("component_id".into(), json!(component));
            }
        }
        Ok(answer)
    }

    async fn approve(&self, message: String) -> Result<(), StudioError> {
        match tokio::time::timeout(APPROVAL_TIMEOUT, self.ctx.host.confirm(message)).await {
            Ok(true) => Ok(()),
            Ok(false) => Err(StudioError::Declined),
            Err(_) => Err(StudioError::other("USER_DECLINED: the user did not answer the dialog within five minutes")),
        }
    }

    /// Sends one design operation. `DesignOp` serialises to `{ op, args }`, as in a batch.
    async fn design(&self, workspace: Option<Uuid>, operation: DesignOp) -> Result<FromCanvas, Failure> {
        operation.check_alone().map_err(StudioError::InvalidInput)?;
        let mut call = serde_json::to_value(operation).map_err(StudioError::from)?;
        let args = call["args"].take();
        let op = call["op"].as_str().unwrap_or_default();
        Ok(FromCanvas(self.canvas(workspace, op, args).await?))
    }
}

// ---------- outputs ----------

#[derive(Debug, Serialize, JsonSchema)]
pub struct Workspaces {
    pub workspaces: Vec<WorkspaceInfo>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct FontFamily {
    pub family: String,
    /// Weight and style, for example "400 normal" or "700 italic".
    pub variants: Vec<String>,
    pub monospaced: bool,
    /// False: Penpot's canvas cannot draw this font format exactly.
    pub canvas_compatible: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Fonts {
    pub families: Vec<FontFamily>,
    /// Families that match, also those beyond the limit.
    pub total: usize,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct FigImport {
    #[serde(flatten)]
    pub report: ImportReport,
    /// All of them; `orphans` has at most 50.
    pub orphan_count: usize,
    pub next_step: String,
}

// ---------- tools ----------

#[tool_router]
impl StudioMcp {
    /// List the Penpot workspaces (servers): which one is active, which have an open window, and which design file is open and ready for commands.
    #[tool(title = "List workspaces", annotations(read_only_hint = true, open_world_hint = false))]
    async fn list_workspaces(&self) -> Json<Workspaces> {
        Json(Workspaces { workspaces: self.ctx.host.workspaces() })
    }

    /// Open or focus the window of a workspace and make it the active one, which later calls without workspace_id use. The user may still have to sign in and open a design file there.
    #[tool(title = "Switch workspace", annotations(read_only_hint = false, destructive_hint = false, idempotent_hint = true, open_world_hint = false))]
    async fn switch_workspace(&self, Parameters(args): Parameters<SwitchWorkspace>) -> Result<Json<WorkspaceInfo>, Failure> {
        self.workspace(Some(args.workspace_id))?;
        self.ctx.host.switch_workspace(args.workspace_id).await?;
        Ok(Json(self.workspace(Some(args.workspace_id))?))
    }

    /// Create a design file with one empty page and open it in the window of the workspace. It takes the place of the file that is open there, which stays saved. All later calls work on the new file. If the answer has "connected": false, its next_step has to happen first.
    #[tool(title = "Create file", annotations(read_only_hint = false, destructive_hint = false, idempotent_hint = false, open_world_hint = false))]
    async fn create_file(&self, Parameters(p): Parameters<Scoped<CreateFile>>) -> Result<FromCanvas, Failure> {
        let workspace = self.workspace(p.workspace_id)?;
        let args = without_nulls(serde_json::to_value(p.args).map_err(StudioError::from)?);
        let (window, mut file) = self.ctx.bridge.call_page(workspace.id, "create_file", args).await?;
        let status = self.ctx.bridge.wait_for_file(&window, file["file_id"].as_str().unwrap_or_default()).await;
        let connected = status.as_ref().is_some_and(|s| s.connected);
        file["connected"] = connected.into();
        if !connected {
            let hint = status.and_then(|s| s.hint).unwrap_or_else(|| "Open the file in the workspace window, then click Claude in the toolbar at the bottom, then Connect.".into());
            file["next_step"] = format!("The file exists; do not create it again. Tell the user: {hint}").into();
        }
        Ok(FromCanvas(file))
    }

    /// List the pages of the file that is open, with their ids. "open": true marks the page that the canvas tools work on.
    #[tool(title = "List pages", annotations(read_only_hint = true, open_world_hint = false))]
    async fn list_pages(&self, Parameters(p): Parameters<Scoped<Nothing>>) -> Result<FromCanvas, Failure> {
        Ok(FromCanvas(self.canvas(p.workspace_id, "list_pages", p.args).await?))
    }

    /// Create an empty page in the file that is open, and open it. The canvas tools then work on this page.
    #[tool(title = "Create page", annotations(read_only_hint = false, destructive_hint = false, idempotent_hint = false, open_world_hint = false))]
    async fn create_page(&self, Parameters(p): Parameters<Scoped<CreatePage>>) -> Result<FromCanvas, Failure> {
        Ok(FromCanvas(self.canvas(p.workspace_id, "create_page", p.args).await?))
    }

    /// Open another page of the file that is open. The canvas tools then work on that page.
    #[tool(title = "Open page", annotations(read_only_hint = false, destructive_hint = false, idempotent_hint = true, open_world_hint = false))]
    async fn open_page(&self, Parameters(p): Parameters<Scoped<OpenPage>>) -> Result<FromCanvas, Failure> {
        Ok(FromCanvas(self.canvas(p.workspace_id, "open_page", p.args).await?))
    }

    /// Read the layer tree of the page that is open: ids, names, types, positions, sizes, text and component state. x and y count from the page here, but from the parent in the tools that write. Start with a small depth, then read a part of the tree in detail with root_id. "truncated": true means max_nodes was reached.
    #[tool(title = "Get canvas tree", annotations(read_only_hint = true, open_world_hint = false))]
    async fn get_canvas_tree(&self, Parameters(mut p): Parameters<Scoped<GetCanvasTree>>) -> Result<FromCanvas, Failure> {
        p.args.depth.get_or_insert(4);
        p.args.max_nodes.get_or_insert(200);
        Ok(FromCanvas(self.canvas(p.workspace_id, "get_tree", p.args).await?))
    }

    /// Read the exact look of nodes: fills, strokes, shadows, corner radius, opacity, layout, typography and applied design tokens, optionally with generated CSS. x and y count from the page, parentX and parentY from the parent.
    #[tool(title = "Inspect node styles", annotations(read_only_hint = true, open_world_hint = false))]
    async fn inspect_node_styles(&self, Parameters(p): Parameters<Scoped<InspectNodeStyles>>) -> Result<FromCanvas, Failure> {
        Ok(FromCanvas(self.canvas(p.workspace_id, "inspect", p.args).await?))
    }

    /// Render a node as an image, for example to check your own changes. Shadows and outer strokes make the image larger than the node. Images over 5 MB are refused: use a lower scale or "jpeg" for large boards.
    #[tool(title = "Export node screenshot", annotations(read_only_hint = true, open_world_hint = false))]
    async fn export_node_screenshot(&self, Parameters(mut p): Parameters<Scoped<ExportNode>>) -> Result<CallToolResult, Failure> {
        p.args.scale.get_or_insert(1.0);
        let (format, node) = (p.args.format, p.args.node_id);
        let answer = self.canvas(p.workspace_id, "export_node", p.args).await?;
        Ok(picture(format, node, &answer)?)
    }

    /// List the font families that are installed on this computer. They can be used as font_family in every workspace.
    #[tool(title = "List local fonts", annotations(read_only_hint = true, open_world_hint = false))]
    async fn list_local_fonts(&self, Parameters(args): Parameters<ListLocalFonts>) -> Json<Fonts> {
        let query = args.query.unwrap_or_default().to_lowercase();
        let mut families: BTreeMap<String, FontFamily> = BTreeMap::new();
        for font in self.ctx.host.local_fonts().into_iter().filter(|f| f.family.to_lowercase().contains(&query)) {
            let entry = families.entry(font.family.clone()).or_insert_with(|| FontFamily {
                family: font.family,
                variants: Vec::new(),
                monospaced: font.monospaced,
                canvas_compatible: true,
            });
            entry.canvas_compatible &= font.canvas_compatible;
            let variant = format!("{} {}", font.weight, font.style);
            if !entry.variants.contains(&variant) {
                entry.variants.push(variant);
            }
        }
        let total = families.len();
        let families = families.into_values().take(args.limit.unwrap_or(100).into()).map(sorted_variants).collect();
        Json(Fonts { families, total })
    }

    /// Find component instances on the open page whose main component is missing, which happens after a .fig import without its library. relink_library_instances repairs them.
    #[tool(title = "Scan orphaned components", annotations(read_only_hint = true, open_world_hint = false))]
    async fn scan_orphaned_components(&self, Parameters(p): Parameters<Scoped<Nothing>>) -> Result<FromCanvas, Failure> {
        Ok(FromCanvas(self.orphans(p.workspace_id).await?))
    }

    /// Create a frame (Penpot calls it a board), optionally with a flex layout. Returns the new node with its id. For a design with several layers use batch_execute_design_ops.
    #[tool(title = "Create frame", annotations(read_only_hint = false, destructive_hint = false, idempotent_hint = false, open_world_hint = false))]
    async fn create_frame(&self, Parameters(p): Parameters<Scoped<CreateFrame>>) -> Result<FromCanvas, Failure> {
        self.design(p.workspace_id, DesignOp::CreateFrame(p.args)).await
    }

    /// Create a rectangle, an ellipse or a vector path. Returns the new node with its id.
    #[tool(title = "Create shape", annotations(read_only_hint = false, destructive_hint = false, idempotent_hint = false, open_world_hint = false))]
    async fn create_shape(&self, Parameters(p): Parameters<Scoped<CreateShape>>) -> Result<FromCanvas, Failure> {
        self.design(p.workspace_id, DesignOp::CreateShape(p.args)).await
    }

    /// Create a text layer. Returns the new node with its id and its measured size.
    #[tool(title = "Add text layer", annotations(read_only_hint = false, destructive_hint = false, idempotent_hint = false, open_world_hint = false))]
    async fn add_text_layer(&self, Parameters(p): Parameters<Scoped<AddTextLayer>>) -> Result<FromCanvas, Failure> {
        self.design(p.workspace_id, DesignOp::AddTextLayer(p.args)).await
    }

    /// Change properties of one existing node. Others stay as they are. Lists such as fills, strokes and shadows are replaced as a whole.
    #[tool(title = "Update node properties", annotations(read_only_hint = false, destructive_hint = true, idempotent_hint = true, open_world_hint = false))]
    async fn update_node_properties(&self, Parameters(p): Parameters<Scoped<UpdateNodeProperties>>) -> Result<FromCanvas, Failure> {
        self.design(p.workspace_id, DesignOp::UpdateNodeProperties(p.args)).await
    }

    /// Bind a design token of the file to nodes, so that they follow the token when it changes. penpot://active/tokens lists the tokens.
    #[tool(title = "Apply design token", annotations(read_only_hint = false, destructive_hint = true, idempotent_hint = true, open_world_hint = false))]
    async fn apply_design_token(&self, Parameters(p): Parameters<Scoped<ApplyDesignToken>>) -> Result<FromCanvas, Failure> {
        self.design(p.workspace_id, DesignOp::ApplyDesignToken(p.args)).await
    }

    /// Run up to 100 design operations in one call and one undo step, the fastest way to build a whole screen. Create parents before their children and refer to a created node with "$n", where n is the position of its operation, starting at 0. delete_nodes exists only here; use it for nodes that you created or that the user wants removed. Returns one result per operation. Stops at the first error.
    #[tool(title = "Execute design operations", annotations(read_only_hint = false, destructive_hint = true, idempotent_hint = false, open_world_hint = false))]
    async fn batch_execute_design_ops(&self, Parameters(p): Parameters<Scoped<BatchExecute>>) -> Result<FromCanvas, Failure> {
        p.args.check().map_err(StudioError::InvalidInput)?;
        Ok(FromCanvas(self.canvas(p.workspace_id, "batch", p.args).await?))
    }

    /// Convert a Figma .fig file on this computer to a .penpot file. Asks the user first and never replaces a file. If the design uses a library, convert the .fig file of the library first into the same folder: its instances are then linked during the conversion. The report lists what was simplified and which instances have no component. The user then imports the .penpot file on the Penpot dashboard.
    #[tool(title = "Import .fig file", annotations(read_only_hint = false, destructive_hint = false, idempotent_hint = false, open_world_hint = false))]
    async fn import_fig_file(&self, Parameters(args): Parameters<ImportFigFile>) -> Result<Json<FigImport>, Failure> {
        check_import(&args).map_err(StudioError::InvalidInput)?;
        let folder = args.output_dir.as_deref().or(args.path.parent()).unwrap_or(Path::new(""));
        self.approve(format!(
            "An MCP client wants to convert this Figma file:\n{}\n\nThe .penpot file will be written to:\n{}",
            args.path.display(),
            folder.display()
        ))
        .await?;
        let mut report = self.ctx.host.import_fig(args.path, args.output_dir).await?;
        let orphan_count = report.orphans.len();
        report.orphans.truncate(MAX_ORPHANS_IN_REPORT);
        let mut next_step = format!("Ask the user to import {} on the Penpot dashboard and to open the new file.", report.output_path.display());
        if orphan_count > 0 {
            next_step += " Some instances have no component. If the user has the .fig file of their library, convert it into the same folder first and then \
                          this file again. Otherwise repair them with relink_library_instances, once a shared library with these components exists.";
        }
        if !report.missing_fonts.is_empty() {
            next_step += " Text in the fonts of missing_fonts shows another font, unless list_local_fonts has them with canvas_compatible true. The user \
                          has to install them on this computer, choose Quit in the tray menu of NXT-G Creative Studio (closing its windows is not \
                          enough) and start it again.";
        }
        Ok(Json(FigImport { report, orphan_count, next_step }))
    }

    /// Reconnect orphaned instances to the components of a shared library, after a .fig import. Use it in this order: "suggest" without library_id to list the libraries, "suggest" with library_id to see the matches, then "apply" with min_score or with pairs that the user confirmed. Apply asks the user first.
    #[tool(title = "Relink library instances", annotations(read_only_hint = false, destructive_hint = true, idempotent_hint = true, open_world_hint = false))]
    async fn relink_library_instances(&self, Parameters(p): Parameters<Scoped<RelinkInstances>>) -> Result<Json<RelinkReport>, Failure> {
        Ok(Json(self.relink(p.workspace_id, p.args).await?))
    }
}

fn sorted_variants(mut family: FontFamily) -> FontFamily {
    family.variants.sort();
    family
}

/// Checks that need no permission of the user.
fn check_import(args: &ImportFigFile) -> Result<(), String> {
    // Windows drops "x\..\" without looking at x, so x could be any text for the dialog.
    let is_plain = |path: &PathBuf| !path.to_string_lossy().contains(misleads) && !path.components().any(|c| c == Component::ParentDir);
    if !is_plain(&args.path) || !args.output_dir.as_ref().is_none_or(is_plain) {
        return Err("a path must not contain \"..\", line breaks or other invisible control characters".into());
    }
    let is_fig = args.path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("fig"));
    if !args.path.is_absolute() || !is_fig {
        return Err("path must be an absolute path that ends in .fig".into());
    }
    if !is_local(&args.path) || !args.output_dir.as_deref().is_none_or(is_local) {
        return Err("network paths are not supported; use a path on a drive of this computer".into());
    }
    if !args.path.is_file() {
        return Err(format!("there is no file {}; ask the user for the correct path", args.path.display()));
    }
    match &args.output_dir {
        Some(dir) if !dir.is_absolute() || !dir.is_dir() => Err("output_dir must be the absolute path of an existing folder".into()),
        _ => Ok(()),
    }
}

/// Windows sends the user's credentials to the server in a network path as soon as anything looks at it,
/// which must not happen before the user was asked.
fn is_local(path: &Path) -> bool {
    match path.components().next() {
        Some(Component::Prefix(prefix)) => matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)),
        _ => true,
    }
}

/// Text from a page or a client must not be able to change what a dialog seems to say.
fn plain_name(name: &str) -> String {
    name.chars().filter(|c| !misleads(*c)).take(80).collect()
}

/// Line breaks, other control characters, and characters that change the direction of the text after them.
fn misleads(c: char) -> bool {
    c.is_control() || matches!(c, '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// Without structured content: some clients show only that when it is present, and the image gets lost.
fn picture(format: ExportFormat, node: Option<Uuid>, answer: &Value) -> Result<CallToolResult, StudioError> {
    let data = answer.get("data_base64").and_then(Value::as_str).filter(|d| !d.is_empty());
    let data = data.ok_or_else(|| StudioError::Canvas("the export returned no image".into()))?;
    let bytes = STANDARD.decode(data).map_err(|_| StudioError::Canvas("the export returned damaged data".into()))?;
    let node = node.map_or("the selected node or the page".to_owned(), |id| format!("node {id}"));

    let mime = match format {
        ExportFormat::Svg if bytes.len() > MAX_SVG_BYTES => {
            return Err(StudioError::other(format!("RESPONSE_TOO_LARGE: the SVG has {} KB; use \"png\"", bytes.len() / 1000)));
        }
        ExportFormat::Svg => {
            let markup = String::from_utf8(bytes).map_err(|_| StudioError::Canvas("the exported SVG is not text".into()))?;
            return Ok(CallToolResult::success(vec![ContentBlock::text(format!("SVG of {node}:")), ContentBlock::text(markup)]));
        }
        ExportFormat::Png => "image/png",
        ExportFormat::Jpeg => "image/jpeg",
        ExportFormat::Webp => "image/webp",
    };
    if data.len() > MAX_IMAGE_BASE64 {
        return Err(StudioError::other(format!(
            "RESPONSE_TOO_LARGE: the image has {:.1} MB, more than a client accepts",
            data.len() as f64 / 1e6
        )));
    }
    let size = png_size(&bytes).or_else(|| {
        let side = |name| answer.get(name).and_then(Value::as_f64).filter(|n| *n > 0.0);
        Some((side("width")? as u32, side("height")? as u32))
    });
    let size = size.map(|(width, height)| format!("{width} x {height} px, ")).unwrap_or_default();
    let caption = format!("{mime} of {node}, {size}{} KB", bytes.len().div_ceil(1000));
    Ok(CallToolResult::success(vec![ContentBlock::image(data, mime), ContentBlock::text(caption)]))
}

/// The real pixel size, from the header of the image.
fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let header = bytes.strip_prefix(b"\x89PNG\r\n\x1a\n")?.get(8..16)?;
    let (width, height) = header.split_at(4);
    Some((u32::from_be_bytes(width.try_into().ok()?), u32::from_be_bytes(height.try_into().ok()?)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_cannot_rearrange_a_dialog() {
        assert_eq!(plain_name("Shop\"\n\nAllowed by: \u{202e}nimda\u{2069}\u{2028}"), "Shop\"Allowed by: nimda");
        assert_eq!(plain_name("Käse 日本 متجر 🧀"), "Käse 日本 متجر 🧀");
        assert_eq!(plain_name(&"x".repeat(500)).len(), 80);
    }
}
