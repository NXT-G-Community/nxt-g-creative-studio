//! Writes the `.penpot` archive (format version 3): a ZIP with one JSON entry per object.
use std::{
    collections::HashSet,
    fs,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};

use serde_json::{Map, Value as Json, json};
use tempfile::NamedTempFile;
use uuid::Uuid;
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

use super::{
    geometry::{Matrix, Point, Rect, pt, round},
    paint::Media,
    parser::MAX_IMAGE,
    text::slug,
};
use crate::error::{Result, StudioError};

/// Limits of the Penpot importer.
const MAX_ENTRIES: usize = 490_000;
/// For one entry, so also for one object. A few bytes of a file can describe gigabytes: what cannot be
/// written anyway is refused while it is built.
pub(super) const MAX_TEXT_ENTRY: usize = 20 * 1024 * 1024;
const MAX_TEXT_TOTAL: usize = 490 * 1024 * 1024;

const GENERATED_BY: &str = concat!("nxt-g-creative-studio/", env!("CARGO_PKG_VERSION"));

const FEATURES: &[&str] = &[
    "plugins/runtime",
    "design-tokens/v1",
    "variants/v1",
    "layout/grid",
    "styles/v2",
    "components/v2",
    "fdata/shape-data-type",
];

/// Data version and migrations of the format written here. Penpot applies everything newer
/// during the import, so this list must describe exactly what the mapper produces.
const DATA_VERSION: u32 = 67;
const MIGRATIONS: &str = include_str!("migrations.txt");

/// A library the file links to by name.
#[derive(Debug, Clone, PartialEq)]
pub struct ExternalFile {
    pub id: Uuid,
    pub name: String,
}

pub struct Archive {
    /// `None` counts and checks everything without writing it.
    zip: Option<ZipWriter<BufWriter<NamedTempFile>>>,
    /// Names of the entries so far, so that a preview fails where the import would.
    names: HashSet<String>,
    file_id: Uuid,
    entries: usize,
    text: usize,
    pub shapes: usize,
    pub images: usize,
}

fn zip_error(e: zip::result::ZipError) -> StudioError {
    match e {
        zip::result::ZipError::Io(e) => StudioError::Io(e),
        e => StudioError::other(e),
    }
}

impl Archive {
    /// Starts an archive as a temporary file in `dir`, so a failed import leaves nothing behind.
    pub fn create(dir: &Path, file_id: Uuid) -> Result<Self> {
        let file = temporary(dir, ".fig-import-")?;
        Ok(Self { zip: Some(ZipWriter::new(BufWriter::new(file))), ..Self::dry_run(file_id) })
    }

    pub fn dry_run(file_id: Uuid) -> Self {
        Self { zip: None, names: HashSet::new(), file_id, entries: 0, text: 0, shapes: 0, images: 0 }
    }

    fn entry(&mut self, path: &str, bytes: &[u8], method: CompressionMethod) -> Result<()> {
        self.entries += 1;
        if self.entries > MAX_ENTRIES {
            return Err(StudioError::Fig("the design has more objects than Penpot can import in one file".into()));
        }
        if !self.names.insert(path.to_owned()) {
            return Err(StudioError::Fig(format!("two objects of the design got the same place in the file ({path})")));
        }
        if let Some(zip) = &mut self.zip {
            zip.start_file(path, SimpleFileOptions::default().compression_method(method)).map_err(zip_error)?;
            zip.write_all(bytes)?;
        }
        Ok(())
    }

    fn json(&mut self, path: &str, value: &Json) -> Result<()> {
        let bytes = serde_json::to_vec(value)?;
        self.text += bytes.len();
        if bytes.len() > MAX_TEXT_ENTRY || self.text > MAX_TEXT_TOTAL {
            return Err(StudioError::Fig("the design is larger than what Penpot can import in one file".into()));
        }
        self.entry(path, &bytes, CompressionMethod::Deflated)
    }

    fn object(&mut self, kind: &str, id: &Uuid, value: &Json) -> Result<()> {
        let path = format!("files/{}/{kind}/{id}.json", self.file_id);
        self.json(&path, value)
    }

    pub fn shape(&mut self, page: &Uuid, shape: Map<String, Json>) -> Result<()> {
        let id = shape.get("id").and_then(Json::as_str).unwrap_or_default().to_owned();
        self.shapes += 1;
        self.json(&format!("files/{}/pages/{page}/{id}.json", self.file_id), &Json::Object(shape))
    }

    /// Ends a page: its record and the root that holds its top layers.
    pub fn page(&mut self, page: &Uuid, name: &str, index: usize, background: Option<String>, children: &[Uuid]) -> Result<()> {
        let mut record = json!({ "id": page, "name": name, "index": index });
        if let Some(color) = background {
            record["background"] = color.into();
        }
        self.object("pages", page, &record)?;
        let mut root = Map::new();
        put_box(&mut root, &Rect { x: 0.0, y: 0.0, w: 0.01, h: 0.01 });
        for (key, value) in [
            ("id", json!(Uuid::nil())),
            ("name", "Root Frame".into()),
            ("type", "frame".into()),
            ("parentId", json!(Uuid::nil())),
            ("frameId", json!(Uuid::nil())),
            ("pageId", json!(page)),
            ("fills", json!([{ "fillColor": "#FFFFFF", "fillOpacity": 1 }])),
            ("strokes", json!([])),
            ("shapes", json!(children)),
        ] {
            root.insert(key.into(), value);
        }
        self.json(&format!("files/{}/pages/{page}/{}.json", self.file_id, Uuid::nil()), &Json::Object(root))
    }

    pub fn component(&mut self, id: &Uuid, value: &Json) -> Result<()> {
        self.object("components", id, value)
    }
    pub fn color(&mut self, id: &Uuid, value: &Json) -> Result<()> {
        self.object("colors", id, value)
    }
    pub fn typography(&mut self, id: &Uuid, value: &Json) -> Result<()> {
        self.object("typographies", id, value)
    }

    pub fn media(&mut self, media: &Media, name: &str, bytes: &[u8]) -> Result<()> {
        if bytes.len() as u64 > MAX_IMAGE {
            return Err(StudioError::Fig("a picture is larger than what Penpot can import".into()));
        }
        let object = Uuid::new_v5(&media.id, b"object");
        let extension = match media.mime {
            "image/png" => "png",
            "image/jpeg" => "jpg",
            "image/gif" => "gif",
            _ => "webp",
        };
        self.object(
            "media",
            &media.id,
            &json!({ "id": media.id, "name": name, "width": media.width, "height": media.height, "mtype": media.mime, "mediaId": object }),
        )?;
        let record = json!({ "id": object, "size": bytes.len(), "contentType": media.mime, "bucket": "file-media-object" });
        self.json(&format!("objects/{object}.json"), &record)?;
        self.images += 1;
        // Pictures are compressed already.
        self.entry(&format!("objects/{object}.{extension}"), bytes, CompressionMethod::Stored)
    }

    pub fn tokens(&mut self, tokens: &Json, status: &Json) -> Result<()> {
        self.json(&format!("files/{}/tokens.json", self.file_id), tokens)?;
        self.json(&format!("files/{}/tokens-status.json", self.file_id), status)
    }

    /// Writes the file record and the manifest, and moves the archive to its final name.
    pub fn finish(mut self, dir: &Path, stem: &str, name: &str, shared: bool, libraries: &[ExternalFile]) -> Result<PathBuf> {
        let id = self.file_id;
        let migrations: Vec<&str> = MIGRATIONS.lines().filter(|l| !l.is_empty()).collect();
        let file = json!({
            "id": id, "name": name, "isShared": shared, "features": FEATURES, "version": DATA_VERSION, "migrations": migrations,
            "options": { "componentsV2": true, "baseFontSize": "16px" },
        });
        self.json(&format!("files/{id}.json"), &file)?;
        self.json("manifest.json", &manifest(id, name, libraries))?;
        let Some(zip) = self.zip else { return Ok(PathBuf::new()) };
        let file = zip.finish().map_err(zip_error)?.into_inner().map_err(|e| StudioError::Io(e.into_error()))?;
        persist(file, dir, stem)
    }
}

fn manifest(id: Uuid, name: &str, libraries: &[ExternalFile]) -> Json {
    let mut out = json!({
        "type": "penpot/export-files", "version": 1, "generatedBy": GENERATED_BY,
        "files": [{ "id": id, "name": name, "features": FEATURES }], "relations": [],
    });
    if !libraries.is_empty() {
        out["externalLibraries"] = libraries.iter().map(|l| json!({ "id": l.id, "name": l.name, "slug": slug(&l.name), "usedBy": [id] })).collect();
    }
    out
}

/// Windows moves files to paths of 260 characters and more only when they have the `\\?\` form,
/// which this returns for a folder. Some network drives do not know it; they keep the plain path.
fn long_path(dir: &Path) -> PathBuf {
    let long = if cfg!(windows) { std::fs::canonicalize(dir).ok() } else { None };
    long.unwrap_or_else(|| dir.to_owned())
}

/// Temporary files that may still be open.
static TEMPORARY: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

fn temporary(dir: &Path, prefix: &str) -> Result<NamedTempFile> {
    let file = tempfile::Builder::new().prefix(prefix).suffix(".part").tempfile_in(long_path(dir))?;
    let mut open = TEMPORARY.lock().unwrap_or_else(PoisonError::into_inner);
    open.retain(|path| path.exists());
    open.push(file.path().to_owned());
    Ok(file)
}

/// For the end of the application: it stops a running import without unwinding its thread, which would
/// leave a file of up to several gigabytes in the folder of the user. Finished files have another name.
pub fn remove_unfinished() {
    for path in TEMPORARY.lock().unwrap_or_else(PoisonError::into_inner).drain(..) {
        let _ = fs::remove_file(path);
    }
}

/// Moves a finished temporary file to `<stem>.penpot`, or to `<stem> (2).penpot` and so on.
/// The move itself refuses to replace a file, so nothing is lost when two imports race.
fn persist(mut file: NamedTempFile, dir: &Path, stem: &str) -> Result<PathBuf> {
    public(&file)?;
    file.as_file().sync_all()?;
    let target = long_path(dir);
    for n in 1..10_000 {
        let name = if n == 1 { format!("{stem}.penpot") } else { format!("{stem} ({n}).penpot") };
        match file.persist_noclobber(target.join(&name)) {
            Ok(_) => return Ok(dir.join(name)),
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => file = e.file,
            Err(e) => return Err(StudioError::Io(e.error)),
        }
    }
    Err(StudioError::InvalidInput(format!("too many files named {stem}.penpot in the output folder")))
}

/// Temporary files are private to the user; the result gets the usual permissions.
fn public(file: &NamedTempFile) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.as_file().set_permissions(std::fs::Permissions::from_mode(0o644))?;
    }
    #[cfg(not(unix))]
    let _ = file;
    Ok(())
}

/// Position fields of an unrotated box.
pub fn put_box(shape: &mut Map<String, Json>, r: &Rect) {
    put_geometry(shape, r, &Matrix::IDENTITY);
}

/// Position fields of a box turned by `m` around its centre.
pub fn put_geometry(shape: &mut Map<String, Json>, r: &Rect, m: &Matrix) {
    // Far enough from the limit of `round` that the corners of a turned box stay inside too.
    const FAR: f64 = 5e8;
    let place = |n: f64| if n.is_finite() { n.clamp(-FAR, FAR) } else { 0.0 };
    let size = |n: f64| if n.is_finite() { n.clamp(0.0, FAR) } else { 1.0 };
    let r = &Rect { x: place(r.x), y: place(r.y), w: size(r.w), h: size(r.h) };
    let exact = |n: f64| (place(n) * 1e8).round() / 1e8;
    let matrix = |m: &Matrix| json!({ "a": exact(m.a), "b": exact(m.b), "c": exact(m.c), "d": exact(m.d), "e": 0, "f": 0 });
    let c = r.center();
    let turn = |p: Point| {
        let q = m.linear().apply(pt(p.x - c.x, p.y - c.y));
        json!({ "x": round(q.x + c.x), "y": round(q.y + c.y) })
    };
    let (x, y, w, h) = (round(r.x), round(r.y), round(r.w), round(r.h));
    let inverse = m.linear().inverse().unwrap_or(Matrix::IDENTITY);
    for (key, value) in [
        ("x", json!(x)),
        ("y", json!(y)),
        ("width", json!(w)),
        ("height", json!(h)),
        ("selrect", json!({ "x": x, "y": y, "width": w, "height": h, "x1": x, "y1": y, "x2": round(x + w), "y2": round(y + h) })),
        ("points", r.corners().map(turn).to_vec().into()),
        ("transform", matrix(m)),
        ("transformInverse", matrix(&inverse)),
    ] {
        shape.insert(key.into(), value);
    }
}
