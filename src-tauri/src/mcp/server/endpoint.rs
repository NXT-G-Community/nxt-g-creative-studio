//! The file in which the running application leaves its MCP address and token.
//!
//! Compiled into the application and, through `#[path]`, into the stdio bridge. It must not use
//! anything else from this crate.
use std::path::{Path, PathBuf};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Replaces the default location, for tests and for a second installation.
pub const PATH_VARIABLE: &str = "NXT_G_STUDIO_ENDPOINT";
/// The `identifier` in `tauri.conf.json`: this folder is Tauri's `app_config_dir`.
const APP_FOLDER: &str = "dev.nxt-g.creative-studio";
const FILE_NAME: &str = "mcp-endpoint.json";

pub const MCP_PATH: &str = "/mcp";
pub const IDENTITY_PATH: &str = "/identity";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Endpoint {
    /// `http://127.0.0.1:3450`, without a path.
    pub origin: String,
    pub token: String,
}

/// `None`: the operating system reports no configuration folder.
pub fn default_path() -> Option<PathBuf> {
    match std::env::var_os(PATH_VARIABLE).filter(|v| !v.is_empty()) {
        Some(path) => Some(path.into()),
        None => Some(dirs::config_dir()?.join(APP_FOLDER).join(FILE_NAME)),
    }
}

pub fn read(path: &Path) -> std::io::Result<Endpoint> {
    Ok(serde_json::from_slice(&std::fs::read(path)?)?)
}

impl Endpoint {
    /// What `GET /identity?nonce=...` answers. The bridge checks it before it sends the token, because
    /// after the end of the application another program may listen on its port. That program could pass
    /// the question on to a restarted application, so the answer is valid for one address only.
    pub fn proof(&self, nonce: &str) -> String {
        let mut hash = Sha256::new();
        for part in [self.token.as_str(), self.origin.as_str(), nonce] {
            hash.update(part);
            hash.update([0]);
        }
        URL_SAFE_NO_PAD.encode(hash.finalize())
    }
}
