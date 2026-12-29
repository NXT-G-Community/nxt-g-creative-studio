//! Makes what a release consists of. Runs on the computer that builds, never on that of a user.
//!
//! - `release new-key <private key file> <public key file>`
//! - `release pack <version> <folder> <package>`: packs the program folder.
//! - `release feed <package> <private key file> <feed file> [note]...`: the signed list for the update server.
//! - `release list <package>`: what is in a package.
#[path = "../src/setup/package.rs"]
#[allow(dead_code)] // Unpacking is the part of the setup.
mod package;

use std::{
    error::Error,
    io::Read,
    path::{Path, PathBuf},
};

use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};
use base64::{Engine as _, engine::general_purpose::STANDARD};

type Outcome = Result<(), Box<dyn Error>>;

/// Which bar of the mark a file belongs to. The order is that of the setup window: app, editor, text engine,
/// Figma import, fonts, Claude connection.
fn part(path: &str) -> u8 {
    match path {
        "nxt-g-mcp.exe" | "nxt-g-mcp" => 5,
        _ if path.starts_with("file-types/") => 3,
        _ if path.starts_with("penpot-frontend/fonts/") => 4,
        _ if path.starts_with("penpot-frontend/js/render-wasm") => 2,
        _ if path.starts_with("penpot-frontend/") => 1,
        _ => 0,
    }
}

fn collect(root: &Path, below: &str, files: &mut Vec<(String, u8, PathBuf)>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(root.join(below))? {
        let entry = entry?;
        let name = entry.file_name().into_string().map_err(|n| std::io::Error::other(format!("{n:?} is not a plain name")))?;
        let path = if below.is_empty() { name } else { format!("{below}/{name}") };
        if entry.file_type()?.is_dir() {
            collect(root, &path, files)?;
        } else {
            files.push((path.clone(), part(&path), entry.path()));
        }
    }
    Ok(())
}

fn summary(index: &package::Index) {
    println!("version {}, {} files, {} bytes", index.version, index.files.len(), index.total());
    for part in 0..=6 {
        let of_part = index.files.iter().filter(|f| f.part == part);
        println!("  part {part}: {} files, {} bytes", of_part.clone().count(), of_part.map(|f| f.size).sum::<u64>());
    }
}

fn new_key(private: &Path, public: &Path) -> Outcome {
    if private.exists() {
        return Err("the private key exists; a new one would lock out every installed copy".into());
    }
    let mut seed = [0u8; 32];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut seed)?;
    let pair = Ed25519KeyPair::from_seed_unchecked(&seed).map_err(|e| e.to_string())?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    std::io::Write::write_all(&mut options.open(private)?, STANDARD.encode(seed).as_bytes())?;
    std::fs::write(public, STANDARD.encode(pair.public_key().as_ref()) + "\n")?;
    Ok(())
}

fn feed(package: &Path, private: &Path, target: &Path, notes: &[String]) -> Outcome {
    let version = package::Package::open(package)?.index.version;
    let (size, sha256) = package::digest(std::fs::File::open(package)?)?;
    let name = package.file_name().and_then(|n| n.to_str()).ok_or("the package has no plain name")?;
    let manifest = serde_json::json!({ "version": version, "notes": notes, "url": name, "size": size, "sha256": sha256 }).to_string();
    let seed = STANDARD.decode(std::fs::read_to_string(private)?.trim())?;
    let pair = Ed25519KeyPair::from_seed_unchecked(&seed).map_err(|e| e.to_string())?;
    let signature = STANDARD.encode(pair.sign(manifest.as_bytes()).as_ref());
    std::fs::write(target, serde_json::to_vec_pretty(&serde_json::json!({ "manifest": manifest, "signature": signature }))?)?;
    println!("version {version}, {size} bytes, public key {}", STANDARD.encode(pair.public_key().as_ref()));
    Ok(())
}

fn main() -> Outcome {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["new-key", private, public] => new_key(Path::new(private), Path::new(public)),
        ["pack", version, folder, target] => {
            let mut files = Vec::new();
            collect(Path::new(folder), "", &mut files)?;
            summary(&package::write(Path::new(target), version, &files, 19)?);
            Ok(())
        }
        ["feed", package, private, target, ..] => feed(Path::new(package), Path::new(private), Path::new(target), &arguments[4..]),
        ["list", package] => {
            summary(&package::Package::open(Path::new(package))?.index);
            Ok(())
        }
        _ => Err("see the first lines of examples/release.rs".into()),
    }
}
