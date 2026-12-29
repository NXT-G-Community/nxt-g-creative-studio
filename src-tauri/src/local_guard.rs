//! Access control for the loopback HTTP servers (reverse proxy and offline engine).
//!
//! Any program on this computer, and any website through DNS rebinding, can reach a loopback port.
//! Both servers can act as the signed-in user, so every request must carry a cookie that only the
//! workspace window received, and must use a loopback `Host`.
//!
//! Browsers do not separate cookies by port. A page that the window loads from another port of
//! 127.0.0.1, for example a plugin under development, therefore sends the cookie to that program and
//! can send requests here. Both servers refuse such requests from a page, but the program itself then
//! knows the secret. Only a host name of its own for each server would prevent that.
use std::sync::Arc;

use axum::{
    Router,
    extract::{Query, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Redirect, Response},
    routing::get,
};
use rand::Rng;
use serde::Deserialize;
use subtle::ConstantTimeEq;
use tokio::net::TcpListener;
use url::{Position, Url};

pub const COOKIE: &str = "studio_guard";
pub const ENTER_PATH: &str = "/__studio/enter";

/// A random secret, valid for one run of the application.
#[derive(Clone)]
pub struct Guard {
    secret: Arc<str>,
}

impl Default for Guard {
    fn default() -> Self {
        Self::new()
    }
}

impl Guard {
    pub fn new() -> Self {
        Self { secret: random_token().into() }
    }

    /// First URL for the window: it exchanges the secret for an `HttpOnly` cookie, then redirects to `next`.
    pub fn entry_url(&self, origin: &Url, next: &str) -> Url {
        let mut url = origin.join(ENTER_PATH).expect("constant path");
        url.query_pairs_mut().append_pair("k", &self.secret).append_pair("next", next);
        url
    }

    /// Wraps `router` so that nothing in it is reachable without the cookie.
    pub fn protect(&self, router: Router) -> Router {
        let enter = Router::new().route(ENTER_PATH, get(enter)).with_state(self.clone());
        router
            .layer(middleware::from_fn_with_state(self.clone(), require_cookie))
            .merge(enter)
            .layer(middleware::from_fn(require_loopback_host))
    }

    fn accepts(&self, given: &str) -> bool {
        bool::from(given.as_bytes().ct_eq(self.secret.as_bytes()))
    }
}

/// 256 bits, URL-safe.
pub fn random_token() -> String {
    use base64::Engine as _;
    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

#[derive(Deserialize)]
struct Enter {
    k: String,
    #[serde(default)]
    next: String,
}

async fn enter(State(guard): State<Guard>, Query(query): Query<Enter>) -> Response {
    if !guard.accepts(&query.k) {
        return StatusCode::FORBIDDEN.into_response();
    }
    // Not `Strict`: a login at another site ends with a navigation back to the server. Both servers
    // refuse everything else that a page of another origin sends.
    let cookie = format!("{COOKIE}={}; HttpOnly; SameSite=Lax; Path=/", guard.secret);
    ([(header::SET_COOKIE, cookie), (header::CACHE_CONTROL, "no-store".to_owned())], Redirect::to(&same_origin_path(&query.next))).into_response()
}

/// `next` as a path on this server. Browsers read "//host", "/\host" and "/<tab>/host" as another
/// host, so the decision is left to a URL parser that follows the same rules.
fn same_origin_path(next: &str) -> String {
    let here = Url::parse("http://127.0.0.1/").expect("constant URL");
    match here.join(next) {
        Ok(url) if url.origin() == here.origin() && !url.path().starts_with("//") => url[Position::BeforePath..].to_owned(),
        _ => "/".to_owned(),
    }
}

fn guard_cookie(headers: &HeaderMap) -> Option<&str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .find_map(|pair| pair.trim().strip_prefix(COOKIE)?.strip_prefix('='))
}

async fn require_cookie(State(guard): State<Guard>, request: Request, next: Next) -> Response {
    if guard_cookie(request.headers()).is_some_and(|given| guard.accepts(given)) {
        next.run(request).await
    } else {
        (StatusCode::UNAUTHORIZED, "This address only works in the window that NXT-G Creative Studio opened.").into_response()
    }
}

/// Blocks DNS rebinding: the browser then sends the attacker's host name.
pub async fn require_loopback_host(request: Request, next: Next) -> Response {
    if is_loopback_host(request.headers().get(header::HOST)) {
        next.run(request).await
    } else {
        StatusCode::MISDIRECTED_REQUEST.into_response()
    }
}

pub fn is_loopback_host(host: Option<&HeaderValue>) -> bool {
    host.and_then(|h| h.to_str().ok())
        .map(|h| h.rsplit_once(':').map_or(h, |(name, port)| if port.bytes().all(|b| b.is_ascii_digit()) { name } else { h }))
        .is_some_and(|name| matches!(name, "127.0.0.1" | "localhost" | "[::1]"))
}

/// Binds `preferred` when it is free, otherwise any free port. A stable port keeps the browser
/// origin, and with it localStorage, the same between runs.
pub async fn bind_loopback(preferred: u16) -> std::io::Result<TcpListener> {
    match TcpListener::bind(("127.0.0.1", preferred)).await {
        Ok(listener) => Ok(listener),
        Err(_) => TcpListener::bind(("127.0.0.1", 0)).await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn serve(guard: &Guard) -> Url {
        let app = guard.protect(Router::new().route("/", get(|| async { "secret page" })));
        let listener = bind_loopback(0).await.unwrap();
        let origin = Url::parse(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await });
        origin
    }

    #[tokio::test]
    async fn only_the_window_with_the_cookie_gets_in() {
        let guard = Guard::new();
        let origin = serve(&guard).await;
        let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
        assert_eq!(http.get(origin.clone()).send().await.unwrap().status(), 401);
        assert_eq!(http.get(origin.join("/__studio/enter?k=wrong").unwrap()).send().await.unwrap().status(), 403);

        let entered = http.get(guard.entry_url(&origin, "//evil.example/")).send().await.unwrap();
        assert_eq!(entered.headers()["location"], "/");
        assert!(entered.headers()["set-cookie"].to_str().unwrap().contains("; HttpOnly; SameSite=Lax;"));
        let cookie = entered.headers()["set-cookie"].to_str().unwrap().split(';').next().unwrap().to_owned();
        let page = http.get(origin.clone()).header("cookie", format!("other=1; {cookie}")).send().await.unwrap();
        assert_eq!(page.text().await.unwrap(), "secret page");

        let rebinding = http.get(origin).header("cookie", cookie).header("host", "evil.example").send().await.unwrap();
        assert_eq!(rebinding.status(), 421);
    }

    #[tokio::test]
    async fn a_fallback_route_is_protected_too() {
        let guard = Guard::new();
        let app = guard.protect(Router::new().fallback(|| async { "anything" }));
        let listener = bind_loopback(0).await.unwrap();
        let origin = Url::parse(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await });
        let http = reqwest::Client::new();
        for path in ["/", "/deep/path", "/__studio/other"] {
            assert_eq!(http.post(origin.join(path).unwrap()).send().await.unwrap().status(), 401, "{path}");
        }
        assert_eq!(http.get(guard.entry_url(&origin, "/")).send().await.unwrap().status(), 401, "this client keeps no cookies");
    }

    #[test]
    fn next_stays_on_this_server() {
        for (next, path) in [
            ("/", "/"),
            ("", "/"),
            ("/#/workspace?file-id=1", "/#/workspace?file-id=1"),
            ("/a/../b?c", "/b?c"),
            ("//evil.example/x", "/"),
            ("/\\evil.example", "/"),
            ("/\t/evil.example", "/"),
            ("/.//evil.example", "/"),
            ("https://evil.example/", "/"),
            ("javascript:alert(1)", "/"),
        ] {
            assert_eq!(same_origin_path(next), path, "{next:?}");
        }
    }

    #[test]
    fn only_loopback_names_are_hosts() {
        for (host, ok) in [
            ("127.0.0.1:42000", true),
            ("localhost", true),
            ("[::1]:80", true),
            ("[::1]", true),
            ("127.0.0.1.evil.example:42000", false),
            ("evil.example", false),
            ("", false),
        ] {
            assert_eq!(is_loopback_host(Some(&HeaderValue::from_static(host))), ok, "{host}");
        }
        assert!(!is_loopback_host(None));
    }

    #[tokio::test]
    async fn a_taken_port_is_replaced() {
        let first = bind_loopback(0).await.unwrap();
        let taken = first.local_addr().unwrap().port();
        let second = bind_loopback(taken).await.unwrap();
        assert_ne!(second.local_addr().unwrap().port(), taken);
        assert!(second.local_addr().unwrap().ip().is_loopback());
        drop(first);
        assert_eq!(bind_loopback(taken).await.unwrap().local_addr().unwrap().port(), taken);
    }
}
