//! The isolated window of each workspace: creation, extra windows, closing and clearing its data.
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use base64::{Engine as _, prelude::BASE64_STANDARD};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, ipc::CapabilityBuilder, webview::{NewWindowResponse, PageLoadEvent}};
use tauri_plugin_opener::OpenerExt;
use url::Url;
use uuid::Uuid;

use crate::{
    brand, designs,
    error::{Result, StudioError},
    proxy::ProxyTarget,
    state::{self, AppState},
    workspaces::Workspace,
};

const CANVAS_BRIDGE_JS: &str = include_str!("../../launcher-ui/mcp-canvas-bridge.js");
const FONT_BRIDGE_JS: &str = include_str!("../../launcher-ui/font-bridge.js");
/// The loader while a workspace starts, and our own pages: Home, team, account, sign-in, editor and presentation (see
/// `launcher-ui/studio/README.md`), with a stylesheet for the few pages that stay the server's own. The parts share one scope, so that a page sees none of
/// their names. All of it runs before Penpot does: `workspace-dressing.js` leaves other origins alone, and `route.js`
/// decides whose page an address belongs to.
const DRESSING_JS: &str = concat!(
    "(() => {\n",
    include_str!("../../launcher-ui/bars3d.js"),
    "\n",
    include_str!("../../launcher-ui/stage.js"),
    "\n",
    include_str!("../../launcher-ui/workspace-dressing.js"),
    "\n",
    include_str!("../../launcher-ui/studio/route.js"),
    "\nconst studio = () => {\nconst CSS_OF_STUDIO = __STUDIO_CSS__;\n",
    include_str!("../../launcher-ui/studio/engine.js"),
    include_str!("../../launcher-ui/studio/engine-library.js"),
    include_str!("../../launcher-ui/studio/engine-prototype.js"),
    include_str!("../../launcher-ui/studio/engine-comments.js"),
    include_str!("../../launcher-ui/studio/engine-tokens.js"),
    include_str!("../../launcher-ui/studio/engine-viewer.js"),
    include_str!("../../launcher-ui/studio/engine-grid.js"),
    include_str!("../../launcher-ui/studio/engine-fonts.js"),
    include_str!("../../launcher-ui/studio/engine-notice.js"),
    include_str!("../../launcher-ui/studio/icons.js"),
    include_str!("../../launcher-ui/studio/kit.js"),
    include_str!("../../launcher-ui/studio/color.js"),
    include_str!("../../launcher-ui/studio/server.js"),
    include_str!("../../launcher-ui/studio/tabs.js"),
    include_str!("../../launcher-ui/studio/assets.js"),
    include_str!("../../launcher-ui/studio/libraries.js"),
    include_str!("../../launcher-ui/studio/component.js"),
    include_str!("../../launcher-ui/studio/tokens.js"),
    include_str!("../../launcher-ui/studio/prototype.js"),
    include_str!("../../launcher-ui/studio/inspect.js"),
    include_str!("../../launcher-ui/studio/comments.js"),
    include_str!("../../launcher-ui/studio/versions.js"),
    include_str!("../../launcher-ui/studio/rulers.js"),
    include_str!("../../launcher-ui/studio/handles.js"),
    include_str!("../../launcher-ui/studio/export.js"),
    include_str!("../../launcher-ui/studio/share.js"),
    include_str!("../../launcher-ui/studio/left.js"),
    include_str!("../../launcher-ui/studio/grid.js"),
    include_str!("../../launcher-ui/studio/right.js"),
    include_str!("../../launcher-ui/studio/tools.js"),
    include_str!("../../launcher-ui/studio/thumbs.js"),
    include_str!("../../launcher-ui/studio/import.js"),
    include_str!("../../launcher-ui/studio/home.js"),
    include_str!("../../launcher-ui/studio/people.js"),
    include_str!("../../launcher-ui/studio/fonts.js"),
    include_str!("../../launcher-ui/studio/account.js"),
    include_str!("../../launcher-ui/studio/login.js"),
    include_str!("../../launcher-ui/studio/notices.js"),
    include_str!("../../launcher-ui/studio/present.js"),
    include_str!("../../launcher-ui/studio/waiting.js"),
    include_str!("../../launcher-ui/studio/shell.js"),
    "\nShell.start();\n};\nbegin(studio);\n})();"
);
const EDITOR_CSS: &str = concat!(
    include_str!("../../launcher-ui/studio/studio.css"),
    include_str!("../../launcher-ui/studio/tabs.css"),
    include_str!("../../launcher-ui/studio/left.css"),
    include_str!("../../launcher-ui/studio/right.css"),
    include_str!("../../launcher-ui/studio/assets.css"),
    include_str!("../../launcher-ui/studio/component.css"),
    include_str!("../../launcher-ui/studio/tokens.css"),
    include_str!("../../launcher-ui/studio/prototype.css"),
    include_str!("../../launcher-ui/studio/comments.css"),
    include_str!("../../launcher-ui/studio/rulers.css"),
    include_str!("../../launcher-ui/studio/tools.css"),
    include_str!("../../launcher-ui/studio/home.css"),
    include_str!("../../launcher-ui/studio/login.css"),
    include_str!("../../launcher-ui/studio/pages.css"),
    include_str!("../../launcher-ui/studio/fonts.css"),
    include_str!("../../launcher-ui/studio/share.css"),
    include_str!("../../launcher-ui/studio/present.css"),
    include_str!("../../launcher-ui/studio/waiting.css"),
);
const CONFIG_PLACEHOLDER: &str = "__STUDIO_CONFIG__";

/// `DRESSING_JS` with the stylesheets in it. The fonts are part of the stylesheet, because a page of a server
/// cannot load files of the app.
static DRESSING: LazyLock<String> = LazyLock::new(|| {
    let fonts: [(&str, &[u8]); 4] = [
        ("__SANS__", include_bytes!("../../launcher-ui/fonts/Geist-latin.woff2")),
        ("__SANS_EXT__", include_bytes!("../../launcher-ui/fonts/Geist-latin-ext.woff2")),
        ("__MONO__", include_bytes!("../../launcher-ui/fonts/Geist-Mono-latin.woff2")),
        ("__MONO_EXT__", include_bytes!("../../launcher-ui/fonts/Geist-Mono-latin-ext.woff2")),
    ];
    let skin = fonts.iter().fold(include_str!("../../launcher-ui/workspace-skin.css").to_owned(), |css, (name, font)| {
        css.replace(name, &format!("data:font/woff2;base64,{}", BASE64_STANDARD.encode(font)))
    });
    DRESSING_JS
        .replace("__STUDIO_SKIN__", &serde_json::Value::String(skin).to_string())
        .replace("__STUDIO_CSS__", &serde_json::Value::String(EDITOR_CSS.to_owned()).to_string())
});

/// For WebView2. Replaces the default arguments of Tauri, which also switch SmartScreen off; that is
/// meant for local content. The rest keeps timers running while the window is minimised or covered,
/// because that is where it is when the user talks to an MCP client.
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,CalculateNativeWinOcclusion \
    --disable-background-timer-throttling --disable-renderer-backgrounding --disable-backgrounding-occluded-windows";

/// Windows that pages of one workspace may have opened at the same time, besides the main window.
const MAX_EXTRA_WINDOWS: usize = 8;
/// Pages may open this many windows or browser tabs at once, and then one per second.
const POPUP_BURST: f64 = 3.0;

/// More returns from a login than this within the given time are a redirect loop. A normal login needs
/// two: one for a gate in front of the server and one for Penpot itself.
const MAX_RETURNS: usize = 3;
const RETURNS_WITHIN: Duration = Duration::from_secs(60);

// ---------- bookkeeping ----------

/// `ws-<uuid without dashes>-<random>`. Every window gets a label of its own: Tauri never takes back
/// a permission, so a label that is used again would keep the rights of the server it showed before.
fn new_label(id: Uuid) -> String {
    format!("ws-{}-{:08x}", id.simple(), rand::random::<u32>())
}

/// The workspace a window belongs to. The label comes from Tauri, so a page cannot forge it.
pub fn workspace_of_label(label: &str) -> Option<Uuid> {
    label.strip_prefix("ws-")?.get(..32)?.parse().ok()
}

#[derive(Default)]
pub struct Windows(Mutex<Inner>);

#[derive(Default)]
struct Inner {
    /// Label of the main window of each workspace.
    main: HashMap<Uuid, String>,
    /// The origin each window was opened for. Windows are listed before they exist.
    origins: HashMap<String, Url>,
    popups: HashMap<Uuid, Allowance>,
    locks: HashMap<Uuid, Arc<tokio::sync::Mutex<()>>>,
}

struct Allowance {
    left: f64,
    since: Instant,
}

impl Allowance {
    fn take(&mut self, now: Instant) -> bool {
        self.left = (self.left + now.duration_since(self.since).as_secs_f64()).min(POPUP_BURST);
        self.since = now;
        let allowed = self.left >= 1.0;
        if allowed {
            self.left -= 1.0;
        }
        allowed
    }
}

/// An identity provider sends the user back to the real address of the server. In a workspace with custom
/// headers that address lacks the headers and the login of the proxy, so the window opens the same page
/// behind the proxy. A gate that keeps its login in a cookie of the real address then asks for a login
/// again, and again: after a few returns the window stays at the real address. Penpot works there, but
/// without local fonts and MCP.
#[derive(Default)]
struct Returns {
    recent: Vec<Instant>,
    given_up: bool,
}

impl Returns {
    fn allowed(&mut self, now: Instant) -> bool {
        self.recent.retain(|at| now.duration_since(*at) < RETURNS_WITHIN);
        self.recent.push(now);
        if !self.given_up && self.recent.len() > MAX_RETURNS {
            self.given_up = true;
            tracing::warn!("the login of this server does not work through the proxy; the window stays at its real address, without local fonts and MCP");
        }
        !self.given_up
    }
}

impl Windows {
    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Hold this while opening, closing, editing or clearing a workspace. Never take it on the main
    /// thread: creating a window waits for that thread.
    pub fn exclusive(&self, id: Uuid) -> Arc<tokio::sync::Mutex<()>> {
        self.inner().locks.entry(id).or_default().clone()
    }

    fn main(&self, id: Uuid) -> Option<String> {
        self.inner().main.get(&id).cloned()
    }

    pub fn closed(&self, label: &str) {
        let mut inner = self.inner();
        inner.origins.remove(label);
        inner.main.retain(|_, main| main != label);
    }

    /// Whether a page of this workspace may open one more window or browser tab now. Pages can ask
    /// without a click, and neither WebView2 nor Tauri limits that.
    fn popup_allowed(&self, id: Uuid) -> bool {
        let now = Instant::now();
        self.inner().popups.entry(id).or_insert(Allowance { left: POPUP_BURST, since: now }).take(now)
    }

    fn extra_windows(&self, id: Uuid) -> usize {
        let inner = self.inner();
        inner.origins.keys().filter(|label| workspace_of_label(label) == Some(id) && inner.main.get(&id) != Some(*label)).count()
    }
}

fn window_title(workspace: &Workspace) -> String {
    format!("{} — {}", workspace.name, brand::NAME)
}

fn of_workspace(app: &AppHandle, id: Uuid) -> impl Iterator<Item = WebviewWindow> {
    app.webview_windows().into_iter().filter(move |(label, _)| workspace_of_label(label) == Some(id)).map(|(_, window)| window)
}

/// Tells the launcher that the list, the open windows or the active workspace changed.
pub fn notify_launcher(app: &AppHandle) {
    let _ = app.emit_to("launcher", "launcher://workspaces-changed", ());
}

// ---------- opening ----------

/// The folder with everything that belongs to one workspace on this computer.
pub fn data_dir(app: &AppHandle, id: Uuid) -> Result<PathBuf> {
    Ok(state::data_root(app)?.join("workspaces").join(id.to_string()))
}

struct Target {
    /// First URL to load.
    entry: Url,
    /// Origin that may use the bridges.
    origin: Url,
}

async fn resolve_target(app: &AppHandle, workspace: &Workspace) -> Result<Target> {
    let state = app.state::<AppState>();
    if workspace.is_local_offline {
        let engine = state.offline(app).await?;
        return Ok(Target { entry: engine.entry_url.clone(), origin: engine.origin.clone() });
    }
    let server_url = workspace.server_url.clone().ok_or_else(|| StudioError::InvalidInput("this workspace has no server URL".into()))?;
    if workspace.custom_headers.is_empty() {
        return Ok(Target { entry: server_url.clone(), origin: server_url });
    }
    // A WebView can only add headers to its first navigation, so these workspaces go through the proxy.
    let target = ProxyTarget { workspace_id: workspace.id, server_url, custom_headers: workspace.custom_headers.clone() };
    let handle = state.proxies.ensure(target).await?;
    Ok(Target { entry: handle.entry_url, origin: handle.origin })
}

/// Shows the window of a workspace and creates it when needed. Window creation on Windows deadlocks
/// inside a synchronous command, so everything here is async.
pub async fn open(app: &AppHandle, id: Uuid) -> Result<WebviewWindow> {
    let state = app.state::<AppState>();
    let lock = state.windows.exclusive(id);
    let _exclusive = lock.lock().await;
    let workspace = state.workspaces.get(id)?;
    let window = match state.windows.main(id).and_then(|label| app.get_webview_window(&label)) {
        Some(window) => window,
        None => {
            let target = resolve_target(app, &workspace).await?;
            let label = new_label(id);
            state.windows.inner().main.insert(id, label.clone());
            build_window(app, &workspace, &label, target.entry, &target.origin)?
        }
    };
    // The window is there. What fails from here on is worth a log line, not an error for the user.
    if let Err(error) = window.unminimize().and_then(|()| window.show()).and_then(|()| window.set_focus()) {
        tracing::warn!(%error, "could not bring a window to the front");
    }
    if let Err(error) = state.workspaces.mark_opened(id) {
        tracing::warn!(%error, "could not store when a workspace was opened");
    }
    notify_launcher(app);
    Ok(window)
}

fn build_window(app: &AppHandle, workspace: &Workspace, label: &str, entry: Url, origin: &Url) -> Result<WebviewWindow> {
    let state = app.state::<AppState>();
    state.windows.inner().origins.insert(label.to_owned(), origin.clone());
    let window = try_build_window(app, workspace, label, entry, origin);
    if window.is_err() {
        state.windows.closed(label);
    }
    window
}

fn try_build_window(app: &AppHandle, workspace: &Workspace, label: &str, entry: Url, origin: &Url) -> Result<WebviewWindow> {
    let page_origin = origin.origin().ascii_serialization();

    // IPC is granted to this pair only: this window, showing this origin. Listening to Tauri events is
    // left out on purpose, because a page could then read the events of every other window.
    let capability = CapabilityBuilder::new(format!("{label}-bridge"))
        .local(false)
        .remote(format!("{page_origin}/*"))
        .window(label)
        .permission("allow-mcp-canvas-subscribe")
        .permission("allow-mcp-command-response")
        .permission("allow-mcp-canvas-status")
        .permission("allow-list-local-fonts")
        .permission("allow-read-local-font")
        // The import on the Home page: only files that the person picks in the system's dialog.
        .permission("allow-pick-designs")
        .permission("allow-convert-design")
        .permission("allow-read-design")
        .permission("allow-drop-design");
    app.add_capability(capability)?;

    // The isolation itself: cookies, localStorage, IndexedDB and cache live in this folder.
    let profile = data_dir(app, workspace.id)?.join("webview");
    std::fs::create_dir_all(&profile)?;

    // `server` is only shown on the sign-in page: behind the proxy the page cannot know it.
    let server = workspace.server_url.as_ref().and_then(Url::host_str);
    let config = serde_json::json!({ "origin": page_origin, "nonce": Uuid::new_v4(), "label": label, "server": server, "offline": workspace.is_local_offline }).to_string();
    let builder = WebviewWindowBuilder::new(app, label, WebviewUrl::External(entry))
        .title(window_title(workspace))
        .inner_size(1440.0, 900.0)
        .min_inner_size(960.0, 600.0)
        // Laptop screens with display scaling are often smaller than the default size.
        .prevent_overflow()
        .center()
        .data_directory(profile)
        // All windows with the same data folder must use the same arguments.
        .additional_browser_args(BROWSER_ARGS)
        // macOS ignores data_directory and isolates by profile id instead.
        .profile_identifier(*workspace.id.as_bytes())
        // Penpot has its own HTML5 drag and drop.
        .disable_drag_drop_handler()
        .initialization_script_for_all_frames(CANVAS_BRIDGE_JS.replace(CONFIG_PLACEHOLDER, &config))
        .initialization_script(FONT_BRIDGE_JS.replace(CONFIG_PLACEHOLDER, &config))
        .initialization_script(DRESSING.replace(CONFIG_PLACEHOLDER, &config))
        // The colour of the loader, so that nothing flashes before it.
        .background_color(tauri::window::Color(0x17, 0x17, 0x1B, 0xFF))
        // Single sign-on may leave the server, but only over http(s). IPC stays limited to `origin`.
        .on_navigation({
            let (app, id, label, returns) = (app.clone(), workspace.id, label.to_owned(), Mutex::new(Returns::default()));
            move |url| {
                let inside = app.state::<AppState>().proxies.local_url(id, url);
                if let Some(inside) = inside.filter(|_| returns.lock().unwrap_or_else(PoisonError::into_inner).allowed(Instant::now())) {
                    let (app, label) = (app.clone(), label.clone());
                    // Not from within this handler: the WebView is busy with the navigation it asks about.
                    tauri::async_runtime::spawn(async move {
                        if let Some(Err(error)) = app.get_webview_window(&label).map(|window| window.navigate(inside)) {
                            tracing::warn!(%error, "could not return to the proxy after a login");
                        }
                    });
                    return false;
                }
                matches!(url.scheme(), "https" | "http" | "about" | "blob" | "data")
            }
        })
        // After a move to another site, for example for single sign-on, no canvas is left to talk to.
        .on_page_load({
            let origin = origin.clone();
            move |window, payload| {
                if payload.event() != PageLoadEvent::Started {
                    return;
                }
                designs::page_left(window.app_handle(), window.label());
                if payload.url().origin() != origin.origin() {
                    let state = window.state::<AppState>();
                    state.channels.lock().unwrap_or_else(PoisonError::into_inner).remove(window.label());
                    state.bridge.set_status(window.label(), None);
                }
            }
        })
        .on_new_window({
            let (app, id, origin) = (app.clone(), workspace.id, origin.clone());
            move |url, _features| {
                open_from_page(&app, id, &origin, url);
                NewWindowResponse::Deny
            }
        });
    Ok(builder.build()?)
}

/// `window.open` and `target="_blank"`: Penpot's own pages get another window that shares the login,
/// everything else goes to the system browser.
fn open_from_page(app: &AppHandle, id: Uuid, origin: &Url, url: Url) {
    let own_page = url.origin() == origin.origin();
    if !own_page && !matches!(url.scheme(), "https" | "http" | "mailto") {
        return;
    }
    let state = app.state::<AppState>();
    if !state.windows.popup_allowed(id) || (own_page && state.windows.extra_windows(id) >= MAX_EXTRA_WINDOWS) {
        tracing::warn!("a page asked for too many windows; one was not opened");
        return;
    }
    if !own_page {
        if let Err(error) = app.opener().open_url(url.as_str(), None::<&str>) {
            tracing::warn!(%error, "could not open the system browser");
        }
        return;
    }
    let (app, origin) = (app.clone(), origin.clone());
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let lock = state.windows.exclusive(id);
        let _exclusive = lock.lock().await;
        // The workspace may have been edited, cleared or deleted since the click.
        let still_open = state.windows.inner().origins.iter().any(|(label, current)| workspace_of_label(label) == Some(id) && *current == origin);
        let Ok(workspace) = state.workspaces.get(id) else { return };
        if !still_open {
            return;
        }
        match build_window(&app, &workspace, &new_label(id), url, &origin) {
            Ok(window) => drop(window.set_focus()),
            Err(error) => tracing::warn!(%error, "could not open an extra window"),
        }
        notify_launcher(&app);
    });
}

// ---------- closing and clearing; the caller holds the lock of the workspace ----------

/// Shows a new name in the title of windows that stay open.
pub fn retitle(app: &AppHandle, workspace: &Workspace) {
    for window in of_workspace(app, workspace.id) {
        let _ = window.set_title(&window_title(workspace));
    }
}

pub fn close(app: &AppHandle, id: Uuid) {
    for window in of_workspace(app, id) {
        let _ = window.destroy();
    }
}

/// Deletes cookies, storage and cache. Removing the folder is not enough while the browser process
/// lives: it keeps cookies in memory and writes them back. So the page is unloaded and the browser
/// clears its own data first. It releases the files shortly after the window is gone (on Windows up
/// to a few seconds), so the removal is retried.
pub async fn clear_profile(app: &AppHandle, id: Uuid) -> Result<()> {
    let dir = data_dir(app, id)?.join("webview");
    let blank = Url::parse("about:blank").map_err(StudioError::other)?;
    let window = of_workspace(app, id).next();
    // WebKitGTK keeps the cookies of a closed window until the application ends, so an invisible
    // window has to ask for the removal. WebView2 ends its process with the last window.
    #[cfg(target_os = "linux")]
    let window = match window {
        None if dir.exists() => {
            let builder = WebviewWindowBuilder::new(app, new_label(id), WebviewUrl::External(blank.clone()));
            Some(builder.data_directory(dir.clone()).visible(false).build()?)
        }
        window => window,
    };
    if let Some(window) = window {
        if let Err(error) = window.navigate(blank) {
            tracing::warn!(%error, "could not unload the page before clearing its data");
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
        if let Err(error) = window.clear_all_browsing_data() {
            tracing::warn!(%error, "the browser could not clear its data");
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    close(app, id);
    tokio::time::sleep(Duration::from_millis(300)).await;
    #[cfg(target_vendor = "apple")]
    app.remove_profile(*id.as_bytes()).await?;
    let mut last = None;
    for attempt in 0..20u64 {
        match tokio::fs::remove_dir_all(&dir).await {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => last = Some(e),
        }
        tokio::time::sleep(Duration::from_millis(100 + attempt * 50)).await;
    }
    Err(last.map_or_else(|| StudioError::other("the session data could not be removed"), Into::into))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_are_new_every_time_and_lead_back_to_their_workspace() {
        let id = Uuid::new_v4();
        let (a, b) = (new_label(id), new_label(id));
        assert_ne!(a, b);
        assert_eq!((workspace_of_label(&a), workspace_of_label(&b)), (Some(id), Some(id)));
        assert_eq!(workspace_of_label("launcher"), None);
        assert_eq!(workspace_of_label("ws-short"), None);
    }

    #[test]
    fn the_window_script_carries_its_stylesheet_and_fonts() {
        for placeholder in ["__STUDIO_SKIN__", "__STUDIO_CSS__", "__SANS", "__MONO"] {
            assert!(!DRESSING.contains(placeholder), "{placeholder}");
        }
        assert!(DRESSING.contains(CONFIG_PLACEHOLDER));
        assert_eq!(DRESSING.matches("data:font/woff2;base64,").count(), 4);
        // The stylesheet is inside of a JavaScript string.
        let start = DRESSING.find("const SKIN = ").unwrap() + "const SKIN = ".len();
        let skin: String = serde_json::Deserializer::from_str(&DRESSING[start..]).into_iter().next().unwrap().unwrap();
        assert!(skin.contains("body.light") && skin.matches('{').count() == skin.matches('}').count());
        assert_eq!(EDITOR_CSS.matches('{').count(), EDITOR_CSS.matches('}').count());
    }

    #[test]
    fn the_editor_is_put_together_in_the_agreed_order() {
        let order: HashMap<String, Vec<String>> = serde_json::from_str(include_str!("../../launcher-ui/studio/order.json")).unwrap();
        for (kind, whole) in [("early", DRESSING_JS), ("js", DRESSING_JS), ("css", EDITOR_CSS)] {
            let mut from = 0;
            for name in &order[kind] {
                let part = std::fs::read_to_string(format!("{}/../launcher-ui/studio/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap();
                from += whole[from..].find(&part).unwrap_or_else(|| panic!("{name} is missing or too late")) + part.len();
            }
        }
    }

    #[test]
    fn pages_cannot_flood_the_desktop_with_windows() {
        let start = Instant::now();
        let mut allowance = Allowance { left: POPUP_BURST, since: start };
        let burst = (0..50).filter(|_| allowance.take(start)).count();
        assert_eq!(burst, 3);
        assert!(!allowance.take(start + Duration::from_millis(400)));
        assert!(allowance.take(start + Duration::from_millis(1500)));
        assert_eq!((0..50).filter(|_| allowance.take(start + Duration::from_secs(60))).count(), 3);
    }

    #[test]
    fn a_login_that_never_succeeds_behind_the_proxy_stops_returning_there() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let mut returns = Returns::default();
        // Logins now and then are normal, also several at once.
        assert!([0, 1, 2, 100, 101, 102, 4000].into_iter().all(|s| returns.allowed(at(s))));
        assert!(returns.allowed(at(5000)) && returns.allowed(at(5001)) && returns.allowed(at(5002)));
        assert!(!returns.allowed(at(5003)), "a loop ends");
        assert!(!returns.allowed(at(9000)), "and does not start again on a reload");
    }

    #[test]
    fn closed_windows_lose_their_origin() {
        let (windows, id) = (Windows::default(), Uuid::new_v4());
        let (main, extra) = (new_label(id), new_label(id));
        let origin = Url::parse("https://design.example.com/").unwrap();
        windows.inner().main.insert(id, main.clone());
        for label in [&main, &extra] {
            windows.inner().origins.insert(label.clone(), origin.clone());
        }
        assert_eq!((windows.extra_windows(id), windows.extra_windows(Uuid::new_v4())), (1, 0));
        windows.closed(&extra);
        assert_eq!((windows.extra_windows(id), windows.main(id)), (0, Some(main.clone())));
        windows.closed(&main);
        assert_eq!((windows.main(id), windows.inner().origins.get(&main)), (None, None));
    }
}
