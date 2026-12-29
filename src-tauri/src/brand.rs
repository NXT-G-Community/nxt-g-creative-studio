//! The names of this program, in one place.
pub const NAME: &str = "NXT-G Creative Studio";
pub const PUBLISHER: &str = "NXT-G";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The `identifier` in `tauri.conf.json`: the name of the data folders.
pub const IDENTIFIER: &str = "dev.nxt-g.creative-studio";
pub const APP_EXE: &str = if cfg!(windows) { "nxt-g-studio.exe" } else { "nxt-g-studio" };
pub const BRIDGE_EXE: &str = if cfg!(windows) { "nxt-g-mcp.exe" } else { "nxt-g-mcp" };
/// The name of the MCP server in the configuration of a client.
pub const MCP_SERVER: &str = "nxt-g-creative-studio";
