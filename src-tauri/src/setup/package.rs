//! The file with everything that gets installed. The installer carries one and every update is one.
//!
//! `NXTGPKG1`, the length of the index (u32, little endian), the index as JSON, and then the contents of all
//! files, one after another, as a single zstd stream. Files are in the order in which they are unpacked.
//!
//! Compiled into the application and, through `#[path]`, into `examples/release.rs`. It must not use anything
//! else from this crate.
use std::{
    fs::File,
    io::{self, BufReader, Read, Write},
    path::{Component, Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const MAGIC: &[u8; 8] = b"NXTGPKG1";
const MAX_INDEX: u32 = 8 << 20;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// Relative, with `/` between the folders.
    pub path: String,
    pub size: u64,
    pub sha256: String,
    /// Which bar of the mark this file belongs to, 0 to 6.
    pub part: u8,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Index {
    pub version: String,
    pub files: Vec<Entry>,
}

impl Index {
    pub fn total(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
}

fn invalid(reason: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("the package is damaged: {reason}"))
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The length and SHA-256 of what is left in `source`.
pub fn digest(mut source: impl Read) -> io::Result<(u64, String)> {
    let (mut hash, mut size, mut buffer) = (Sha256::new(), 0, vec![0; 1 << 17]);
    loop {
        match source.read(&mut buffer)? {
            0 => return Ok((size, hex(&hash.finalize()))),
            read => {
                hash.update(&buffer[..read]);
                size += read as u64;
            }
        }
    }
}

/// Only plain names below the target folder. Windows also gives a meaning to `:` and to a dot or space at the end.
fn safe(path: &str) -> Option<PathBuf> {
    let plain = |name: &str| !name.is_empty() && !name.contains(['\\', ':', '<', '>', '"', '|', '?', '*']) && !name.ends_with(['.', ' ']) && !name.chars().any(char::is_control);
    let result = PathBuf::from(path);
    (path.split('/').all(plain) && result.components().all(|c| matches!(c, Component::Normal(_)))).then_some(result)
}

pub struct Package {
    pub index: Index,
    contents: Box<dyn Read + Send>,
}

impl Package {
    pub fn open(path: &Path) -> io::Result<Self> {
        let mut file = BufReader::with_capacity(1 << 18, File::open(path)?);
        let (mut magic, mut length) = ([0; 8], [0; 4]);
        file.read_exact(&mut magic)?;
        file.read_exact(&mut length)?;
        let length = u32::from_le_bytes(length);
        if &magic != MAGIC || length > MAX_INDEX {
            return Err(invalid("it does not start like a package"));
        }
        let mut json = vec![0; length as usize];
        file.read_exact(&mut json)?;
        let index: Index = serde_json::from_slice(&json).map_err(invalid)?;
        if let Some(bad) = index.files.iter().find(|f| safe(&f.path).is_none()) {
            return Err(invalid(format_args!("{:?} is not a file name", bad.path)));
        }
        Ok(Self { index, contents: Box::new(zstd::stream::read::Decoder::with_buffer(file)?) })
    }

    /// Unpacks the files that `wanted` accepts into `target` and checks every one. `progress` gets the entry and how
    /// many bytes of all files are done; it stops the work by returning an error.
    pub fn unpack(mut self, target: &Path, wanted: impl Fn(&Entry) -> bool, mut progress: impl FnMut(&Entry, u64) -> io::Result<()>) -> io::Result<()> {
        let (mut done, mut buffer) = (0, vec![0; 1 << 17]);
        for entry in &self.index.files {
            let path = target.join(safe(&entry.path).ok_or_else(|| invalid(&entry.path))?);
            let mut file = if wanted(entry) {
                std::fs::create_dir_all(path.parent().unwrap_or(target))?;
                let file = File::create(&path)?;
                // Only for trying the setup on Linux. On Windows the name decides what is a program.
                #[cfg(unix)]
                if entry.path.starts_with("nxt-g-") {
                    std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
                }
                Some(file)
            } else {
                None
            };
            let (mut left, mut hash) = (entry.size, Sha256::new());
            progress(entry, done)?;
            while left > 0 {
                let want = buffer.len().min(usize::try_from(left).unwrap_or(usize::MAX));
                let read = self.contents.read(&mut buffer[..want])?;
                if read == 0 {
                    return Err(invalid("it ends too early"));
                }
                hash.update(&buffer[..read]);
                if let Some(file) = &mut file {
                    file.write_all(&buffer[..read])?;
                }
                left -= read as u64;
                done += read as u64;
                progress(entry, done)?;
            }
            if hex(&hash.finalize()) != entry.sha256 {
                return Err(invalid(format_args!("{} has other contents than expected", entry.path)));
            }
        }
        Ok(())
    }
}

/// Packs `files` (name in the package, part, source).
#[allow(dead_code, reason = "used by examples/release.rs and by the tests")]
pub fn write(target: &Path, version: &str, files: &[(String, u8, PathBuf)], level: i32) -> io::Result<Index> {
    let mut sorted: Vec<_> = files.iter().collect();
    sorted.sort_by(|a, b| (a.1, &a.0).cmp(&(b.1, &b.0)));
    let mut entries = Vec::new();
    for (path, part, source) in &sorted {
        if safe(path).is_none() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("{path:?} cannot be packed")));
        }
        let (size, sha256) = digest(File::open(source)?)?;
        entries.push(Entry { path: path.clone(), size, sha256, part: *part });
    }
    let index = Index { version: version.to_owned(), files: entries };
    let json = serde_json::to_vec(&index)?;
    let mut out = File::create(target)?;
    out.write_all(MAGIC)?;
    out.write_all(&u32::try_from(json.len()).map_err(io::Error::other)?.to_le_bytes())?;
    out.write_all(&json)?;
    let mut stream = zstd::stream::write::Encoder::new(out, level)?;
    // Penpot's code repeats itself over long distances. Unpacking needs this much memory for a moment.
    stream.window_log(25)?;
    for (_, _, source) in &sorted {
        io::copy(&mut File::open(source)?, &mut stream)?;
    }
    stream.finish()?.sync_all()?;
    Ok(index)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(dir: &Path) -> PathBuf {
        std::fs::write(dir.join("a"), vec![7; 300_000]).unwrap();
        std::fs::write(dir.join("b"), b"small").unwrap();
        let files = [("fonts/b.ttf".to_owned(), 4, dir.join("b")), ("app.exe".to_owned(), 0, dir.join("a")), ("empty".to_owned(), 5, dir.join("e"))];
        std::fs::write(dir.join("e"), b"").unwrap();
        let target = dir.join("test.nxp");
        write(&target, "2.0.0", &files, 3).unwrap();
        target
    }

    #[test]
    fn everything_comes_out_as_it_went_in() {
        let dir = tempfile::tempdir().unwrap();
        let package = Package::open(&sample(dir.path())).unwrap();
        assert_eq!((package.index.version.as_str(), package.index.total()), ("2.0.0", 300_005));
        assert_eq!(package.index.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["app.exe", "fonts/b.ttf", "empty"]);
        let (out, mut last) = (dir.path().join("out"), 0);
        package.unpack(&out, |_| true, |_, done| { last = done; Ok(()) }).unwrap();
        assert_eq!(last, 300_005);
        assert_eq!(std::fs::read(out.join("app.exe")).unwrap(), vec![7; 300_000]);
        assert_eq!(std::fs::read(out.join("fonts/b.ttf")).unwrap(), b"small");
        assert_eq!(std::fs::read(out.join("empty")).unwrap(), b"");
    }

    #[test]
    fn some_files_can_be_taken_out_and_the_work_can_be_stopped() {
        let dir = tempfile::tempdir().unwrap();
        let path = sample(dir.path());
        let out = dir.path().join("out");
        Package::open(&path).unwrap().unpack(&out, |e| e.path == "fonts/b.ttf", |_, _| Ok(())).unwrap();
        assert!(out.join("fonts/b.ttf").exists() && !out.join("app.exe").exists());
        let stopped = Package::open(&path).unwrap().unpack(&out, |_| true, |_, done| if done > 1000 { Err(io::Error::other("stop")) } else { Ok(()) });
        assert_eq!(stopped.unwrap_err().to_string(), "stop");
    }

    #[test]
    fn damage_and_dangerous_names_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = sample(dir.path());
        let good = std::fs::read(&path).unwrap();
        std::fs::write(&path, &good[..good.len() - 6]).unwrap();
        assert!(Package::open(&path).unwrap().unpack(&dir.path().join("x"), |_| true, |_, _| Ok(())).is_err());
        std::fs::write(&path, b"something else entirely").unwrap();
        assert!(Package::open(&path).is_err());
        for name in ["../x", "/x", "a/../../x", "C:/x", "a\\b", "", "a//b", "x.", "a:b", "./a"] {
            assert!(safe(name).is_none(), "{name}");
        }
        assert!(safe("penpot-frontend/js/main.js").is_some());
        assert!(write(&path, "1", &[("../x".into(), 0, dir.path().join("a"))], 1).is_err());
    }
}
