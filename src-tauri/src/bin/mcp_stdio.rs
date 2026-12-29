//! `nxt-g-mcp`: connects MCP clients that speak stdio to the server in NXT-G Creative Studio.
//!
//! Messages pass through unchanged, so the bridge needs no update when tools change. It adds what stdio
//! clients do not have: the address and token of the application, starting the application, and a new
//! session when the application was restarted. stdout carries only protocol messages.
#[path = "../mcp/server/endpoint.rs"]
mod endpoint;

use std::{
    collections::{HashMap, VecDeque},
    path::PathBuf,
    process::Stdio,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use reqwest::{
    Client, Method, Response, StatusCode,
    header::{ACCEPT, CONTENT_TYPE},
};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::Command,
    sync::mpsc,
    task::{AbortHandle, JoinHandle},
    time::{Instant, sleep, timeout},
};

use endpoint::{Endpoint, IDENTITY_PATH, MCP_PATH};

const START_TIMEOUT: Duration = Duration::from_secs(30);
/// After a failed start the application may be running without its MCP server. Starting it again for every
/// request would only bring its window to the front, again and again.
const START_PAUSE: Duration = Duration::from_secs(60);
const PROBE_TIMEOUT: Duration = Duration::from_secs(2);
/// For messages without an answer. They must not hold up the input for long.
const NOTIFY_TIMEOUT: Duration = Duration::from_secs(5);
/// Time for running requests after stdin closed, for example with `echo ... | nxt-g-mcp`.
const DRAIN_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_ATTEMPTS: usize = 3;
const APP_NAME: &str = if cfg!(windows) { "nxt-g-studio.exe" } else { "nxt-g-studio" };

const SESSION_HEADER: &str = "mcp-session-id";
const VERSION_HEADER: &str = "mcp-protocol-version";
/// Since this version requests carry their own metadata and there are no sessions.
const FIRST_SESSIONLESS_VERSION: &str = "2026-07-28";
const HANDSHAKE_ID: &str = "nxt-g-mcp-handshake";

macro_rules! log {
    ($($part:tt)*) => { eprintln!("nxt-g-mcp: {}", format_args!($($part)*)) };
}

/// Shown to the user or the model by the client.
#[derive(Debug, Clone, thiserror::Error)]
enum Problem {
    #[error("APP_NOT_RUNNING: NXT-G Creative Studio could not be reached ({0}). Ask the user to open it and to look at the MCP status in its launcher, then try again.")]
    NotRunning(String),
    #[error(
        "CONNECTION_LOST: NXT-G Creative Studio was closed while it worked on this request ({0}). The change may have been applied: look at the canvas before you repeat it."
    )]
    Lost(String),
    #[error("SERVER_ERROR: NXT-G Creative Studio refused the request ({0}).")]
    Refused(String),
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One confirmed connection to a running application.
struct Link {
    number: u64,
    endpoint: Endpoint,
    session: Option<Session>,
}

struct Session {
    /// Absent when the server works without sessions.
    id: Option<String>,
    version: String,
}

#[derive(Default)]
struct Connection {
    link: Option<Arc<Link>>,
    counter: u64,
    failure: Option<(Instant, Problem)>,
}

struct Bridge {
    http: Client,
    output: mpsc::Sender<String>,
    connection: tokio::sync::Mutex<Connection>,
    /// The `initialize` request of the client, to open a new session after a restart.
    handshake: Mutex<Option<Value>>,
    running: Mutex<HashMap<String, AbortHandle>>,
    listener: Mutex<Option<AbortHandle>>,
}

// ---------- finding and starting the application ----------

impl Bridge {
    /// A link that is not `broken`, to an application that has just proved its identity. Starts the
    /// application when it is not running.
    async fn link(self: &Arc<Self>, mut broken: Option<u64>) -> Result<Arc<Link>, Problem> {
        let known = self.connection.lock().await.link.clone();
        if let Some(link) = known.filter(|l| Some(l.number) != broken) {
            if self.is_our_application(&link.endpoint).await {
                return Ok(link);
            }
            broken = Some(link.number);
        }
        let mut connection = self.connection.lock().await;
        // Another request may have connected while this one waited.
        if let Some(link) = connection.link.as_ref().filter(|l| Some(l.number) != broken) {
            return Ok(link.clone());
        }
        connection.link = None;
        let endpoint = match self.find().await {
            Ok(endpoint) => endpoint,
            Err(reason) => {
                if let Some((_, problem)) = connection.failure.as_ref().filter(|(at, _)| at.elapsed() < START_PAUSE) {
                    return Err(problem.clone());
                }
                log!("{reason}; starting the application");
                self.start_application().await.inspect_err(|problem| {
                    log!("{problem}");
                    connection.failure = Some((Instant::now(), problem.clone()));
                })?
            }
        };
        connection.failure = None;
        let link = Arc::new(self.open(connection.counter + 1, endpoint).await?);
        connection.counter = link.number;
        connection.link = Some(link.clone());
        if link.session.is_some() {
            self.listen(link.clone());
        }
        Ok(link)
    }

    async fn open(&self, number: u64, endpoint: Endpoint) -> Result<Link, Problem> {
        let mut link = Link { number, endpoint, session: None };
        let handshake = lock(&self.handshake).clone();
        if let Some(handshake) = handshake {
            link.session = Some(self.replay(&link, handshake).await?);
            log!("opened a new session with the restarted application");
        }
        Ok(link)
    }

    /// The endpoint in the file, if the application answers there.
    async fn find(&self) -> Result<Endpoint, String> {
        let path = endpoint::default_path().ok_or("the configuration folder of this user is unknown")?;
        let endpoint = endpoint::read(&path).map_err(|e| format!("no address in {}: {e}", path.display()))?;
        if self.is_our_application(&endpoint).await { Ok(endpoint) } else { Err(format!("no answer from {}", endpoint.origin)) }
    }

    /// Another program may use the port after the application has ended, and it must not get the token.
    /// Connections are not reused, so this comes before everything that carries the token.
    async fn is_our_application(&self, endpoint: &Endpoint) -> bool {
        #[derive(Deserialize)]
        struct Identity {
            proof: String,
        }
        let nonce = uuid::Uuid::new_v4().simple().to_string();
        let request = self.http.get(format!("{}{IDENTITY_PATH}?nonce={nonce}", endpoint.origin)).timeout(PROBE_TIMEOUT);
        let Ok(response) = request.send().await else { return false };
        response.json::<Identity>().await.is_ok_and(|identity| identity.proof == endpoint.proof(&nonce))
    }

    async fn start_application(&self) -> Result<Endpoint, Problem> {
        launch().map_err(Problem::NotRunning)?;
        let deadline = Instant::now() + START_TIMEOUT;
        loop {
            sleep(Duration::from_millis(250)).await;
            match self.find().await {
                Ok(endpoint) => return Ok(endpoint),
                Err(reason) if Instant::now() >= deadline => {
                    return Err(Problem::NotRunning(format!("{reason} after {} seconds", START_TIMEOUT.as_secs())));
                }
                Err(_) => {}
            }
        }
    }

    /// Repeats the handshake of the client on a new connection.
    async fn replay(&self, link: &Link, mut handshake: Value) -> Result<Session, Problem> {
        let failed = |reason: String| Problem::NotRunning(format!("no new session: {reason}"));
        handshake["id"] = json!(HANDSHAKE_ID);
        let mut response = self.post(link, &handshake).send().await.map_err(|e| failed(describe(&e)))?;
        if !response.status().is_success() {
            return Err(failed(response.status().to_string()));
        }
        let id = session_id(&response);
        let mut events = Events::of(&response);
        while let Some(text) = events.next(&mut response).await.map_err(|e| failed(describe(&e)))? {
            let answer: Value = serde_json::from_str(&text).unwrap_or_default();
            if let Some(version) = answer["result"]["protocolVersion"].as_str() {
                let session = Session { id, version: version.to_owned() };
                let link = Link { number: link.number, endpoint: link.endpoint.clone(), session: Some(session) };
                let initialized = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
                self.post(&link, &initialized).timeout(NOTIFY_TIMEOUT).send().await.map_err(|e| failed(describe(&e)))?;
                return link.session.ok_or_else(|| failed("no answer".into()));
            }
        }
        Err(failed("no answer to initialize".into()))
    }
}

/// Starts `nxt-g-studio` from the folder of this executable, independent of this process.
fn launch() -> Result<(), String> {
    let app: PathBuf = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name(APP_NAME);
    if !app.is_file() {
        return Err(format!("{} does not exist", app.display()));
    }
    // The standard streams belong to the MCP client. An inherited one would stay open after this process ends.
    let command = || {
        let mut command = Command::new(&app);
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        // On Windows the application would otherwise lock the working folder of the client.
        command.current_dir(app.parent().unwrap_or(&app));
        command
    };
    #[cfg(windows)]
    let started = {
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        keep_standard_streams_private();
        let flags = CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW;
        // Clients put their servers into a job that ends them all. Some jobs do not allow to leave.
        command().creation_flags(flags | CREATE_BREAKAWAY_FROM_JOB).spawn().or_else(|_| command().creation_flags(flags).spawn())
    };
    #[cfg(unix)]
    let started = command().process_group(0).spawn();
    started.map(drop).map_err(|e| format!("{}: {e}", app.display()))
}

/// Windows passes every inheritable handle to a child, even with redirected standard streams.
#[cfg(windows)]
fn keep_standard_streams_private() {
    use std::{ffi::c_void, io, os::windows::io::AsRawHandle};
    const HANDLE_FLAG_INHERIT: u32 = 1;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetHandleInformation(handle: *mut c_void, mask: u32, flags: u32) -> i32;
    }
    for handle in [io::stdin().as_raw_handle(), io::stdout().as_raw_handle(), io::stderr().as_raw_handle()] {
        // SAFETY: the handles are owned by this process and stay open; a missing one only makes the call fail.
        unsafe { SetHandleInformation(handle.cast(), HANDLE_FLAG_INHERIT, 0) };
    }
}

// ---------- requests to the application ----------

impl Bridge {
    fn request(&self, method: Method, link: &Link, accept: &str) -> reqwest::RequestBuilder {
        let url = format!("{}{MCP_PATH}", link.endpoint.origin);
        let mut request = self.http.request(method, url).bearer_auth(&link.endpoint.token).header(ACCEPT, accept);
        if let Some(id) = link.session.as_ref().and_then(|s| s.id.as_ref()) {
            request = request.header(SESSION_HEADER, id);
        }
        request
    }

    fn post(&self, link: &Link, message: &Value) -> reqwest::RequestBuilder {
        let mut request = self
            .request(Method::POST, link, "application/json, text/event-stream")
            .header(CONTENT_TYPE, "application/json")
            .body(message.to_string());
        let own = message.pointer("/params/_meta").and_then(|m| m.get("io.modelcontextprotocol/protocolVersion")).and_then(Value::as_str);
        let is_handshake = message["method"] == "initialize";
        let session = link.session.as_ref().map(|s| s.version.as_str()).filter(|_| !is_handshake);
        if let Some(version) = own.or(session) {
            request = request.header(VERSION_HEADER, version);
            if version >= FIRST_SESSIONLESS_VERSION {
                for (name, value) in routing_headers(message) {
                    request = request.header(name, value);
                }
            }
        }
        request
    }

    /// Sends one request of the client and passes on everything the application answers.
    async fn serve(self: Arc<Self>, message: Value) -> Result<(), Problem> {
        let result = self.forward(&message).await;
        if let Err(problem) = &result {
            self.fail(&message["id"], problem).await;
        }
        lock(&self.running).remove(&message["id"].to_string());
        result
    }

    async fn fail(&self, id: &Value, problem: &Problem) {
        let error = json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32000, "message": problem.to_string() } });
        // A closed channel means that the client is gone; the main loop ends the process.
        let _ = self.output.send(error.to_string()).await;
    }

    async fn forward(self: &Arc<Self>, message: &Value) -> Result<(), Problem> {
        let mut broken = None;
        let mut reason = String::new();
        for _ in 0..MAX_ATTEMPTS {
            let link = self.link(broken).await?;
            broken = Some(link.number);
            let response = match self.post(&link, message).send().await {
                Ok(response) => response,
                Err(error) if error.is_connect() || is_repeatable(message) => {
                    reason = describe(&error);
                    log!("connection failed: {reason}");
                    continue;
                }
                Err(error) => return Err(Problem::Lost(describe(&error))),
            };
            let status = response.status();
            if status.is_success() {
                match self.relay(&link, message, response).await {
                    Err(Problem::Lost(cause)) if is_repeatable(message) => reason = cause,
                    result => return result,
                }
                continue;
            }
            let body = response.text().await.unwrap_or_default();
            if self.pass_on_error(&message["id"], &body).await {
                return Ok(());
            }
            reason = format!("{status} {}", body.chars().take(300).collect::<String>());
            // After a restart of the application the session, or everything, is new.
            if !matches!(status, StatusCode::NOT_FOUND | StatusCode::UNAUTHORIZED) {
                break;
            }
        }
        Err(Problem::Refused(reason))
    }

    /// An HTTP error can carry the JSON-RPC answer to this very request.
    async fn pass_on_error(&self, id: &Value, body: &str) -> bool {
        let is_answer = serde_json::from_str::<Value>(body).is_ok_and(|v| v["error"].is_object() && v["id"] == *id);
        is_answer && self.output.send(one_line(body.to_owned())).await.is_ok()
    }

    async fn relay(self: &Arc<Self>, link: &Arc<Link>, message: &Value, mut response: Response) -> Result<(), Problem> {
        let session = session_id(&response);
        let mut events = Events::of(&response);
        while let Some(text) = events.next(&mut response).await.map_err(|e| Problem::Lost(describe(&e)))? {
            let answers = is_answer_to(&text, &message["id"]);
            if answers && message["method"] == "initialize" {
                self.remember_session(link, message, session.clone(), &text).await;
            }
            let _ = self.output.send(one_line(text)).await;
            if answers {
                return Ok(());
            }
        }
        Err(Problem::Lost("the answer is missing".into()))
    }

    async fn remember_session(&self, link: &Link, handshake: &Value, id: Option<String>, answer: &str) {
        let answer: Value = serde_json::from_str(answer).unwrap_or_default();
        let Some(version) = answer["result"]["protocolVersion"].as_str() else { return };
        *lock(&self.handshake) = Some(handshake.clone());
        let session = Some(Session { id, version: version.to_owned() });
        let mut connection = self.connection.lock().await;
        if connection.link.as_ref().is_some_and(|l| l.number == link.number) {
            connection.link = Some(Arc::new(Link { number: link.number, endpoint: link.endpoint.clone(), session }));
        }
    }

    /// Notifications and answers of the client. They never start the application.
    async fn notify(self: &Arc<Self>, message: &Value) {
        if message["method"] == "notifications/cancelled" {
            // Before the application hears of it: it then ends the stream without an answer, which would
            // look like a lost connection. Without a session, closing the connection is the cancellation.
            if let Some(request) = lock(&self.running).remove(&message["params"]["requestId"].to_string()) {
                request.abort();
            }
        }
        // The lock is taken while a connection is being made, and a new session knows nothing of this message.
        let link = self.connection.try_lock().ok().and_then(|connection| connection.link.clone());
        let Some(link) = link.filter(|l| l.session.is_some()) else { return };
        if !self.is_our_application(&link.endpoint).await {
            return log!("a notification was not delivered: the application is gone");
        }
        match self.post(&link, message).timeout(NOTIFY_TIMEOUT).send().await {
            Ok(response) if response.status().is_success() => {}
            Ok(response) => log!("the application refused a notification: {}", response.status()),
            Err(error) => log!("a notification was not delivered: {}", describe(&error)),
        }
        if message["method"] == "notifications/initialized" {
            self.listen(link);
        }
    }

    /// Receives notifications that the application sends on its own.
    fn listen(self: &Arc<Self>, link: Arc<Link>) {
        if link.session.as_ref().is_none_or(|s| s.id.is_none()) {
            return;
        }
        let bridge = self.clone();
        let task = tokio::spawn(async move {
            // The next request finds out why the application does not answer, and reconnects.
            while bridge.is_our_application(&link.endpoint).await {
                let mut request = bridge.request(Method::GET, &link, "text/event-stream");
                if let Some(session) = &link.session {
                    request = request.header(VERSION_HEADER, &session.version);
                }
                let Ok(mut response) = request.send().await else { return };
                if !response.status().is_success() {
                    return;
                }
                let mut events = Events::of(&response);
                while let Ok(Some(text)) = events.next(&mut response).await {
                    if bridge.output.send(one_line(text)).await.is_err() {
                        return;
                    }
                }
                sleep(Duration::from_secs(1)).await;
            }
        });
        if let Some(previous) = lock(&self.listener).replace(task.abort_handle()) {
            previous.abort();
        }
    }

    async fn close_session(&self) {
        let link = self.connection.lock().await.link.clone();
        if let Some(link) = link.filter(|l| l.session.as_ref().is_some_and(|s| s.id.is_some()))
            && self.is_our_application(&link.endpoint).await
        {
            let _ = self.request(Method::DELETE, &link, "application/json").timeout(Duration::from_secs(1)).send().await;
        }
    }
}

/// Only a tool call can change something; everything else may be sent twice.
fn is_repeatable(message: &Value) -> bool {
    message["method"] != "tools/call"
}

fn session_id(response: &Response) -> Option<String> {
    response.headers().get(SESSION_HEADER)?.to_str().ok().map(ToOwned::to_owned)
}

/// The cause is more useful than "error sending request".
fn describe(error: &reqwest::Error) -> String {
    let mut cause: &dyn std::error::Error = error;
    while let Some(source) = cause.source() {
        cause = source;
    }
    cause.to_string()
}

/// `Mcp-Method` and `Mcp-Name`, which protocol version 2026-07-28 requires over HTTP.
fn routing_headers(message: &Value) -> Vec<(&'static str, String)> {
    let Some(method) = message["method"].as_str() else { return Vec::new() };
    let mut headers = vec![("mcp-method", method.to_owned())];
    let field = match method {
        "tools/call" | "prompts/get" => "name",
        "resources/read" | "resources/subscribe" | "resources/unsubscribe" => "uri",
        "tasks/get" | "tasks/update" | "tasks/cancel" => "taskId",
        _ => return headers,
    };
    if let Some(name) = message["params"][field].as_str() {
        let plain = name.bytes().all(|b| (0x20..=0x7e).contains(&b)) && name.trim() == name && !name.starts_with("=?base64?");
        headers.push(("mcp-name", if plain { name.to_owned() } else { format!("=?base64?{}?=", STANDARD.encode(name)) }));
    }
    headers
}

/// An answer has the id of the request and no method.
fn is_answer_to(text: &str, id: &Value) -> bool {
    #[derive(Deserialize)]
    struct Head {
        id: Option<Value>,
        method: Option<serde::de::IgnoredAny>,
    }
    serde_json::from_str::<Head>(text).is_ok_and(|head| head.method.is_none() && head.id.as_ref() == Some(id))
}

/// A line break in JSON can only be white space, and stdio uses it as the separator.
fn one_line(text: String) -> String {
    if text.contains(['\n', '\r']) { text.replace(['\n', '\r'], " ") } else { text }
}

/// The messages in a response: one JSON body, or a stream of server-sent events.
enum Events {
    Json(Vec<u8>),
    Stream { buffer: Vec<u8>, searched: usize, data: Option<String>, ready: Vec<String> },
}

impl Events {
    fn of(response: &Response) -> Self {
        let kind = response.headers().get(CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or_default();
        if kind.starts_with("text/event-stream") {
            Self::Stream { buffer: Vec::new(), searched: 0, data: None, ready: Vec::new() }
        } else {
            Self::Json(Vec::new())
        }
    }

    async fn next(&mut self, response: &mut Response) -> reqwest::Result<Option<String>> {
        loop {
            if let Self::Stream { ready, .. } = self
                && !ready.is_empty()
            {
                return Ok(Some(ready.remove(0)));
            }
            match (&mut *self, response.chunk().await?) {
                (Self::Json(body), Some(chunk)) => body.extend_from_slice(&chunk),
                (Self::Json(body), None) => {
                    let text = String::from_utf8_lossy(&std::mem::take(body)).into_owned();
                    return Ok(Some(text).filter(|t| !t.trim().is_empty()));
                }
                (Self::Stream { .. }, Some(chunk)) => self.push(&chunk),
                (Self::Stream { .. }, None) => return Ok(None),
            }
        }
    }

    fn push(&mut self, chunk: &[u8]) {
        let Self::Stream { buffer, searched, data, ready } = self else { return };
        buffer.extend_from_slice(chunk);
        let mut start = 0;
        while let Some(length) = buffer[*searched..].iter().position(|b| *b == b'\n') {
            let end = *searched + length;
            let line = String::from_utf8_lossy(&buffer[start..end]);
            let line = line.trim_end_matches('\r');
            if line.is_empty() {
                ready.extend(data.take().filter(|d| !d.is_empty()));
            } else if let Some(part) = line.strip_prefix("data:") {
                let part = part.strip_prefix(' ').unwrap_or(part);
                match data {
                    Some(data) => {
                        data.push('\n');
                        data.push_str(part);
                    }
                    None => *data = Some(part.to_owned()),
                }
            }
            start = end + 1;
            *searched = start;
        }
        buffer.drain(..start);
        *searched = buffer.len();
    }
}

// ---------- standard streams ----------

async fn write_output(mut messages: mpsc::Receiver<String>) {
    let mut stdout = tokio::io::stdout();
    while let Some(mut message) = messages.recv().await {
        message.push('\n');
        if stdout.write_all(message.as_bytes()).await.is_err() || stdout.flush().await.is_err() {
            log!("the client closed the output");
            std::process::exit(0);
        }
    }
}

type Served = JoinHandle<Result<(), Problem>>;

/// Messages of the client, in order. What follows `initialize` needs the session from its answer, and
/// not every client waits for that answer.
struct Input {
    bridge: Arc<Bridge>,
    initialize: Option<Served>,
    held: VecDeque<Value>,
}

impl Input {
    async fn accept(&mut self, message: Value) {
        if self.initialize.is_some() {
            self.held.push_back(message);
        } else if is_request(&message) {
            let is_initialize = message["method"] == "initialize";
            let task = self.bridge.start(message);
            self.initialize = is_initialize.then_some(task);
        } else {
            self.bridge.notify(&message).await;
        }
    }

    /// Waits for the answer to `initialize`. Never ends without one.
    async fn initialized(&mut self) -> Result<(), Problem> {
        let Some(task) = &mut self.initialize else { return std::future::pending().await };
        let result = task.await;
        self.initialize = None;
        // The task fails only if it was aborted, and then nobody waits for an answer.
        result.unwrap_or(Ok(()))
    }

    /// Sends what was held back, up to the next `initialize`. After a failure every request gets the same
    /// answer: another attempt would take just as long.
    async fn release(&mut self, result: Result<(), Problem>) {
        while self.initialize.is_none()
            && let Some(message) = self.held.pop_front()
        {
            match &result {
                Err(problem) if message["method"] != "initialize" => {
                    if is_request(&message) {
                        self.bridge.fail(&message["id"], problem).await;
                    }
                }
                _ => self.accept(message).await,
            }
        }
    }

    async fn read(&mut self) {
        let mut lines = BufReader::new(tokio::io::stdin()).split(b'\n');
        loop {
            let line = tokio::select! {
                result = self.initialized() => {
                    self.release(result).await;
                    continue;
                }
                line = lines.next_segment() => line,
            };
            let line = match line {
                Ok(Some(line)) => line,
                Ok(None) => return,
                Err(error) => return log!("the input failed: {error}"),
            };
            if line.trim_ascii().is_empty() {
                continue;
            }
            match serde_json::from_slice::<Value>(&line) {
                // Batches exist only in protocol version 2025-03-26.
                Ok(Value::Array(batch)) => {
                    for message in batch {
                        self.accept(message).await;
                    }
                }
                Ok(message) => self.accept(message).await,
                Err(error) => {
                    let answer = json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": format!("Parse error: {error}") } });
                    let _ = self.bridge.output.send(answer.to_string()).await;
                }
            }
        }
    }

    /// After the end of the input: sends what is still held back and waits for the running requests.
    async fn drain(&mut self) {
        while self.initialize.is_some() {
            let result = self.initialized().await;
            self.release(result).await;
        }
        while !lock(&self.bridge.running).is_empty() {
            sleep(Duration::from_millis(20)).await;
        }
    }
}

fn is_request(message: &Value) -> bool {
    message.get("method").is_some() && message.get("id").is_some_and(|id| !id.is_null())
}

impl Bridge {
    fn start(self: &Arc<Self>, message: Value) -> Served {
        let id = message["id"].to_string();
        // Holding the lock until the entry exists keeps a fast task from removing it too early.
        let mut running = lock(&self.running);
        let task = tokio::spawn(self.clone().serve(message));
        running.insert(id, task.abort_handle());
        task
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    // A proxy from the environment must never see loopback traffic. Connections are not reused, so that
    // "connection refused" always means that the application did not get the message.
    let http = Client::builder().no_proxy().connect_timeout(PROBE_TIMEOUT).pool_max_idle_per_host(0).build();
    let http = match http {
        Ok(http) => http,
        Err(error) => {
            log!("cannot start: {error}");
            std::process::exit(1);
        }
    };
    let (output, messages) = mpsc::channel(64);
    let writer = tokio::spawn(write_output(messages));
    let bridge = Arc::new(Bridge {
        http,
        output,
        connection: tokio::sync::Mutex::default(),
        handshake: Mutex::default(),
        running: Mutex::default(),
        listener: Mutex::default(),
    });

    let mut input = Input { bridge: bridge.clone(), initialize: None, held: VecDeque::new() };
    input.read().await;
    let _ = timeout(DRAIN_TIMEOUT, input.drain()).await;
    drop(input);
    let _ = timeout(DRAIN_TIMEOUT, bridge.close_session()).await;
    if let Some(listener) = lock(&bridge.listener).take() {
        listener.abort();
    }
    drop(bridge);
    // The writer ends when the last sender is gone; tasks that still run keep theirs.
    let _ = timeout(Duration::from_millis(200), writer).await;
    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stream(chunks: &[&[u8]]) -> Vec<String> {
        let mut events = Events::Stream { buffer: Vec::new(), searched: 0, data: None, ready: Vec::new() };
        chunks.iter().for_each(|chunk| events.push(chunk));
        let Events::Stream { ready, .. } = events else { return Vec::new() };
        ready
    }

    #[test]
    fn events_survive_any_split() {
        let text = "id: 0\ndata:\n\nevent: message\r\ndata: {\"a\":\r\ndata: \"é\"}\r\n\r\n: comment\n\ndata:{}\n\ndata: unfinished\n";
        let expected = ["{\"a\":\n\"é\"}", "{}"];
        assert_eq!(stream(&[text.as_bytes()]), expected);
        let bytes: Vec<&[u8]> = text.as_bytes().chunks(1).collect();
        assert_eq!(stream(&bytes), expected);
    }

    #[test]
    fn names_that_are_not_plain_ascii_are_encoded() {
        let headers = |message: Value| routing_headers(&message);
        assert_eq!(
            headers(json!({ "method": "tools/call", "params": { "name": "get_canvas_tree" } })),
            [("mcp-method", "tools/call".to_owned()), ("mcp-name", "get_canvas_tree".to_owned())]
        );
        assert_eq!(headers(json!({ "method": "resources/read", "params": { "uri": "penpot://é" } }))[1].1, "=?base64?cGVucG90Oi8vw6k=?=");
        assert_eq!(headers(json!({ "method": "tools/list" })).len(), 1);
    }

    #[test]
    fn only_an_answer_ends_a_request() {
        assert!(is_answer_to(r#"{"id":1,"result":{}}"#, &json!(1)));
        assert!(!is_answer_to(r#"{"id":1,"method":"ping"}"#, &json!(1)));
        assert!(!is_answer_to(r#"{"id":"1","result":{}}"#, &json!(1)));
        assert_eq!(one_line("{\n \"a\": 1\r\n}".into()), "{  \"a\": 1  }");
    }
}
