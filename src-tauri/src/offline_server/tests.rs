//! Tests through HTTP, the way the frontend talks to the server, and of the archive format.
use std::io::Write;
use std::path::Path;

use futures_util::{SinkExt, StreamExt};
use reqwest::header::{HeaderMap, HeaderValue};
use tempfile::TempDir;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use super::transit::Transit;
use super::*;

/// Exported by Penpot 2.20.0: a board, a text and an image.
const ARCHIVE: &[u8] = include_bytes!("testdata/board-text-image.penpot");
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x02\x00\x00\x00\x03\x08\x06\x00\x00\x00";

struct Client {
    server: OfflineServer,
    http: reqwest::Client,
    cookie: String,
    /// Like the frontend, the client names its window in a header of every request.
    session: Uuid,
}

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

fn config(dir: &Path, frontend: bool) -> OfflineConfig {
    let frontend_dir = dir.join("frontend");
    if frontend {
        std::fs::create_dir_all(frontend_dir.join("js")).unwrap();
        std::fs::write(frontend_dir.join("index.html"), "<title>frontend</title>").unwrap();
        std::fs::write(frontend_dir.join("js/render-wasm.wasm"), b"\0asm").unwrap();
        std::fs::write(frontend_dir.join("js/main.js"), "0").unwrap();
    }
    OfflineConfig {
        db_path: dir.join("offline_studio.db"),
        blob_dir: dir.join("blobs"),
        frontend_dir: frontend.then_some(frontend_dir),
        // Tests never leave this computer.
        google_fonts: google(dir, "http://127.0.0.1:1"),
        preferred_port: 0,
    }
}

fn google(dir: &Path, origin: &str) -> GoogleFonts {
    let url = |path: &str| Url::parse(&format!("{origin}{path}")).unwrap();
    GoogleFonts::with_sources(dir.join("google-fonts"), url("/css"), url("/s/"))
}

impl Client {
    async fn start(dir: &TempDir, frontend: bool) -> Self {
        Self::start_with(config(dir.path(), frontend)).await
    }

    async fn start_with(config: OfflineConfig) -> Self {
        let server = OfflineServer::start(config).await.unwrap();
        let session = Uuid::new_v4();
        let headers = HeaderMap::from_iter([("x-session-id".parse().unwrap(), session.to_string().parse().unwrap())]);
        let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).default_headers(headers);
        let http = http.build().unwrap();
        let entered = http.get(server.entry_url.clone()).send().await.unwrap();
        let cookie = entered.headers()["set-cookie"].to_str().unwrap().split(';').next().unwrap().to_owned();
        Self { server, http, cookie, session }
    }

    fn url(&self, path: &str) -> Url {
        self.server.origin.join(path).unwrap()
    }

    async fn get(&self, path: &str) -> reqwest::Response {
        self.http.get(self.url(path)).header("cookie", &self.cookie).send().await.unwrap()
    }

    async fn post(&self, method: &str, params: Transit) -> (u16, Transit) {
        let request = self.http.post(self.url(&format!("/api/main/methods/{method}")));
        let request = request.header("cookie", &self.cookie).header("content-type", "application/transit+json");
        let response = request.body(params.encode()).send().await.unwrap();
        let (status, body) = (response.status().as_u16(), response.bytes().await.unwrap());
        (status, if body.is_empty() { Transit::Nil } else { Transit::decode(&body).unwrap() })
    }

    async fn ok(&self, method: &str, params: Transit) -> Transit {
        let (status, body) = self.post(method, params).await;
        assert!(status == 200 || status == 204, "{method}: {status} {body:?}");
        body
    }

    async fn read(&self, method: &str, id: Uuid) -> Transit {
        self.ok(method, Transit::map([("id", id)])).await
    }

    async fn upload(&self, method: &str, fields: &[(&str, String)], part: &str, name: &str, bytes: &[u8]) -> (u16, Transit) {
        let mut body = Vec::new();
        for (key, value) in fields {
            write!(body, "--b0\r\nContent-Disposition: form-data; name=\"{key}\"\r\n\r\n{value}\r\n").unwrap();
        }
        write!(body, "--b0\r\nContent-Disposition: form-data; name=\"{part}\"; filename=\"{name}\"\r\n\r\n").unwrap();
        body.extend_from_slice(bytes);
        body.extend_from_slice(b"\r\n--b0--\r\n");
        let request = self.http.post(self.url(&format!("/api/main/methods/{method}"))).header("cookie", &self.cookie);
        let request = request.header("content-type", "multipart/form-data; boundary=b0").body(body);
        let response = request.send().await.unwrap();
        (response.status().as_u16(), Transit::decode(&response.bytes().await.unwrap()).unwrap())
    }

    /// Id of the drafts project.
    async fn project(&self) -> Uuid {
        let profile = self.ok("get-profile", Transit::map([("x", 1)])).await;
        uuid(&profile, "default-project-id")
    }

    async fn new_file(&self) -> Transit {
        let params = Transit::map([("name", Transit::str("Drawing")), ("project-id", self.project().await.into())]);
        self.ok("create-file", params).await
    }

    /// Uploads a picture; the answer is its id in `file_id`.
    async fn new_image(&self, file_id: Uuid) -> Uuid {
        let fields = [("file-id", file_id.to_string()), ("is-local", "true".into()), ("name", "Dot".into())];
        let (status, media) = self.upload("upload-file-media-object", &fields, "content", "dot.png", PNG).await;
        assert_eq!(status, 200, "{media:?}");
        uuid(&media, "id")
    }

    async fn link(&self, file_id: Uuid, library_id: Uuid) {
        self.ok("link-file-to-library", Transit::map([("file-id", file_id), ("library-id", library_id)])).await;
    }

    /// Deletes files in the trash for good and returns the status; a success is an event stream.
    async fn purge(&self, ids: &[Uuid]) -> u16 {
        let request = self.http.post(self.url("/api/main/methods/permanently-delete-team-files"));
        let request = request.header("cookie", &self.cookie).header("content-type", "application/transit+json");
        let ids = Transit::map([("ids", Transit::set_of(ids.iter().copied()))]);
        request.body(ids.encode()).send().await.unwrap().status().as_u16()
    }

    /// The live events of a window that has the file open.
    async fn window(&self, session: Uuid, file_id: Uuid) -> Socket {
        let address = self.url(&format!("/ws/notifications?session-id={session}")).as_str().replace("http:", "ws:");
        let mut request = address.into_client_request().unwrap();
        request.headers_mut().insert("cookie", self.cookie.parse().unwrap());
        let (mut socket, _) = connect_async(request).await.unwrap();
        let subscribe = Transit::map([("type", Transit::kw("subscribe-file")), ("file-id", file_id.into())]);
        socket.send(String::from_utf8(subscribe.encode()).unwrap().into()).await.unwrap();
        // The answer to a message sent to everybody shows that the subscription was handled.
        let echo = Transit::map([("type", Transit::kw("broadcast")), ("msg", Transit::str("ready"))]);
        socket.send(String::from_utf8(echo.encode()).unwrap().into()).await.unwrap();
        socket
    }

    async fn restart(self, dir: &TempDir) -> Self {
        let address = self.server.origin.clone();
        drop(self);
        while reqwest::get(address.clone()).await.is_ok() {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        Self::start(dir, true).await
    }

    async fn job(&self, method: &str, params: Transit) -> Transit {
        let mut job = self.ok(method, params).await;
        while job.get("status").unwrap().as_name() == Some("running") {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            job = self.read("get-job", uuid(&job, "id")).await;
        }
        assert_eq!(job.get("status").unwrap().as_name(), Some("completed"), "{job:?}");
        job.get("result").unwrap().clone()
    }

    async fn export(&self, ids: &[Uuid], kind: &str) -> Vec<u8> {
        let options = Transit::map([
            ("file-ids", Transit::set_of(ids.iter().copied())),
            ("export-type", Transit::kw(kind)),
        ]);
        let result = self.job("create-export-binfile-job", Transit::map([("params", options)])).await;
        let download = self.get(result.get("resource-uri").unwrap().as_str().unwrap()).await;
        assert_eq!(download.headers()["content-type"], "application/zip");
        download.bytes().await.unwrap().to_vec()
    }
}

async fn next_event(socket: &mut Socket) -> Transit {
    let message = tokio::time::timeout(std::time::Duration::from_secs(5), socket.next()).await.unwrap();
    Transit::decode(&message.unwrap().unwrap().into_data()).unwrap()
}

fn kind(event: &Transit) -> &str {
    event.get("type").unwrap().as_kw().unwrap()
}

fn uuid(map: &Transit, key: &str) -> Uuid {
    map.get(key).and_then(Transit::as_uuid).unwrap_or_else(|| panic!("no id {key} in {map:?}"))
}

fn int(map: &Transit, key: &str) -> i64 {
    map.get(key).and_then(Transit::as_i64).unwrap()
}

fn first_page(file: &Transit) -> Uuid {
    file.get_in(&["data", "pages"]).unwrap().items().unwrap()[0].as_uuid().unwrap()
}

fn shapes(file: &Transit) -> Vec<&Transit> {
    let page = file.get_in(&["data", "pages-index"]).unwrap().get_key(&first_page(file).into()).unwrap();
    page.get("objects").unwrap().entries().unwrap().iter().map(|(_, shape)| shape).collect()
}

fn names(file: &Transit) -> Vec<String> {
    let mut names: Vec<String> =
        shapes(file).iter().map(|shape| shape.get("name").unwrap().as_str().unwrap().to_owned()).collect();
    names.sort();
    names
}

fn rectangle(page_id: Uuid, name: &str) -> (Uuid, Transit) {
    let (id, root) = (Uuid::new_v4(), Uuid::nil());
    let point = |x: i64, y: i64| Transit::tagged("point", Transit::map([("x", x), ("y", y)]));
    let matrix = || {
        let values = [("a", 1.0), ("b", 0.0), ("c", 0.0), ("d", 1.0), ("e", 0.0), ("f", 0.0)];
        Transit::tagged("matrix", Transit::map(values.map(|(key, value)| (key, Transit::Float(value)))))
    };
    let selrect = [("x", 10), ("y", 20), ("width", 30), ("height", 40), ("x1", 10), ("y1", 20), ("x2", 40), ("y2", 60)];
    let shape = Transit::tagged(
        "shape",
        Transit::map([
            ("id", Transit::Uuid(id)),
            ("type", Transit::kw("rect")),
            ("name", Transit::str(name)),
            ("parent-id", root.into()),
            ("frame-id", root.into()),
            ("x", 10.into()),
            ("y", 20.into()),
            ("width", 30.into()),
            ("height", 40.into()),
            ("rotation", 0.into()),
            ("selrect", Transit::tagged("rect", Transit::map(selrect))),
            ("points", Transit::Vector(vec![point(10, 20), point(40, 20), point(40, 60), point(10, 60)])),
            ("transform", matrix()),
            ("transform-inverse", matrix()),
            ("fills", Transit::Vector(vec![Transit::map([("fill-color", Transit::str("#ff0000"))])])),
        ]),
    );
    let change = Transit::map([
        ("type", Transit::kw("add-obj")),
        ("id", id.into()),
        ("page-id", page_id.into()),
        ("parent-id", root.into()),
        ("frame-id", root.into()),
        ("obj", shape),
    ]);
    (id, change)
}

fn update(file: &Transit, revn: i64, session: Uuid, changes: Vec<Transit>) -> Transit {
    Transit::map([
        ("id", Transit::Uuid(uuid(file, "id"))),
        ("revn", revn.into()),
        ("vern", int(file, "vern").into()),
        ("session-id", session.into()),
        ("changes", Transit::Vector(changes)),
    ])
}

#[tokio::test]
async fn everything_needs_the_cookie_of_the_window() {
    let dir = TempDir::new().unwrap();
    let client = Client::start(&dir, true).await;
    for path in ["/", "/js/config.js", "/js/main.js", "/api/main/methods/get-profile", "/ws/notifications", "/assets/by-id/x"] {
        assert_eq!(client.http.get(client.url(path)).send().await.unwrap().status(), 401, "{path}");
    }
    let method = client.url("/api/main/methods/get-profile");
    for (name, value) in [("origin", "http://127.0.0.1:1"), ("origin", "null"), ("sec-fetch-site", "same-site")] {
        let request = client.http.get(method.clone()).header("cookie", &client.cookie).header(name, value);
        assert_eq!(request.send().await.unwrap().status(), 403, "{name}: {value}");
    }
    let own = client.server.origin.as_str().trim_end_matches('/');
    let request = client.http.get(method).header("cookie", &client.cookie).header("origin", own);
    assert_eq!(request.header("sec-fetch-site", "same-origin").send().await.unwrap().status(), 200);
    assert_eq!(client.get("/api/main/methods/delete-file").await.status(), 405);
}

#[tokio::test]
async fn the_frontend_is_served_like_by_nginx() {
    let dir = TempDir::new().unwrap();
    let client = Client::start(&dir, true).await;
    for (path, status, content_type, cached) in [
        ("/", 200, "text/html", false),
        ("/settings", 200, "text/html; charset=utf-8", false),
        ("/js/config.js", 200, "text/javascript", false),
        ("/js/main.js?version=1", 200, "text/javascript", true),
        ("/js/render-wasm.wasm", 200, "application/wasm", true),
        ("/js/missing.js", 404, "", false),
        ("/deep/path", 308, "", false),
        ("/js/../../offline_studio.db", 200, "text/html; charset=utf-8", false),
        ("/js/%2e%2e/%2e%2e/offline_studio.db", 200, "", false),
    ] {
        let response = client.get(path).await;
        let header = |name: &str| response.headers().get(name).map(|value| value.to_str().unwrap()).unwrap_or_default();
        if path.contains("offline_studio") {
            // The URL parser resolves the dots; what matters is that the database stays out of reach.
            let body = response.bytes().await.unwrap();
            assert!(!body.starts_with(b"SQLite"), "{path}");
            continue;
        }
        assert_eq!(response.status(), status, "{path}");
        assert!(header("content-type").starts_with(content_type), "{path}: {}", header("content-type"));
        assert_eq!(header("cache-control").starts_with("public"), cached, "{path}");
        assert_eq!(header("cross-origin-embedder-policy"), "", "it would block the windows of plugins");
    }
    let config = client.get("/js/config.js").await.text().await.unwrap();
    assert!(config.contains("disable-registration") && config.contains("disable-onboarding"));
    assert!(config.contains("enable-google-fonts-provider"), "imported designs refer to them");
}

#[tokio::test]
async fn mcp_is_on_until_the_user_switches_it_off() {
    let dir = tempfile::tempdir().unwrap();
    let client = Client::start(&dir, true).await;
    assert!(client.get("/js/config.js").await.text().await.unwrap().contains(" enable-mcp"));
    let enabled = |profile: &Transit| profile.get("props").and_then(|props| props.get("mcp-enabled")).cloned();
    let profile = client.ok("get-profile", Transit::map([("x", 1)])).await;
    assert_eq!(enabled(&profile), Some(Transit::Bool(true)));

    let keys = client.ok("get-access-tokens", Transit::map([("x", 1)])).await;
    let [key] = keys.items().unwrap().as_slice() else { panic!("{keys:?}") };
    // The frontend compares the type with a string and takes a key without a date as valid.
    assert_eq!(key.get("type"), Some(&Transit::str("mcp")));
    assert!(key.get("expires-at").is_none_or(Transit::is_nil));
    let new_key = |kind: &str| Transit::map([("name", Transit::str("MCP")), ("type", Transit::str(kind))]);
    assert_eq!(client.ok("create-access-token", new_key("mcp")).await.get("token"), key.get("token"));
    assert_eq!(client.post("create-access-token", new_key("api")).await.0, 501);

    let off = Transit::map([("props", Transit::map([("mcp-enabled", Transit::Bool(false))]))]);
    client.ok("delete-access-token", Transit::map([("id", uuid(key, "id"))])).await;
    client.ok("update-profile-props", off).await;
    let client = client.restart(&dir).await;
    let profile = client.ok("get-profile", Transit::map([("x", 1)])).await;
    assert_eq!(enabled(&profile), Some(Transit::Bool(false)));
}

#[tokio::test]
async fn without_a_frontend_there_is_a_built_in_page() {
    let dir = TempDir::new().unwrap();
    let client = Client::start(&dir, false).await;
    let page = client.get("/").await;
    let policy = page.headers()["content-security-policy"].to_str().unwrap().to_owned();
    let text = page.text().await.unwrap();
    let nonce = policy.split("'nonce-").nth(1).unwrap().split('\'').next().unwrap().to_owned();
    assert!(text.contains(&format!("<script nonce=\"{nonce}\">")) && !text.contains("{{"));
    assert_eq!(client.get("/other").await.status(), 404);
    // Its script uses the JSON form of the methods.
    let teams = client.http.get(client.url("/api/main/methods/get-teams")).header("cookie", &client.cookie);
    let teams: serde_json::Value = teams.header("accept", "application/json").send().await.unwrap().json().await.unwrap();
    assert_eq!(teams[0]["isDefault"], true);
}

#[tokio::test]
async fn edits_survive_a_restart() {
    let dir = TempDir::new().unwrap();
    let client = Client::start(&dir, true).await;
    let file = client.new_file().await;
    let id = uuid(&file, "id");
    let session = Uuid::new_v4();
    let page = first_page(&file);
    let answer = client.ok("update-file", update(&file, 0, session, vec![rectangle(page, "First").1])).await;
    assert_eq!(int(&answer, "revn"), 0);
    let lagged = answer.get("lagged").unwrap().items().unwrap();
    assert_eq!((lagged.len(), int(&lagged[0], "revn"), uuid(&lagged[0], "session-id")), (1, 1, session));
    // Another window that still shows the empty file gets both changes.
    let other = client.ok("update-file", update(&file, 0, Uuid::new_v4(), vec![rectangle(page, "Second").1])).await;
    assert_eq!(other.get("lagged").unwrap().items().unwrap().len(), 2);

    let origin = client.server.origin.clone();
    drop(client);
    for _ in 0..50 {
        if reqwest::get(origin.clone()).await.is_err() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(reqwest::get(origin).await.is_err(), "the server stops when it is dropped");

    let client = Client::start(&dir, true).await;
    let file = client.read("get-file", id).await;
    assert_eq!(int(&file, "revn"), 2);
    assert_eq!(names(&file), ["First", "Root Frame", "Second"]);
}

#[tokio::test]
async fn conflicting_and_broken_updates_change_nothing() {
    let dir = TempDir::new().unwrap();
    let client = Client::start(&dir, true).await;
    let file = client.new_file().await;
    let page = first_page(&file);
    let session = Uuid::new_v4();
    let code = |body: &Transit| body.get("code").unwrap().as_kw().unwrap().to_owned();

    let (status, body) = client.post("update-file", update(&file, 5, session, vec![rectangle(page, "A").1])).await;
    assert_eq!((status, code(&body).as_str()), (400, "revn-conflict"));
    let mut other = update(&file, 0, session, vec![rectangle(page, "A").1]);
    other.set("vern", 7);
    let (status, body) = client.post("update-file", other).await;
    assert_eq!((status, code(&body).as_str()), (409, "vern-conflict"));
    let unknown = Transit::map([("type", Transit::kw("paint-the-sky"))]);
    let (status, _) = client.post("update-file", update(&file, 0, session, vec![rectangle(page, "A").1, unknown])).await;
    assert_eq!(status, 400);
    let (status, body) = client.post("send-to-the-cloud", Transit::map([("id", 1)])).await;
    assert_eq!((status, code(&body).as_str()), (501, "method-not-supported-offline"));

    let after = client.read("get-file", uuid(&file, "id")).await;
    assert_eq!((int(&after, "revn"), names(&after)), (0, vec!["Root Frame".to_owned()]));
}

#[tokio::test]
async fn other_windows_hear_about_changes() {
    let dir = TempDir::new().unwrap();
    let client = Client::start(&dir, true).await;
    let file = client.new_file().await;
    let id = uuid(&file, "id");
    let (writer, reader) = (Uuid::new_v4(), Uuid::new_v4());
    let mut reading = client.window(reader, id).await;
    let mut writing = client.window(writer, id).await;
    let ready = next_event(&mut reading).await;
    assert_eq!(uuid(&ready, "session-id"), writer);

    let change = rectangle(first_page(&file), "Live").1;
    client.ok("update-file", update(&file, 0, writer, vec![change])).await;
    let event = next_event(&mut reading).await;
    assert_eq!(kind(&event), "file-change");
    assert_eq!((uuid(&event, "topic"), uuid(&event, "file-id"), int(&event, "revn")), (id, id, 1));

    client.ok("delete-file", Transit::map([("id", id)])).await;
    let mut kinds = Vec::new();
    while kinds.last().is_none_or(|kind| kind != "file-deleted") {
        kinds.push(kind(&next_event(&mut writing).await).to_owned());
    }
    assert!(!kinds.contains(&"file-change".to_owned()), "a window does not hear about its own changes");
}

#[tokio::test]
async fn images_are_stored_once_and_served_in_ranges() {
    let dir = TempDir::new().unwrap();
    let client = Client::start(&dir, true).await;
    let file = client.new_file().await;
    let fields = [("file-id", uuid(&file, "id").to_string()), ("is-local", "true".into()), ("name", "Dot".into())];
    let (status, media) = client.upload("upload-file-media-object", &fields, "content", "../../dot.png", PNG).await;
    assert_eq!(status, 200, "{media:?}");
    assert_eq!((int(&media, "width"), int(&media, "height")), (2, 3));
    let path = format!("/assets/by-id/{}", uuid(&media, "media-id"));
    let request = client.http.get(client.url(&path)).header("cookie", &client.cookie).header("range", "bytes=1-3");
    let part = request.send().await.unwrap();
    assert_eq!((part.status().as_u16(), part.headers()["content-type"].to_str().unwrap()), (206, "image/png"));
    assert_eq!(part.bytes().await.unwrap().as_ref(), b"PNG");
    assert_eq!(client.get(&format!("/assets/by-file-media-id/{}", uuid(&media, "id"))).await.status(), 200);

    let svg = b"<svg xmlns='http://www.w3.org/2000/svg' width='4' height='5'><script>alert(1)</script></svg>";
    let (_, media) = client.upload("upload-file-media-object", &fields, "content", "a.svg", svg).await;
    let picture = client.get(&format!("/assets/by-id/{}", uuid(&media, "media-id"))).await;
    assert!(picture.headers()["content-security-policy"].to_str().unwrap().starts_with("sandbox;"));
    let (status, _) = client.upload("upload-file-media-object", &fields, "content", "a.png", b"<html></html>").await;
    assert_eq!(status, 400);
    assert_eq!(client.get(&format!("/assets/by-id/{}", Uuid::new_v4())).await.status(), 404);
}

#[tokio::test]
async fn errors_are_not_cached() {
    let dir = TempDir::new().unwrap();
    let client = Client::start(&dir, true).await;
    let media = client.new_image(uuid(&client.new_file().await, "id")).await;
    let path = format!("/assets/by-file-media-id/{media}");
    let caching = |response: &reqwest::Response| response.headers()["cache-control"].to_str().unwrap().to_owned();
    let found = client.get(&path).await;
    assert!(found.status() == 200 && caching(&found).contains("immutable"));

    let blobs = client.server.engine.store.object_path(
        &client.server.engine.store.read(|connection| {
            let media = super::store::find_media(connection, media)?.unwrap();
            Ok(client.server.engine.store.object(connection, media.media_id)?.unwrap())
        }).unwrap(),
    );
    std::fs::remove_file(blobs).unwrap();
    let missing = client.get(&path).await;
    assert!(missing.status() == 404 && caching(&missing).starts_with("no-store"), "{}", caching(&missing));
}

// --- Google Fonts

const RULES: &str = "@font-face { font-family: 'Inter'; src: url(https://fonts.gstatic.com/s/inter/v20/a-B_c.0.woff2) }";

/// Plays both servers of Google and writes down what it was asked for.
async fn play_google() -> (String, Arc<std::sync::Mutex<Vec<String>>>, tokio::task::AbortHandle) {
    use axum::extract::Request;
    use axum::http::StatusCode;
    let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = asked.clone();
    let answer = move |request: Request| {
        let path = request.uri().to_string();
        let extra = ["cookie", "referer", "origin", "x-session-id"].iter().any(|name| request.headers().contains_key(*name));
        log.lock().unwrap().push(format!("{path}{}", if extra { " with data of the user" } else { "" }));
        async move {
            let known: (StatusCode, Vec<u8>) = match path.as_str() {
                "/css?family=Inter%3Aregular%2C700italic&display=block" => (StatusCode::OK, RULES.into()),
                "/s/inter/v20/a-B_c.0.woff2" => (StatusCode::OK, b"wOF2 font".into()),
                "/s/inter/v20/page.ttf" => (StatusCode::OK, b"<html>Sign in to this network</html>".into()),
                "/s/inter/v20/moved.ttf" => return (StatusCode::FOUND, [("location", "/s/inter/v20/a-B_c.0.woff2")], Vec::new()),
                _ => (StatusCode::NOT_FOUND, b"\0\x01\0\0 not this one".into()),
            };
            (known.0, [("location", "")], known.1)
        }
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, axum::Router::new().fallback(answer)).await });
    (origin, asked, server.abort_handle())
}

#[tokio::test]
async fn google_fonts_are_downloaded_once_and_stay() {
    const CSS: &str = "/internal/gfonts/css?family=Inter:regular,700italic&display=block";
    const FILE: &str = "/internal/gfonts/font/inter/v20/a-B_c.0.woff2";
    let dir = TempDir::new().unwrap();
    let (origin, asked, server) = play_google().await;
    let with_google = || OfflineConfig { google_fonts: google(dir.path(), &origin), ..config(dir.path(), true) };
    let client = Client::start_with(with_google()).await;
    let read = async |client: &Client, path: &str| {
        let response = client.get(path).await;
        let header = |name: &str| response.headers()[name].to_str().unwrap().to_owned();
        assert!(response.status() == 200 && header("cache-control").contains("immutable"), "{path}: {}", response.status());
        (header("content-type"), response.text().await.unwrap())
    };
    for _ in 0..2 {
        assert_eq!(read(&client, CSS).await, ("text/css; charset=utf-8".into(), RULES.into()));
        assert_eq!(read(&client, FILE).await, ("font/woff2".into(), "wOF2 font".into()));
    }
    // One request each, without anything that belongs to the user.
    assert_eq!(*asked.lock().unwrap(), ["/css?family=Inter%3Aregular%2C700italic&display=block", "/s/inter/v20/a-B_c.0.woff2"]);

    // Neither of these answers is a font, so none of them is kept.
    for path in ["inter/v20/page.ttf", "inter/v20/moved.ttf", "inter/v20/gone.ttf"] {
        let response = client.get(&format!("/internal/gfonts/font/{path}")).await;
        assert!(response.status() == 502 && response.headers()["cache-control"].to_str().unwrap().starts_with("no-store"), "{path}");
    }
    assert_eq!(std::fs::read_dir(dir.path().join("google-fonts")).unwrap().count(), 2);

    // Without internet, the stored files are enough.
    drop(client);
    server.abort();
    while !server.is_finished() {
        tokio::task::yield_now().await;
    }
    let client = Client::start_with(with_google()).await;
    assert_eq!(read(&client, CSS).await.1, RULES);
    assert_eq!(read(&client, FILE).await.1, "wOF2 font");
    assert_eq!(client.get("/internal/gfonts/font/inter/v20/other.ttf").await.status(), 502);
}

#[tokio::test]
async fn only_addresses_of_google_fonts_are_passed_on() {
    let dir = TempDir::new().unwrap();
    let (origin, asked, _server) = play_google().await;
    let client = Client::start_with(OfflineConfig { google_fonts: google(dir.path(), &origin), ..config(dir.path(), true) }).await;
    for path in [
        "font/inter/v20/%2e%2e%2fcss.ttf", "font/inter/%2e%2e/a.ttf", "font/inter/v20/a%5cb.ttf", "font/inter/v20/a.ttf%3fx=1.ttf", "font/inter/v20/a.svg",
        "font/inter/v20/.ttf", "font/inter/a.ttf", "font/inter/v20/x/a.ttf", "font/%2f%2fevil.example/a.ttf", "font/http:/evil.example/a.ttf",
        "css", "css?family=", "css?family=Inter%26text=a", "css?family=Inter%0d%0aX:1", "css?display=block",
    ] {
        assert_eq!(client.get(&format!("/internal/gfonts/{path}")).await.status(), 400, "{path}");
    }
    let file = client.url("/internal/gfonts/font/inter/v20/a-B_c.0.woff2");
    assert_eq!(client.http.get(file.clone()).send().await.unwrap().status(), 401, "only the window gets in");
    let foreign = client.http.get(file).header("cookie", &client.cookie).header("origin", "http://127.0.0.1:1");
    assert_eq!(foreign.send().await.unwrap().status(), 403, "pages on other ports do not");
    assert!(asked.lock().unwrap().is_empty(), "{asked:?}");
}

#[tokio::test]
async fn without_internet_only_the_first_font_has_to_wait() {
    let dir = TempDir::new().unwrap();
    let (origin, asked, _server) = play_google().await;
    let closed = google(dir.path(), "http://127.0.0.1:1");
    assert!(closed.file("inter/v20/a.ttf").await.err().unwrap().to_string().contains("error sending request"));
    assert!(closed.file("inter/v20/b.ttf").await.err().unwrap().to_string().contains("a moment ago"));
    // A network that blocks one host of Google still gets the fonts of the other one.
    let url = |address: &str| Url::parse(address).unwrap();
    let half = GoogleFonts::with_sources(dir.path().join("half"), url("http://localhost:1/css"), url(&format!("{origin}/s/")));
    assert!(half.css("Inter:regular").await.is_err() && half.file("inter/v20/a-B_c.0.woff2").await.is_ok());
    // An answer from Google, even a refusal, is no reason to pause.
    let open = google(dir.path(), &origin);
    for path in ["inter/v20/a.ttf", "inter/v20/b.ttf"] {
        assert!(open.file(path).await.err().unwrap().to_string().contains("404"), "{path}");
    }
    assert_eq!(asked.lock().unwrap().len(), 3);
}

// --- libraries

fn commit(id: Uuid, changes: Vec<Transit>) -> Transit {
    Transit::map([("commit-id", Transit::Uuid(id)), ("changes", Transit::Vector(changes))])
}

/// The request that the editor sends: changes in groups with ids.
fn grouped_update(file: &Transit, revn: i64, commits: Vec<Transit>) -> Transit {
    let mut request = update(file, revn, Uuid::new_v4(), Vec::new());
    request.remove("changes");
    request.set("changes-with-metadata", Transit::Vector(commits));
    request
}

#[tokio::test]
async fn a_rejected_commit_does_not_stop_the_editor() {
    let dir = TempDir::new().unwrap();
    let client = Client::start(&dir, true).await;
    let file = client.new_file().await;
    let page = first_page(&file);
    let unknown = || Transit::map([("type", Transit::kw("paint-the-sky"))]);
    let ids = |answer: &Transit| answer.get_in(&["rejected", "commit-ids"]).unwrap().items().unwrap().to_vec();

    let (bad, after) = (Uuid::new_v4(), Uuid::new_v4());
    let commits = vec![commit(bad, vec![rectangle(page, "Half").1, unknown()]), commit(after, vec![rectangle(page, "After").1])];
    let answer = client.ok("update-file", grouped_update(&file, 0, commits)).await;
    assert_eq!((int(&answer, "revn"), ids(&answer)), (0, vec![bad.into(), after.into()]));
    assert_eq!(uuid(answer.get("rejected").unwrap(), "failed-commit-id"), bad);
    assert!(answer.get("lagged").unwrap().items().unwrap().is_empty());
    let same = client.read("get-file", uuid(&file, "id")).await;
    assert_eq!((int(&same, "revn"), names(&same)), (0, vec!["Root Frame".to_owned()]));

    let commits = vec![commit(Uuid::new_v4(), vec![rectangle(page, "Good").1]), commit(bad, vec![unknown()])];
    let answer = client.ok("update-file", grouped_update(&file, 0, commits)).await;
    assert_eq!(ids(&answer), [Transit::Uuid(bad)]);
    let saved = client.read("get-file", uuid(&file, "id")).await;
    assert_eq!((int(&saved, "revn"), names(&saved)), (1, vec!["Good".to_owned(), "Root Frame".to_owned()]));
}

#[tokio::test]
async fn only_other_windows_hear_that_a_version_was_restored() {
    let dir = TempDir::new().unwrap();
    let client = Client::start(&dir, true).await;
    let file = client.new_file().await;
    let id = uuid(&file, "id");
    let label = Transit::map([("file-id", Transit::Uuid(id)), ("label", Transit::str("Before"))]);
    let version = uuid(&client.ok("create-file-snapshot", label).await, "id");
    let change = rectangle(first_page(&file), "Later").1;
    client.ok("update-file", update(&file, 0, Uuid::new_v4(), vec![change])).await;

    let mut restoring = client.window(client.session, id).await;
    let mut other = client.window(Uuid::new_v4(), id).await;
    assert_eq!(kind(&next_event(&mut restoring).await), "broadcast", "both are connected");
    client.ok("restore-file-snapshot", Transit::map([("file-id", id), ("id", version)])).await;
    let restored = client.read("get-file", id).await;
    assert_eq!(shapes(&restored).len(), 1, "only the root is left");
    let mut event = next_event(&mut other).await;
    if kind(&event) == "broadcast" {
        // The other window can connect before the first one is ready.
        event = next_event(&mut other).await;
    }
    assert_eq!((kind(&event), uuid(&event, "session-id")), ("file-restored", client.session));
    assert_eq!((int(&event, "vern"), event.get("label")), (int(&restored, "vern"), Some(&Transit::str("Before"))));
    // Everybody hears of the deletion, so nothing came before it.
    client.ok("delete-file", Transit::map([("id", id)])).await;
    assert_eq!(kind(&next_event(&mut restoring).await), "file-deleted");
}

fn image_of(file: &Transit, name: &str) -> Uuid {
    let shape = shapes(file).into_iter().find(|shape| shape.get("name").unwrap().as_str() == Some(name)).unwrap();
    uuid(shape.get("fills").unwrap().items().unwrap()[0].get("fill-image").unwrap(), "id")
}

#[tokio::test]
async fn images_of_a_library_stay_in_the_files_that_use_them() {
    let dir = TempDir::new().unwrap();
    let client = Client::start(&dir, true).await;
    let (library, user) = (client.new_file().await, client.new_file().await);
    let (library_id, user_id) = (uuid(&library, "id"), uuid(&user, "id"));
    let foreign = client.new_image(library_id).await;
    let picture = |name: &str| {
        let (_, mut change) = rectangle(first_page(&user), name);
        let image = Transit::map([("id", Transit::Uuid(foreign)), ("width", 2.into()), ("height", 3.into())]);
        change.get_mut("obj").unwrap().set("fills", Transit::Vector(vec![Transit::map([("fill-image", image)])]));
        change
    };
    client.ok("update-file", grouped_update(&user, 0, vec![commit(Uuid::new_v4(), vec![picture("One")])])).await;
    // The editor still knows the image by the id in the library.
    client.ok("update-file", grouped_update(&user, 1, vec![commit(Uuid::new_v4(), vec![picture("Two")])])).await;
    let saved = client.read("get-file", user_id).await;
    let own = image_of(&saved, "One");
    assert!(own != foreign && image_of(&saved, "Two") == own, "one copy per image");

    // A version from the time when files kept the id of the library.
    let version = uuid(&client.ok("create-file-snapshot", Transit::map([("file-id", user_id)])).await, "id");
    {
        let database = rusqlite::Connection::open(config(dir.path(), true).db_path).unwrap();
        let sql = "SELECT data FROM file_snapshot WHERE id = ?1";
        let blob: Vec<u8> = database.query_row(sql, [version.to_string()], |row| row.get(0)).unwrap();
        let data = String::from_utf8(store::unpack(&blob).unwrap().encode()).unwrap();
        assert!(data.contains(&own.to_string()));
        let old = Transit::decode(data.replace(&own.to_string(), &foreign.to_string()).as_bytes()).unwrap();
        let old = rusqlite::params![version.to_string(), store::pack(&old).unwrap()];
        database.execute("UPDATE file_snapshot SET data = ?2 WHERE id = ?1", old).unwrap();
    }
    client.ok("restore-file-snapshot", Transit::map([("file-id", user_id), ("id", version)])).await;
    assert_eq!(image_of(&client.read("get-file", user_id).await, "One"), own);

    client.ok("delete-file", Transit::map([("id", library_id)])).await;
    assert_eq!(client.purge(&[library_id]).await, 200);
    let client = client.restart(&dir).await;
    assert_eq!(client.get(&format!("/assets/by-file-media-id/{foreign}")).await.status(), 404);
    let image = client.get(&format!("/assets/by-file-media-id/{own}")).await;
    assert_eq!((image.status().as_u16(), image.bytes().await.unwrap().as_ref()), (200, PNG));
    assert!(client.export(&[user_id], "include-libraries").await.windows(PNG.len()).any(|bytes| bytes == PNG));
}

#[tokio::test]
async fn a_library_stays_until_no_file_uses_it() {
    let dir = TempDir::new().unwrap();
    let client = Client::start(&dir, true).await;
    let (base, library, user) = (client.new_file().await, client.new_file().await, client.new_file().await);
    let [base, library, user] = [&base, &library, &user].map(|file| uuid(file, "id"));
    client.link(library, base).await;
    client.link(user, library).await;
    for id in [base, library] {
        client.ok("delete-file", Transit::map([("id", id)])).await;
    }
    // The user of the libraries still finds, reads and edits them.
    let known = async |client: &Client| {
        let libraries = client.ok("get-file-libraries", Transit::map([("file-id", user)])).await;
        let mut ids: Vec<Uuid> = libraries.items().unwrap().iter().map(|entry| uuid(entry, "id")).collect();
        ids.sort();
        ids
    };
    let mut both = vec![base, library];
    both.sort();
    assert_eq!(known(&client).await, both);
    let trashed = client.read("get-file", library).await;
    let edit = async |client: &Client, revn: i64, name: &str| {
        let change = rectangle(first_page(&trashed), name).1;
        client.post("update-file", update(&trashed, revn, Uuid::new_v4(), vec![change])).await.0
    };
    assert_eq!(edit(&client, 0, "Main").await, 200);
    assert_eq!(names(&client.read("get-file", library).await), ["Main", "Root Frame"]);
    client.ok("rename-file", Transit::map([("id", Transit::Uuid(library)), ("name", Transit::str("Kit"))])).await;
    let image = client.new_image(library).await;
    let copy = Transit::map([("id", image), ("file-id", library)]);
    client.ok("clone-file-media-object", copy.clone()).await;
    let fields = [("file-id", library.to_string()), ("object-id", "main".into()), ("tag", "component".into())];
    assert_eq!(client.upload("create-file-object-thumbnail", &fields, "media", "main.png", PNG).await.0, 200);
    let version = uuid(&client.ok("create-file-snapshot", Transit::map([("file-id", library)])).await, "id");
    let version = Transit::map([("file-id", library), ("id", version)]);
    client.ok("get-file-snapshot", version.clone()).await;
    assert_eq!(client.purge(&[library, base]).await, 409, "a file outside of the trash uses them");

    let expire = |dir: &TempDir| {
        let database = rusqlite::Connection::open(config(dir.path(), true).db_path).unwrap();
        database.execute("UPDATE file SET deleted_at = 1 WHERE deleted_at IS NOT NULL", []).unwrap();
    };
    expire(&dir);
    let client = client.restart(&dir).await;
    assert_eq!(known(&client).await, both, "the week in the trash is over, but they are in use");
    let trash = client.ok("get-team-deleted-files", Transit::map([("x", 1)])).await;
    let now = store::now_millis();
    let is_shown = |entry: &Transit| matches!(entry.get("will-be-deleted-at"), Some(Transit::Instant(time)) if *time > now);
    assert!(trash.items().unwrap().len() == 2 && trash.items().unwrap().iter().all(is_shown));

    client.ok("delete-file", Transit::map([("id", user)])).await;
    assert_eq!(edit(&client, 1, "Late").await, 404, "no file outside of the trash uses it");
    for (method, params) in [
        ("rename-file", Transit::map([("id", Transit::Uuid(library)), ("name", Transit::str("Late"))])),
        ("clone-file-media-object", copy),
        ("create-file-snapshot", Transit::map([("file-id", library)])),
        ("get-file-snapshot", version.clone()),
        ("restore-file-snapshot", version),
    ] {
        assert_eq!(client.post(method, params).await.0, 404, "{method}");
    }
    assert_eq!(client.purge(&[library]).await, 409, "the file in the trash can come back");
    assert_eq!(client.purge(&[user]).await, 200);
    let client = client.restart(&dir).await;
    let trash = client.ok("get-team-deleted-files", Transit::map([("x", 1)])).await;
    assert!(trash.items().unwrap().is_empty(), "the libraries go after their last user");
}

#[tokio::test]
async fn windows_with_users_of_a_library_get_all_its_changes() {
    let dir = TempDir::new().unwrap();
    let client = Client::start(&dir, true).await;
    let library = client.new_file().await;
    let id = uuid(&library, "id");
    client.ok("set-file-shared", Transit::map([("id", Transit::Uuid(id)), ("is-shared", true.into())])).await;
    let mut events = client.server.engine.events.subscribe();
    let (shape, add) = rectangle(first_page(&library), "Main");
    let size = Transit::map([("type", Transit::kw("set-base-font-size")), ("base-font-size", Transit::str("18px"))]);
    let page = Transit::map([
        ("type", Transit::kw("mod-page")),
        ("id", first_page(&library).into()),
        ("name", Transit::str("Not for others")),
    ]);
    client.ok("update-file", update(&library, 0, Uuid::new_v4(), vec![add, page, size])).await;
    let event = events.recv().await.unwrap().message;
    assert_eq!(event.get("type").unwrap().as_kw(), Some("library-change"));
    let changes = event.get("changes").unwrap().items().unwrap();
    let kinds: Vec<&str> = changes.iter().map(|change| change.get("type").unwrap().as_kw().unwrap()).collect();
    assert_eq!(kinds, ["add-obj", "set-base-font-size"]);
    assert_eq!(uuid(&changes[0], "id"), shape);
}

// --- archives

fn write_archive(path: &Path, entries: &[(&str, &[u8])]) {
    let mut writer = ZipWriter::new(std::fs::File::create(path).unwrap());
    for (name, bytes) in entries {
        writer.start_file(*name, SimpleFileOptions::default()).unwrap();
        writer.write_all(bytes).unwrap();
    }
    writer.finish().unwrap();
}

fn unzip(bytes: &[u8]) -> std::collections::BTreeMap<String, Vec<u8>> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut entries = std::collections::BTreeMap::new();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).unwrap();
        let mut content = Vec::new();
        std::io::Read::read_to_end(&mut entry, &mut content).unwrap();
        entries.insert(entry.name().unwrap().into_owned(), content);
    }
    entries
}

fn plain_numbers(value: serde_json::Value) -> serde_json::Value {
    use serde_json::Value;
    match value {
        Value::Number(number) => number.as_f64().unwrap().into(),
        Value::Array(items) => items.into_iter().map(plain_numbers).collect(),
        Value::Object(entries) => entries.into_iter().map(|(key, value)| (key, plain_numbers(value))).collect(),
        other => other,
    }
}

fn json(bytes: &[u8]) -> serde_json::Value {
    serde_json::from_slice(bytes).unwrap()
}

#[tokio::test]
async fn an_archive_of_penpot_arrives_and_leaves_unchanged() {
    let dir = TempDir::new().unwrap();
    let client = Client::start(&dir, true).await;
    let source = dir.path().join("source.penpot");
    std::fs::write(&source, ARCHIVE).unwrap();
    let imported = client.server.import_penpot(&source).await.unwrap();
    let file = client.read("get-file", imported[0].file_id).await;
    assert_eq!(names(&file), ["Board", "Hello offline", "Root Frame", "red"]);
    let image = shapes(&file).into_iter().find_map(|shape| shape.get_in(&["fills"])?.items()?.first()?.get("fill-image"));
    let image = client.get(&format!("/assets/by-file-media-id/{}", uuid(image.unwrap(), "id"))).await;
    assert_eq!((image.status().as_u16(), image.headers()["content-type"].to_str().unwrap()), (200, "image/png"));

    let exported = client.export(&[imported[0].file_id], "include-libraries").await;
    let (before, after) = (unzip(ARCHIVE), unzip(&exported));
    let folder = |entries: &std::collections::BTreeMap<String, Vec<u8>>| {
        let manifest = json(&entries["manifest.json"]);
        format!("files/{}/", manifest["files"][0]["id"].as_str().unwrap())
    };
    let (old, new) = (folder(&before), folder(&after));
    let mut compared = 0;
    for (name, content) in before.iter().filter(|(name, _)| name.starts_with(&format!("{old}pages/"))) {
        let copy = after.get(&name.replace(&old, &new)).unwrap_or_else(|| panic!("{name} is missing"));
        // Only the ids of images differ, and whole numbers may be written as 0 or 0.0.
        let normal = |value: &[u8]| {
            let mut value = plain_numbers(json(value));
            for fill in value["fills"].as_array_mut().into_iter().flatten() {
                if let Some(image) = fill.get_mut("fillImage").and_then(serde_json::Value::as_object_mut) {
                    image.remove("id");
                }
            }
            value
        };
        assert_eq!(normal(copy), normal(content), "{name}");
        compared += 1;
    }
    assert_eq!(compared, 5, "the page and four shapes");
    let images = |entries: &std::collections::BTreeMap<String, Vec<u8>>| {
        let mut images: Vec<_> = entries.iter().filter(|(name, _)| name.ends_with(".png")).map(|(_, bytes)| bytes.clone()).collect();
        images.sort();
        images
    };
    assert_eq!(images(&before), images(&after));

    // The own export is accepted too, and a copy has its own images.
    let again = dir.path().join("again.penpot");
    std::fs::write(&again, exported).unwrap();
    let copy = client.server.import_penpot(&again).await.unwrap();
    assert_eq!(names(&client.read("get-file", copy[0].file_id).await), names(&file));
    let twin = client.ok("duplicate-file", Transit::map([("file-id", copy[0].file_id)])).await;
    assert_eq!(names(&client.read("get-file", uuid(&twin, "id")).await), names(&file));
}

#[tokio::test]
async fn hostile_and_foreign_archives_are_refused() {
    let dir = TempDir::new().unwrap();
    let client = Client::start(&dir, true).await;
    let path = dir.path().join("test.penpot");
    let id = "5570a12e-c6b0-81a1-8009-281bb6189b0b";
    let manifest = format!(r#"{{"type":"penpot/export-files","version":1,"files":[{{"id":"{id}","name":"A"}}]}}"#);
    let head = |rest: &str| format!(r#"{{"id":"{id}","name":"A","features":["components/v2"],"version":67{rest}}}"#);
    let entry = format!("files/{id}.json");
    let bomb = vec![b' '; 21 * 1024 * 1024];
    type Entries<'a> = Vec<(&'a str, Vec<u8>)>;
    let cases: Vec<(Entries<'_>, &str)> = vec![
        (vec![("../../evil.txt", b"x".to_vec())], "no manifest"),
        (vec![("manifest.json", b"{\"type\":\"other\"}".to_vec())], "no Penpot files"),
        (vec![("manifest.json", manifest.clone().into_bytes())], "lacks the file"),
        (vec![("manifest.json", bomb)], "too large"),
        (vec![("manifest.json", manifest.clone().into_bytes()), (entry.as_str(), head("").into_bytes())], "older version"),
        (
            vec![("manifest.json", manifest.clone().into_bytes()), (entry.as_str(), head("").replace("67", "99").into_bytes())],
            "newer version",
        ),
        (
            vec![
                ("manifest.json", manifest.clone().into_bytes()),
                (entry.as_str(), head("").replace("components/v2", "holograms/v9").into_bytes()),
            ],
            "holograms/v9",
        ),
    ];
    for (entries, expected) in cases {
        let entries: Vec<(&str, &[u8])> = entries.iter().map(|(name, bytes)| (*name, bytes.as_slice())).collect();
        write_archive(&path, &entries);
        let error = client.server.import_penpot(&path).await.unwrap_err().to_string();
        assert!(error.contains(expected), "expected '{expected}' in: {error}");
    }
    std::fs::write(&path, b"PK no zip").unwrap();
    assert!(client.server.import_penpot(&path).await.is_err());
    assert!(!dir.path().parent().unwrap().join("evil.txt").exists());

    let project = Transit::map([("project-id", client.project().await)]);
    let files = client.ok("get-project-files", project).await;
    assert!(files.items().unwrap().is_empty(), "nothing is left of a failed import");
}

#[tokio::test]
async fn a_damaged_archive_leaves_nothing_behind() {
    let dir = TempDir::new().unwrap();
    let client = Client::start(&dir, true).await;
    let mut entries = unzip(ARCHIVE);
    let is_shape = |name: &str| name.matches('/').count() == 4 && !name.ends_with(&format!("{}.json", Uuid::nil()));
    let shape = entries.keys().find(|name| is_shape(name)).unwrap().clone();
    let mut value = json(&entries[&shape]);
    value["selrect"]["width"] = "wide".into();
    entries.insert(shape, value.to_string().into_bytes());
    let path = dir.path().join("damaged.penpot");
    let list: Vec<(&str, &[u8])> = entries.iter().map(|(name, bytes)| (name.as_str(), bytes.as_slice())).collect();
    write_archive(&path, &list);
    let error = client.server.import_penpot(&path).await.unwrap_err();
    assert!(matches!(error, StudioError::Offline(_)), "{error}");
    let files = client.ok("get-project-files", Transit::map([("project-id", client.project().await)])).await;
    assert!(files.items().unwrap().is_empty());
}

#[tokio::test]
async fn shared_libraries_travel_with_their_users() {
    let dir = TempDir::new().unwrap();
    let client = Client::start(&dir, true).await;
    let (library, user) = (client.new_file().await, client.new_file().await);
    let (library_id, user_id) = (uuid(&library, "id"), uuid(&user, "id"));
    client.ok("set-file-shared", Transit::map([("id", Transit::Uuid(library_id)), ("is-shared", true.into())])).await;
    let link = Transit::map([("file-id", user_id), ("library-id", library_id)]);
    client.ok("link-file-to-library", link).await;
    let (_, mut change) = rectangle(first_page(&user), "Linked");
    let fill = Transit::map([
        ("fill-color", Transit::str("#112233")),
        ("fill-color-ref-id", Uuid::new_v4().into()),
        ("fill-color-ref-file", library_id.into()),
    ]);
    change.get_mut("obj").unwrap().set("fills", Transit::Vector(vec![fill]));
    client.ok("update-file", update(&user, 0, Uuid::new_v4(), vec![change])).await;

    let path = dir.path().join("both.penpot");
    std::fs::write(&path, client.export(&[user_id], "include-libraries").await).unwrap();
    let imported = client.server.import_penpot(&path).await.unwrap();
    assert_eq!(imported.len(), 2);
    let (new_user, new_library) = (imported[0].file_id, imported[1].file_id);
    let libraries = client.ok("get-file-libraries", Transit::map([("file-id", new_user)])).await;
    assert_eq!(uuid(&libraries.items().unwrap()[0], "id"), new_library);
    let file = client.read("get-file", new_user).await;
    let reference = |file: &Transit| {
        let shape = shapes(file).into_iter().find(|shape| shape.get("name").unwrap().as_str() == Some("Linked")).unwrap().clone();
        shape.get("fills").unwrap().items().unwrap()[0].get("fill-color-ref-file").and_then(Transit::as_uuid)
    };
    assert_eq!(reference(&file), Some(new_library));

    std::fs::write(&path, client.export(&[user_id], "detach-libraries").await).unwrap();
    let detached = client.server.import_penpot(&path).await.unwrap();
    assert_eq!(detached.len(), 1);
    assert_eq!(reference(&client.read("get-file", detached[0].file_id).await), None);

    let options = Transit::map([
        ("file-ids", Transit::vector([user_id])),
        ("export-type", Transit::kw("merge-libraries")),
    ]);
    let mut job = client.ok("create-export-binfile-job", Transit::map([("params", options)])).await;
    while job.get("status").unwrap().as_name() == Some("running") {
        job = client.read("get-job", uuid(&job, "id")).await;
    }
    assert_eq!(job.get("status").unwrap().as_name(), Some("failed"), "unsupported merges are not hidden");
}

#[tokio::test]
async fn methods_accept_json() {
    let dir = TempDir::new().unwrap();
    let client = Client::start(&dir, false).await;
    let mut headers = HeaderMap::new();
    headers.insert("cookie", client.cookie.parse().unwrap());
    headers.insert("accept", HeaderValue::from_static("application/json"));
    let body = serde_json::json!({"projectId": client.project().await, "name": "From JSON"});
    let request = client.http.post(client.url("/api/rpc/command/create-file")).headers(headers).json(&body);
    let created: serde_json::Value = request.send().await.unwrap().json().await.unwrap();
    assert_eq!(created["name"], "From JSON");
    assert!(created["data"]["pagesIndex"].is_object());
}
