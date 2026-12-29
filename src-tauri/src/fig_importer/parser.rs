//! The .fig container: optional ZIP -> `canvas.fig` -> "fig-kiwi" + version + schema chunk +
//! data chunk.
use std::{
    collections::HashMap,
    fs::File,
    io::{Read, Seek},
    path::Path,
};

use sha2::{Digest, Sha256};

use super::kiwi::{Schema, Value};
use crate::error::{Result, StudioError};

const MIB: u64 = 1024 * 1024;
/// Limits against zip bombs. Real documents stay far below them.
const MAX_CANVAS: u64 = 512 * MIB;
const MAX_SCHEMA: u64 = 16 * MIB;
const MAX_MESSAGE: u64 = 1024 * MIB;
const MAX_META: u64 = MIB;
const MAX_ENTRIES: usize = 200_000;
/// Penpot refuses larger objects in an archive.
pub const MAX_IMAGE: u64 = 100 * MIB;
/// All pictures of one file together: they are stored without compression, so this is also the
/// space an import can take on the disk.
const MAX_IMAGES: u64 = if cfg!(test) { 4 * MIB } else { 4096 * MIB };

/// Computed text layout and editor bookkeeping. It takes most of the space in large files and
/// Penpot lays text out by itself.
const UNUSED_FIELDS: &[&str] = &[
    "glyphs",
    "baselines",
    "decorations",
    "editInfo",
    "hyperlinkBoxes",
    "logicalIndexToCharacterOffsetMap",
    "thumbnailInfo",
];

pub struct FigDocument {
    /// Root `Message`: { nodeChanges: [...], blobs: [...] }.
    pub message: Value,
    pub images: ImageStore,
    /// Name of the file in Figma, when the archive has a `meta.json`.
    pub name: Option<String>,
    /// SHA-256 of the canvas, so the same file always gets the same ids.
    pub digest: [u8; 32],
}

trait Source: Read + Seek + Send {}
impl<T: Read + Seek + Send> Source for T {}

/// Pictures stay in the archive until they are needed: files with a gigabyte of images are common.
#[derive(Default)]
pub struct ImageStore {
    zip: Option<zip::ZipArchive<Box<dyn Source>>>,
    index: HashMap<String, usize>,
    unpacked: u64,
}

impl ImageStore {
    pub fn len(&self) -> usize {
        self.index.len()
    }
    /// `None` when the file does not hold this picture or it is damaged or too large: one bad
    /// picture must not stop the import. `hash` is a hexadecimal SHA-1.
    pub fn read(&mut self, hash: &str) -> Result<Option<Vec<u8>>> {
        let (Some(zip), Some(i)) = (self.zip.as_mut(), self.index.get(hash)) else { return Ok(None) };
        let Ok(entry) = zip.by_index(*i) else { return Ok(None) };
        let mut bytes = Vec::new();
        let read = entry.take(MAX_IMAGE + 1).read_to_end(&mut bytes);
        // Pictures that turn out to be useless count too: unpacking them takes just as long.
        self.unpacked += bytes.len() as u64;
        if self.unpacked > MAX_IMAGES {
            return Err(bad(format!("the pictures of this design take more than {} MB", MAX_IMAGES / MIB)));
        }
        Ok((read.is_ok() && bytes.len() as u64 <= MAX_IMAGE).then_some(bytes))
    }
}

fn bad(msg: impl Into<String>) -> StudioError {
    StudioError::Fig(msg.into())
}

pub fn open(path: &Path) -> Result<FigDocument> {
    parse_source(Box::new(File::open(path)?))
}

#[cfg(test)]
pub fn parse(bytes: Vec<u8>) -> Result<FigDocument> {
    parse_source(Box::new(std::io::Cursor::new(bytes)))
}

fn parse_source(mut source: Box<dyn Source>) -> Result<FigDocument> {
    let mut magic = [0u8; 4];
    let got = source.read(&mut magic)?;
    source.rewind()?;
    if &magic[..got] != b"PK\x03\x04" {
        let raw = read_capped(source, MAX_CANVAS)?;
        return Ok(FigDocument { message: canvas(&raw)?, images: ImageStore::default(), name: None, digest: digest(&raw) });
    }

    let mut zip = zip::ZipArchive::new(source).map_err(|e| bad(e.to_string()))?;
    if zip.len() > MAX_ENTRIES {
        return Err(bad("the archive has too many entries"));
    }
    // Entries that share their data are a way to hide a bomb; no exporter writes them.
    if zip.has_overlapping_files().unwrap_or(false) {
        return Err(bad("entries of the archive overlap"));
    }
    let mut index = HashMap::new();
    let (mut binary, mut meta) = (None, None);
    for i in 0..zip.len() {
        let Some(Ok(name)) = zip.name_for_index(i) else { continue };
        match &*name {
            "canvas.fig" => binary = Some(i),
            "meta.json" => meta = Some(i),
            _ => {
                if let Some(hash) = image_hash(&name) {
                    index.insert(hash, i);
                }
            }
        }
    }
    let mut read = |i: usize, cap: u64| -> Result<Vec<u8>> {
        read_capped(zip.by_index(i).map_err(|e| bad(e.to_string()))?, cap)
    };
    let name = match meta {
        // A damaged meta.json only costs the original file name.
        Some(i) => read(i, MAX_META).ok().and_then(|b| file_name(&b)),
        None => None,
    };
    let raw = read(binary.ok_or_else(|| bad("the archive has no canvas.fig"))?, MAX_CANVAS)?;
    Ok(FigDocument { message: canvas(&raw)?, images: ImageStore { zip: Some(zip), index, unpacked: 0 }, name, digest: digest(&raw) })
}

fn digest(raw: &[u8]) -> [u8; 32] {
    Sha256::digest(raw).into()
}

fn image_hash(name: &str) -> Option<String> {
    let file = name.strip_prefix("images/")?;
    let hash = file.split('.').next()?;
    (hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit())).then(|| hash.to_ascii_lowercase())
}

fn file_name(meta: &[u8]) -> Option<String> {
    let meta: serde_json::Value = serde_json::from_slice(meta).ok()?;
    let name = meta.get("file_name")?.as_str()?.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

fn canvas(b: &[u8]) -> Result<Value> {
    match b.get(..8) {
        Some(b"fig-kiwi") => {}
        Some(b"fig-jam.") => return Err(bad("FigJam boards (.jam) are not supported, only Figma design files")),
        Some(b"fig-deck") => return Err(bad("Figma Slides (.deck) files are not supported, only Figma design files")),
        _ => return Err(bad("this is not a Figma file (the fig-kiwi signature is missing)")),
    }
    let u32_at = |at: usize| {
        let raw = b.get(at..at.checked_add(4)?)?;
        raw.try_into().ok().map(u32::from_le_bytes)
    };
    // After the signature and the version of the format.
    let mut at = 12usize;
    let mut chunks = Vec::new();
    while let (Some(len), true) = (u32_at(at), chunks.len() < 2) {
        let start = at + 4;
        let end = start.checked_add(len as usize).ok_or_else(|| bad("a chunk is too large"))?;
        chunks.push(b.get(start..end).ok_or_else(|| bad("the file ends in the middle of a chunk"))?);
        at = end;
    }
    let [schema, data] = chunks[..] else {
        return Err(bad("the file has no schema or no document data"));
    };
    let schema = Schema::parse(&inflate(schema, MAX_SCHEMA)?)?;
    let message = schema.decode("Message", &inflate(data, MAX_MESSAGE)?, &|f| UNUSED_FIELDS.contains(&f))?;
    if message.items("nodeChanges").is_empty() {
        return Err(bad("the document has no layers"));
    }
    Ok(message)
}

/// Older files use raw DEFLATE, newer ones Zstandard.
fn inflate(chunk: &[u8], cap: u64) -> Result<Vec<u8>> {
    if chunk.starts_with(&[0x28, 0xB5, 0x2F, 0xFD]) {
        read_capped(zstd::stream::read::Decoder::new(chunk)?, cap)
    } else {
        read_capped(flate2::read::DeflateDecoder::new(chunk), cap)
    }
}

fn read_capped(r: impl Read, cap: u64) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    r.take(cap + 1).read_to_end(&mut out).map_err(|e| bad(format!("the compressed data is damaged ({e})")))?;
    if out.len() as u64 > cap {
        return Err(bad(format!("a part of the file is larger than {} MB", cap / MIB)));
    }
    Ok(out)
}
