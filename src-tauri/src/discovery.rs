//! Health check and Penpot server detection. Does not depend on Tauri.
use std::time::{Duration, Instant};

use reqwest::{Client, Response, StatusCode, header::{HeaderMap, LOCATION}, redirect::Policy};
use serde::Serialize;
use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    /// Penpot detected and its backend is ready.
    Online,
    /// The frontend answers but `/readyz` fails (backend or database not ready).
    Degraded,
    /// An SSO or access proxy intercepts the request (redirect, 401, 403).
    AuthWall,
    /// Something answers, but it is not Penpot.
    NotPenpot,
    /// Untrusted certificate or failed TLS handshake.
    TlsError,
    Offline,
}

#[derive(Debug, Clone, Serialize)]
pub struct ServerHealth {
    pub status: Status,
    /// Normalized URL that should be stored.
    pub url: String,
    pub version: Option<String>,
    pub latency_ms: Option<u64>,
    /// The server runs with `enable-mcp`, so the canvas bridge can be used.
    pub mcp_available: bool,
    /// Plain HTTP to another machine: traffic, including the password, is not encrypted.
    pub insecure: bool,
    pub detail: Option<String>,
}

impl ServerHealth {
    fn of(base: &Url, status: Status, detail: impl Into<Option<String>>) -> Self {
        Self { status, url: base.to_string(), version: None, latency_ms: None, mcp_available: false,
            insecure: base.scheme() == "http" && !is_loopback(base), detail: detail.into() }
    }
}

pub fn is_loopback(url: &Url) -> bool {
    match url.host() {
        Some(url::Host::Domain(name)) => name == "localhost" || name.ends_with(".localhost"),
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

/// reqwest follows the proxy settings of Windows but knows no exception for this computer or for
/// intranet names such as `http://penpot/`, which browsers never send to a proxy by default.
pub fn bypass_proxy(url: &Url) -> bool {
    is_loopback(url) || matches!(url.host(), Some(url::Host::Domain(name)) if !name.contains('.'))
}

/// `design.example.com` -> `https://design.example.com/`. Many self-hosted servers run plain HTTP
/// inside an office network, so HTTP is accepted when typed explicitly and reported as `insecure`.
pub fn normalize(input: &str) -> Result<Url, String> {
    let raw = input.trim();
    if raw.is_empty() {
        return Err("the URL is empty".into());
    }
    let with_scheme = if raw.contains("://") { raw.to_owned() } else { format!("https://{raw}") };
    let mut url = Url::parse(&with_scheme).map_err(|e| e.to_string())?;
    if url.host_str().is_none_or(str::is_empty) {
        return Err("the URL has no host name".into());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("do not put credentials in the URL".into());
    }
    if !matches!(url.scheme(), "http" | "https") {
        return Err(format!("scheme '{}' is not supported", url.scheme()));
    }
    url.set_query(None);
    url.set_fragment(None);
    if !url.path().ends_with('/') {
        let path = format!("{}/", url.path());
        url.set_path(&path);
    }
    Ok(url)
}

pub fn client(headers: HeaderMap, base: &Url) -> reqwest::Result<Client> {
    let builder = if bypass_proxy(base) { Client::builder().no_proxy() } else { Client::builder() };
    builder
        .user_agent(concat!("nxt-g-creative-studio/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(4))
        .timeout(Duration::from_secs(8))
        .redirect(Policy::none()) // a redirect to another host means SSO; do not follow it
        .default_headers(headers)
        .build()
}

/// Checks a server. When `http://` only redirects to `https://` on the same host, the secure address
/// is checked and returned instead, so that it gets stored.
pub async fn probe(client: &Client, base: &Url) -> ServerHealth {
    match probe_once(client, base).await {
        Probe::Done(health) => health,
        Probe::MovedTo(secure) => match probe_once(client, &secure).await {
            Probe::Done(health) => health,
            Probe::MovedTo(_) => ServerHealth::of(&secure, Status::AuthWall, "too many redirects".to_owned()),
        },
    }
}

enum Probe {
    Done(ServerHealth),
    MovedTo(Url),
}

/// The same address with `https`, when that is all a redirect changes about the origin.
fn secure_address(base: &Url, location: &str) -> Option<Url> {
    let target = base.join(location).ok()?;
    let moved = base.scheme() == "http" && target.scheme() == "https" && target.host() == base.host() && target.port().is_none();
    let mut secure = base.clone();
    (moved && secure.set_port(None).is_ok() && secure.set_scheme("https").is_ok()).then_some(secure)
}

async fn probe_once(client: &Client, base: &Url) -> Probe {
    let started = Instant::now();
    let index = match client.get(base.clone()).send().await {
        Ok(r) => r,
        Err(e) => {
            let text = format!("{e:?}");
            let tls = text.contains("certificate") || text.contains("Tls") || text.contains("InvalidCertificate");
            return Probe::Done(ServerHealth::of(base, if tls { Status::TlsError } else { Status::Offline }, e.without_url().to_string()));
        }
    };
    let latency = started.elapsed().as_millis() as u64;
    let code = index.status();
    let location = index.headers().get(LOCATION).filter(|_| code.is_redirection()).and_then(|l| l.to_str().ok());
    if let Some(secure) = location.and_then(|l| secure_address(base, l)) {
        return Probe::MovedTo(secure);
    }
    if code.is_redirection() || code == StatusCode::UNAUTHORIZED || code == StatusCode::FORBIDDEN {
        return Probe::Done(ServerHealth { latency_ms: Some(latency), ..ServerHealth::of(base, Status::AuthWall, format!("HTTP {code}")) });
    }
    let html = capped_text(index).await;
    let Some(version) = js_string(&html, "penpotVersion") else {
        return Probe::Done(ServerHealth { latency_ms: Some(latency), ..ServerHealth::of(base, Status::NotPenpot, format!("HTTP {code}")) });
    };
    let config = fetch_text(client, base, "js/config.js").await.unwrap_or_default();
    let mcp_available = js_string(&config, "penpotFlags").unwrap_or_default().split_whitespace().any(|f| f == "enable-mcp");
    let ready = match base.join("readyz") {
        Ok(u) => client.get(u).send().await.is_ok_and(|r| r.status().is_success()),
        Err(_) => false,
    };
    let status = if ready { Status::Online } else { Status::Degraded };
    Probe::Done(ServerHealth { version: Some(version), latency_ms: Some(latency), mcp_available, ..ServerHealth::of(base, status, None::<String>) })
}

async fn fetch_text(client: &Client, base: &Url, path: &str) -> Option<String> {
    let res = client.get(base.join(path).ok()?).send().await.ok()?;
    res.status().is_success().then_some(())?;
    Some(capped_text(res).await)
}

/// The launcher checks every server in the list, so a broken one must not fill the memory.
async fn capped_text(mut response: Response) -> String {
    const MAX: usize = 512 * 1024;
    let mut bytes = Vec::new();
    while let Ok(Some(chunk)) = response.chunk().await {
        bytes.extend_from_slice(&chunk);
        if bytes.len() >= MAX {
            bytes.truncate(MAX);
            break;
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Reads the value of `name = "value"` without executing any JavaScript.
fn js_string(source: &str, name: &str) -> Option<String> {
    let mut rest = source;
    while let Some(at) = rest.find(name) {
        rest = &rest[at + name.len()..];
        let Some(value) = rest.trim_start().strip_prefix('=') else { continue };
        let Some(value) = value.trim_start().strip_prefix('"') else { continue };
        return value.split('"').next().map(str::to_owned);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls() {
        assert_eq!(normalize(" design.example.com ").unwrap().as_str(), "https://design.example.com/");
        assert_eq!(normalize("https://example.com/penpot?x=1#/a").unwrap().as_str(), "https://example.com/penpot/");
        assert!(normalize("http://localhost:9001").is_ok());
        assert!(normalize("http://192.168.1.20:9001").is_ok());
        assert!(normalize("https://user:pw@example.com").is_err());
        assert!(normalize("").is_err());
        assert!(normalize("file:///etc/passwd").is_err());
    }

    #[test]
    fn only_a_plain_upgrade_to_https_is_followed() {
        let base = normalize("http://design.example.com:8080/penpot").unwrap();
        for location in ["https://design.example.com/", "https://design.example.com/penpot/login?next=1"] {
            assert_eq!(secure_address(&base, location).unwrap().as_str(), "https://design.example.com/penpot/");
        }
        for location in ["/login", "https://sso.example.com/", "http://design.example.com/", "https://design.example.com:8443/", "https://"] {
            assert_eq!(secure_address(&base, location), None, "{location}");
        }
        let secure = normalize("https://design.example.com").unwrap();
        assert_eq!(secure_address(&secure, "https://design.example.com/login"), None);
    }

    #[test]
    fn local_names_are_never_sent_to_a_proxy() {
        for url in ["http://localhost:9001/", "http://127.0.0.1/", "http://[::1]:9001/", "http://penpot/", "http://a.localhost/"] {
            assert!(bypass_proxy(&Url::parse(url).unwrap()), "{url}");
        }
        for url in ["https://design.example.com/", "http://192.168.1.4/", "http://[fd00::1]/"] {
            assert!(!bypass_proxy(&Url::parse(url).unwrap()), "{url}");
        }
    }

    #[test]
    fn version_is_not_confused_with_tag() {
        let html = r#"globalThis.penpotVersionTag = "2.20.0-1"; globalThis.penpotVersion = "2.20.0";"#;
        assert_eq!(js_string(html, "penpotVersion").as_deref(), Some("2.20.0"));
    }

    /// Run with: STUDIO_LIVE=http://localhost:9001 cargo test live -- --nocapture
    #[tokio::test]
    async fn live() {
        let Ok(base) = std::env::var("STUDIO_LIVE") else { return };
        let base = normalize(&base).unwrap();
        let c = client(HeaderMap::new(), &base).unwrap();
        let h = probe(&c, &base).await;
        println!("{}", serde_json::to_string(&h).unwrap());
        assert_eq!(h.status, Status::Online);
        assert!(h.version.unwrap().starts_with("2."));
        let off = probe(&c, &normalize("http://localhost:9").unwrap()).await;
        assert_eq!(off.status, Status::Offline);
    }
}
