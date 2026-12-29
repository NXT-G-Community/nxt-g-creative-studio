//! The entry of this program in the configuration of Claude Desktop.
use std::{
    io,
    path::{Path, PathBuf},
};

use serde_json::{Map, Value, json};

use super::{install::Places, system::same_path};
use crate::{
    brand,
    error::Result,
    workspaces::write_private_json,
};

const FILE: &str = "claude_desktop_config.json";

/// Claude Desktop reads `%APPDATA%\Claude`. Installed as a Windows package it has a private copy of that folder.
fn folders(places: &Places) -> Vec<PathBuf> {
    let packages = std::fs::read_dir(places.local.join("Packages")).into_iter().flatten().flatten();
    let private = packages.filter(|p| p.file_name().to_string_lossy().starts_with("Claude_")).map(|p| p.path().join("LocalCache").join("Roaming").join("Claude"));
    std::iter::once(places.roaming.join("Claude")).chain(private).filter(|folder| folder.is_dir()).collect()
}

/// `None`: there is something in the file that this program does not understand, so it stays as it is.
fn read(path: &Path) -> Result<Option<Map<String, Value>>> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Some(Map::new())),
        Err(e) => return Err(e.into()),
    };
    let text = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    if text.trim_ascii().is_empty() {
        return Ok(Some(Map::new()));
    }
    let config = serde_json::from_slice::<Map<String, Value>>(text).ok();
    Ok(config.filter(|c| c.get("mcpServers").is_none_or(Value::is_object)))
}

fn write(path: &Path, config: &Map<String, Value>) -> Result<()> {
    let backup = path.with_extension("before-nxt-g.json");
    if path.is_file() && !backup.exists() {
        std::fs::copy(path, backup)?;
    }
    write_private_json(path, config)
}

pub enum Outcome {
    /// Claude has to be started again to notice.
    Connected,
    Unchanged,
    /// Claude Desktop is not on this computer.
    NotFound,
    /// A configuration could not be read.
    Unreadable(PathBuf),
}

/// Adds this program.
pub fn connect(places: &Places, bridge: &Path) -> Result<Outcome> {
    let folders = folders(places);
    let mut outcome = if folders.is_empty() { Outcome::NotFound } else { Outcome::Unchanged };
    for path in folders.iter().map(|f| f.join(FILE)) {
        let Some(mut config) = read(&path)? else {
            outcome = Outcome::Unreadable(path);
            continue;
        };
        let before = config.clone();
        let servers = config.entry("mcpServers").or_insert_with(|| json!({}));
        if let Some(servers) = servers.as_object_mut() {
            servers.insert(brand::MCP_SERVER.into(), json!({ "command": bridge, "args": [] }));
        }
        if config != before {
            write(&path, &config)?;
            if !matches!(outcome, Outcome::Unreadable(_)) {
                outcome = Outcome::Connected;
            }
        }
    }
    Ok(outcome)
}

/// Takes the entry out again, when it leads to this installation.
pub fn disconnect(places: &Places, bridge: &Path) -> Result<()> {
    for path in folders(places).iter().map(|f| f.join(FILE)) {
        let Some(mut config) = read(&path)? else { continue };
        let Some(servers) = config.get_mut("mcpServers").and_then(Value::as_object_mut) else { continue };
        let ours = servers.get(brand::MCP_SERVER).and_then(|s| s["command"].as_str()).is_some_and(|c| same_path(Path::new(c), bridge));
        if ours {
            servers.remove(brand::MCP_SERVER);
            write(&path, &config)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setup::install::tests::places;

    #[test]
    fn claude_keeps_its_other_settings_and_servers() {
        let dir = tempfile::tempdir().unwrap();
        let places = places(dir.path());
        assert!(matches!(connect(&places, Path::new("/x/nxt-g-mcp")).unwrap(), Outcome::NotFound));

        let (plain, packaged) = (places.roaming.join("Claude"), places.local.join("Packages/Claude_abc/LocalCache/Roaming/Claude"));
        std::fs::create_dir_all(&plain).unwrap();
        std::fs::create_dir_all(&packaged).unwrap();
        let old = json!({ "theme": "dark", "mcpServers": { "other": { "command": "x" }} });
        std::fs::write(plain.join(FILE), format!("\u{feff}{old}")).unwrap();
        assert!(matches!(connect(&places, Path::new("/x/nxt-g-mcp")).unwrap(), Outcome::Connected));
        let read_back = |folder: &Path| serde_json::from_slice::<Value>(&std::fs::read(folder.join(FILE)).unwrap()).unwrap();
        let expected = json!({ "theme": "dark", "mcpServers": { "other": { "command": "x" }, "nxt-g-creative-studio": { "command": "/x/nxt-g-mcp", "args": [] } } });
        assert_eq!(read_back(&plain), expected);
        assert_eq!(read_back(&packaged)["mcpServers"]["nxt-g-creative-studio"]["command"], "/x/nxt-g-mcp");
        assert!(plain.join("claude_desktop_config.before-nxt-g.json").exists());
        assert!(matches!(connect(&places, Path::new("/x/nxt-g-mcp")).unwrap(), Outcome::Unchanged));

        disconnect(&places, Path::new("/elsewhere/nxt-g-mcp")).unwrap();
        assert_eq!(read_back(&plain), expected);
        disconnect(&places, Path::new("/x/nxt-g-mcp")).unwrap();
        assert_eq!(read_back(&plain), json!({ "theme": "dark", "mcpServers": { "other": { "command": "x" } } }));
    }

    #[test]
    fn a_file_that_is_not_understood_stays_as_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let places = places(dir.path());
        let file = places.roaming.join("Claude").join(FILE);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "{ \"mcpServers\": { // comment").unwrap();
        assert!(matches!(connect(&places, Path::new("/x")).unwrap(), Outcome::Unreadable(_)));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ \"mcpServers\": { // comment");
    }
}
