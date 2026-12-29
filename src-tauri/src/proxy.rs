//! Loopback reverse proxy in front of one Penpot server.
//!
//! A WebView can add headers to its first navigation only, so a server behind Cloudflare Access,
//! oauth2-proxy or a similar gate is opened through this proxy, which adds the workspace's custom
//! headers to every request. The page sees a single loopback origin, so there is no CORS either.
//!
//! The root of the proxy is the `server_url` of the workspace, including its base path:
//! `http://127.0.0.1:<port>/api/x` is `https://host/penpot/api/x`. Everything the server says about
//! its own address (redirects, cookies, asset links, `config.js`) is translated to the loopback origin.
use std::{
    collections::{BTreeMap, HashMap},
    fmt, io,
    net::SocketAddr,
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock},
    task::{Context, Poll},
    time::Duration,
};

use axum::{
    Router,
    body::{Body, Bytes, HttpBody},
    extract::{
        FromRequestParts, Request, State,
        ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade},
    },
    http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header, request::Parts},
    response::{IntoResponse, Response},
    serve::Listener,
};
use flate2::write::MultiGzDecoder;
use futures_util::{
    SinkExt, StreamExt, TryStreamExt,
    future::{Either, select},
    stream,
};
use sha2::{Digest, Sha256};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    net::{TcpListener, TcpStream},
    task::JoinHandle,
};
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{
        self,
        handshake::{client::generate_key, derive_accept_key},
        protocol::{Role, WebSocketConfig},
    },
};
use tokio_util::sync::{CancellationToken, DropGuard, WaitForCancellationFutureOwned};
use url::{Position, Url};
use uuid::Uuid;

use crate::{
    discovery,
    error::{Result, StudioError},
    local_guard::{self, Guard},
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Connecting plus the answer to the WebSocket handshake. An open socket has no time limit.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(20);
/// Below the usual keep-alive of nginx and load balancers (60 to 75 seconds), so that a request is
/// rarely written to a connection the server is just closing.
const IDLE_CONNECTION: Duration = Duration::from_secs(30);
const CLOSE_GRACE: Duration = Duration::from_secs(5);
/// The canvas socket carries exported images as single messages.
const MAX_WS_MESSAGE: usize = 128 << 20;
const MAX_CONFIG_JS: usize = 1 << 20;

const CONFIG_JS: &str = "/js/config.js";
const NOTIFICATIONS: &str = "/ws/notifications";

/// What one proxy instance forwards to. Each open workspace has its own instance, so a request from
/// workspace A can never reach the server of workspace B, whichever window has the focus.
#[derive(Clone, PartialEq, Eq)]
pub struct ProxyTarget {
    pub workspace_id: Uuid,
    pub server_url: Url,
    pub custom_headers: BTreeMap<String, String>,
}

/// The header values are credentials, so only their names may reach a log.
impl fmt::Debug for ProxyTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProxyTarget")
            .field("workspace_id", &self.workspace_id)
            .field("server_url", &self.server_url.as_str())
            .field("custom_headers", &self.custom_headers.keys().collect::<Vec<_>>())
            .finish()
    }
}

#[derive(Debug, Clone)]
pub struct ProxyHandle {
    /// `http://127.0.0.1:<port>/`
    pub origin: Url,
    /// First URL the window opens; sets the guard cookie and redirects to `/`.
    pub entry_url: Url,
}

// ---------- instances ----------

#[derive(Default)]
pub struct ProxyManager {
    slots: Mutex<HashMap<Uuid, Arc<Slot>>>,
}

#[derive(Default)]
struct Slot {
    /// Held while a proxy starts, so that concurrent callers get the same instance.
    starting: tokio::sync::Mutex<()>,
    state: Mutex<SlotState>,
}

#[derive(Default)]
struct SlotState {
    running: Option<Running>,
    /// The previous instance, until it has released its port.
    closing: Option<JoinHandle<()>>,
    /// Counts `stop` calls, to notice one that arrives during a start.
    stops: u64,
}

struct Running {
    target: ProxyTarget,
    handle: ProxyHandle,
    proxy: Arc<Proxy>,
    task: JoinHandle<()>,
    /// Closes the listener and every connection when dropped.
    _stop: DropGuard,
}

impl Slot {
    fn state(&self) -> MutexGuard<'_, SlotState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl SlotState {
    fn shut_down(&mut self) {
        if let Some(Running { task, .. }) = self.running.take() {
            self.closing = Some(task);
        }
    }
}

impl ProxyManager {
    /// Starts the proxy of a workspace, or returns the running one when the target is unchanged.
    pub async fn ensure(&self, target: ProxyTarget) -> Result<ProxyHandle> {
        let slot = self.slots().entry(target.workspace_id).or_default().clone();
        let _one_at_a_time = slot.starting.lock().await;
        let (closing, stops) = {
            let mut state = slot.state();
            if let Some(running) = &state.running
                && running.target == target
                && !running.task.is_finished()
            {
                running.proxy.renew_clients();
                return Ok(running.handle.clone());
            }
            state.shut_down();
            (state.closing.take(), state.stops)
        };
        if let Some(task) = closing {
            // The new instance wants the same port. A connection that refuses to end must not block it.
            let _ = tokio::time::timeout(CLOSE_GRACE, task).await;
        }
        let running = Running::start(target).await?;
        let mut state = slot.state();
        if state.stops != stops {
            return Err(StudioError::Proxy("the workspace was closed while its proxy was starting".into()));
        }
        let handle = running.handle.clone();
        state.running = Some(running);
        Ok(handle)
    }

    /// Closes the listener and all connections of a workspace, open WebSockets and uploads included.
    pub fn stop(&self, workspace_id: Uuid) {
        let slot = self.slots().get(&workspace_id).cloned();
        if let Some(slot) = slot {
            let mut state = slot.state();
            state.stops += 1;
            state.shut_down();
        }
    }

    /// The address behind the running proxy of a workspace that shows the same page as `url`, when `url`
    /// belongs to its server: by the address of the workspace, or by the public address of the server.
    pub fn local_url(&self, workspace_id: Uuid, url: &Url) -> Option<Url> {
        let slot = self.slots().get(&workspace_id).cloned()?;
        let state = slot.state();
        state.running.as_ref()?.proxy.local_url(url)?.parse().ok()
    }

    fn slots(&self) -> MutexGuard<'_, HashMap<Uuid, Arc<Slot>>> {
        self.slots.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Stable per workspace: the browser keeps localStorage and its cache per origin, port included.
fn preferred_port(id: Uuid) -> u16 {
    42_000 + (id.as_u128() % 7_000) as u16
}

impl Running {
    async fn start(target: ProxyTarget) -> Result<Self> {
        let tcp = local_guard::bind_loopback(preferred_port(target.workspace_id)).await?;
        let origin = Url::parse(&format!("http://{}/", tcp.local_addr()?)).map_err(|e| StudioError::Proxy(e.to_string()))?;
        let proxy = Arc::new(Proxy::new(&target, origin.clone())?);
        let guard = Guard::new();
        let app = guard.protect(Router::new().fallback(forward).with_state(proxy.clone()));
        let handle = ProxyHandle { entry_url: guard.entry_url(&origin, "/"), origin };

        let stop = CancellationToken::new();
        let server = axum::serve(ClosableListener { tcp, stop: stop.clone() }, app).with_graceful_shutdown(stop.clone().cancelled_owned());
        let workspace = target.workspace_id;
        let task = tokio::spawn(async move {
            if let Err(error) = server.await {
                tracing::error!(%workspace, %error, "the proxy ended unexpectedly");
            }
        });
        tracing::info!(%workspace, origin = %handle.origin, "proxy started");
        Ok(Self { target, handle, proxy, task, _stop: stop.drop_guard() })
    }
}

/// A graceful shutdown waits for open requests and forgets upgraded connections. These streams fail
/// as soon as the proxy is stopped, which ends uploads, downloads and WebSockets alike.
struct ClosableListener {
    tcp: TcpListener,
    stop: CancellationToken,
}

struct Closable {
    io: TcpStream,
    stopped: Pin<Box<WaitForCancellationFutureOwned>>,
}

impl Listener for ClosableListener {
    type Io = Closable;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Closable, SocketAddr) {
        let (io, address) = Listener::accept(&mut self.tcp).await;
        let _ = io.set_nodelay(true);
        (Closable { io, stopped: Box::pin(self.stop.clone().cancelled_owned()) }, address)
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        self.tcp.local_addr()
    }
}

impl Closable {
    fn check(&mut self, cx: &mut Context<'_>) -> io::Result<()> {
        if self.stopped.as_mut().poll(cx).is_ready() { Err(io::ErrorKind::ConnectionAborted.into()) } else { Ok(()) }
    }
}

impl AsyncRead for Closable {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        self.check(cx)?;
        Pin::new(&mut self.io).poll_read(cx, buf)
    }
}

impl AsyncWrite for Closable {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
        self.check(cx)?;
        Pin::new(&mut self.io).poll_write(cx, buf)
    }

    fn poll_write_vectored(mut self: Pin<&mut Self>, cx: &mut Context<'_>, bufs: &[io::IoSlice<'_>]) -> Poll<io::Result<usize>> {
        self.check(cx)?;
        Pin::new(&mut self.io).poll_write_vectored(cx, bufs)
    }

    fn is_write_vectored(&self) -> bool {
        self.io.is_write_vectored()
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_shutdown(cx)
    }
}

// ---------- forwarding ----------

struct Proxy {
    workspace: Uuid,
    /// Ends with `/`.
    server: Url,
    origin: Url,
    custom_headers: HeaderMap,
    /// `penpotPublicURI` of the server, learned from its `config.js`. Usually equal to `server`, but a
    /// workspace may use an internal address while the server writes links with its public one.
    public: RwLock<Option<PublicUri>>,
    /// Marks the cookies that belong to this server.
    cookie_tag: String,
    clients: RwLock<Clients>,
}

struct PublicUri {
    url: Url,
    /// As the administrator wrote it, without the slash at the end. The server copies this spelling into
    /// its links, while `url` has a lowercase host and no default port.
    written: String,
}

#[derive(Clone)]
struct Clients {
    http: reqwest::Client,
    /// WebSocket handshakes do not exist in the HTTP/2 that `http` may negotiate.
    http1: reqwest::Client,
}

impl Clients {
    /// Both follow the fixed system proxy, or `HTTPS_PROXY` and `HTTP_PROXY` when they are set. A setup
    /// script (PAC) or automatic detection in the Windows settings is not read by reqwest, although the
    /// WebView follows it: where only such a proxy leads out, those variables have to be set.
    fn new(server: &Url) -> reqwest::Result<Self> {
        // On Windows the system proxy would also get the requests for local servers.
        let direct = discovery::bypass_proxy(server);
        let client = || {
            let builder = if direct { reqwest::Client::builder().no_proxy() } else { reqwest::Client::builder() };
            builder
                .connect_timeout(CONNECT_TIMEOUT)
                .pool_idle_timeout(IDLE_CONNECTION)
                .redirect(reqwest::redirect::Policy::none())
                .referer(false)
                // Bodies are passed on as they are, whatever features another crate enables in reqwest.
                .no_gzip()
                .no_brotli()
                .no_zstd()
                .no_deflate()
        };
        Ok(Self { http: client().build()?, http1: client().http1_only().build()? })
    }
}

async fn forward(State(proxy): State<Arc<Proxy>>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    if proxy.is_foreign(&parts) {
        tracing::warn!(workspace = %proxy.workspace, "request of another page refused");
        return (StatusCode::FORBIDDEN, "Requests from other pages are not allowed.").into_response();
    }
    let Some(url) = proxy.remote_url(parts.uri.path(), parts.uri.query()) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let result = if is_websocket(&parts.headers) { proxy.websocket(parts, url).await } else { proxy.http(&parts, body, url).await };
    result.unwrap_or_else(IntoResponse::into_response)
}

impl Proxy {
    fn new(target: &ProxyTarget, origin: Url) -> Result<Self> {
        let mut server = target.server_url.clone();
        if !matches!(server.scheme(), "http" | "https") || server.host_str().is_none() {
            return Err(StudioError::InvalidInput("the server URL must start with http:// or https://".into()));
        }
        if !server.path().ends_with('/') {
            server.set_path(&format!("{}/", server.path()));
        }
        server.set_query(None);
        server.set_fragment(None);

        let mut custom_headers = HeaderMap::new();
        for (name, value) in &target.custom_headers {
            let (Ok(key), Ok(mut value)) = (HeaderName::try_from(name), HeaderValue::try_from(value)) else {
                return Err(StudioError::InvalidInput(format!("header '{name}' is not valid")));
            };
            // Keeps the value out of the debug output of the HTTP libraries.
            value.set_sensitive(true);
            custom_headers.insert(key, value);
        }

        let cookie_tag = Sha256::digest(server.as_str()).iter().take(4).fold("studio-".to_owned(), |tag, byte| format!("{tag}{byte:02x}")) + "-";
        let clients = Clients::new(&server).map_err(|e| StudioError::Proxy(e.to_string()))?;
        Ok(Self {
            workspace: target.workspace_id,
            server,
            origin,
            custom_headers,
            public: RwLock::default(),
            cookie_tag,
            clients: RwLock::new(clients),
        })
    }

    fn clients(&self) -> Clients {
        self.clients.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// A client reads the proxy settings of the system only once. They may have changed, for example with
    /// a VPN, by the time the window is opened again. Open requests continue on the old client.
    fn renew_clients(&self) {
        match Clients::new(&self.server) {
            Ok(clients) => *self.clients.write().unwrap_or_else(PoisonError::into_inner) = clients,
            Err(error) => tracing::warn!(workspace = %self.workspace, %error, "the proxy settings were not read again"),
        }
    }

    /// Whether another page tries to act with the session of the user. Neither cookies nor `SameSite`
    /// know ports, so a page of any other program on 127.0.0.1, for example a plugin, sends the guard
    /// cookie too. Pages and files may be opened from anywhere: links and sign-in redirects lead here.
    fn is_foreign(&self, Parts { method, uri, headers, .. }: &Parts) -> bool {
        let foreign = match headers.get("sec-fetch-site") {
            Some(site) => site != "same-origin",
            // Not sent with every WebSocket handshake.
            None => headers.get(header::ORIGIN).is_some_and(|origin| *origin != self.origin.origin().ascii_serialization()),
        };
        let opens_page = headers.get("sec-fetch-mode").is_some_and(|mode| mode == "navigate");
        let reads = matches!(*method, Method::GET | Method::HEAD) && !is_websocket(headers);
        foreign && !(reads && (opens_page || !["/api/", "/mcp/"].iter().any(|path| uri.path().starts_with(path))))
    }

    /// The addresses under which the server knows itself.
    fn bases(&self) -> Vec<Url> {
        let public = self.public.read().unwrap_or_else(PoisonError::into_inner).as_ref().map(|public| public.url.clone());
        std::iter::once(self.server.clone()).chain(public.filter(|public| *public != self.server)).collect()
    }

    /// The URL on the server. Built from its parts, because joining would let a path like `//other`
    /// choose the host. `None` when dot segments lead out of the base path.
    fn remote_url(&self, path: &str, query: Option<&str>) -> Option<Url> {
        let mut url = self.server.clone();
        url.set_path(&format!("{}{path}", self.server.path().trim_end_matches('/')));
        url.set_query(query);
        url.path().starts_with(self.server.path()).then_some(url)
    }

    /// The loopback URL of a page on the server, or `None` for any other address.
    fn local_url(&self, url: &Url) -> Option<String> {
        let rest = self.bases().iter().filter(|base| url.origin() == base.origin()).find_map(|base| below(base, &url[Position::BeforePath..]))?;
        Some(format!("{}{rest}", self.origin.origin().ascii_serialization()))
    }

    async fn http(&self, parts: &Parts, body: Body, url: Url) -> std::result::Result<Response, Failure> {
        let path = parts.uri.path();
        let mut headers = self.request_headers(&parts.headers);
        let kind = Rewrite::of(path);
        if kind != Rewrite::Nothing {
            let gzip = headers.get(header::ACCEPT_ENCODING).and_then(|v| v.to_str().ok()).is_some_and(|v| v.contains("gzip"));
            headers.insert(header::ACCEPT_ENCODING, HeaderValue::from_static(if gzip { "gzip" } else { "identity" }));
        }
        if kind == Rewrite::ConfigJs {
            // The file is changed on its way, so the browser must always get the whole of it.
            for name in [header::RANGE, header::IF_RANGE, header::IF_NONE_MATCH, header::IF_MODIFIED_SINCE] {
                headers.remove(name);
            }
        }

        let mut request = reqwest::Request::new(parts.method.clone(), url.clone());
        *request.headers_mut() = headers;
        if !body.is_end_stream() {
            // Content-Length is among the headers, so a known size is passed on with the stream.
            *request.body_mut() = Some(reqwest::Body::wrap_stream(body.into_data_stream()));
        }
        let response = self.clients().http.execute(request).await.map_err(|e| self.failure(&e, &parts.headers))?;

        let status = response.status();
        let mut headers = self.response_headers(response.headers(), &url);
        let body = reqwest::Body::from(response);
        let has_body = parts.method != Method::HEAD && !matches!(status, StatusCode::NO_CONTENT | StatusCode::NOT_MODIFIED | StatusCode::PARTIAL_CONTENT);
        let gzip = match headers.get(header::CONTENT_ENCODING).map(HeaderValue::as_bytes) {
            None | Some(b"identity") => Some(false),
            Some(b"gzip") => Some(true),
            // Not what was asked for, so the text cannot be read.
            Some(_) => None,
        };
        let body = match (kind, gzip) {
            (Rewrite::ConfigJs, Some(gzip)) if has_body && status == StatusCode::OK => {
                let bytes = axum::body::to_bytes(Body::new(body), MAX_CONFIG_JS).await.map_err(|_| self.broken(&parts.headers))?;
                let script = TextFilter::new(gzip, vec![]).all(&bytes, MAX_CONFIG_JS).map_err(|_| self.broken(&parts.headers))?;
                changed_body(&mut headers);
                headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
                Body::from(self.local_config(script))
            }
            (Rewrite::AssetLinks, Some(gzip)) if has_body && is_text(&headers) => {
                changed_body(&mut headers);
                Body::from_stream(self.asset_links(gzip).stream(body))
            }
            _ => Body::new(body),
        };
        Ok((status, headers, body).into_response())
    }

    fn request_headers(&self, from: &HeaderMap) -> HeaderMap {
        let mut headers = end_to_end(from);
        headers.remove(header::HOST);

        let cookies = self.remote_cookies(&headers);
        headers.remove(header::COOKIE);
        if let Some(mut cookies) = HeaderValue::try_from(cookies).ok().filter(|c| !c.is_empty()) {
            cookies.set_sensitive(true);
            headers.insert(header::COOKIE, cookies);
        }
        let parsed = |name: HeaderName| from.get(name).and_then(|v| Url::parse(v.to_str().ok()?).ok()).filter(|url| url.origin() == self.origin.origin());
        if parsed(header::ORIGIN).is_some()
            && let Ok(origin) = HeaderValue::try_from(self.server.origin().ascii_serialization())
        {
            headers.insert(header::ORIGIN, origin);
        }
        if let Some(page) = parsed(header::REFERER) {
            headers.remove(header::REFERER);
            if let Some(referer) = self.remote_url(page.path(), page.query()).and_then(|url| HeaderValue::try_from(url.as_str()).ok()) {
                headers.insert(header::REFERER, referer);
            }
        }
        for (name, value) in &self.custom_headers {
            headers.insert(name, value.clone());
        }
        headers
    }

    fn response_headers(&self, from: &HeaderMap, requested: &Url) -> HeaderMap {
        let mut headers = end_to_end(from);
        // Statements about the host name of the server, which is not the host the browser sees.
        // Clear-Site-Data would also delete the guard cookie and lock the window out.
        for name in ["strict-transport-security", "alt-svc", "clear-site-data"] {
            headers.remove(name);
        }
        if let Some(location) = headers.get(header::LOCATION).and_then(|v| requested.join(v.to_str().ok()?).ok()) {
            let location = self.local_url(&location).unwrap_or_else(|| location.into());
            if let Ok(location) = HeaderValue::try_from(location) {
                headers.insert(header::LOCATION, location);
            }
        }
        for name in [header::CONTENT_SECURITY_POLICY, header::CONTENT_SECURITY_POLICY_REPORT_ONLY] {
            let policies: Vec<_> = headers.get_all(&name).iter().filter_map(|v| HeaderValue::try_from(self.local_policy(v.to_str().ok()?)).ok()).collect();
            headers.remove(&name);
            for policy in policies {
                headers.append(&name, policy);
            }
        }
        headers.remove(header::SET_COOKIE);
        for cookie in self.local_cookies(from) {
            headers.append(header::SET_COOKIE, cookie);
        }
        headers
    }

    // ---------- cookies ----------

    /// Every server cookie gets a prefix in the browser, which solves several problems at once:
    /// `__Host-` and `__Secure-` names are allowed on plain HTTP again, no server can replace the guard
    /// cookie, and after the workspace is pointed at another server the old session is not sent there.
    fn local_cookies(&self, from: &HeaderMap) -> Vec<HeaderValue> {
        from.get_all(header::SET_COOKIE).iter().filter_map(|v| self.local_cookie(std::str::from_utf8(v.as_bytes()).ok()?)).collect()
    }

    fn local_cookie(&self, cookie: &str) -> Option<HeaderValue> {
        let mut parts = cookie.split(';').map(str::trim);
        let mut local = format!("{}{}", self.cookie_tag, parts.next().filter(|pair| pair.contains('='))?);
        for attribute in parts.filter(|a| !a.is_empty()) {
            let (name, value) = attribute.split_once('=').map_or((attribute, ""), |(n, v)| (n.trim(), v.trim()));
            match name.to_ascii_lowercase().as_str() {
                // The loopback origin has another host and no TLS.
                "domain" | "secure" | "partitioned" => {}
                // Browsers reject `None` without `Secure`, and there is no other site here anyway.
                "samesite" if value.eq_ignore_ascii_case("none") => local.push_str("; SameSite=Lax"),
                // Without a usable path the browser derives one from the request.
                "path" if !value.starts_with('/') => {}
                "path" => {
                    // A path above the base covers the whole proxy. One next to it is never requested.
                    let above = self.server.path().starts_with(&format!("{}/", value.trim_end_matches('/')));
                    let path = if above { "/".into() } else { below(&self.server, value)? };
                    local.push_str("; Path=");
                    local.push_str(&path);
                }
                _ => {
                    local.push_str("; ");
                    local.push_str(attribute);
                }
            }
        }
        HeaderValue::from_bytes(local.as_bytes()).ok()
    }

    fn remote_cookies(&self, headers: &HeaderMap) -> Vec<u8> {
        let mut remote: Vec<&[u8]> = vec![];
        for pair in headers.get_all(header::COOKIE).iter().flat_map(|v| v.as_bytes().split(|b| *b == b';')).map(<[u8]>::trim_ascii) {
            if let Some(own) = pair.strip_prefix(self.cookie_tag.as_bytes()) {
                remote.push(own);
            } else if !pair.is_empty() && !pair.starts_with(b"studio-") && !pair.starts_with(local_guard::COOKIE.as_bytes()) {
                // Set by a script of the page.
                remote.push(pair);
            }
        }
        remote.join(&b"; "[..])
    }

    // ---------- content ----------

    /// Lets a policy that names the server also accept the loopback origin. `'self'` needs no change.
    fn local_policy(&self, header: &str) -> String {
        let host = self.server.host_str().unwrap_or_default();
        let names_server = |source: &str| {
            let source = source.to_ascii_lowercase();
            let name = source.split_once("://").map_or(source.as_str(), |(_, rest)| rest).split(['/', ':']).next().unwrap_or_default();
            matches!(source.as_str(), "https:" | "wss:") || name == host || name.strip_prefix('*').is_some_and(|suffix| suffix.starts_with('.') && host.ends_with(suffix))
        };
        let authority = &self.origin[Position::BeforeHost..Position::AfterPort];
        let directive = |text: &str| {
            let mut words = text.split_ascii_whitespace();
            let name = words.next()?.to_ascii_lowercase();
            if name == "upgrade-insecure-requests" || name == "block-all-mixed-content" {
                return None;
            }
            let extra = if words.any(names_server) { format!(" http://{authority} ws://{authority}") } else { String::new() };
            Some(format!("{}{extra}", text.trim()))
        };
        let policy = |text: &str| text.split(';').filter_map(directive).collect::<Vec<_>>().join("; ");
        header.split(',').map(policy).filter(|p| !p.is_empty()).collect::<Vec<_>>().join(", ")
    }

    fn local_config(&self, script: Vec<u8>) -> Vec<u8> {
        let public = public_uri(&String::from_utf8_lossy(&script));
        *self.public.write().unwrap_or_else(PoisonError::into_inner) = public;
        let mut script = script;
        script.extend_from_slice(CONFIG_SHIM.replace("__SERVER__", &serde_json::Value::from(self.server.as_str()).to_string()).as_bytes());
        script
    }

    /// Exports, thumbnails and font downloads are answered with absolute links to `/assets/by-id/`.
    /// The browser would open them without the custom headers, so they are pointed at the proxy.
    fn asset_links(&self, gzip: bool) -> TextFilter {
        let local = format!("{}{ASSETS}", self.origin.origin().ascii_serialization());
        // The JSON answers of Penpot escape slashes, its Transit answers do not.
        let escaped = |text: &str| text.replace('/', "\\/");
        let mut bases: Vec<_> = self.bases().iter().map(|base| base.as_str().trim_end_matches('/').to_owned()).collect();
        if let Some(public) = &*self.public.read().unwrap_or_else(PoisonError::into_inner)
            && public.written.starts_with("http")
            && !bases.contains(&public.written)
        {
            bases.push(public.written.clone());
        }
        let mut replacements = vec![];
        for base in bases {
            // Penpot adds a second slash when its public URI already ends with one.
            for link in [format!("{base}{ASSETS}"), format!("{base}/{ASSETS}")] {
                replacements.push((escaped(&link), escaped(&local)));
                replacements.push((link, local.clone()));
            }
        }
        TextFilter::new(gzip, replacements)
    }

    // ---------- WebSockets ----------

    /// The handshake goes through reqwest, so that it uses the same certificates, system proxy and
    /// keep-alive as every other request.
    async fn websocket(&self, mut parts: Parts, url: Url) -> std::result::Result<Response, Failure> {
        let mut upgrade = match WebSocketUpgrade::from_request_parts(&mut parts, &()).await {
            Ok(upgrade) => upgrade.max_message_size(MAX_WS_MESSAGE).max_frame_size(MAX_WS_MESSAGE),
            Err(rejection) => return Ok(rejection.into_response()),
        };
        let key = generate_key();
        let mut headers = self.request_headers(&parts.headers);
        // Both sides negotiate their own frames, so extensions such as compression are not passed on.
        for name in [header::SEC_WEBSOCKET_EXTENSIONS, header::SEC_WEBSOCKET_ACCEPT, header::CONTENT_LENGTH] {
            headers.remove(name);
        }
        headers.insert(header::CONNECTION, HeaderValue::from_static("Upgrade"));
        headers.insert(header::UPGRADE, HeaderValue::from_static("websocket"));
        headers.insert(header::SEC_WEBSOCKET_VERSION, HeaderValue::from_static("13"));
        headers.insert(header::SEC_WEBSOCKET_KEY, HeaderValue::try_from(&key).map_err(|_| self.broken(&parts.headers))?);
        let mut request = reqwest::Request::new(Method::GET, url.clone());
        *request.headers_mut() = headers;

        let response = match tokio::time::timeout(HANDSHAKE_TIMEOUT, self.clients().http1.execute(request)).await {
            Ok(response) => response.map_err(|e| self.failure(&e, &parts.headers))?,
            Err(_) => return Err(self.failed(StatusCode::GATEWAY_TIMEOUT, TOO_SLOW, &parts.headers)),
        };
        let headers = self.response_headers(response.headers(), &url);
        if response.status() != StatusCode::SWITCHING_PROTOCOLS {
            let status = response.status();
            return Ok((status, headers, Body::new(reqwest::Body::from(response))).into_response());
        }
        if response.headers().get(header::SEC_WEBSOCKET_ACCEPT).is_none_or(|accept| accept.as_bytes() != derive_accept_key(key.as_bytes()).as_bytes()) {
            return Err(self.broken(&parts.headers));
        }
        let upstream = response.upgrade().await.map_err(|e| self.failure(&e, &parts.headers))?;
        let config = WebSocketConfig::default().max_message_size(Some(MAX_WS_MESSAGE)).max_frame_size(Some(MAX_WS_MESSAGE));
        let server = WebSocketStream::from_raw_socket(upstream, Role::Client, Some(config)).await;

        if let Some(protocol) = headers.get(header::SEC_WEBSOCKET_PROTOCOL) {
            upgrade.set_selected_protocol(protocol.clone());
        }
        // Finished exports are announced here.
        let links = (parts.uri.path() == NOTIFICATIONS).then(|| self.asset_links(false));
        let mut accepted = upgrade.on_upgrade(move |client| pump(client, server, links));
        for cookie in headers.get_all(header::SET_COOKIE) {
            accepted.headers_mut().append(header::SET_COOKIE, cookie.clone());
        }
        Ok(accepted)
    }

    // ---------- errors ----------

    fn failure(&self, error: &reqwest::Error, headers: &HeaderMap) -> Failure {
        // The debug text contains the URL, whose query may hold a token: it is searched, never logged.
        let text = format!("{error:?}");
        let (status, message) = if error.is_timeout() {
            (StatusCode::GATEWAY_TIMEOUT, TOO_SLOW)
        } else if error.is_connect() && (text.contains("certificate") || text.contains("Certificate") || text.contains("Tls")) {
            (StatusCode::BAD_GATEWAY, "No secure connection to the server is possible. Its certificate is not trusted, has expired or belongs to another name.")
        } else if error.is_connect() {
            (StatusCode::BAD_GATEWAY, "The server cannot be reached. It may be down, or this computer may be offline.")
        } else {
            (StatusCode::BAD_GATEWAY, BROKEN)
        };
        self.failed(status, message, headers)
    }

    fn broken(&self, headers: &HeaderMap) -> Failure {
        self.failed(StatusCode::BAD_GATEWAY, BROKEN, headers)
    }

    fn failed(&self, status: StatusCode, message: &'static str, headers: &HeaderMap) -> Failure {
        let server = self.server.origin().ascii_serialization();
        tracing::warn!(workspace = %self.workspace, server, status = status.as_u16(), message, "request not forwarded");
        let page = headers.get(header::ACCEPT).and_then(|v| v.to_str().ok()).is_some_and(|v| v.contains("text/html"));
        Failure { status, message, server, page }
    }
}

const TOO_SLOW: &str = "The server did not answer in time.";
const BROKEN: &str = "The server ended the connection without a complete answer.";

struct Failure {
    status: StatusCode,
    message: &'static str,
    /// An origin made by the URL parser, which cannot contain markup.
    server: String,
    /// The window itself asked for a page, as opposed to a script asking for data.
    page: bool,
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        let Self { status, message, server, page } = self;
        let (kind, body) = if page {
            let html = format!(
                "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><title>Server not available</title>\
                 <style>body{{font:16px/1.5 system-ui,sans-serif;max-width:34rem;margin:20vh auto;padding:0 1.5rem;color:#ddd;background:#18181a}}a{{color:#7efff5}}</style>\
                 <h1>Server not available</h1><p>{server}</p><p>{message}</p><p><a href=\"\">Try again</a></p>"
            );
            ("text/html; charset=utf-8", html)
        } else {
            ("text/plain; charset=utf-8", format!("{server}: {message}"))
        };
        (status, [(header::CONTENT_TYPE, kind), (header::CACHE_CONTROL, "no-store")], body).into_response()
    }
}

// ---------- headers ----------

fn is_websocket(headers: &HeaderMap) -> bool {
    headers.get(header::UPGRADE).is_some_and(|v| v.as_bytes().eq_ignore_ascii_case(b"websocket"))
}

/// Copies the headers that are meant for the other end, not for this connection (RFC 9110, 7.6.1).
fn end_to_end(from: &HeaderMap) -> HeaderMap {
    const HOP_BY_HOP: [&str; 9] =
        ["connection", "keep-alive", "proxy-connection", "proxy-authenticate", "proxy-authorization", "te", "trailer", "transfer-encoding", "upgrade"];
    let mut headers = from.clone();
    for named in from.get_all(header::CONNECTION).iter().filter_map(|v| v.to_str().ok()).flat_map(|v| v.split(',')) {
        headers.remove(named.trim());
    }
    for name in HOP_BY_HOP {
        headers.remove(name);
    }
    headers
}

/// `path` (with query and fragment, if any) relative to the base path, starting with `/`.
fn below(base: &Url, path: &str) -> Option<String> {
    let rest = path.strip_prefix(base.path().trim_end_matches('/'))?;
    match rest.bytes().next() {
        Some(b'/') => Some(rest.to_owned()),
        None | Some(b'?' | b'#') => Some(format!("/{rest}")),
        Some(_) => None,
    }
}

fn is_text(headers: &HeaderMap) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| ["application/json", "application/transit+json", "text/event-stream"].contains(&v.split(';').next().unwrap_or_default().trim()))
}

fn changed_body(headers: &mut HeaderMap) {
    for name in [header::CONTENT_LENGTH, header::CONTENT_ENCODING, header::ETAG, header::LAST_MODIFIED, header::ACCEPT_RANGES] {
        headers.remove(name);
    }
}

// ---------- text ----------

const ASSETS: &str = "/assets/by-id/";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Rewrite {
    Nothing,
    ConfigJs,
    AssetLinks,
}

/// The answers with links that the server made itself: exports, fonts, thumbnails and the logos of
/// organizations. All others are left alone, because an address in a design, a comment or plugin data
/// belongs to the user: the page would save the loopback address for the whole team.
const LINK_METHODS: [&str; 7] =
    ["export-binfile", "get-job", "download-font", "download-font-family", "create-file-thumbnail", "get-team", "get-teams"];
/// The same for the notifications, which also bring the changes other people make to a design. Quotes
/// inside of a text are escaped, so a text cannot contain this.
const EXPORT_UPDATE: &str = r#""~:type":"~:export-update""#;

impl Rewrite {
    fn of(path: &str) -> Self {
        if path == CONFIG_JS {
            Self::ConfigJs
        } else if path.strip_prefix("/api/").is_some_and(|path| path.starts_with("export") || path.rsplit('/').next().is_some_and(|name| LINK_METHODS.contains(&name))) {
            Self::AssetLinks
        } else {
            Self::Nothing
        }
    }
}

/// Appended to `config.js`, where the server's entrypoint declares `var penpotPublicURI = "https://…"`.
/// With that value the frontend would call the remote origin instead of the proxy. "Copy link" builds
/// on the same setting, so copied text gets the address back that other people can open.
const CONFIG_SHIM: &str = r#"
;(() => {
  const slash = (uri) => uri.replace(/\/*$/, "/");
  const local = location.origin + "/", server = __SERVER__;
  const shared = slash(String(globalThis.penpotPublicURI || server));
  const ws = (uri) => uri.replace(/^http/, "ws");
  for (const name of Object.keys(globalThis)) {
    const uri = globalThis[name];
    if (!/^penpot\w*URI$/.test(name) || typeof uri !== "string") continue;
    for (const base of [server, shared]) {
      if (uri.startsWith(base)) globalThis[name] = local + uri.slice(base.length);
      else if (uri.startsWith(ws(base))) globalThis[name] = ws(local) + uri.slice(ws(base).length);
    }
  }
  globalThis.penpotPublicURI = local;
  const clipboard = globalThis.navigator?.clipboard;
  if (clipboard?.writeText) {
    const write = clipboard.writeText.bind(clipboard);
    clipboard.writeText = (text) => write(String(text).replaceAll(local, shared));
  }
})();
"#;

/// Reads the last active `penpotPublicURI = "…"` without running the script.
fn public_uri(config: &str) -> Option<PublicUri> {
    config.lines().map(str::trim).filter(|line| !line.starts_with("//")).filter_map(|line| {
        let value = line.split_once("penpotPublicURI")?.1.trim_start().strip_prefix('=')?.trim_start();
        let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let written = value[1..].split(quote).next()?;
        Some(PublicUri { url: discovery::normalize(written).ok()?, written: written.trim_end_matches('/').to_owned() })
    }).next_back()
}

/// How much is expanded at once. gzip reaches a ratio of 1000, so one piece may need 16 MiB.
const PIECE: usize = 16 << 10;

/// Replaces fixed texts in a stream, also when a chunk ends in the middle of one.
struct TextFilter {
    gunzip: Option<MultiGzDecoder<Vec<u8>>>,
    /// What to look for, always starting with `http`, and what to write instead.
    replacements: Vec<(String, String)>,
    pending: Vec<u8>,
}

impl TextFilter {
    fn new(gzip: bool, replacements: Vec<(String, String)>) -> Self {
        Self { gunzip: gzip.then(|| MultiGzDecoder::new(vec![])), replacements, pending: vec![] }
    }

    /// `None` marks the end of the text.
    fn next(&mut self, chunk: Option<&[u8]>) -> io::Result<Vec<u8>> {
        match (&mut self.gunzip, chunk) {
            (None, chunk) => self.pending.extend_from_slice(chunk.unwrap_or_default()),
            (Some(gunzip), Some(chunk)) => {
                io::Write::write_all(gunzip, chunk)?;
                io::Write::flush(gunzip)?;
                self.pending.append(gunzip.get_mut());
            }
            (Some(gunzip), None) => {
                gunzip.try_finish()?;
                self.pending.append(gunzip.get_mut());
            }
        }
        let text = std::mem::take(&mut self.pending);
        let mut output = Vec::with_capacity(text.len());
        let mut rest = text.as_slice();
        while let Some(at) = rest.iter().position(|b| *b == b'h') {
            output.extend_from_slice(&rest[..at]);
            rest = &rest[at..];
            if let Some((from, to)) = self.replacements.iter().find(|(from, _)| rest.starts_with(from.as_bytes())) {
                output.extend_from_slice(to.as_bytes());
                rest = &rest[from.len()..];
            } else if chunk.is_some() && self.replacements.iter().any(|(from, _)| from.as_bytes().starts_with(rest)) {
                self.pending = rest.to_vec();
                return Ok(output);
            } else {
                output.push(b'h');
                rest = &rest[1..];
            }
        }
        output.extend_from_slice(rest);
        Ok(output)
    }

    /// Fails when the result is longer than `limit`.
    fn all(mut self, text: &[u8], limit: usize) -> io::Result<Vec<u8>> {
        let mut output = vec![];
        for piece in text.chunks(PIECE).map(Some).chain([None]) {
            output.append(&mut self.next(piece)?);
            if output.len() > limit {
                return Err(io::ErrorKind::FileTooLarge.into());
            }
        }
        Ok(output)
    }

    fn stream(mut self, body: reqwest::Body) -> impl futures_util::Stream<Item = io::Result<Vec<u8>>> + Send + 'static {
        let pieces = |mut chunk: Bytes| {
            stream::iter(std::iter::from_fn(move || (!chunk.is_empty()).then(|| Ok::<_, axum::Error>(Some(chunk.split_to(chunk.len().min(PIECE)))))))
        };
        Body::new(body)
            .into_data_stream()
            .map_ok(pieces)
            .try_flatten()
            .chain(stream::once(async { Ok(None) }))
            .map(move |piece| self.next(piece.map_err(io::Error::other)?.as_deref()))
    }
}

// ---------- WebSocket traffic ----------

/// Copies messages both ways until one side is gone. Pings, pongs and close codes are passed on too.
async fn pump(client: WebSocket, server: WebSocketStream<reqwest::Upgraded>, links: Option<TextFilter>) {
    let (mut to_client, mut from_client) = client.split();
    let (mut to_server, mut from_server) = server.split();
    // Both return whether the side they read from has said goodbye. They keep reading after a close
    // frame, because that is what sends the answer to it.
    let up = async {
        let mut closed = false;
        while let Some(Ok(message)) = from_client.next().await {
            closed |= matches!(message, Message::Close(_));
            if to_server.send(to_tungstenite(message)).await.is_err() && !closed {
                break;
            }
        }
        closed
    };
    let down = async {
        let mut closed = false;
        while let Some(Ok(message)) = from_server.next().await {
            let Some(message) = to_axum(message, links.as_ref()) else { continue };
            closed |= matches!(message, Message::Close(_));
            if to_client.send(message).await.is_err() && !closed {
                break;
            }
        }
        closed
    };
    match select(std::pin::pin!(up), std::pin::pin!(down)).await {
        Either::Left((true, down)) => drop(tokio::time::timeout(CLOSE_GRACE, down).await),
        Either::Right((true, up)) => drop(tokio::time::timeout(CLOSE_GRACE, up).await),
        // A lost connection: returning drops the other one, which its peer sees as a lost connection.
        Either::Left((false, _)) | Either::Right((false, _)) => {}
    }
}

fn to_tungstenite(message: Message) -> tungstenite::Message {
    match message {
        Message::Text(text) => tungstenite::Message::text(text.as_str()),
        Message::Binary(data) => tungstenite::Message::Binary(data),
        Message::Ping(data) => tungstenite::Message::Ping(data),
        Message::Pong(data) => tungstenite::Message::Pong(data),
        Message::Close(frame) => tungstenite::Message::Close(
            frame.map(|f| tungstenite::protocol::CloseFrame { code: f.code.into(), reason: f.reason.as_str().into() }),
        ),
    }
}

fn to_axum(message: tungstenite::Message, links: Option<&TextFilter>) -> Option<Message> {
    Some(match message {
        tungstenite::Message::Text(text) => Message::text(match links {
            Some(links) if text.contains(EXPORT_UPDATE) => links.replacements.iter().fold(text.to_string(), |text, (from, to)| text.replace(from, to)),
            _ => text.to_string(),
        }),
        tungstenite::Message::Binary(data) => Message::Binary(data),
        tungstenite::Message::Ping(data) => Message::Ping(data),
        tungstenite::Message::Pong(data) => Message::Pong(data),
        tungstenite::Message::Close(frame) => Message::Close(frame.map(|f| CloseFrame { code: f.code.into(), reason: f.reason.as_str().into() })),
        // Only produced when writing raw frames.
        tungstenite::Message::Frame(_) => return None,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::{
        extract::ws::Utf8Bytes,
        response::AppendHeaders,
        routing::{any, get, post},
    };
    use reqwest::{Client, RequestBuilder};
    use tokio::sync::{Notify, mpsc};
    use tokio_tungstenite::{MaybeTlsStream, connect_async, connect_async_with_config, tungstenite::client::IntoClientRequest};

    use super::*;

    async fn upstream(router: Router) -> Url {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = Url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap();
        tokio::spawn(async move { axum::serve(listener, router).await });
        url
    }

    /// Answers with what it received: first line, then one line per header.
    async fn echo(request: Request) -> String {
        let headers = request.headers().iter().map(|(k, v)| format!("{k}: {}\n", String::from_utf8_lossy(v.as_bytes())));
        format!("{} {}\n{}", request.method(), request.uri(), headers.collect::<String>())
    }

    fn target(server_url: &Url, headers: &[(&str, &str)]) -> ProxyTarget {
        ProxyTarget { workspace_id: Uuid::new_v4(), server_url: server_url.clone(), custom_headers: headers.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect() }
    }

    /// A workspace window: it entered through the entry URL and holds the guard cookie.
    struct Window {
        http: Client,
        origin: Url,
        cookie: String,
        id: Uuid,
        manager: ProxyManager,
    }

    impl Window {
        async fn open(target: ProxyTarget) -> Self {
            let (id, manager) = (target.workspace_id, ProxyManager::default());
            let handle = manager.ensure(target).await.unwrap();
            let http = Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
            let entered = http.get(handle.entry_url).send().await.unwrap();
            assert_eq!((entered.status().as_u16(), entered.headers()["location"].as_bytes()), (303, &b"/"[..]));
            let cookie = pair(entered.headers()["set-cookie"].to_str().unwrap());
            Self { http, origin: handle.origin, cookie, id, manager }
        }

        fn request(&self, method: Method, path: &str) -> RequestBuilder {
            self.http.request(method, self.url(path)).header("cookie", &self.cookie)
        }

        fn get(&self, path: &str) -> RequestBuilder {
            self.request(Method::GET, path)
        }

        async fn text(&self, path: &str) -> String {
            self.get(path).send().await.unwrap().text().await.unwrap()
        }

        fn url(&self, path: &str) -> String {
            format!("{}{path}", self.origin.as_str().trim_end_matches('/'))
        }

        async fn socket(&self, path: &str) -> std::result::Result<(WebSocketStream<MaybeTlsStream<TcpStream>>, tungstenite::handshake::client::Response), tungstenite::Error> {
            let mut request = self.url(path).replacen("http", "ws", 1).into_client_request().unwrap();
            for (name, value) in [("cookie", self.cookie.as_str()), ("origin", self.origin.as_str().trim_end_matches('/')), ("sec-websocket-protocol", "one, two")] {
                request.headers_mut().insert(name, value.parse().unwrap());
            }
            let config = WebSocketConfig::default().max_frame_size(Some(MAX_WS_MESSAGE));
            connect_async_with_config(request, Some(config), true).await
        }
    }

    fn pair(set_cookie: &str) -> String {
        set_cookie.split(';').next().unwrap().to_owned()
    }

    #[tokio::test]
    async fn requests_look_like_they_were_made_for_the_server() {
        let server = upstream(Router::new().fallback(echo)).await;
        let window = Window::open(target(&server, &[("CF-Access-Client-Secret", "s3cret"), ("Authorization", "Basic gate")])).await;
        let origin = window.origin.as_str().trim_end_matches('/').to_owned();
        let seen = window
            .get("/api/main/methods/get-profile?a=1%2F2&b=%20")
            .header("authorization", "Token from the page")
            .header("origin", &origin)
            .header("referer", format!("{origin}/view?page=2"))
            .header("connection", "x-private")
            .header("x-private", "1")
            .header("te", "trailers")
            .header("accept-encoding", "gzip, br")
            .send().await.unwrap().text().await.unwrap();
        let host = &server[Position::BeforeHost..Position::AfterPort];
        assert!(seen.starts_with("GET /api/main/methods/get-profile?a=1%2F2&b=%20\n"), "{seen}");
        for line in [
            "cf-access-client-secret: s3cret".to_owned(),
            "authorization: Basic gate".into(),
            format!("host: {host}"),
            format!("origin: http://{host}"),
            format!("referer: http://{host}/view?page=2"),
        ] {
            assert!(seen.lines().any(|l| l == line), "{line} in {seen}");
        }
        for absent in ["cookie", "x-private", "te:", "connection", "from the page", "transfer-encoding"] {
            assert!(!seen.contains(absent), "{absent} in {seen}");
        }
        // Other origins (SSO pages, plugins) are not disguised.
        assert!(window.get("/x").header("origin", "https://plugin.example").send().await.unwrap().text().await.unwrap().contains("origin: https://plugin.example"));
        // A path cannot choose another host.
        assert!(window.text("//evil.example/x").await.starts_with("GET //evil.example/x\n"));
        assert!(window.text("/assets/by-id/1").await.contains("cf-access-client-secret"));
    }

    #[tokio::test]
    async fn nothing_is_forwarded_without_the_guard_cookie() {
        let hits = Arc::new(AtomicUsize::new(0));
        let server = upstream(Router::new().fallback({
            let hits = hits.clone();
            async move || {
                hits.fetch_add(1, Ordering::SeqCst);
            }
        })).await;
        let window = Window::open(target(&server, &[("x-key", "s3cret")])).await;
        for path in ["/", "/api/main/methods/get-profile", "/js/config.js", NOTIFICATIONS] {
            assert_eq!(window.http.get(window.url(path)).send().await.unwrap().status(), 401);
        }
        assert_eq!(window.get("/").header("host", "evil.example").send().await.unwrap().status(), 421);
        assert_eq!(hits.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn pages_of_other_programs_cannot_act() {
        let server = upstream(Router::new().route("/ws/notifications", any(socket)).fallback(echo)).await;
        let window = Window::open(target(&server, &[])).await;
        let own = window.origin.as_str().trim_end_matches('/').to_owned();
        let foreign = [("sec-fetch-site", "same-site"), ("sec-fetch-site", "cross-site"), ("origin", "http://127.0.0.1:4400"), ("origin", "null")];
        let status = async |method: &Method, path: &str, headers: &[(&str, &str)]| {
            let request = headers.iter().fold(window.request(method.clone(), path), |request, (name, value)| request.header(*name, *value));
            request.send().await.unwrap().status().as_u16()
        };
        for header in foreign {
            // The server decodes and shortens paths in its own way, so writing is refused on all of them.
            for path in ["/api/main/methods/update-file", "//api/main/methods/update-file", "/%61pi/x", "/mcp/stream", "/"] {
                assert_eq!(status(&Method::POST, path, &[header]).await, 403, "{header:?} {path}");
            }
            assert_eq!(status(&Method::GET, "/api/main/methods/get-profile", &[header]).await, 403, "{header:?}");
            for path in ["/", "/api/auth/oidc/callback?code=1"] {
                assert_eq!(status(&Method::GET, path, &[header, ("sec-fetch-mode", "navigate")]).await, 200, "{header:?} {path}");
            }
        }
        for header in [("origin", own.as_str()), ("sec-fetch-site", "same-origin")] {
            assert_eq!(status(&Method::POST, "/api/main/methods/update-file", &[header]).await, 200);
        }
        // A form on a page that hides its address.
        assert_eq!(status(&Method::POST, "/oauth2/sign_in", &[("origin", "null"), ("sec-fetch-site", "same-origin")]).await, 200);

        let mut other_page = window.url(NOTIFICATIONS).replacen("http", "ws", 1).into_client_request().unwrap();
        for (name, value) in [("cookie", window.cookie.as_str()), ("origin", "http://127.0.0.1:4400")] {
            other_page.headers_mut().insert(name, value.parse().unwrap());
        }
        let Err(tungstenite::Error::Http(denied)) = connect_async(other_page).await else { panic!("accepted") };
        assert_eq!(denied.status(), 403);
        assert!(window.socket(NOTIFICATIONS).await.is_ok());
    }

    #[tokio::test]
    async fn two_workspaces_do_not_mix() {
        let servers = [upstream(Router::new().fallback(echo)).await, upstream(Router::new().fallback(echo)).await];
        let manager = ProxyManager::default();
        let http = Client::new();
        let mut cookies = vec![];
        let targets = [target(&servers[0], &[("x-key", "alpha")]), target(&servers[1], &[("x-key", "beta")])];
        let handles = [manager.ensure(targets[0].clone()).await.unwrap(), manager.ensure(targets[1].clone()).await.unwrap()];
        assert_ne!(handles[0].origin, handles[1].origin);
        for handle in &handles {
            let entered = Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap().get(handle.entry_url.clone()).send().await.unwrap();
            cookies.push(pair(entered.headers()["set-cookie"].to_str().unwrap()));
        }
        for (mine, other, key, foreign) in [(0, 1, "alpha", "beta"), (1, 0, "beta", "alpha")] {
            let seen = http.get(handles[mine].origin.clone()).header("cookie", &cookies[mine]).send().await.unwrap().text().await.unwrap();
            assert!(seen.contains(&format!("x-key: {key}")) && seen.contains(&format!("host: {}", &servers[mine][Position::BeforeHost..Position::AfterPort])) && !seen.contains(foreign), "{seen}");
            assert_eq!(http.get(handles[mine].origin.clone()).header("cookie", &cookies[other]).send().await.unwrap().status(), 401);
        }
        manager.stop(targets[0].workspace_id);
        assert!(http.get(handles[1].origin.clone()).header("cookie", &cookies[1]).send().await.unwrap().status().is_success());
    }

    #[tokio::test]
    async fn sessions_survive_the_change_of_host() {
        let set = [
            "__Host-auth=one; Path=/; Secure; HttpOnly; SameSite=None; Partitioned",
            "__Secure-gate=two=2; Domain=.example.com; Path=/penpot/api; Secure; Max-Age=60",
            "auth-token=three; Path=/; SameSite=Strict",
            "elsewhere=4; Path=/other",
            "studio_guard=evil; Path=/",
        ];
        let router = Router::new()
            .route("/penpot/login", get(async move || AppendHeaders(set.map(|cookie| ("set-cookie", cookie)))))
            .fallback(echo);
        let mut server = upstream(router).await;
        server.set_path("/penpot/");
        let mut workspace = target(&server, &[]);
        let window = Window::open(workspace.clone()).await;
        let answer = window.get("/login").send().await.unwrap();
        let got: Vec<_> = answer.headers().get_all("set-cookie").iter().map(|v| v.to_str().unwrap().to_owned()).collect();
        let tag = got[0].split("__Host-").next().unwrap().to_owned();
        assert!(tag.starts_with("studio-") && tag.len() == 16, "{tag}");
        assert_eq!(got, [
            format!("{tag}__Host-auth=one; Path=/; HttpOnly; SameSite=Lax"),
            format!("{tag}__Secure-gate=two=2; Path=/api; Max-Age=60"),
            format!("{tag}auth-token=three; Path=/; SameSite=Strict"),
            format!("{tag}studio_guard=evil; Path=/"),
        ]);

        let jar = got.iter().map(|c| pair(c)).collect::<Vec<_>>().join("; ");
        let sent = |window: &Window| window.http.get(window.url("/x")).header("cookie", format!("theme=dark; {jar}; {}", window.cookie));
        let seen = sent(&window).send().await.unwrap().text().await.unwrap();
        assert!(seen.contains("cookie: theme=dark; __Host-auth=one; __Secure-gate=two=2; auth-token=three; studio_guard=evil\n"), "{seen}");

        // The same browser profile, after the workspace was pointed at another server.
        workspace.server_url = upstream(Router::new().fallback(echo)).await;
        let seen = sent(&Window::open(workspace).await).send().await.unwrap().text().await.unwrap();
        assert!(seen.contains("cookie: theme=dark\n"), "{seen}");
    }

    #[tokio::test]
    async fn a_large_upload_is_streamed() {
        const SIZE: usize = 350 << 20;
        const CHUNK: usize = 1 << 20;
        let go = Arc::new(Notify::new());
        let (started, mut has_started) = mpsc::channel(1);
        let receive = {
            let go = go.clone();
            async move |headers: HeaderMap, body: Body| {
                let mut body = body.into_data_stream();
                let mut total = body.next().await.unwrap().unwrap().len();
                started.send(()).await.unwrap();
                go.notified().await;
                while let Some(chunk) = body.next().await {
                    total += chunk.unwrap().len();
                }
                format!("{total} {}", headers["content-length"].to_str().unwrap())
            }
        };
        let server = upstream(Router::new().route("/api/upload", post(receive))).await;
        let window = Window::open(target(&server, &[])).await;
        let produced = Arc::new(AtomicUsize::new(0));
        let chunk = Bytes::from(vec![7u8; CHUNK]);
        let body = stream::iter(0..SIZE / CHUNK).map({
            let produced = produced.clone();
            move |_| { produced.fetch_add(CHUNK, Ordering::SeqCst); Ok::<_, io::Error>(chunk.clone()) }
        });
        let request = window.request(Method::POST, "/api/upload").header("content-length", SIZE).body(reqwest::Body::wrap_stream(body));
        let upload = tokio::spawn(request.send());
        has_started.recv().await.unwrap();
        tokio::time::sleep(Duration::from_millis(500)).await;
        // The server does not read, so only socket buffers can have been filled.
        let held = produced.load(Ordering::SeqCst);
        assert!(held < 48 << 20, "{held} bytes were taken while the server was not reading");
        go.notify_one();
        assert_eq!(upload.await.unwrap().unwrap().text().await.unwrap(), format!("{SIZE} {SIZE}"));
    }

    #[tokio::test]
    async fn events_arrive_while_the_answer_is_still_open() {
        let (sender, receiver) = mpsc::channel::<std::result::Result<String, io::Error>>(1);
        let receiver = Arc::new(Mutex::new(Some(receiver)));
        let events = async move || {
            let receiver = receiver.lock().unwrap().take().unwrap();
            let body = stream::unfold(receiver, async |mut r| r.recv().await.map(|m| (m, r)));
            ([("content-type", "text/event-stream")], Body::from_stream(body))
        };
        let server = upstream(Router::new().route("/api/main/methods/export-binfile", get(events))).await;
        let window = Window::open(target(&server, &[])).await;
        sender.send(Ok("event: progress\n\n".into())).await.unwrap();
        let mut answer = window.get("/api/main/methods/export-binfile").send().await.unwrap();
        assert_eq!(answer.chunk().await.unwrap().unwrap(), "event: progress\n\n");
        // An event may end in the middle of an address.
        sender.send(Ok(format!("data: {server}ass"))).await.unwrap();
        assert_eq!(answer.chunk().await.unwrap().unwrap(), "data: ");
        sender.send(Ok("ets/by-id/7\n\n".into())).await.unwrap();
        assert_eq!(answer.chunk().await.unwrap().unwrap(), format!("{}assets/by-id/7\n\n", window.origin));
        drop(sender);
        assert_eq!(answer.chunk().await.unwrap(), None);
    }

    fn gzip(text: &str) -> Vec<u8> {
        let mut encoder = flate2::write::GzEncoder::new(vec![], flate2::Compression::best());
        io::Write::write_all(&mut encoder, text.as_bytes()).unwrap();
        encoder.finish().unwrap()
    }

    #[tokio::test]
    async fn bodies_match_their_encoding() {
        let text = |server: &str| format!(r#"["^ ","~:uri","~r{server}/assets/by-id/1","~:note","{server}/view and {server}//assets/by-id/2"]"#);
        let api = async move |State(server): State<String>| {
            ([("content-type", "application/transit+json"), ("content-encoding", "gzip")], gzip(&text(&server)))
        };
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let server = format!("http://{}", listener.local_addr().unwrap());
        let router = Router::new()
            .route("/api/main/methods/{name}", get(api))
            .route("/api/blob", get(async || ([("content-type", "application/zip"), ("content-encoding", "gzip")], gzip("zip"))))
            .route("/js/main.js", get(async |headers: HeaderMap| {
                assert_eq!(headers["accept-encoding"], "gzip, br");
                ([("content-type", "text/javascript"), ("content-encoding", "br"), ("etag", "\"1\"")], "not really brotli")
            }))
            .with_state(server.clone());
        tokio::spawn(async move { axum::serve(listener, router).await });
        let window = Window::open(target(&Url::parse(&server).unwrap(), &[])).await;
        let get = async |path: &str| window.get(path).header("accept-encoding", "gzip, br").send().await.unwrap();

        let script = get("/js/main.js").await;
        assert_eq!((script.headers()["content-encoding"].to_str().unwrap(), script.headers()["etag"].to_str().unwrap()), ("br", "\"1\""));
        assert_eq!(script.headers()["content-length"], "17");
        assert_eq!(script.text().await.unwrap(), "not really brotli");
        let blob = get("/api/blob").await;
        assert_eq!((blob.headers()["content-encoding"].clone(), blob.bytes().await.unwrap()), (HeaderValue::from_static("gzip"), gzip("zip").into()));
        // A design is not changed: the page would save the loopback address for everybody.
        for method in ["get-file", "get-file-fragment", "get-page", "get-comments", "update-file", "get-view-only-bundle"] {
            let design = get(&format!("/api/main/methods/{method}")).await;
            assert_eq!((design.headers()["content-encoding"].clone(), design.bytes().await.unwrap()), (HeaderValue::from_static("gzip"), gzip(&text(&server)).into()));
        }
        let job = get("/api/main/methods/get-job").await;
        assert!(!job.headers().contains_key("content-encoding"));
        let local = window.url("");
        assert_eq!(job.text().await.unwrap(), format!(r#"["^ ","~:uri","~r{local}/assets/by-id/1","~:note","{server}/view and {local}/assets/by-id/2"]"#));
    }

    #[test]
    fn replacing_does_not_depend_on_the_chunks() {
        let text = "h https://a.example/assets/by-id/1 http https://a.example/asse https://a.example//assets/by-id/2 https://a.exam";
        let filter = || TextFilter::new(false, vec![("https://a.example/assets/by-id/".into(), "[L]".into()), ("https://a.example//assets/by-id/".into(), "[L]".into())]);
        let expected = "h [L]1 http https://a.example/asse [L]2 https://a.exam";
        for size in 1..text.len() {
            let mut filter = filter();
            let mut output: Vec<u8> = text.as_bytes().chunks(size).flat_map(|c| filter.next(Some(c)).unwrap()).collect();
            output.extend(filter.next(None).unwrap());
            assert_eq!(String::from_utf8(output).unwrap(), expected, "chunks of {size}");
        }
        assert!(TextFilter::new(true, vec![]).all(b"not gzip", 100).is_err());
    }

    #[tokio::test]
    async fn small_files_that_expand_to_huge_ones() {
        let limit = |text: &str| TextFilter::new(true, vec![]).all(&gzip(text), 1000);
        assert_eq!(limit(&"h".repeat(1000)).unwrap().len(), 1000);
        assert_eq!(limit(&"h".repeat(1001)).unwrap_err().kind(), io::ErrorKind::FileTooLarge);

        const SIZE: usize = 64 << 20;
        let bomb = Bytes::from(gzip(&"0".repeat(SIZE)));
        assert!(bomb.len() < MAX_CONFIG_JS);
        // The answer to an export has no limit, but is expanded in pieces while the page reads it.
        let mut expanded = std::pin::pin!(TextFilter::new(true, vec![]).stream(reqwest::Body::from(bomb.clone())));
        let mut total = 0;
        while let Some(piece) = expanded.next().await {
            let piece = piece.unwrap();
            assert!(piece.len() <= 1100 * PIECE, "{}", piece.len());
            total += piece.len();
        }
        assert_eq!(total, SIZE);

        let config = async move || ([("content-type", "text/javascript"), ("content-encoding", "gzip")], bomb.clone());
        let window = Window::open(target(&upstream(Router::new().route(CONFIG_JS, get(config))).await, &[])).await;
        assert_eq!(window.get(CONFIG_JS).header("accept-encoding", "gzip").send().await.unwrap().status(), 502);
    }

    #[test]
    fn links_in_the_spelling_of_the_administrator() {
        let server = Url::parse("http://penpot:8080/").unwrap();
        let proxy = Proxy::new(&target(&server, &[]), Url::parse("http://127.0.0.1:42000/").unwrap()).unwrap();
        for written in ["https://Design.Example.com", "https://design.example.com:443/", "https://design.example.com/Penpot/", "http://penpot:8080", "HTTPS://design.example.com"] {
            proxy.local_config(format!("var penpotPublicURI = \"{written}\";").into_bytes());
            let base = written.trim_end_matches('/');
            let link = format!(r#"{{"uri":"{base}/assets/by-id/1","text":"{}"}}"#, format!("{base}//assets/by-id/2").replace('/', "\\/"));
            let local = String::from_utf8(proxy.asset_links(false).all(link.as_bytes(), 1000).unwrap()).unwrap();
            if written.starts_with("http") {
                assert_eq!(local, r#"{"uri":"http://127.0.0.1:42000/assets/by-id/1","text":"http:\/\/127.0.0.1:42000\/assets\/by-id\/2"}"#, "{written}");
            } else {
                assert_eq!(local, link);
            }
        }
    }

    #[tokio::test]
    async fn a_base_path_and_redirects() {
        let router = Router::new()
            .route("/penpot/go", get(async |request: Request| {
                let to = request.uri().query().unwrap().replace("%20", " ").replace("%23", "#").replace("HOST", request.headers()["host"].to_str().unwrap());
                (StatusCode::FOUND, [("location", to)])
            }))
            .fallback(echo);
        let mut server = upstream(router).await;
        server.set_path("/penpot/");
        let window = Window::open(target(&server, &[])).await;
        assert!(window.text("/").await.starts_with("GET /penpot/\n"));
        assert!(window.text("/api/x?y").await.starts_with("GET /penpot/api/x?y\n"));
        let referer = window.get("/x").header("referer", window.url("/a")).send().await.unwrap().text().await.unwrap();
        assert!(referer.contains(&format!("referer: {server}a\n")), "{referer}");

        let host = server[..Position::AfterPort].to_owned();
        for (location, expected) in [
            ("http://HOST/penpot/?screen=dashboard%23x".to_owned(), window.url("/?screen=dashboard#x")),
            ("http://HOST/penpot".into(), window.url("/")),
            ("/penpot/404".into(), window.url("/404")),
            ("%20/penpot/404".into(), window.url("/404")),
            ("next".into(), window.url("/next")),
            // Outside of the base path only the real address is right.
            ("/login".into(), format!("{host}/login")),
            ("/penpotato".into(), format!("{host}/penpotato")),
            ("https://sso.example/authorize?x=1".into(), "https://sso.example/authorize?x=1".into()),
            // Must not turn into a link to another host.
            ("http://HOST/penpot//evil.example/".into(), window.url("//evil.example/")),
        ] {
            let answer = window.get(&format!("/go?{location}")).send().await.unwrap();
            assert_eq!(answer.status(), 302);
            assert_eq!(answer.headers()["location"], expected.as_str(), "{location}");
        }
    }

    #[test]
    fn paths_stay_below_the_base() {
        let proxy = |url: &str| Proxy::new(&target(&Url::parse(url).unwrap(), &[]), Url::parse("http://127.0.0.1:42000/").unwrap()).unwrap();
        let base = proxy("https://host.example/penpot");
        assert_eq!(base.remote_url("/api/x%2Fy", Some("a=b c")).unwrap().as_str(), "https://host.example/penpot/api/x%2Fy?a=b%20c");
        assert_eq!(base.remote_url("/../admin", None), None);
        assert_eq!(base.remote_url("/%2e%2e/admin", None), None);
        assert_eq!(proxy("https://host.example").remote_url("//evil.example", None).unwrap().host_str(), Some("host.example"));
        assert!(Proxy::new(&target(&Url::parse("ftp://host.example/").unwrap(), &[]), base.origin.clone()).is_err());
    }

    #[tokio::test]
    async fn config_js_points_at_the_proxy() {
        let config = async |headers: HeaderMap| {
            assert!(!headers.contains_key("if-none-match") && !headers.contains_key("range"));
            let text = "// Frontend configuration\n//var penpotPublicURI = \"http://comment.example\";\nvar penpotPublicURI = \"http://old.example\";\nvar penpotPublicURI = \"https://design.example.com\";";
            ([("content-type", "text/javascript"), ("content-encoding", "gzip"), ("etag", "\"1\"")], gzip(text))
        };
        let server = upstream(Router::new()
            .route("/js/config.js", get(config))
            .route("/api/main/methods/get-job", get(async || ([("content-type", "application/json")], r#"{"uri":"https:\/\/design.example.com\/assets\/by-id\/1"}"#)))
            .route("/api/login", get(async || (StatusCode::FOUND, [("location", "https://design.example.com/?screen=dashboard")])))).await;
        let window = Window::open(target(&server, &[])).await;
        assert!(window.text("/api/main/methods/get-job").await.contains("design.example.com"), "not known yet");
        let login = Url::parse("https://design.example.com/api/auth/oidc/callback?code=a%2Fb&state=c").unwrap();
        assert_eq!(window.manager.local_url(window.id, &login), None);

        let answer = window.get("/js/config.js?version=1").header("accept-encoding", "gzip").header("if-none-match", "\"1\"").header("range", "bytes=0-5").send().await.unwrap();
        assert_eq!(answer.headers()["cache-control"], "no-store");
        assert!(["etag", "content-encoding"].iter().all(|name| !answer.headers().contains_key(*name)));
        let script = answer.text().await.unwrap();
        assert!(script.starts_with("// Frontend configuration\n") && script.contains("globalThis.penpotPublicURI = local;"), "{script}");
        assert!(script.contains(&format!("server = \"{server}\";")), "{script}");

        // From now on the public address counts as the server as well.
        assert_eq!(window.text("/api/main/methods/get-job").await, format!(r#"{{"uri":"{}assets\/by-id\/1"}}"#, window.origin.as_str().replace('/', "\\/")));
        assert_eq!(window.get("/api/login").send().await.unwrap().headers()["location"], format!("{}?screen=dashboard", window.origin).as_str());
        let inside = window.manager.local_url(window.id, &login).unwrap();
        assert_eq!(inside.as_str(), format!("{}api/auth/oidc/callback?code=a%2Fb&state=c", window.origin));
        assert_eq!(window.manager.local_url(window.id, &server.join("/x").unwrap()).unwrap().as_str(), format!("{}x", window.origin));
        assert_eq!(window.manager.local_url(window.id, &Url::parse("https://login.example.com/").unwrap()), None);
        window.manager.stop(window.id);
        assert_eq!(window.manager.local_url(window.id, &login), None);
    }

    #[tokio::test]
    async fn host_policies_do_not_reach_the_loopback_origin() {
        let headers = async || {
            [
                ("strict-transport-security", "max-age=31536000"),
                ("alt-svc", "h3=\":443\""),
                ("clear-site-data", "\"cookies\""),
                ("x-frame-options", "SAMEORIGIN"),
                ("content-security-policy", "default-src 'self'; connect-src 'self' wss://127.0.0.1; img-src https: data:; script-src 'nonce-a' https://cdn.example; upgrade-insecure-requests"),
            ]
        };
        let server = upstream(Router::new().route("/", get(headers))).await;
        let window = Window::open(target(&server, &[])).await;
        let answer = window.get("/").send().await.unwrap();
        for gone in ["strict-transport-security", "alt-svc", "clear-site-data"] {
            assert!(!answer.headers().contains_key(gone), "{gone}");
        }
        assert_eq!(answer.headers()["x-frame-options"], "SAMEORIGIN");
        let host = &window.origin[Position::BeforeHost..Position::AfterPort];
        assert_eq!(answer.headers()["content-security-policy"], format!(
            "default-src 'self'; connect-src 'self' wss://127.0.0.1 http://{host} ws://{host}; img-src https: data: http://{host} ws://{host}; script-src 'nonce-a' https://cdn.example"
        ).as_str());
    }

    /// Sends the handshake it received as the first message, then echoes. "bye" makes it close.
    async fn socket(upgrade: WebSocketUpgrade, request: Request) -> Response {
        let seen = echo(request).await;
        let mut answer = upgrade.protocols(["two"]).max_frame_size(MAX_WS_MESSAGE).on_upgrade(async move |mut socket| {
            socket.send(Message::text(seen)).await.unwrap();
            while let Some(Ok(message)) = socket.recv().await {
                match message {
                    Message::Text(text) if text == "bye" => {
                        let _ = socket.send(Message::Close(Some(CloseFrame { code: 4001, reason: Utf8Bytes::from_static("done") }))).await;
                    }
                    Message::Ping(_) | Message::Pong(_) => {}
                    Message::Close(frame) => drop(socket.send(Message::text(format!("{frame:?}"))).await),
                    message => socket.send(message).await.unwrap(),
                }
            }
        });
        answer.headers_mut().append("set-cookie", "__Host-ws=1; Secure; Path=/".parse().unwrap());
        answer
    }

    #[tokio::test]
    async fn websockets() {
        use tungstenite::Message as Ws;
        let router = Router::new()
            .route("/penpot/ws/notifications", any(socket))
            .route("/penpot/mcp/ws", any(socket))
            .route("/penpot/ws/denied", get(async || (StatusCode::FORBIDDEN, "no")));
        let mut server = upstream(router).await;
        server.set_path("/penpot/");
        let window = Window::open(target(&server, &[("x-key", "s3cret")])).await;
        let origin = server[..Position::AfterPort].to_owned();

        for path in ["/ws/notifications?session-id=1", "/mcp/ws"] {
            let (mut ws, answer) = window.socket(path).await.unwrap();
            assert_eq!(answer.headers()["sec-websocket-protocol"], "two");
            assert!(answer.headers()["set-cookie"].to_str().unwrap().ends_with("__Host-ws=1; Path=/"));
            let seen = ws.next().await.unwrap().unwrap().into_text().unwrap();
            assert!(seen.starts_with(&format!("GET /penpot{path}\n")), "{seen}");
            for line in ["x-key: s3cret".to_owned(), format!("origin: {origin}"), "sec-websocket-protocol: one, two".into()] {
                assert!(seen.lines().any(|l| l == line), "{line} in {seen}");
            }
            assert!(!seen.contains("cookie") && !seen.contains("studio"), "{seen}");

            ws.send(Ws::binary(vec![1, 2, 3])).await.unwrap();
            assert_eq!(ws.next().await.unwrap().unwrap(), Ws::binary(vec![1, 2, 3]));
            ws.send(Ws::Ping(Bytes::from_static(b"beat"))).await.unwrap();
            assert_eq!(ws.next().await.unwrap().unwrap(), Ws::Pong(Bytes::from_static(b"beat")));
            // Larger than the default frame limit of the library.
            let large = "x".repeat(20 << 20);
            ws.send(Ws::text(large.clone())).await.unwrap();
            loop {
                match ws.next().await.unwrap().unwrap() {
                    Ws::Pong(_) => {}
                    message => break assert!(message.into_text().unwrap() == large.as_str()),
                }
            }
            for (kind, translated) in [("export-update", path != "/mcp/ws"), ("file-change", false), ("library-change", false)] {
                let message = |base: &Url| format!(r#"{{"~:type":"~:{kind}","~:resource-uri":"{base}assets/by-id/1","~:text":"\"~:type\":\"~:export-update\""}}"#);
                ws.send(Ws::text(message(&server))).await.unwrap();
                let got = ws.next().await.unwrap().unwrap().into_text().unwrap();
                assert_eq!(got.as_str(), message(if translated { &window.origin } else { &server }));
            }

            ws.send(Ws::text("bye")).await.unwrap();
            let Ws::Close(Some(frame)) = ws.next().await.unwrap().unwrap() else { panic!("no close frame") };
            assert_eq!((u16::from(frame.code), frame.reason.as_str()), (4001, "done"));
            assert!(ws.next().await.is_none());
        }

        let Err(tungstenite::Error::Http(denied)) = window.socket("/ws/denied").await else { panic!("accepted") };
        assert_eq!(denied.status(), 403);
        let mut without_cookie = window.url(NOTIFICATIONS).replacen("http", "ws", 1).into_client_request().unwrap();
        without_cookie.headers_mut().insert("origin", "https://evil.example".parse().unwrap());
        let Err(tungstenite::Error::Http(denied)) = connect_async(without_cookie).await else { panic!("accepted") };
        assert_eq!(denied.status(), 401);
    }

    #[tokio::test]
    async fn the_close_code_of_the_page_reaches_the_server() {
        let (sender, mut receiver) = mpsc::unbounded_channel();
        let listen = async move |upgrade: WebSocketUpgrade| {
            upgrade.protocols(["two"]).on_upgrade(async move |mut socket| {
                while let Some(message) = socket.recv().await {
                    if let Ok(Message::Close(frame)) = message {
                        let _ = sender.send(frame.map(|f| (f.code, f.reason.to_string())));
                    }
                }
                let _ = sender.send(None);
            })
        };
        let window = Window::open(target(&upstream(Router::new().route("/ws", any(listen))).await, &[])).await;
        let (mut ws, _) = window.socket("/ws").await.unwrap();
        ws.close(Some(tungstenite::protocol::CloseFrame { code: 1001.into(), reason: "leaving".into() })).await.unwrap();
        assert_eq!(receiver.recv().await.unwrap(), Some((1001, "leaving".into())));
        assert_eq!(receiver.recv().await.unwrap(), None);
        // A lost page, for example a crashed WebView, ends the upstream connection as well.
        let (ws, _) = window.socket("/ws").await.unwrap();
        drop(ws);
        assert_eq!(tokio::time::timeout(Duration::from_secs(5), receiver.recv()).await.unwrap().unwrap(), None);
    }

    #[tokio::test]
    async fn a_server_that_is_down() {
        let free = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let server = Url::parse(&format!("http://{}/", free.local_addr().unwrap())).unwrap();
        drop(free);
        let window = Window::open(target(&server, &[("x-key", "s3cret")])).await;
        let data = window.get("/api/x?token=t0ken").send().await.unwrap();
        assert_eq!((data.status().as_u16(), data.headers()["content-type"].to_str().unwrap()), (502, "text/plain; charset=utf-8"));
        let page = window.get("/").header("accept", "text/html,*/*").send().await.unwrap();
        assert_eq!((page.status().as_u16(), page.headers()["cache-control"].to_str().unwrap()), (502, "no-store"));
        let (data, page) = (data.text().await.unwrap(), page.text().await.unwrap());
        assert!(data.contains("cannot be reached") && page.contains("Try again"));
        assert!(!(data + &page).contains("s3cret"));
        let Err(tungstenite::Error::Http(socket)) = window.socket("/ws/notifications").await else { panic!("accepted") };
        assert_eq!(socket.status(), 502);
    }

    #[tokio::test]
    async fn a_server_that_does_not_answer() {
        // Accepts connections (the kernel does), but never says a word in the TLS handshake.
        let silent = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let server = Url::parse(&format!("https://{}/", silent.local_addr().unwrap())).unwrap();
        let window = Window::open(target(&server, &[])).await;
        let answer = window.get("/").send().await.unwrap();
        assert_eq!(answer.status(), 504);
        assert!(answer.text().await.unwrap().contains("in time"));
    }

    #[test]
    fn header_values_stay_out_of_messages() {
        let url = Url::parse("https://host.example/").unwrap();
        let secret = target(&url, &[("x-key", "s3cret")]);
        assert!(!format!("{secret:?}").contains("s3cret") && format!("{secret:?}").contains("x-key"));
        let proxy = Proxy::new(&secret, url.clone()).unwrap();
        assert!(!format!("{:?}", proxy.request_headers(&HeaderMap::new())).contains("s3cret"));
        let error = Proxy::new(&target(&url, &[("x-key", "s3cret\n")]), url).err().unwrap().to_string();
        assert!(error.contains("x-key") && !error.contains("s3cret"), "{error}");
    }

    #[tokio::test]
    async fn one_instance_per_workspace() {
        let server = upstream(Router::new().route("/ws", any(socket)).fallback(echo)).await;
        let manager = Arc::new(ProxyManager::default());
        let first = target(&server, &[("x-key", "one")]);
        let id = first.workspace_id;
        let starts = (0..8).map(|_| { let (m, t) = (manager.clone(), first.clone()); tokio::spawn(async move { m.ensure(t).await.unwrap() }) });
        let handles = futures_util::future::join_all(starts).await;
        let handle = handles[0].as_ref().unwrap().clone();
        assert!(handles.iter().all(|h| h.as_ref().unwrap().entry_url == handle.entry_url), "concurrent callers share one instance");
        assert_eq!(handle.origin.port(), Some(preferred_port(id)));

        // Opening the window again renews the clients, which does not disturb what is open.
        let http = Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
        let cookie = pair(http.get(handle.entry_url.clone()).send().await.unwrap().headers()["set-cookie"].to_str().unwrap());
        let mut socket = handle.origin.join("ws").unwrap().as_str().replacen("http", "ws", 1).into_client_request().unwrap();
        socket.headers_mut().insert("cookie", cookie.parse().unwrap());
        let (mut ws, _) = connect_async(socket).await.unwrap();
        ws.next().await.unwrap().unwrap();
        assert_eq!(manager.ensure(first.clone()).await.unwrap().entry_url, handle.entry_url);
        ws.send(tungstenite::Message::text("still here")).await.unwrap();
        assert_eq!(ws.next().await.unwrap().unwrap().into_text().unwrap(), "still here");
        assert_eq!(http.get(handle.origin.clone()).header("cookie", &cookie).send().await.unwrap().status(), 200);

        // New headers: a new instance with a new secret, on the same origin.
        let second = ProxyTarget { custom_headers: [("x-key".into(), "two".into())].into(), ..first };
        let changed = manager.ensure(second.clone()).await.unwrap();
        assert_eq!(changed.origin, handle.origin);
        assert_ne!(changed.entry_url, handle.entry_url);
        assert_eq!(Client::new().get(handle.entry_url).send().await.unwrap().status(), 403);

        manager.stop(id);
        let again = manager.ensure(second).await.unwrap();
        assert_eq!(again.origin, handle.origin, "the port is free again");
    }

    #[tokio::test]
    async fn stop_ends_open_connections() {
        let open = Arc::new(Notify::new());
        let ended = Arc::new(Notify::new());
        struct OnDrop(Arc<Notify>);
        impl Drop for OnDrop {
            fn drop(&mut self) {
                self.0.notify_one();
            }
        }
        let hang = {
            let (open, ended) = (open.clone(), ended.clone());
            async move || {
                let _ended = OnDrop(ended);
                open.notify_one();
                std::future::pending::<()>().await
            }
        };
        let server = upstream(Router::new().route("/hang", get(hang)).route("/ws", any(socket))).await;
        let window = Window::open(target(&server, &[])).await;
        let (mut ws, _) = window.socket("/ws").await.unwrap();
        ws.next().await.unwrap().unwrap();
        let waiting = tokio::spawn(window.get("/hang").send());
        open.notified().await;

        let id = window.id;
        window.manager.stop(id);
        let quick = Duration::from_secs(3);
        assert!(tokio::time::timeout(quick, waiting).await.unwrap().unwrap().is_err());
        tokio::time::timeout(quick, ended.notified()).await.expect("the request to the server is cancelled");
        assert!(tokio::time::timeout(quick, ws.next()).await.unwrap().is_none_or(|m| m.is_err()));
        assert!(window.get("/").send().await.is_err(), "nobody listens any more");
        window.manager.stop(id);
        window.manager.stop(Uuid::new_v4());
    }
}
