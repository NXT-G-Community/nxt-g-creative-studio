//! HTTP side of the offline server: RPC, live events, images, and the Penpot frontend or the built-in page.
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use axum::body::{Body, Bytes, HttpBody, to_bytes};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{any, get};
use axum::{Router, http};
use base64::Engine as _;
use tokio::sync::broadcast::error::RecvError;
use tokio_util::sync::CancellationToken;
use tower_http::services::{ServeDir, ServeFile};
use uuid::Uuid;

use super::engine::{Engine, Event};
use super::fault::{Fault, Outcome};
use super::gfonts::{self, GoogleFonts};
use super::rpc::{self, Params, Reply};
use super::transit::Transit;
use super::{media, store};

/// Same limit as `PENPOT_HTTP_SERVER_MAX_BODY_SIZE` in the Penpot images.
const MAX_BODY_BYTES: usize = 350 * 1024 * 1024;
/// Larger messages of the frontend do not exist; everything big goes through RPC.
const MAX_SOCKET_MESSAGE: usize = 1024 * 1024;

/// Penpot flags without everything that needs an account or a mail server. Google Fonts are on, because imported
/// designs refer to them; see `gfonts`. MCP is on although this server has none: `mcp-canvas-bridge.js` connects
/// Penpot's plugin inside the window.
const CONFIG_JS: &str = "// Local Offline Studio\n\
var penpotFlags = \"disable-registration disable-email-verification disable-secure-session-cookies \
disable-onboarding enable-hide-release-modal disable-dashboard-templates-section enable-google-fonts-provider \
disable-admin-console enable-air-gapped-conf enable-mcp\";\n";

const BUILT_IN_PAGE: &str = include_str!("fallback.html");

pub struct Site {
    pub engine: Arc<Engine>,
    /// `http://127.0.0.1:<port>`
    pub origin: String,
    pub frontend: Option<PathBuf>,
    /// Where the application looks for the frontend; the built-in page names it.
    pub install_dir: PathBuf,
    pub google_fonts: GoogleFonts,
    pub shutdown: CancellationToken,
}

type Shared = State<Arc<Site>>;

pub fn router(site: Site) -> Router {
    let site = Arc::new(site);
    let api = Router::new()
        .route("/api/main/methods/{name}", get(rpc_get).post(rpc_post))
        .route("/api/rpc/command/{name}", get(rpc_get).post(rpc_post))
        .route("/api/{*path}", any(unknown_api))
        .route("/ws/notifications", get(notifications))
        .route("/internal/gfonts/css", get(google_css))
        .route("/internal/gfonts/font/{*path}", get(google_font_file))
        .layer(middleware::from_fn_with_state(site.clone(), same_origin_only));
    let pages = Router::new()
        .route("/assets/by-id/{id}", get(asset_by_id))
        .route("/assets/by-file-media-id/{id}", get(asset_by_media_id))
        .route("/assets/by-file-media-id/{id}/thumbnail", get(asset_thumbnail))
        .route("/js/config.js", get(config_js))
        .fallback(page);
    api.merge(pages).layer(middleware::from_fn(security_headers)).with_state(site)
}

fn is_foreign(site: &Site, headers: &HeaderMap) -> bool {
    let differs = |name: &str, expected: &str| headers.get(name).is_some_and(|value| value != expected);
    differs("origin", &site.origin) || differs("sec-fetch-site", "same-origin")
}

/// The guard cookie also reaches this server from pages on other local ports, because ports do not count as another
/// site. Those pages are kept out here.
async fn same_origin_only(State(site): Shared, request: Request, next: Next) -> Response {
    if is_foreign(&site, request.headers()) {
        let fault = Fault::new(403, "restriction", "cross-origin-request", "Requests from other pages are not allowed.");
        return fault_response(&fault, Format::of(request.headers(), request.uri()));
    }
    next.run(request).await
}

/// Cross-origin isolation (COOP and COEP) stays off: nothing in Penpot needs `SharedArrayBuffer`, and COEP would block
/// the windows of plugins, which are frames from other servers.
async fn security_headers(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    for (name, value) in [
        ("cross-origin-resource-policy", "same-origin"),
        ("x-content-type-options", "nosniff"),
        ("x-frame-options", "SAMEORIGIN"),
        ("referrer-policy", "same-origin"),
        ("permissions-policy", "camera=(), microphone=(), geolocation=()"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    response
}

/// Database and files are read and written outside the async threads.
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Outcome<T> + Send + 'static) -> Outcome<T> {
    match tokio::task::spawn_blocking(work).await {
        Ok(outcome) => outcome,
        Err(error) => {
            tracing::error!(%error, "offline request failed unexpectedly");
            Err(Fault::internal("the request failed unexpectedly"))
        }
    }
}

// --- RPC

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Format {
    Transit,
    Json,
}

impl Format {
    /// Transit unless the caller asks for JSON, like the Penpot backend.
    fn of(headers: &HeaderMap, uri: &Uri) -> Self {
        let query = uri.query().unwrap_or_default();
        let accept = headers.get(header::ACCEPT).and_then(|value| value.to_str().ok()).unwrap_or_default();
        if query.split('&').any(|pair| pair == "_fmt=json") || accept.starts_with("application/json") {
            Self::Json
        } else {
            Self::Transit
        }
    }

    fn write(self, value: &Transit) -> (HeaderValue, Vec<u8>) {
        match self {
            Self::Transit => (HeaderValue::from_static("application/transit+json"), value.encode()),
            Self::Json => (HeaderValue::from_static("application/json"), value.to_json().to_string().into_bytes()),
        }
    }
}

fn body_response(status: u16, format: Format, value: &Transit) -> Response {
    let (content_type, body) = format.write(value);
    let status = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let headers = [(header::CONTENT_TYPE, content_type), (header::CACHE_CONTROL, HeaderValue::from_static("no-store"))];
    (status, headers, body).into_response()
}

fn fault_response(fault: &Fault, format: Format) -> Response {
    if fault.status == 500 {
        tracing::error!(error = %fault, "offline request failed");
    }
    body_response(fault.status, format, &fault.body())
}

async fn unknown_api(uri: Uri, headers: HeaderMap) -> Response {
    let hint = "This part of Penpot is not available in Local Offline Studio.";
    let fault = Fault::new(501, "restriction", "method-not-supported-offline", hint);
    tracing::warn!(path = uri.path(), "Penpot address is not supported offline");
    fault_response(&fault, Format::of(&headers, &uri))
}

/// Only methods that change nothing answer to GET, which other pages can trigger more easily.
async fn rpc_get(State(site): Shared, Path(name): Path<String>, request: Request) -> Response {
    let reads = ["get-", "search-", "has-", "retrieve-"].iter().any(|prefix| name.starts_with(prefix));
    if !reads {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    run_rpc(site, name, request).await
}

async fn rpc_post(State(site): Shared, Path(name): Path<String>, request: Request) -> Response {
    run_rpc(site, name, request).await
}

async fn run_rpc(site: Arc<Site>, name: String, request: Request) -> Response {
    let format = Format::of(request.headers(), request.uri());
    let (parts, body) = request.into_parts();
    let Ok(body) = to_bytes(body, MAX_BODY_BYTES).await else {
        let fault = Fault::new(413, "validation", "request-body-too-large", "The request is too large.");
        return fault_response(&fault, format);
    };
    let outcome = blocking(move || {
        let params = read_params(&parts, body)?;
        Ok(reply_response(rpc::call(&site.engine, &name, &params)?, format))
    });
    outcome.await.unwrap_or_else(|fault| fault_response(&fault, format))
}

fn reply_response(reply: Reply, format: Format) -> Response {
    match reply {
        Reply::Value(value) if !value.is_nil() => body_response(200, format, &value),
        Reply::Value(_) | Reply::Empty => StatusCode::NO_CONTENT.into_response(),
        Reply::Stream(events) => {
            let mut body = Vec::new();
            for (event, value) in events {
                body.extend_from_slice(format!("event: {event}\ndata: ").as_bytes());
                body.extend(value.encode());
                body.extend_from_slice(b"\n\n");
            }
            let headers = [(header::CONTENT_TYPE, "text/event-stream;charset=UTF-8"), (header::CACHE_CONTROL, "no-store")];
            (headers, body).into_response()
        }
    }
}

fn query_pairs(uri: &Uri) -> Vec<(String, String)> {
    url::form_urlencoded::parse(uri.query().unwrap_or_default().as_bytes()).into_owned().collect()
}

fn read_params(parts: &http::request::Parts, body: Bytes) -> Outcome<Params> {
    let query = query_pairs(&parts.uri);
    let session = parts.headers.get("x-session-id").and_then(|value| value.to_str().ok());
    let session = session.and_then(|id| Uuid::parse_str(id).ok());
    let content_type = parts.headers.get(header::CONTENT_TYPE).and_then(|value| value.to_str().ok()).unwrap_or_default();
    let essence = content_type.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
    let mut values = Transit::Map(Vec::new());
    // A repeated name is a list.
    let mut lists: HashMap<String, Vec<Transit>> = HashMap::new();
    for (name, value) in &query {
        lists.entry(name.clone()).or_default().push(Transit::str(value.as_str()));
    }
    for (name, mut list) in lists {
        values.set(&name, if list.len() == 1 { list.remove(0) } else { Transit::Vector(list) });
    }
    if parts.method == Method::GET || body.is_empty() {
        return Ok(Params::new(values, session));
    }
    let given = match essence.as_str() {
        "multipart/form-data" => {
            return Ok(Params::from_form(media::parse_multipart(content_type, &body)?, query, session));
        }
        "application/transit+json" => Transit::decode(&body)?,
        "application/json" => {
            let json = serde_json::from_slice(&body)
                .map_err(|error| Fault::validation("malformed-json", format!("the request is no valid JSON: {error}")))?;
            Transit::from_json(&json)
        }
        _ => {
            let hint = "the request has an unknown content type";
            return Err(Fault::new(415, "validation", "unsupported-content-type", hint));
        }
    };
    let Transit::Map(entries) = given else {
        return Err(Fault::validation("params-validation", "the request must be a map"));
    };
    for (key, value) in entries {
        values.set_key(key, value);
    }
    Ok(Params::new(values, session))
}

// --- live events between open windows

async fn notifications(State(site): Shared, uri: Uri, upgrade: WebSocketUpgrade) -> Response {
    let session = query_pairs(&uri).into_iter().find(|(name, _)| name == "session-id");
    let session = session.and_then(|(_, id)| Uuid::parse_str(&id).ok());
    let engine = site.engine.clone();
    let profile = blocking(move || engine.store.read(rpc::read_profile)).await;
    match profile {
        Ok(profile) => upgrade
            .max_message_size(MAX_SOCKET_MESSAGE)
            .on_upgrade(move |socket| follow_events(site, socket, session, profile.id)),
        Err(fault) => fault_response(&fault, Format::Transit),
    }
}

#[derive(Default)]
struct Topics {
    profile: Uuid,
    team: Option<Uuid>,
    file: Option<Uuid>,
}

impl Topics {
    fn contain(&self, topic: Uuid) -> bool {
        topic == self.profile || self.team == Some(topic) || self.file == Some(topic)
    }
}

async fn follow_events(site: Arc<Site>, mut socket: WebSocket, session: Option<Uuid>, profile: Uuid) {
    let mut events = site.engine.events.subscribe();
    let mut topics = Topics { profile, ..Topics::default() };
    loop {
        tokio::select! {
            () = site.shutdown.cancelled() => return,
            message = socket.recv() => match message {
                Some(Ok(Message::Text(text))) => follow(&site.engine, &mut topics, session, text.as_bytes()),
                Some(Ok(Message::Binary(bytes))) => follow(&site.engine, &mut topics, session, &bytes),
                // Pings are answered by the library.
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                Some(Ok(Message::Close(_)) | Err(_)) | None => return,
            },
            event = events.recv() => match event {
                Ok(Event { topic, session_id, message }) => {
                    let own = session.is_some() && session_id == session;
                    if topics.contain(topic) && !own {
                        let text = String::from_utf8_lossy(&message.encode()).into_owned();
                        if socket.send(Message::Text(text.into())).await.is_err() {
                            return;
                        }
                    }
                }
                // The next save returns the changes that a slow window missed.
                Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return,
            },
        }
    }
}

fn follow(engine: &Engine, topics: &mut Topics, session: Option<Uuid>, bytes: &[u8]) {
    let Ok(mut message) = Transit::decode(bytes) else { return };
    let id = |key: &str| message.get(key).and_then(Transit::as_uuid);
    match message.get("type").and_then(Transit::as_name) {
        Some("subscribe-team") => topics.team = id("team-id"),
        Some("subscribe-file") => topics.file = id("file-id"),
        Some("unsubscribe-file") if topics.file == id("file-id") => topics.file = None,
        Some("broadcast") => {
            message.set("subs-id", topics.profile);
            message.set("profile-id", topics.profile);
            message.set("session-id", session);
            engine.publish(topics.profile, session, message);
        }
        // Presence and pointers of other people do not exist here.
        _ => {}
    }
}

// --- images and downloads

async fn asset_by_id(State(site): Shared, Path(id): Path<Uuid>, request: Request) -> Response {
    if let Some(artifact) = site.engine.artifact(id) {
        let mut response = send_file(artifact.path, artifact.content_type, request).await;
        let headers = response.headers_mut();
        // Without a name here, the page that starts the download chooses it.
        headers.insert(header::CONTENT_DISPOSITION, HeaderValue::from_static("attachment"));
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        return response;
    }
    send_object(site, id, request).await
}

async fn asset_by_media_id(state: Shared, path: Path<Uuid>, request: Request) -> Response {
    send_media(state, path, request, false).await
}

async fn asset_thumbnail(state: Shared, path: Path<Uuid>, request: Request) -> Response {
    send_media(state, path, request, true).await
}

async fn send_media(State(site): Shared, Path(id): Path<Uuid>, request: Request, thumbnail: bool) -> Response {
    let engine = site.engine.clone();
    let found = blocking(move || engine.store.read(|connection| store::find_media(connection, id))).await;
    match found {
        // Small pictures are drawn from the original, there is no image library here to shrink them.
        Ok(Some(media)) => {
            let object = media.thumbnail_id.filter(|_| thumbnail).unwrap_or(media.media_id);
            send_object(site, object, request).await
        }
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(fault) => fault_response(&fault, Format::Transit),
    }
}

async fn send_object(site: Arc<Site>, id: Uuid, request: Request) -> Response {
    let engine = site.engine.clone();
    let found = blocking(move || {
        let object = engine.store.read(|connection| engine.store.object(connection, id))?;
        Ok(object.map(|object| (engine.store.object_path(&object), object.content_type)))
    });
    let (path, content_type) = match found.await {
        Ok(Some(found)) => found,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(fault) => return fault_response(&fault, Format::Transit),
    };
    let mut response = send_file(path, &content_type, request).await;
    // An object never changes; its bytes are found by their hash. An error can be gone at the next try.
    let caching = if is_content(&response) {
        HeaderValue::from_static("private, max-age=86400, immutable")
    } else {
        NOT_CACHED
    };
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, caching);
    if content_type == "image/svg+xml" {
        // Opened on its own, an SVG is a document of this origin; it must not run scripts.
        let policy = "sandbox; default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:";
        headers.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(policy));
    }
    response
}

async fn google_css(State(site): Shared, uri: Uri) -> Response {
    let family = query_pairs(&uri).into_iter().find(|(name, _)| name == "family");
    google_font(site.google_fonts.css(&family.map(|(_, family)| family).unwrap_or_default()).await)
}

async fn google_font_file(State(site): Shared, Path(path): Path<String>) -> Response {
    google_font(site.google_fonts.file(&path).await)
}

/// The font bridge of the window turns an error into a failed request, after which Penpot takes another font.
fn google_font(asset: Result<gfonts::Asset, gfonts::Failure>) -> Response {
    let status = match asset {
        Ok(gfonts::Asset { bytes, content_type }) => {
            let headers = [(header::CONTENT_TYPE, content_type), (header::CACHE_CONTROL, "private, max-age=86400, immutable")];
            return (headers, bytes).into_response();
        }
        Err(gfonts::Failure::Address) => StatusCode::BAD_REQUEST,
        Err(gfonts::Failure::Download(reason)) => {
            tracing::warn!(%reason, "a Google font could not be downloaded");
            StatusCode::BAD_GATEWAY
        }
    };
    (status, [(header::CACHE_CONTROL, NOT_CACHED)]).into_response()
}

/// Sends a file with support for ranges; `content_type` replaces a guess from the file name.
async fn send_file(path: PathBuf, content_type: &str, request: Request) -> Response {
    let mut response = served(ServeFile::new(path).try_call(request).await);
    if let (true, Ok(value)) = (response.status().is_success(), HeaderValue::from_str(content_type)) {
        response.headers_mut().insert(header::CONTENT_TYPE, value);
    }
    response
}

/// Whether the browser may keep a response: a file, a part of it, or the news that it did not change.
fn is_content(response: &Response) -> bool {
    response.status().is_success() || response.status() == StatusCode::NOT_MODIFIED
}

fn served<B>(result: std::io::Result<http::Response<B>>) -> Response
where
    B: HttpBody<Data = Bytes, Error: Into<axum::BoxError>> + Send + 'static,
{
    use std::io::ErrorKind::{InvalidFilename, NotADirectory, NotFound, PermissionDenied};
    match result {
        Ok(response) => response.map(Body::new),
        Err(error) if matches!(error.kind(), NotFound | NotADirectory | PermissionDenied | InvalidFilename) => {
            StatusCode::NOT_FOUND.into_response()
        }
        Err(error) => {
            tracing::error!(%error, "file cannot be read");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

// --- pages

const NOT_CACHED: HeaderValue = HeaderValue::from_static("no-store, no-cache, max-age=0");

async fn config_js(State(site): Shared) -> Response {
    if site.frontend.is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let headers =
        [(header::CONTENT_TYPE, HeaderValue::from_static("text/javascript")), (header::CACHE_CONTROL, NOT_CACHED)];
    (headers, CONFIG_JS).into_response()
}

/// Static files with the rules of the nginx configuration in the Penpot frontend image.
async fn page(State(site): Shared, request: Request) -> Response {
    if !matches!(*request.method(), Method::GET | Method::HEAD) {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let Some(root) = &site.frontend else { return built_in_page(&site, request.uri().path()) };
    let path = request.uri().path().to_owned();
    let extension = path.rsplit_once('.').map(|(_, extension)| extension.to_ascii_lowercase());
    let build_file = extension.is_some_and(|extension| {
        ["js", "css", "jpg", "png", "svg", "gif", "ttf", "woff", "woff2", "wasm", "map"].contains(&extension.as_str())
    });
    let mut response = served(ServeDir::new(root).try_call(request).await);
    if response.status() == StatusCode::NOT_FOUND && !build_file {
        if path.trim_start_matches('/').contains('/') {
            return Redirect::permanent("/404").into_response();
        }
        // Addresses inside the application.
        response = send_file(root.join("index.html"), "text/html; charset=utf-8", Request::new(Body::empty())).await;
    }
    let caching = if build_file && is_content(&response) {
        HeaderValue::from_static("public, max-age=604800")
    } else {
        NOT_CACHED
    };
    response.headers_mut().insert(header::CACHE_CONTROL, caching);
    response
}

/// The small file manager for computers without the Penpot frontend.
fn built_in_page(site: &Site, path: &str) -> Response {
    if path != "/" {
        return StatusCode::NOT_FOUND.into_response();
    }
    let nonce = base64::engine::general_purpose::STANDARD.encode(Uuid::new_v4());
    let policy = format!(
        "default-src 'none'; script-src 'nonce-{nonce}'; style-src 'nonce-{nonce}'; connect-src 'self'; \
         base-uri 'none'; form-action 'none'; frame-ancestors 'none'"
    );
    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8"));
    headers.insert(header::CACHE_CONTROL, NOT_CACHED);
    if let Ok(policy) = HeaderValue::from_str(&policy) {
        headers.insert(header::CONTENT_SECURITY_POLICY, policy);
    }
    let folder = site.install_dir.display().to_string();
    let folder = folder.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    (headers, BUILT_IN_PAGE.replace("{{nonce}}", &nonce).replace("{{folder}}", &folder)).into_response()
}
