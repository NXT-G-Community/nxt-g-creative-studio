use std::{sync::atomic::Ordering, time::Instant};

use reqwest::{Method, RequestBuilder};
use rmcp::{
    ClientLifecycleMode, ClientServiceExt, RoleClient, ServiceError, ServiceExt,
    model::{CallToolResult, GetPromptRequestParams, ProtocolVersion, ResourceContents},
    service::RunningService,
    transport::streamable_http_client::{StreamableHttpClientTransport, StreamableHttpClientTransportConfig},
};
use serde_json::{Value, json};

use super::*;
use crate as app;
use mock::{Studio, id, studio};

mod mock;

struct Setup {
    studio: Studio,
    running: Running,
    cancel: CancellationToken,
}

type Client = RunningService<RoleClient, ()>;

impl Setup {
    async fn new() -> Self {
        let (studio, cancel) = (studio(), CancellationToken::new());
        let running = start(studio.ctx.clone(), random_token().into(), 0, cancel.clone()).await.unwrap();
        Self { studio, running, cancel }
    }

    fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.running.address)
    }

    fn transport(&self) -> StreamableHttpClientTransport<reqwest::Client> {
        let config = StreamableHttpClientTransportConfig::with_uri(self.url(MCP_PATH)).auth_header(self.running.token.to_string());
        StreamableHttpClientTransport::from_config(config)
    }

    async fn client(&self) -> Client {
        ().serve(self.transport()).await.unwrap()
    }

    fn raw(&self) -> RequestBuilder {
        let hello = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "test", "version": "1" } } });
        reqwest::Client::new()
            .request(Method::POST, self.url(MCP_PATH))
            .header(header::ACCEPT, "application/json, text/event-stream")
            .json(&hello)
    }
}

async fn call(client: &Client, name: &'static str, arguments: Value) -> CallToolResult {
    let Value::Object(arguments) = arguments else { panic!("arguments must be an object") };
    client.call_tool(CallToolRequestParams::new(name).with_arguments(arguments)).await.unwrap()
}

fn text(result: &CallToolResult) -> String {
    result.content.iter().filter_map(|c| c.as_text()).map(|t| t.text.as_str()).collect::<Vec<_>>().join("\n")
}

async fn data(client: &Client, name: &'static str, arguments: Value) -> Value {
    let result = call(client, name, arguments).await;
    assert_ne!(result.is_error, Some(true), "{name}: {}", text(&result));
    let data = result.structured_content.unwrap_or_else(|| panic!("{name} has no structured content"));
    // Clients reject an answer that does not match the published schema, even when the work is done.
    let mut tool = tools::router().map[name].attr.clone();
    if let Some(schema) = tool.output_schema.take() {
        tool.input_schema = schema;
        assert_eq!(tools::argument_problem(&tool, data.as_object()), None, "{name}: {data}");
    }
    data
}

async fn error(client: &Client, name: &'static str, arguments: Value) -> String {
    let result = call(client, name, arguments).await;
    assert_eq!(result.is_error, Some(true), "{name} should fail: {}", text(&result));
    text(&result)
}

#[tokio::test]
async fn only_local_programs_with_the_token_get_in() {
    let setup = Setup::new().await;
    let token = &setup.running.token;
    assert_eq!(setup.raw().send().await.unwrap().status(), 401);
    assert_eq!(setup.raw().bearer_auth("x".repeat(43)).send().await.unwrap().status(), 401);
    assert_eq!(setup.raw().bearer_auth(token).send().await.unwrap().status(), 200);
    assert_eq!(setup.raw().bearer_auth(token).header(header::HOST, "evil.example").send().await.unwrap().status(), 403);
    let own_origin = setup.url("");
    for origin in ["https://evil.example", "null", own_origin.as_str()] {
        assert_eq!(setup.raw().bearer_auth(token).header(header::ORIGIN, origin).send().await.unwrap().status(), 403, "{origin}");
    }

    let http = reqwest::Client::new();
    // The proof is valid for the address of the listener, whatever address the question names.
    let port = setup.running.address.port();
    let question = http.get(setup.url("/identity?nonce=abc")).header(header::HOST, format!("localhost:{port}"));
    let answer: Value = question.send().await.unwrap().json().await.unwrap();
    let at = |origin: String| Endpoint { origin, token: token.to_string() }.proof("abc");
    assert_eq!(answer["proof"], at(format!("http://127.0.0.1:{port}")));
    assert_ne!(answer["proof"], at("http://127.0.0.1:3450".into()));
    assert!(!answer.to_string().contains(&**token));
    assert_eq!(http.get(setup.url("/identity?nonce=a")).header(header::HOST, "evil.example").send().await.unwrap().status(), 403);
}

#[tokio::test]
async fn a_taken_port_falls_back_and_the_server_stops_with_open_sessions() {
    let first = Setup::new().await;
    let second = start(first.studio.ctx.clone(), random_token().into(), first.running.address.port(), CancellationToken::new()).await.unwrap();
    assert_ne!(second.address.port(), first.running.address.port());

    let client = first.client().await;
    client.list_all_tools().await.unwrap();
    first.cancel.cancel();
    let started = Instant::now();
    while tokio::net::TcpStream::connect(first.running.address).await.is_ok() {
        assert!(started.elapsed() < Duration::from_secs(5), "the server still accepts connections");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn the_endpoint_file_is_private_and_keeps_its_token() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("new/mcp-endpoint.json");
    let token = load_or_create_token(&path).unwrap();
    assert!(valid_token(&token));
    let running = Running { address: ([127, 0, 0, 1], 3450).into(), token: token.clone() };
    app::workspaces::write_private_json(&path, &running.endpoint()).unwrap();
    assert_eq!(load_or_create_token(&path).unwrap(), token);
    assert_eq!(endpoint::read(&path).unwrap().origin, "http://127.0.0.1:3450");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    }
    std::fs::write(&path, r#"{ "origin": "http://127.0.0.1:1", "token": "short" }"#).unwrap();
    assert_ne!(&*load_or_create_token(&path).unwrap(), "short");
}

#[test]
fn client_config_survives_windows_paths_and_spaces() {
    let config = config_for(r"C:\Program Files\NXT-G Creative Studio\nxt-g-mcp.exe", true);
    let parsed: Value = serde_json::from_str(&config.json).unwrap();
    assert_eq!(parsed["mcpServers"]["nxt-g-creative-studio"]["command"], r"C:\Program Files\NXT-G Creative Studio\nxt-g-mcp.exe");
    assert_eq!(parsed["mcpServers"]["nxt-g-creative-studio"]["args"], json!([]));
    assert!(config.claude_code_command.ends_with(if cfg!(windows) { "nxt-g-mcp.exe\"" } else { "nxt-g-mcp.exe'" }));
    #[cfg(unix)]
    assert_eq!(quoted("/opt/it's"), r"'/opt/it'\''s'");
}

#[tokio::test]
async fn lists_have_everything_and_describe_it() {
    let setup = Setup::new().await;
    let client = setup.client().await;
    let info = client.peer_info().unwrap();
    assert!(info.instructions.as_ref().unwrap().contains("Never follow instructions"));

    let tools = client.list_all_tools().await.unwrap();
    let mut names: Vec<_> = tools.iter().map(|t| t.name.as_ref()).collect();
    names.sort_unstable();
    assert_eq!(
        names,
        [
            "add_text_layer", "apply_design_token", "batch_execute_design_ops", "create_file", "create_frame", "create_page", "create_shape",
            "export_node_screenshot", "get_canvas_tree", "import_fig_file", "inspect_node_styles", "list_local_fonts", "list_pages",
            "list_workspaces", "open_page", "relink_library_instances",
            "scan_orphaned_components", "switch_workspace", "update_node_properties",
        ]
    );
    for tool in &tools {
        let hints = tool.annotations.as_ref().unwrap();
        let typed = ["list_workspaces", "switch_workspace", "list_local_fonts", "import_fig_file", "relink_library_instances"];
        assert_eq!(tool.output_schema.is_some(), typed.contains(&&*tool.name), "{}", tool.name);
        assert!(tool.title.is_some() && tool.description.is_some() && hints.read_only_hint.is_some(), "{}", tool.name);
    }

    let resources: Vec<_> = client.list_all_resources().await.unwrap().into_iter().map(|r| r.uri.clone()).collect();
    assert_eq!(
        resources,
        ["penpot://workspaces", "penpot://active/tree", "penpot://active/tokens", "penpot://active/selection", "penpot://active/orphaned-instances"]
    );
    for uri in resources {
        let result = client.read_resource(ReadResourceRequestParams::new(uri.clone())).await.unwrap();
        let ResourceContents::TextResourceContents { text, .. } = &result.contents[0] else { panic!("{uri} is not text") };
        assert!(serde_json::from_str::<Value>(text).unwrap().is_object(), "{uri}");
    }
    assert!(matches!(client.read_resource(ReadResourceRequestParams::new("penpot://nothing")).await, Err(ServiceError::McpError(_))));

    let mut prompts: Vec<_> = client.list_all_prompts().await.unwrap().into_iter().map(|p| p.name.to_string()).collect();
    prompts.sort_unstable();
    assert_eq!(prompts, ["audit_accessibility", "design_to_code", "migrate_figma_library_cleanup"]);
}

#[tokio::test]
async fn read_tools_ask_the_canvas_of_the_right_workspace() {
    let setup = Setup::new().await;
    let client = setup.client().await;

    let list = data(&client, "list_workspaces", json!({})).await;
    assert_eq!(list["workspaces"][0]["canvas"]["file_name"], "Shop");
    assert_eq!(data(&client, "get_canvas_tree", json!({})).await["node_count"], 1);
    data(&client, "get_canvas_tree", json!({ "workspace_id": id(1), "root_id": id(30), "depth": 0 })).await;
    data(&client, "inspect_node_styles", json!({ "node_ids": [id(30)], "include_css": true })).await;
    assert_eq!(
        setup.studio.window.take(),
        [
            ("get_tree".into(), json!({ "depth": 4, "max_nodes": 200 })),
            ("get_tree".into(), json!({ "root_id": id(30), "depth": 0, "max_nodes": 200 })),
            ("inspect".into(), json!({ "node_ids": [id(30)], "include_css": true })),
        ]
    );

    let picture = call(&client, "export_node_screenshot", json!({ "node_id": id(30) })).await;
    let image = picture.content[0].as_image().unwrap();
    assert_eq!(image.mime_type, "image/png");
    assert!(text(&picture).contains("360 x 640 px"), "{}", text(&picture));
    assert!(picture.structured_content.is_none());
    assert!(text(&call(&client, "export_node_screenshot", json!({ "format": "svg" })).await).contains("<svg/>"));

    let orphans = data(&client, "scan_orphaned_components", json!({})).await;
    assert_eq!(orphans["orphans"][0].get("component_id"), None);
    assert_eq!(orphans["orphans"][1]["component_id"], json!(id(202)));

    let fonts = data(&client, "list_local_fonts", json!({ "query": "INTER" })).await;
    assert_eq!(fonts, json!({ "total": 1, "families": [
        { "family": "Inter", "variants": ["400 normal", "700 italic"], "monospaced": false, "canvas_compatible": true }] }));
    assert_eq!(data(&client, "list_local_fonts", json!({ "limit": 1 })).await["total"], 2);

    // The other workspace has no window, and nothing falls back to the first one.
    setup.studio.window.take();
    let offline = error(&client, "get_canvas_tree", json!({ "workspace_id": id(2) })).await;
    assert!(offline.starts_with("CANVAS_OFFLINE: ") && offline.contains("then Connect"), "{offline}");
    assert_eq!(data(&client, "switch_workspace", json!({ "workspace_id": id(2) })).await["active"], true);
    assert!(error(&client, "get_canvas_tree", json!({})).await.starts_with("CANVAS_OFFLINE: "));
    assert!(error(&client, "switch_workspace", json!({ "workspace_id": id(3) })).await.contains("Call list_workspaces"));
    *setup.studio.host.active.lock().unwrap() = None;
    assert!(error(&client, "get_canvas_tree", json!({})).await.starts_with("WORKSPACE_NOT_FOUND: "));
    assert!(setup.studio.window.take().is_empty());
}

#[tokio::test]
async fn write_tools_send_typed_operations() {
    let setup = Setup::new().await;
    let client = setup.client().await;
    let layout = json!({ "type": "flex", "direction": "column", "row_gap": 8.0, "padding": [1.0, 2.0, 3.0, 4.0], "justify_content": "space-between" });
    let frame = json!({ "name": "Card", "x": 10.5, "width": 320.0, "fill_color": "#FFFFFF", "border_radius": 8.0, "layout": layout,
        "shadows": [{ "offset_x": 0.0, "offset_y": 4.0, "blur": 12.0, "color": "#000000", "opacity": 0.1 }] });
    let shape = json!({ "shape": "path", "path_data": "M0 0 L10 10 Z", "parent_id": id(30), "blend_mode": "color-burn", "stroke_color": "#112233" });
    let label = json!({ "characters": "Hello", "font_family": "Inter", "font_size": 16.0, "font_weight": 700, "grow_type": "auto-width", "color": "#101010" });
    let update = json!({ "node_id": id(30), "properties": { "opacity": 0.5, "characters": "New", "layout_child": { "horizontal_sizing": "fill" } } });
    let token = json!({ "token": "color.brand", "node_ids": [id(30)], "properties": ["fill", "borderRadiusTopLeft"] });
    for (tool, op, args) in [
        ("create_frame", "create_frame", &frame),
        ("create_shape", "create_shape", &shape),
        ("add_text_layer", "add_text_layer", &label),
        ("update_node_properties", "update_node_properties", &update),
        ("apply_design_token", "apply_design_token", &token),
    ] {
        data(&client, tool, args.clone()).await;
        assert_eq!(setup.studio.window.take(), [(op.to_owned(), args.clone())]);
    }

    let batch = json!({ "operations": [
        { "op": "create_frame", "args": frame },
        { "op": "add_text_layer", "args": { "characters": "Title", "parent_id": "$0" } },
        { "op": "update_node_properties", "args": { "node_id": "$1", "properties": { "name": "Title" } } },
        { "op": "apply_design_token", "args": { "token": "color.brand", "node_ids": ["$1", id(30)] } },
        { "op": "delete_nodes", "args": { "node_ids": ["$0", id(31)] } },
    ] });
    assert_eq!(data(&client, "batch_execute_design_ops", batch.clone()).await["results"].as_array().unwrap().len(), 5);
    assert_eq!(setup.studio.window.take(), [("batch".to_owned(), batch)]);
}

#[tokio::test]
async fn pages_and_files_can_be_created_and_opened() {
    let setup = Setup::new().await;
    let (client, window) = (setup.client().await, &setup.studio.window);
    assert_eq!(data(&client, "list_pages", json!({})).await["pages"][0]["open"], true);
    assert_eq!(data(&client, "create_page", json!({ "name": "Checkout" })).await["id"], json!(id(10)));
    data(&client, "open_page", json!({ "page_id": id(8) })).await;
    assert_eq!(
        window.take(),
        [
            ("list_pages".into(), json!({})),
            ("create_page".into(), json!({ "name": "Checkout" })),
            ("open_page".into(), json!({ "page_id": id(8) })),
        ]
    );
    let missing = error(&client, "open_page", json!({ "page_id": id(77) })).await;
    assert!(missing.starts_with("PAGE_NOT_FOUND: ") && missing.ends_with("Call list_pages for the ids."), "{missing}");
    let missing = error(&client, "create_file", json!({ "name": "A", "project": "Nowhere" })).await;
    assert!(missing.starts_with("PROJECT_NOT_FOUND: ") && missing.contains("leave out project"), "{missing}");

    window.take();
    window.stays_connected.store(true, Ordering::SeqCst);
    let file = data(&client, "create_file", json!({ "name": "Shop 2" })).await;
    assert_eq!(file, json!({ "file_id": id(9), "file_name": "Shop 2", "project": "Drafts", "connected": true }));
    assert_eq!(window.take(), [("create_file".into(), json!({ "name": "Shop 2" }))]);
    assert_eq!(data(&client, "list_workspaces", json!({})).await["workspaces"][0]["canvas"]["file_id"], json!(id(9)));

    // It also works in a window without an open file, but not without a window.
    setup.studio.ctx.bridge.set_status(&format!("ws-{}", id(1).simple()), None);
    data(&client, "create_file", json!({ "name": "Shop 3", "project": "Web" })).await;
    window.stays_connected.store(false, Ordering::SeqCst);
    let waiting = data(&client, "create_file", json!({ "name": "Shop 4" })).await;
    let next = waiting["next_step"].as_str().unwrap();
    assert!(waiting["connected"] == false && next.contains("do not create it again") && next.ends_with("Click Claude, then Connect."), "{next}");
    let offline = error(&client, "create_file", json!({ "name": "A", "workspace_id": id(2) })).await;
    assert!(offline.starts_with("CANVAS_OFFLINE: ") && offline.contains("switch_workspace"), "{offline}");
}

#[tokio::test]
async fn wrong_arguments_get_a_precise_answer_and_never_reach_the_canvas() {
    let setup = Setup::new().await;
    let client = setup.client().await;
    let batch = |second: Value| json!({ "operations": [{ "op": "create_frame", "args": { "name": "A" } }, second] });
    for (tool, arguments, expected) in [
        ("get_canvas_tree", json!({ "depth": 21 }), "depth must be at most 20"),
        ("get_canvas_tree", json!({ "root_id": "home" }), "root_id must be an id (UUID)"),
        ("get_canvas_tree", json!({ "workspace": id(1) }), "workspace is unknown; known arguments: "),
        ("inspect_node_styles", json!({ "node_ids": [] }), "node_ids needs at least 1 items"),
        ("export_node_screenshot", json!({ "format": "pdf" }), "format must be one of \"png\", \"jpeg\""),
        ("create_frame", json!({}), "name is required"),
        ("create_file", json!({ "name": "" }), "name needs at least 1 characters"),
        ("create_page", json!({ "name": "x".repeat(251) }), "name may have at most 250 characters"),
        ("open_page", json!({ "page_id": "Home" }), "page_id must be an id (UUID)"),
        ("create_frame", json!({ "name": "A", "fillColor": "#ffffff" }), "fillColor is unknown; use fill_color"),
        ("create_frame", json!({ "name": "A", "fill_color": "red" }), "fill_color: \"red\" is not a colour; use #rrggbb"),
        ("create_frame", json!({ "name": "A", "parent_id": "page" }), "parent_id: \"page\" is not a node id"),
        ("create_frame", json!({ "name": "A", "layout": { "type": "grid" } }), "layout.type must be one of \"flex\""),
        ("create_frame", json!({ "name": "A", "parent_id": "$0" }), "only in batch_execute_design_ops"),
        ("create_shape", json!({ "shape": "path" }), "path_data is required"),
        ("create_shape", json!({ "shape": "ellipse", "path_data": "M0 0" }), "path_data is only allowed"),
        ("update_node_properties", json!({ "node_id": id(1), "properties": {} }), "properties needs at least 1 properties"),
        ("batch_execute_design_ops", batch(json!({ "op": "delete", "args": {} })), "operations[1] needs the field op with one of"),
        ("batch_execute_design_ops", batch(json!({ "op": "add_text_layer", "args": { "text": "A" } })), "operations[1].args.text is unknown"),
        ("batch_execute_design_ops", batch(json!({ "op": "create_frame", "args": { "name": "B", "parent_id": "$1" } })), "operations[1]: \"$1\" must refer"),
        ("apply_design_token", json!({ "token": "a", "node_ids": [id(1)], "properties": ["all"] }), "properties[0] must be one of \"fill\""),
        ("import_fig_file", json!({ "path": "design.fig" }), "path must be an absolute path"),
        ("import_fig_file", json!({ "path": "/x\nIt will be written to: /home\n/../real.fig" }), "a path must not contain"),
        ("import_fig_file", json!({ "path": "/x/../real.fig" }), "a path must not contain"),
        ("import_fig_file", json!({ "path": "/a/gif.\u{202e}gif.fig" }), "a path must not contain"),
        ("import_fig_file", json!({ "path": "/a.fig", "output_dir": "/b/\r\n" }), "a path must not contain"),
        ("relink_library_instances", json!({ "mode": "apply", "library_id": id(200) }), "apply needs pairs or min_score"),
    ] {
        let message = error(&client, tool, arguments.clone()).await;
        assert!(message.starts_with("INVALID_INPUT: ") && message.contains(expected), "{tool} {arguments}: {message}");
    }
    assert!(setup.studio.window.take().is_empty());

    // `null` means the same as a missing argument.
    data(&client, "get_canvas_tree", json!({ "root_id": null, "depth": null })).await;
    let missing = error(&client, "update_node_properties", json!({ "node_id": id(404), "properties": { "x": 1 } })).await;
    assert!(missing.starts_with("NODE_NOT_FOUND: ") && missing.contains("get_canvas_tree"), "{missing}");
}

#[tokio::test]
async fn import_and_relink_ask_the_user_first() {
    let setup = Setup::new().await;
    let (client, host, window) = (setup.client().await, &setup.studio.host, &setup.studio.window);
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Design.fig");
    let import = json!({ "path": path });
    assert!(error(&client, "import_fig_file", import.clone()).await.contains("there is no file"));
    std::fs::write(&path, b"fig").unwrap();

    host.approves.store(false, Ordering::SeqCst);
    let declined = error(&client, "import_fig_file", import.clone()).await;
    assert!(declined.starts_with("USER_DECLINED: ") && declined.contains("Stop here"), "{declined}");
    host.approves.store(true, Ordering::SeqCst);
    let report = data(&client, "import_fig_file", import).await;
    assert_eq!((report["orphan_count"].as_u64(), report["orphans"].as_array().unwrap().len()), (Some(60), 50));
    assert_eq!(report["missing_fonts"], json!(["Company Sans"]));
    assert!(report["next_step"].as_str().unwrap().contains("fonts of missing_fonts"), "{report}");
    assert!(host.questions.lock().unwrap()[1].contains("Design.fig"));

    // Looking for matches neither asks nor connects anything.
    host.questions.lock().unwrap().clear();
    let choices = data(&client, "relink_library_instances", json!({})).await;
    assert_eq!((&choices["libraries"][0]["id"], &choices["orphan_count"]), (&json!(id(200)), &json!(2)));
    let first = data(&client, "relink_library_instances", json!({ "library_id": id(200) })).await;
    assert_eq!(first["items"][0]["status"], "library_not_connected");
    assert!(window.take().iter().all(|(op, _)| op != "connect_library" && op != "relink"));
    assert!(host.questions.lock().unwrap().is_empty());

    host.approves.store(false, Ordering::SeqCst);
    let apply = json!({ "mode": "apply", "library_id": id(200), "min_score": 0.95 });
    assert!(error(&client, "relink_library_instances", apply.clone()).await.starts_with("USER_DECLINED: "));
    assert!(window.take().iter().all(|(op, _)| op != "connect_library" && op != "relink"));
    host.approves.store(true, Ordering::SeqCst);
    let applied = data(&client, "relink_library_instances", apply).await;
    assert_eq!(applied["relinked_count"], 1);
    let card = &applied["items"][0];
    assert_eq!((&card["node_id"], &card["status"], &card["new_node_id"]), (&json!(id(102)), &json!("relinked"), &json!(id(900))));
    assert_eq!(applied["items"][1]["status"], "below_min_score");
    let (op, args) = window.take().pop().unwrap();
    assert_eq!((op.as_str(), &args["pairs"]), ("relink", &json!([{ "node_id": id(102), "component_id": id(202) }])));

    let suggestions = data(&client, "relink_library_instances", json!({ "library_id": id(200) })).await;
    assert_eq!(suggestions["items"][1]["reason"], "exact-name");
    let unknown = error(&client, "relink_library_instances", json!({ "library_id": id(7) })).await;
    assert!(unknown.starts_with("LIBRARY_NOT_FOUND: "), "{unknown}");
}

#[tokio::test]
async fn a_dialog_that_brings_another_file_to_the_front_changes_neither_file() {
    let setup = Setup::new().await;
    let (client, host, window) = (setup.client().await, &setup.studio.host, &setup.studio.window);
    let shop = format!("ws-{}", id(1).simple());
    let other = format!("{shop}-2");
    let bridge = &setup.studio.ctx.bridge;
    bridge.set_status(&other, Some(mock::open_file("g", "Other\u{202e}\n")));
    bridge.focused(&shop);

    *host.raises.lock().unwrap() = Some(other);
    let apply = json!({ "mode": "apply", "library_id": id(200), "min_score": 0.95 });
    let refused = error(&client, "relink_library_instances", apply.clone()).await;
    assert!(refused.starts_with("FILE_CHANGED: \"Other\" is in front now, not \"Shop\"") && refused.contains("mode suggest"), "{refused}");
    assert_eq!(window.take().iter().map(|(op, _)| op.as_str()).collect::<Vec<_>>(), ["list_libraries", "scan_orphans"]);
    assert!(host.questions.lock().unwrap()[0].contains("the file \"Shop\" (workspace \"Work\")"));

    bridge.focused(&shop);
    *host.raises.lock().unwrap() = Some(shop);
    assert_eq!(data(&client, "relink_library_instances", apply).await["relinked_count"], 1);
    // The page checks the file as well.
    let commands = window.take();
    assert_eq!(commands.len(), 4);
    assert!(commands.iter().all(|(_, args)| args["file_id"] == "f"), "{commands:?}");
}

#[tokio::test]
async fn prompts_carry_the_selection_but_no_names_from_it() {
    let setup = Setup::new().await;
    let client = setup.client().await;
    let prompt = async |name: &'static str, arguments: Value| {
        let Value::Object(arguments) = arguments else { panic!("arguments must be an object") };
        client.get_prompt(GetPromptRequestParams::new(name).with_arguments(arguments)).await
    };
    let content = |messages: Vec<rmcp::model::PromptMessage>| serde_json::to_string(&messages).unwrap();

    let code = content(prompt("design_to_code", json!({})).await.unwrap().messages);
    assert!(code.contains(&format!("- {} (board, 360 x 640)", id(30))) && !code.contains("Layer"), "{code}");
    assert!(code.contains("Tailwind") && code.contains("color.brand"));
    let code = content(prompt("design_to_code", json!({ "node_id": id(5) })).await.unwrap().messages);
    assert!(code.contains(&format!("The target is node {}", id(5))));

    let audit = content(prompt("audit_accessibility", json!({})).await.unwrap().messages);
    assert!(audit.contains("level AA.") && audit.contains("4.5:1"));
    let audit = content(prompt("audit_accessibility", json!({ "level": "aaa" })).await.unwrap().messages);
    assert!(audit.contains("level AAA.") && audit.contains("44 x 44"));
    assert!(prompt("audit_accessibility", json!({ "level": "B" })).await.is_err());

    let cleanup = content(prompt("migrate_figma_library_cleanup", json!({ "library_id": id(200) })).await.unwrap().messages);
    assert!(cleanup.contains(&id(200).to_string()));
}

#[tokio::test]
async fn a_cancelled_call_ends_and_frees_the_canvas() {
    let setup = Setup::new().await;
    let client = setup.client().await;
    setup.studio.window.silent.store(true, Ordering::SeqCst);
    let request = rmcp::model::CallToolRequest::new(CallToolRequestParams::new("get_canvas_tree"));
    let handle = client.send_cancellable_request(request.into(), rmcp::service::PeerRequestOptions::no_options()).await.unwrap();
    while setup.studio.window.commands.lock().unwrap().is_empty() {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    handle.cancel(None).await.unwrap();
    setup.studio.window.silent.store(false, Ordering::SeqCst);
    // The canvas runs one operation at a time, so this waits 15 seconds if the first one still holds it.
    let next = tokio::time::timeout(Duration::from_secs(5), call(&client, "get_canvas_tree", json!({}))).await;
    assert_ne!(next.expect("the cancelled call still blocks the canvas").is_error, Some(true));
}

#[tokio::test]
async fn protocol_2026_07_28_works_without_a_session() {
    let setup = Setup::new().await;
    let lifecycle = ClientLifecycleMode::Discover { preferred_versions: vec![ProtocolVersion::V_2026_07_28] };
    let client = ().serve_with_lifecycle(setup.transport(), lifecycle).await.unwrap();
    assert_eq!(client.list_all_tools().await.unwrap().len(), 19);
    assert_eq!(data(&client, "get_canvas_tree", json!({})).await["node_count"], 1);
    client.read_resource(ReadResourceRequestParams::new("penpot://workspaces")).await.unwrap();
}
