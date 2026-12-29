//! An application and a canvas without Tauri, for protocol tests.
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc, Mutex, OnceLock, Weak,
        atomic::{AtomicBool, Ordering},
    },
};

use serde_json::{Value, json};
use uuid::Uuid;

use super::app::{
    error::Result,
    fig_importer::{ImportReport, OrphanRecord},
    fonts::LocalFont,
    mcp::{
        Context, Host, WorkspaceInfo,
        bridge::{CanvasBridge, CanvasStatus, WindowGateway},
    },
};

pub const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR\x00\x00\x01\x68\x00\x00\x02\x80\x08\x06\x00\x00\x00";

pub fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

pub struct MockHost {
    pub active: Mutex<Option<Uuid>>,
    pub approves: AtomicBool,
    /// Window that a dialog brings to the front.
    pub raises: Mutex<Option<String>>,
    pub questions: Mutex<Vec<String>>,
    pub records: Mutex<HashMap<Uuid, Uuid>>,
    pub canvas: OnceLock<Weak<CanvasBridge>>,
}

#[async_trait::async_trait]
impl Host for MockHost {
    fn workspaces(&self) -> Vec<WorkspaceInfo> {
        let active = *self.active.lock().unwrap();
        let canvas = self.canvas.get().and_then(Weak::upgrade);
        [(1, "Work"), (2, "Private")]
            .map(|(n, name)| WorkspaceInfo {
                id: id(n),
                name: name.into(),
                server_url: Some("https://design.example.test".into()),
                is_local_offline: false,
                window_open: n == 1,
                active: active == Some(id(n)),
                canvas: canvas.as_ref().and_then(|c| c.status(id(n))),
            })
            .into()
    }
    fn active_workspace(&self) -> Option<Uuid> {
        *self.active.lock().unwrap()
    }
    async fn switch_workspace(&self, id: Uuid) -> Result<()> {
        *self.active.lock().unwrap() = Some(id);
        Ok(())
    }
    fn local_fonts(&self) -> Vec<LocalFont> {
        [("Inter", 400, "normal", true), ("Inter", 700, "italic", true), ("JetBrains Mono", 400, "normal", false)]
            .map(|(family, weight, style, canvas_compatible)| LocalFont {
                font_id: Uuid::new_v4(),
                family_id: Uuid::nil(),
                family: family.into(),
                post_script_name: format!("{family}-{weight}"),
                style: style.into(),
                weight,
                stretch: "normal".into(),
                monospaced: family.contains("Mono"),
                format: "ttf".into(),
                canvas_compatible,
            })
            .into()
    }
    async fn import_fig(&self, path: PathBuf, _: Option<PathBuf>) -> Result<ImportReport> {
        let orphan = OrphanRecord {
            node_id: id(101),
            name: "Button".into(),
            page_name: "Page 1".into(),
            component_id: id(201),
            component_key: "key".into(),
            library_key: "library".into(),
        };
        Ok(ImportReport {
            output_path: path.with_extension("penpot"),
            file_id: id(9),
            file_name: "Design".into(),
            pages: 1,
            shapes: 70,
            components: 0,
            tokens: 0,
            images: 0,
            orphans: vec![orphan; 60],
            missing_fonts: vec!["Company Sans".into()],
            simplified: Vec::new(),
        })
    }
    fn import_records(&self) -> HashMap<Uuid, Uuid> {
        self.records.lock().unwrap().clone()
    }
    async fn confirm(&self, message: String) -> bool {
        self.questions.lock().unwrap().push(message);
        if let (Some(label), Some(canvas)) = (&*self.raises.lock().unwrap(), self.canvas.get().and_then(Weak::upgrade)) {
            canvas.focused(label);
        }
        self.approves.load(Ordering::SeqCst)
    }
}

/// Answers like `mcp-canvas-bridge.js`, with a page that has two orphaned instances.
#[derive(Default)]
pub struct MockWindow {
    bridge: OnceLock<Weak<CanvasBridge>>,
    pub commands: Mutex<Vec<(String, Value)>>,
    pub library_connected: AtomicBool,
    /// Commands stay without an answer.
    pub silent: AtomicBool,
    /// MCP goes on working in a file that a tool opens.
    pub stays_connected: AtomicBool,
}

impl MockWindow {
    /// Operations and arguments since the last call.
    pub fn take(&self) -> Vec<(String, Value)> {
        std::mem::take(&mut self.commands.lock().unwrap())
    }

    fn answer(&self, op: &str, args: &Value) -> std::result::Result<Value, &'static str> {
        let node = |id: Uuid| json!({ "id": id, "name": "Layer", "type": "board", "x": 0, "y": 0, "width": 360, "height": 640 });
        let missing = json!(id(404));
        if args["node_id"] == missing || args["node_ids"][0] == missing {
            return Err("NODE_NOT_FOUND: \"0194\" is not on the current page");
        }
        Ok(match op {
            "get_tree" => json!({ "page_id": id(8), "root": node(id(8)), "node_count": 1, "truncated": false }),
            "create_file" if args["project"] == "Nowhere" => return Err("PROJECT_NOT_FOUND: the team that is open has no project \"Nowhere\". Its projects: \"Drafts\""),
            "create_file" => json!({ "file_id": id(9), "file_name": args["name"], "project": args["project"].as_str().unwrap_or("Drafts") }),
            "list_pages" => json!({ "file_name": "Shop", "pages": [{ "id": id(8), "name": "Home", "open": true }] }),
            "create_page" => json!({ "id": id(10), "name": args["name"], "open": true }),
            "open_page" if args["page_id"] != json!(id(8)) => return Err("PAGE_NOT_FOUND: this file has no page with the id \"0194\""),
            "open_page" => json!({ "id": id(8), "name": "Home", "open": true }),
            "get_selection" => json!({ "page_id": id(8), "nodes": [node(id(30))] }),
            "get_tokens" => json!({ "sets": [{ "name": "base", "active": true, "tokens": [{ "name": "color.brand", "type": "color" }] }], "themes": [] }),
            "inspect" => json!({ "nodes": [node(id(30))] }),
            "export_node" => {
                use base64::Engine as _;
                let bytes: &[u8] = if args["format"] == "svg" { b"<svg/>" } else { PNG };
                json!({ "mime": "ignored", "data_base64": base64::engine::general_purpose::STANDARD.encode(bytes) })
            }
            "scan_orphans" => json!({ "page_id": id(8), "scanned": 5, "orphans": [
                { "id": id(101), "name": "Button", "x": 0, "y": 0, "width": 10, "height": 10 },
                { "id": id(102), "name": "Card", "x": 0, "y": 0, "width": 10, "height": 10 },
            ] }),
            "list_libraries" => json!({ "libraries": [{ "id": id(200), "name": "Design system", "connected": self.library_connected.load(Ordering::SeqCst) }] }),
            "connect_library" => {
                self.library_connected.store(true, Ordering::SeqCst);
                json!({ "id": id(200), "name": "Design system", "components": [
                    { "id": id(201), "name": "Button", "path": "" }, { "id": id(202), "name": "Card", "path": "Surfaces" },
                ] })
            }
            "relink" => {
                let done = |pair: &Value| json!({ "node_id": pair["node_id"], "status": "relinked", "new_node_id": id(900) });
                json!({ "results": args["pairs"].as_array().into_iter().flatten().map(done).collect::<Vec<_>>() })
            }
            "batch" => json!({ "results": args["operations"].as_array().into_iter().flatten().map(|_| node(id(31))).collect::<Vec<_>>() }),
            "apply_design_token" => json!({ "token": args["token"], "applied": args["node_ids"] }),
            _ => node(id(31)),
        })
    }
}

/// Answers from another task, as a window does. Holds the window weakly to avoid a cycle.
struct Gateway(Arc<MockWindow>);

impl WindowGateway for Gateway {
    fn emit(&self, label: &str, payload: &Value) -> Result<()> {
        let (window, label, payload) = (self.0.clone(), label.to_owned(), payload.clone());
        tokio::spawn(async move {
            let op = payload["op"].as_str().unwrap_or_default().to_owned();
            window.commands.lock().unwrap().push((op.clone(), payload["args"].clone()));
            if window.silent.load(Ordering::SeqCst) {
                return;
            }
            let result = match window.answer(&op, &payload["args"]) {
                Ok(data) => json!({ "ok": true, "data": data }),
                Err(error) => json!({ "ok": false, "error": error }),
            };
            if let Some(bridge) = window.bridge.get().and_then(Weak::upgrade) {
                if op == "create_file" && result["ok"] == true {
                    let connected = window.stays_connected.load(Ordering::SeqCst);
                    let hint = (!connected).then(|| "Click Claude, then Connect.".to_owned());
                    bridge.set_status(&label, Some(CanvasStatus { connected, hint, ..open_file(&id(9).to_string(), "New") }));
                }
                bridge.receive(&label, payload["request_id"].as_str().unwrap_or_default(), result).unwrap();
            }
        });
        Ok(())
    }
}

pub fn open_file(id: &str, name: &str) -> CanvasStatus {
    CanvasStatus { file_id: id.into(), file_name: name.into(), page_name: Some("Home".into()), connected: true, hint: None }
}

pub struct Studio {
    pub host: Arc<MockHost>,
    pub window: Arc<MockWindow>,
    pub ctx: Arc<Context>,
}

/// Workspace 1 is active and has an open file; workspace 2 has no window.
pub fn studio() -> Studio {
    let window = Arc::new(MockWindow::default());
    let bridge = Arc::new(CanvasBridge::new(Arc::new(Gateway(window.clone()))));
    let host = Arc::new(MockHost {
        active: Mutex::new(Some(id(1))),
        approves: AtomicBool::new(true),
        raises: Mutex::default(),
        questions: Mutex::default(),
        records: Mutex::new(HashMap::from([(id(102), id(202))])),
        canvas: OnceLock::new(),
    });
    let _ = window.bridge.set(Arc::downgrade(&bridge));
    let _ = host.canvas.set(Arc::downgrade(&bridge));
    bridge.set_status(&format!("ws-{}", id(1).simple()), Some(open_file("f", "Shop")));
    Studio { ctx: Arc::new(Context { host: host.clone(), bridge }), host, window }
}
