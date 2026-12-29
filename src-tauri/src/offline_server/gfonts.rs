//! Google Fonts for the offline studio, with a copy of every downloaded file on disk.
//!
//! Penpot asks its own server for these fonts, and nginx in the Penpot frontend image passes the requests on to
//! Google. Here a file is downloaded when a design needs it for the first time and then stays on this computer, so
//! the design looks the same without internet. Google sees the address of this computer and the name of the font,
//! and nothing of the design.
//!
//! Stored files are never checked for changes: the address of a font file contains its version.
use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use axum::body::Bytes;
use reqwest::{Client, Url, header, redirect};
use sha2::{Digest, Sha256};

/// Google chooses the font format by browser. This is the one nginx names in the Penpot frontend image; every
/// browser engine that Tauri uses reads the same format.
const BROWSER: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/113.0.0.0 Safari/537.36";
/// Emoji and Chinese fonts have more than 20 MB.
const MAX_FONT_BYTES: usize = 64 * 1024 * 1024;
const MAX_CSS_BYTES: usize = 8 * 1024 * 1024;
/// Browsers open only a few connections to one server. Without internet, a design with many fonts must not keep
/// them all waiting, because saving needs them too. This is the pause after an address did not answer.
const PAUSE_WITHOUT_INTERNET: Duration = Duration::from_secs(30);
/// For a whole file, so that a slow connection gets a large font too. A silent one ends much sooner.
const DOWNLOAD_LIMIT: Duration = Duration::from_secs(15 * 60);

pub struct GoogleFonts {
    /// None when this computer has no usable certificates.
    http: Option<Client>,
    folder: PathBuf,
    css: Url,
    files: Url,
    /// Host -> end of its pause. Networks may block one of the two hosts and let the other one through.
    pauses: Mutex<HashMap<String, Instant>>,
}

pub struct Asset {
    pub bytes: Bytes,
    pub content_type: &'static str,
}

#[derive(Debug, thiserror::Error)]
pub enum Failure {
    #[error("this is not an address of a Google font")]
    Address,
    #[error("{0}")]
    Download(String),
}

impl GoogleFonts {
    pub fn new(folder: PathBuf) -> Self {
        let url = |address| Url::parse(address).expect("constant URL");
        Self::with_sources(folder, url("https://fonts.googleapis.com/css"), url("https://fonts.gstatic.com/s/"))
    }

    pub fn with_sources(folder: PathBuf, css: Url, files: Url) -> Self {
        let http = Client::builder()
            .user_agent(BROWSER)
            .redirect(redirect::Policy::none())
            .connect_timeout(Duration::from_secs(4))
            .read_timeout(Duration::from_secs(15))
            .timeout(DOWNLOAD_LIMIT)
            .build();
        let http = http.inspect_err(|error| tracing::warn!(%error, "Google Fonts are not available")).ok();
        Self { http, folder, css, files, pauses: Mutex::default() }
    }

    /// The `@font-face` rules of `family`, written as Penpot writes it: `Inter:regular,700italic`.
    pub async fn css(&self, family: &str) -> Result<Asset, Failure> {
        let known = |c: char| c.is_ascii_alphanumeric() || " :,-_".contains(c);
        if family.is_empty() || family.len() > 300 || !family.chars().all(known) {
            return Err(Failure::Address);
        }
        let mut address = self.css.clone();
        address.query_pairs_mut().append_pair("family", family).append_pair("display", "block");
        let is_css = |bytes: &[u8]| bytes.windows(10).any(|part| part == b"@font-face");
        let bytes = self.load(address, MAX_CSS_BYTES, is_css).await?;
        Ok(Asset { bytes, content_type: "text/css; charset=utf-8" })
    }

    /// One font file. `path` is what follows `https://fonts.gstatic.com/s/`: family, version and file name.
    pub async fn file(&self, path: &str) -> Result<Asset, Failure> {
        // No part begins with a dot, so none of them leads to another folder.
        let plain = |part: &str| !part.is_empty() && !part.starts_with('.') && part.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
        let content_type = match path.rsplit_once('.').map(|(_, extension)| extension) {
            Some("ttf") => "font/ttf",
            Some("otf") => "font/otf",
            Some("woff") => "font/woff",
            Some("woff2") => "font/woff2",
            _ => return Err(Failure::Address),
        };
        if path.len() > 500 || path.split('/').count() != 3 || !path.split('/').all(plain) {
            return Err(Failure::Address);
        }
        let address = self.files.join(path).map_err(|_| Failure::Address)?;
        let is_font = |bytes: &[u8]| [&b"\0\x01\0\0"[..], b"OTTO", b"true", b"ttcf", b"wOFF", b"wOF2"].iter().any(|magic| bytes.starts_with(magic));
        Ok(Asset { bytes: self.load(address, MAX_FONT_BYTES, is_font).await?, content_type })
    }

    async fn load(&self, address: Url, limit: usize, is_complete: impl Fn(&[u8]) -> bool) -> Result<Bytes, Failure> {
        let name: String = Sha256::digest(address.as_str()).iter().map(|byte| format!("{byte:02x}")).collect();
        let stored = self.folder.join(name);
        if let Some(bytes) = tokio::fs::read(&stored).await.ok().filter(|bytes| is_complete(bytes)) {
            return Ok(bytes.into());
        }
        let bytes = self.download(address, limit).await?;
        if !is_complete(&bytes) {
            return Err(Failure::Download("the answer is not a font".into()));
        }
        let (folder, copy) = (self.folder.clone(), bytes.clone());
        let written = tokio::task::spawn_blocking(move || {
            std::fs::create_dir_all(&folder)?;
            let mut file = tempfile::NamedTempFile::new_in(&folder)?;
            file.write_all(&copy)?;
            // The name must not outlive the content in a power cut: a stored file is never downloaded again.
            file.as_file().sync_all()?;
            file.persist(stored)?;
            Ok::<_, std::io::Error>(())
        });
        if let Ok(Err(error)) = written.await {
            tracing::warn!(%error, "a Google font could not be stored for use without internet");
        }
        Ok(bytes)
    }

    async fn download(&self, address: Url, limit: usize) -> Result<Bytes, Failure> {
        let http = self.http.as_ref().ok_or_else(|| Failure::Download("no HTTP client".into()))?;
        let host = address.host_str().unwrap_or_default().to_owned();
        if self.pauses().get(&host).is_some_and(|end| Instant::now() < *end) {
            return Err(Failure::Download(format!("{host} did not answer a moment ago")));
        }
        let failed = |error: reqwest::Error| {
            if error.is_connect() || error.is_timeout() {
                self.pauses().insert(host.clone(), Instant::now() + PAUSE_WITHOUT_INTERNET);
            }
            Failure::Download(error.without_url().to_string())
        };
        let mut answer = http.get(address).header(header::ACCEPT, "*/*").send().await.map_err(failed)?;
        self.pauses().remove(&host);
        if answer.status() != reqwest::StatusCode::OK {
            return Err(Failure::Download(format!("Google answered {}", answer.status())));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = answer.chunk().await.map_err(failed)? {
            if bytes.len() + chunk.len() > limit {
                return Err(Failure::Download("the file is too large".into()));
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(bytes.into())
    }

    fn pauses(&self) -> MutexGuard<'_, HashMap<String, Instant>> {
        self.pauses.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
