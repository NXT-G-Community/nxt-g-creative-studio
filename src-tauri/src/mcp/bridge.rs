//! Request/response channel between Rust and the canvas of a workspace window.
//!
//! Rust sends `mcp://command` to one window; `mcp-canvas-bridge.js` runs the operation and answers
//! with the `mcp_command_response` command. Window labels always come from Tauri, never from the
//! page, so a page can only answer requests that were sent to its own window.
use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use dashmap::DashMap;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::oneshot;
use uuid::Uuid;

use crate::error::{Result, StudioError};

pub const COMMAND_EVENT: &str = "mcp://command";

const SHORT_TIMEOUT: Duration = Duration::from_secs(15);
const LONG_TIMEOUT: Duration = Duration::from_secs(60);
const LONG_OPERATIONS: [&str; 5] = ["export_node", "batch", "relink", "connect_library", "create_file"];
/// A file that was opened by a tool connects by itself within this time, or not at all.
const FILE_WAIT: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 30 });

/// The page stops at 15 MB, the limit of the Penpot plugin. This limit holds for any page.
const MAX_RESULT_BYTES: usize = 16 * 1024 * 1024;
const MAX_ERROR_CHARS: usize = 2_000;
const MAX_LABEL_CHARS: usize = 300;

/// Sends `payload` as `mcp://command` to exactly one window.
pub trait WindowGateway: Send + Sync + 'static {
    fn emit(&self, label: &str, payload: &Value) -> Result<()>;
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct CanvasStatus {
    pub file_id: String,
    pub file_name: String,
    #[serde(default)]
    pub page_name: Option<String>,
    /// The canvas answers commands. `false`: a file is open but MCP is not connected in Penpot yet.
    pub connected: bool,
    /// Why it is not connected, in words the user can act on.
    #[serde(default)]
    pub hint: Option<String>,
}

impl CanvasStatus {
    /// Names come from the page and end up in tool results.
    fn clipped(mut self) -> Self {
        clip(&mut self.file_id, MAX_LABEL_CHARS);
        clip(&mut self.file_name, MAX_LABEL_CHARS);
        self.page_name.iter_mut().chain(&mut self.hint).for_each(|text| clip(text, MAX_LABEL_CHARS));
        self
    }
}

struct Window {
    workspace: Uuid,
    status: Option<CanvasStatus>,
    /// Grows with every focus change; the largest value is the window that was focused last.
    focus: u64,
    /// Held while an operation runs. The Penpot plugin switches global flags during an operation,
    /// so two at once would disturb each other. Waiting here does not use up the timeout.
    turn: Arc<tokio::sync::Mutex<()>>,
}

impl Window {
    fn connected(&self) -> bool {
        self.status.as_ref().is_some_and(|s| s.connected)
    }
}

struct Pending {
    label: String,
    /// The answer comes from the canvas, so it is lost when the canvas disconnects.
    from_canvas: bool,
    answer: oneshot::Sender<Value>,
}

/// Removes the entry when a call ends in any way, including a dropped future.
struct Cleanup<'a>(&'a DashMap<String, Pending>, &'a str);

impl Drop for Cleanup<'_> {
    fn drop(&mut self) {
        self.0.remove(self.1);
    }
}

pub struct CanvasBridge {
    gateway: Arc<dyn WindowGateway>,
    windows: DashMap<String, Window>,
    /// Dropping an entry wakes its caller, which then reports CANVAS_OFFLINE.
    pending: DashMap<String, Pending>,
    focus_counter: AtomicU64,
}

impl CanvasBridge {
    pub fn new(gateway: Arc<dyn WindowGateway>) -> Self {
        Self { gateway, windows: DashMap::new(), pending: DashMap::new(), focus_counter: AtomicU64::new(0) }
    }

    /// Runs one canvas operation in the window of `workspace` that was focused last.
    pub async fn call(&self, workspace: Uuid, op: &str, args: Value) -> Result<Value> {
        self.call_within(workspace, op, args, timeout_of(op)).await
    }

    /// Runs one operation of the Penpot page itself, which needs no open file and no connected canvas.
    /// Uses the window that `call` would use, or else the one that was focused last, and returns its label.
    pub async fn call_page(&self, workspace: Uuid, op: &str, args: Value) -> Result<(String, Value)> {
        let window = self
            .windows
            .iter()
            .filter(|w| w.workspace == workspace)
            .max_by_key(|w| (w.connected(), w.focus))
            .map(|w| (w.key().clone(), w.turn.clone()));
        let (label, turn) = window
            .ok_or_else(|| StudioError::CanvasOffline("this workspace has no open window; open it with switch_workspace".into()))?;
        let _turn = turn.lock().await;
        let answer = self.ask(&label, false, op, args, timeout_of(op)).await?;
        Ok((label, answer))
    }

    /// Waits until the canvas of `file` is connected in this window. Returns what the window shows in the end.
    pub async fn wait_for_file(&self, label: &str, file: &str) -> Option<CanvasStatus> {
        let end = tokio::time::Instant::now() + FILE_WAIT;
        loop {
            let status = self.windows.get(label)?.status.clone().filter(|s| s.file_id == file);
            if status.as_ref().is_some_and(|s| s.connected) || tokio::time::Instant::now() >= end {
                return status;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }

    async fn call_within(&self, workspace: Uuid, op: &str, args: Value, timeout: Duration) -> Result<Value> {
        let (label, turn) = self.route(workspace)?;
        let _turn = turn.lock().await;
        // The window may have closed or lost its canvas while this call waited for its turn.
        if !self.windows.get(&label).is_some_and(|w| w.connected()) {
            return Err(self.offline(workspace));
        }
        self.ask(&label, true, op, args, timeout).await
    }

    /// The caller holds the turn of the window.
    async fn ask(&self, label: &str, from_canvas: bool, op: &str, args: Value, timeout: Duration) -> Result<Value> {
        let request_id = Uuid::new_v4().to_string();
        let (sender, answer) = oneshot::channel();
        self.pending.insert(request_id.clone(), Pending { label: label.to_owned(), from_canvas, answer: sender });
        let _cleanup = Cleanup(&self.pending, &request_id);
        self.gateway.emit(label, &json!({ "request_id": request_id, "op": op, "args": args }))?;

        match tokio::time::timeout(timeout, answer).await {
            Ok(Ok(result)) => unwrap_result(result),
            Ok(Err(_)) => Err(StudioError::CanvasOffline(
                "the design file was closed or disconnected before it answered; the operation may still have been applied".into(),
            )),
            Err(_) => Err(StudioError::CanvasTimeout(timeout.as_secs())),
        }
    }

    /// Delivers the answer of a page. Only the window that received the request can answer it.
    pub fn receive(&self, label: &str, request_id: &str, result: Value) -> Result<()> {
        let Some((_, pending)) = self.pending.remove_if(request_id, |_, p| p.label == label) else {
            // Usually an answer that came after the timeout.
            tracing::debug!(label, request_id, "ignored an answer without a matching request");
            return Err(StudioError::InvalidInput("no request with this id is waiting for this window".into()));
        };
        let result = if fits(&result, MAX_RESULT_BYTES) {
            result
        } else {
            json!({ "ok": false, "error": "RESPONSE_TOO_LARGE: the answer is larger than 16 MB; ask for less, or export with a lower scale" })
        };
        // A closed channel means the caller gave up at this very moment.
        let _ = pending.answer.send(result);
        Ok(())
    }

    /// `None`: the window shows no design file.
    pub fn set_status(&self, label: &str, status: Option<CanvasStatus>) {
        let status = status.map(CanvasStatus::clipped);
        let connected = status.as_ref().is_some_and(|s| s.connected);
        self.with_window(label, |window| window.status = status);
        if !connected {
            self.pending.retain(|_, p| p.label != label || !p.from_canvas);
        }
    }

    /// The canvas that `call` would use, or else a design file that is open but not connected.
    pub fn status(&self, workspace: Uuid) -> Option<CanvasStatus> {
        self.windows
            .iter()
            .filter(|w| w.workspace == workspace && w.status.is_some())
            .max_by_key(|w| (w.connected(), w.focus))
            .and_then(|w| w.status.clone())
    }

    /// The window that `call` would use right now.
    pub fn target(&self, workspace: Uuid) -> Option<String> {
        self.route(workspace).ok().map(|(label, _)| label)
    }

    /// Number of windows whose canvas answers commands.
    pub fn connected(&self) -> usize {
        self.windows.iter().filter(|w| w.connected()).count()
    }

    pub fn focused(&self, label: &str) {
        let focus = self.next_focus();
        self.with_window(label, |window| window.focus = focus);
    }

    pub fn window_closed(&self, label: &str) {
        self.windows.remove(label);
        self.pending.retain(|_, p| p.label != label);
    }

    fn next_focus(&self) -> u64 {
        self.focus_counter.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// Windows become known with their first event. Labels that belong to no workspace are ignored.
    fn with_window(&self, label: &str, change: impl FnOnce(&mut Window)) {
        let Some(workspace) = workspace_of_label(label) else { return };
        let mut window = self.windows.entry(label.to_owned()).or_insert_with(|| Window {
            workspace,
            status: None,
            // A new window opens in front of the others.
            focus: self.next_focus(),
            turn: Arc::default(),
        });
        change(&mut window);
    }

    fn route(&self, workspace: Uuid) -> Result<(String, Arc<tokio::sync::Mutex<()>>)> {
        self.windows
            .iter()
            .filter(|w| w.workspace == workspace && w.connected())
            .max_by_key(|w| w.focus)
            .map(|w| (w.key().clone(), w.turn.clone()))
            .ok_or_else(|| self.offline(workspace))
    }

    fn offline(&self, workspace: Uuid) -> StudioError {
        let reason = if let Some(status) = self.status(workspace) {
            let name = if status.file_name.is_empty() { "A design file".to_owned() } else { format!("\"{}\"", status.file_name) };
            let hint = status.hint.unwrap_or_else(|| "Click Claude in the toolbar at the bottom of the window, then Connect.".into());
            format!("{name} is open, but its canvas is not connected. {hint}")
        } else if self.windows.iter().any(|w| w.workspace == workspace) {
            "no design file is open in this workspace. Open a file in the workspace window or start one with create_file, then click Claude in the toolbar at the bottom of the window, then Connect.".into()
        } else {
            "this workspace has no open window. Open it in the launcher or with switch_workspace, open a design file, then click Claude in the toolbar at the bottom of the window, then Connect.".into()
        };
        StudioError::CanvasOffline(reason)
    }
}

fn timeout_of(op: &str) -> Duration {
    if LONG_OPERATIONS.contains(&op) { LONG_TIMEOUT } else { SHORT_TIMEOUT }
}

/// `ws-<uuid>` or `ws-<uuid>-<suffix>`, with the UUID in its short or its hyphenated form.
fn workspace_of_label(label: &str) -> Option<Uuid> {
    let id = label.strip_prefix("ws-")?;
    [36, 32].into_iter().find_map(|length| {
        let ends_here = id.get(length..).is_some_and(|rest| rest.is_empty() || rest.starts_with('-'));
        id.get(..length).filter(|_| ends_here)?.parse().ok()
    })
}

/// `{ ok: true, data }` or `{ ok: false, error: "CODE: text" }`.
fn unwrap_result(mut result: Value) -> Result<Value> {
    match result.get("ok").and_then(Value::as_bool) {
        Some(true) => Ok(result.get_mut("data").map(Value::take).unwrap_or_default()),
        Some(false) => {
            let mut error = result.get("error").and_then(Value::as_str).unwrap_or("the page gave no reason").to_owned();
            clip(&mut error, MAX_ERROR_CHARS);
            Err(match error.split_once(": ") {
                Some(("CANVAS_OFFLINE", reason)) => StudioError::CanvasOffline(reason.to_owned()),
                Some(("CANVAS_ERROR", reason)) => StudioError::Canvas(reason.to_owned()),
                _ => StudioError::Canvas(error),
            })
        }
        None => Err(StudioError::Canvas("the page sent an answer in an unknown format".into())),
    }
}

fn clip(text: &mut String, max_chars: usize) {
    if let Some((end, _)) = text.char_indices().nth(max_chars) {
        text.truncate(end);
        text.push('…');
    }
}

/// Measures the JSON form without building it.
fn fits(value: &Value, limit: usize) -> bool {
    struct Budget(usize);
    impl io::Write for Budget {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0 = self.0.checked_sub(bytes.len()).ok_or(io::ErrorKind::FileTooLarge)?;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    serde_json::to_writer(Budget(limit), value).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Records every command and hands it to the test.
    #[derive(Default)]
    struct Recorder(Mutex<Vec<(String, Value)>>);

    impl WindowGateway for Recorder {
        fn emit(&self, label: &str, payload: &Value) -> Result<()> {
            self.0.lock().unwrap().push((label.into(), payload.clone()));
            Ok(())
        }
    }

    impl Recorder {
        async fn command(&self, index: usize) -> (String, Value) {
            for _ in 0..500 {
                if let Some(command) = self.0.lock().unwrap().get(index).cloned() {
                    return command;
                }
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
            panic!("command {index} was never sent");
        }
        fn count(&self) -> usize {
            self.0.lock().unwrap().len()
        }
    }

    fn setup() -> (Arc<Recorder>, Arc<CanvasBridge>, Uuid, String) {
        let recorder = Arc::new(Recorder::default());
        let bridge = Arc::new(CanvasBridge::new(recorder.clone()));
        let id = Uuid::new_v4();
        (recorder, bridge, id, format!("ws-{}", id.simple()))
    }

    fn file(name: &str, connected: bool) -> Option<CanvasStatus> {
        Some(CanvasStatus { file_id: format!("id of {name}"), file_name: name.into(), page_name: None, connected, hint: None })
    }

    fn start(bridge: &Arc<CanvasBridge>, workspace: Uuid, op: &'static str) -> tokio::task::JoinHandle<Result<Value>> {
        let bridge = bridge.clone();
        tokio::spawn(async move { bridge.call(workspace, op, json!({ "name": "a \"b\" \u{2028} </script>" })).await })
    }

    fn id_of(command: &Value) -> &str {
        command["request_id"].as_str().unwrap()
    }

    #[test]
    fn labels_lead_to_their_workspace() {
        let id = Uuid::new_v4();
        let other = Uuid::new_v4().simple();
        for label in [format!("ws-{}", id.simple()), format!("ws-{}-{other}", id.simple()), format!("ws-{id}"), format!("ws-{id}-2")] {
            assert_eq!(workspace_of_label(&label), Some(id), "{label}");
        }
        for label in ["launcher", "ws-", "ws-short", "ws-ééééééééééééééééééééééééé", &format!("ws-{}x", id.simple()), &id.to_string()] {
            assert_eq!(workspace_of_label(label), None, "{label}");
        }
    }

    #[tokio::test]
    async fn an_answer_counts_only_with_the_right_id_and_window() {
        let (recorder, bridge, id, label) = setup();
        let other_id = Uuid::new_v4();
        let other = format!("ws-{}", other_id.simple());
        bridge.set_status(&label, file("A", true));
        bridge.set_status(&other, file("B", true));
        assert_eq!(bridge.connected(), 2);

        let call = start(&bridge, id, "create_frame");
        let (target, command) = recorder.command(0).await;
        assert_eq!(target, label);
        assert_eq!(command["op"], "create_frame");
        assert_eq!(command["args"]["name"], "a \"b\" \u{2028} </script>");

        let real = json!({ "ok": true, "data": { "id": "real" } });
        let fake = json!({ "ok": true, "data": { "id": "fake" } });
        assert!(bridge.receive(&other, id_of(&command), fake.clone()).is_err());
        assert!(bridge.receive(&label, &Uuid::new_v4().to_string(), fake.clone()).is_err());
        bridge.receive(&label, id_of(&command), real).unwrap();
        assert!(bridge.receive(&label, id_of(&command), fake).is_err(), "a request is answered once");
        assert_eq!(call.await.unwrap().unwrap()["id"], "real");
        assert!(bridge.pending.is_empty());
    }

    #[tokio::test]
    async fn the_window_focused_last_gets_the_command() {
        let (recorder, bridge, id, first) = setup();
        let second = format!("{first}-{}", Uuid::new_v4().simple());
        let expect = async |index: usize, label: &str| {
            assert_eq!(bridge.target(id).as_deref(), Some(label));
            let call = start(&bridge, id, "get_tree");
            let (target, command) = recorder.command(index).await;
            assert_eq!(target, label);
            bridge.receive(label, id_of(&command), json!({ "ok": true, "data": null })).unwrap();
            call.await.unwrap().unwrap();
        };
        bridge.set_status(&first, file("First", true));
        bridge.set_status(&second, file("Second", true));
        expect(0, &second).await; // it opened last
        bridge.focused(&first);
        expect(1, &first).await;
        assert_eq!(bridge.status(id).unwrap().file_name, "First");

        // Focus alone is not enough: a window without a connected canvas is skipped.
        bridge.set_status(&first, file("First", false));
        expect(2, &second).await;
        assert_eq!(bridge.status(id).unwrap().file_name, "Second");
        bridge.window_closed(&second);
        assert_eq!(bridge.status(id).unwrap().file_name, "First");
        assert_eq!((bridge.connected(), bridge.target(id)), (0, None));
    }

    #[tokio::test]
    async fn offline_errors_say_what_to_do() {
        let (recorder, bridge, id, label) = setup();
        let error = async || match bridge.call(id, "get_tree", json!({})).await {
            Err(StudioError::CanvasOffline(text)) => text,
            other => panic!("{other:?}"),
        };
        assert!(error().await.contains("no open window"));
        bridge.focused(&label);
        assert!(error().await.contains("no design file is open"));
        bridge.set_status(&label, file("Shop", false));
        assert!(error().await.contains("\"Shop\" is open") && error().await.contains("then Connect"));
        let hint = Some("Ask the administrator to add enable-mcp.".to_owned());
        bridge.set_status(&label, file("Shop", false).map(|s| CanvasStatus { hint, ..s }));
        assert!(error().await.ends_with("Ask the administrator to add enable-mcp."));
        bridge.set_status(&label, None);
        assert!(error().await.contains("no design file is open"));
        bridge.window_closed(&label);
        assert!(error().await.contains("no open window"));
        // Other windows of the application never become canvases.
        bridge.set_status("launcher", file("x", true));
        assert_eq!((bridge.connected(), recorder.count()), (0, 0));
    }

    #[tokio::test]
    async fn timeout_and_cancellation_leave_nothing_behind() {
        let (recorder, bridge, id, label) = setup();
        bridge.set_status(&label, file("A", true));
        let result = bridge.call_within(id, "get_tree", json!({}), Duration::from_millis(20)).await;
        assert!(matches!(result, Err(StudioError::CanvasTimeout(_))));
        assert!(bridge.pending.is_empty());
        let (_, late) = recorder.command(0).await;
        assert!(bridge.receive(&label, id_of(&late), json!({ "ok": true })).is_err());

        let call = start(&bridge, id, "get_tree");
        recorder.command(1).await;
        call.abort();
        assert!(call.await.unwrap_err().is_cancelled());
        assert!(bridge.pending.is_empty());
    }

    #[tokio::test]
    async fn closing_or_disconnecting_ends_waiting_calls() {
        let (recorder, bridge, id, label) = setup();
        for (index, end) in [CanvasBridge::window_closed, |b: &CanvasBridge, l: &str| b.set_status(l, None)].into_iter().enumerate() {
            bridge.set_status(&label, file("A", true));
            let call = start(&bridge, id, "relink");
            recorder.command(index).await;
            end(&bridge, &label);
            assert!(matches!(call.await.unwrap(), Err(StudioError::CanvasOffline(_))));
            assert!(bridge.pending.is_empty());
        }
    }

    #[tokio::test]
    async fn the_page_itself_works_without_a_canvas_and_while_it_changes_the_file() {
        let (recorder, bridge, id, label) = setup();
        let create = |bridge: &Arc<CanvasBridge>| {
            let bridge = bridge.clone();
            tokio::spawn(async move { bridge.call_page(id, "create_file", json!({ "name": "A" })).await })
        };
        assert!(create(&bridge).await.unwrap().unwrap_err().to_string().contains("no open window; open it with switch_workspace"));

        // A window on the dashboard is enough. The status changes before the answer is there.
        bridge.set_status(&label, None);
        let call = create(&bridge);
        let (_, command) = recorder.command(0).await;
        bridge.set_status(&label, file("B", false));
        bridge.receive(&label, id_of(&command), json!({ "ok": true, "data": { "file_id": "id of B" } })).unwrap();
        assert_eq!(call.await.unwrap().unwrap(), (label.clone(), json!({ "file_id": "id of B" })));

        let wait = |file: &'static str| {
            let (bridge, label) = (bridge.clone(), label.clone());
            tokio::spawn(async move { bridge.wait_for_file(&label, file).await })
        };
        let opened = wait("id of B");
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(!opened.is_finished());
        bridge.set_status(&label, file("B", true));
        assert!(opened.await.unwrap().unwrap().connected);
        // A closed window ends both.
        let (opened, call) = (wait("another file"), create(&bridge));
        recorder.command(1).await;
        bridge.window_closed(&label);
        assert_eq!(opened.await.unwrap(), None);
        assert!(matches!(call.await.unwrap(), Err(StudioError::CanvasOffline(_))));
    }

    #[tokio::test]
    async fn one_operation_at_a_time_per_window() {
        let (recorder, bridge, id, label) = setup();
        bridge.set_status(&label, file("A", true));
        let first = start(&bridge, id, "batch");
        let (_, command) = recorder.command(0).await;
        let second = start(&bridge, id, "get_tree");
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert_eq!(recorder.count(), 1, "the second call waits");
        bridge.receive(&label, id_of(&command), json!({ "ok": true, "data": 1 })).unwrap();
        assert_eq!(first.await.unwrap().unwrap(), 1);
        let (_, command) = recorder.command(1).await;
        assert_eq!(command["op"], "get_tree");

        // A call that waited for its turn notices that the canvas is gone.
        let third = start(&bridge, id, "get_tree");
        tokio::time::sleep(Duration::from_millis(10)).await;
        bridge.set_status(&label, file("A", false));
        assert!(matches!(second.await.unwrap(), Err(StudioError::CanvasOffline(_))));
        assert!(matches!(third.await.unwrap(), Err(StudioError::CanvasOffline(_))));
        assert_eq!(recorder.count(), 2);
    }

    #[tokio::test]
    async fn errors_and_oversized_answers() {
        let (recorder, bridge, id, label) = setup();
        bridge.set_status(&label, file("A", true));
        let mut index = 0;
        let mut answer = async |result: Value| {
            let call = start(&bridge, id, "get_tree");
            let (_, command) = recorder.command(index).await;
            index += 1;
            bridge.receive(&label, id_of(&command), result).unwrap();
            call.await.unwrap().map_err(|e| e.to_string())
        };
        let fail = |text: &str| json!({ "ok": false, "error": text });
        assert_eq!(answer(fail("NODE_NOT_FOUND: x")).await.unwrap_err(), "CANVAS_ERROR: NODE_NOT_FOUND: x");
        assert_eq!(answer(fail("CANVAS_ERROR: bad value")).await.unwrap_err(), "CANVAS_ERROR: bad value");
        assert_eq!(answer(fail("CANVAS_OFFLINE: closed")).await.unwrap_err(), "CANVAS_OFFLINE: closed");
        assert!(answer(fail(&"é".repeat(9_000))).await.unwrap_err().chars().count() < 2_100);
        assert!(answer(json!("nonsense")).await.unwrap_err().contains("unknown format"));
        assert!(answer(json!({ "ok": "yes", "data": 1 })).await.is_err());
        assert_eq!(answer(json!({ "ok": true })).await.unwrap(), Value::Null);
        assert!(answer(json!({ "ok": true, "data": "x".repeat(MAX_RESULT_BYTES) })).await.unwrap_err().contains("RESPONSE_TOO_LARGE"));
        assert!(answer(json!({ "ok": true, "data": "x".repeat(15_000_000) })).await.is_ok());
    }

    #[test]
    fn names_from_the_page_are_clipped() {
        let (_, bridge, id, label) = setup();
        bridge.set_status(&label, file(&"n".repeat(5_000), true));
        assert_eq!(bridge.status(id).unwrap().file_name.chars().count(), MAX_LABEL_CHARS + 1);
    }
}
