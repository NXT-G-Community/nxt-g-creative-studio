// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not
// distributed with this file, You can obtain one at http://mozilla.org/MPL/2.0/. Copyright (c) KALEIDOS SUBSIDIARY SL
// Rewritten in Rust after Penpot 2.20.0, backend/src/app/binfile/v3.clj.

//! `.penpot` archives (binfile v3): a ZIP with one JSON entry per page, shape, component and so on.
//!
//! Import and export follow `backend/src/app/binfile/v3.clj` of Penpot 2.20.0. No entry is ever written to disk
//! under its own name, so the paths inside an archive cannot leave the blob folder.
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::Path;

use rusqlite::{Connection, Transaction, params};
use serde_json::{Map, Value, json};
use uuid::Uuid;
use zip::result::ZipError;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use super::engine::Engine;
use super::fault::{Fault, Outcome};
use super::schema::{self, Rule, clip, invalid};
use super::store::{self, FILE_MIGRATIONS, FILE_VERSION, FileRow, MediaRow, ProjectRow, now_millis};
use super::transit::{Transit, rfc3339};
use super::{ImportedFile, files, tokens};

/// Limits of the Penpot importer. They are checked against the unpacked bytes, not against the sizes a ZIP claims.
const MAX_ENTRIES: usize = 500_000;
const MAX_TEXT_ENTRY: u64 = 20 * 1024 * 1024;
const MAX_TEXT_TOTAL: u64 = 500 * 1024 * 1024;
const MAX_BINARY_ENTRY: u64 = 100 * 1024 * 1024;

/// Migrations from here on only repair single values; files without them open correctly.
const FIRST_OPTIONAL_MIGRATION: &str = "0027-separate-tokens-status";
/// Older migrations whose repairs `normalize` always makes, or that only drop unusable prototype links.
const COVERED_MIGRATIONS: &[&str] = &["0002-clean-shape-interactions", "0003-fix-root-shape"];
/// Everything `supported-features` lists in `common/features.cljc`.
const KNOWN_FEATURES: &[&str] = &[
    "fdata/objects-map",
    "fdata/pointer-map",
    "fdata/shape-data-type",
    "fdata/path-data",
    "components/v2",
    "styles/v2",
    "layout/grid",
    "plugins/runtime",
    "tokens/numeric-input",
    "design-tokens/v1",
    "text-editor/v2-html-paste",
    "text-editor/v2",
    "text-editor-wasm/v1",
    "text-editor-wasm/v1-html-paste",
    "render-wasm/v1",
    "variants/v1",
];
const SHAPE_TYPES: &[&str] = &["frame", "group", "bool", "rect", "path", "text", "circle", "svg-raw", "image"];
/// Content types of images and their file extensions.
const IMAGE_TYPES: &[(&str, &str)] = &[
    ("image/png", ".png"),
    ("image/jpeg", ".jpg"),
    ("image/gif", ".gif"),
    ("image/webp", ".webp"),
    ("image/svg+xml", ".svg"),
    ("image/avif", ".avif"),
    ("image/apng", ".apng"),
];

fn extension(content_type: &str) -> Option<&'static str> {
    IMAGE_TYPES.iter().find(|(known, _)| *known == content_type).map(|(_, extension)| *extension)
}

/// What happens to the libraries of an exported file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportMode {
    /// The libraries become files of the archive.
    Include,
    /// The used assets are copied into the file.
    Merge,
    /// The file loses its links.
    Detach,
    /// The archive only names the libraries, to be linked after the import.
    LinkLater,
}

impl ExportMode {
    pub fn parse(name: &str) -> Outcome<Self> {
        match name {
            "include-libraries" => Ok(Self::Include),
            "merge-libraries" => Ok(Self::Merge),
            "detach-libraries" => Ok(Self::Detach),
            "link-later" => Ok(Self::LinkLater),
            other => Err(Fault::validation("params-validation", format!("unknown export type '{}'", clip(other)))),
        }
    }
}

// --- walking file data

/// Calls `visit` on every map below `value`, the innermost first.
fn walk_maps(value: &mut Transit, visit: &mut dyn FnMut(&mut Transit)) {
    match value {
        Transit::Map(entries) => entries.iter_mut().for_each(|(_, value)| walk_maps(value, visit)),
        Transit::List(items) | Transit::Vector(items) | Transit::Set(items) => {
            items.iter_mut().for_each(|item| walk_maps(item, visit));
        }
        // Tokens refer to nothing by id, and paths are bytes.
        Transit::Tagged(tag, _) if tag.starts_with("penpot/token") || tag == "penpot/path-data" => return,
        Transit::Tagged(_, inner) => return walk_maps(inner, visit),
        _ => return,
    }
    if matches!(value, Transit::Map(_)) {
        visit(value);
    }
}

/// Keys whose value is an image, a map with the id of a media object.
const IMAGE_KEYS: &[&str] = &["fill-image", "stroke-image", "image"];
/// Keys whose value is the id of a file: the owner of a color, a typography or a component.
const FILE_KEYS: &[&str] = &["fill-color-ref-file", "stroke-color-ref-file", "typography-ref-file", "component-file", "file-id", "ref-file"];

fn image_id<'a>(map: &'a mut Transit, key: &str) -> Option<&'a mut Transit> {
    map.get_mut(key).filter(|image| image.entries().is_some())?.get_mut("id")
}

/// Replaces the ids of files and media objects; ids that are not in `index` stay.
fn relink(data: &mut Transit, index: &HashMap<Uuid, Uuid>) {
    let swap = |value: &mut Transit| {
        if let Some(id) = value.as_uuid().and_then(|id| index.get(&id)) {
            *value = Transit::Uuid(*id);
        }
    };
    walk_maps(data, &mut |map| {
        FILE_KEYS.iter().for_each(|key| {
            if let Some(value) = map.get_mut(key) {
                swap(value);
            }
        });
        IMAGE_KEYS.iter().for_each(|key| {
            if let Some(id) = image_id(map, key) {
                swap(id);
            }
        });
        if map.get("type").is_some_and(|kind| kind.is_kw("image"))
            && let Some(id) = image_id(map, "metadata")
        {
            swap(id);
        }
    });
}

/// Ids of the media objects that `data` shows.
fn used_media(data: &mut Transit) -> Vec<Uuid> {
    let mut used = Vec::new();
    let mut seen = HashSet::new();
    walk_maps(data, &mut |map| {
        for key in IMAGE_KEYS.iter().copied().chain(["metadata"]) {
            if let Some(id) = image_id(map, key).and_then(|id| id.as_uuid()).filter(|id| seen.insert(*id)) {
                used.push(id);
            }
        }
    });
    used
}

/// Gives the file its own copies of the images that belong to other files, like the backend does after every save. The
/// editor sends the ids of the library when a component or a color with an image is used, and those images disappear
/// together with the library.
pub fn own_media(tx: &Transaction<'_>, file_id: Uuid, data: &mut Transit) -> Outcome<()> {
    let mut index = HashMap::new();
    for id in used_media(data) {
        let Some(foreign) = store::find_media(tx, id)?.filter(|media| media.file_id != file_id) else { continue };
        // The editor keeps the old id until the file is opened again, so the same image arrives more than once.
        let own = match store::find_same_media(tx, file_id, &foreign)? {
            Some(own) => own,
            None => {
                let copy = MediaRow { id: Uuid::new_v4(), file_id, created_at: now_millis(), ..foreign };
                store::insert_media(tx, &copy)?;
                copy.id
            }
        };
        index.insert(id, own);
    }
    if !index.is_empty() {
        relink(data, &index);
    }
    Ok(())
}

fn containers<'a>(data: &'a mut Transit, key: &str) -> impl Iterator<Item = &'a mut Transit> {
    data.get_mut(key).and_then(Transit::entries_mut).into_iter().flatten().map(|(_, container)| container)
}

// --- reading an archive

struct Archive {
    zip: ZipArchive<BufReader<File>>,
    text_left: u64,
}

impl Archive {
    fn open(path: &Path) -> Outcome<Self> {
        let not_an_archive = |error: ZipError| match error {
            ZipError::Io(error) => Fault::from(error),
            _ => Fault::validation("invalid-binfile-v3", "This is not a .penpot file, or it is damaged."),
        };
        let zip = ZipArchive::new(BufReader::new(File::open(path)?)).map_err(not_an_archive)?;
        if zip.len() > MAX_ENTRIES {
            return Err(Fault::validation("too-many-zip-entries", format!("the archive has {} entries", zip.len())));
        }
        Ok(Self { zip, text_left: MAX_TEXT_TOTAL })
    }

    fn read(&mut self, name: &str, limit: u64) -> Outcome<Vec<u8>> {
        let broken = |error: &dyn std::fmt::Display| invalid(format!("cannot read '{}': {error}", clip(name)));
        let entry = self.zip.by_name(name).map_err(|error| broken(&error))?;
        let mut bytes = Vec::new();
        entry.take(limit + 1).read_to_end(&mut bytes).map_err(|error| broken(&error))?;
        if bytes.len() as u64 > limit {
            return Err(Fault::validation("binfile-entry-too-large", format!("'{}' is too large", clip(name))));
        }
        Ok(bytes)
    }

    fn json(&mut self, name: &str) -> Outcome<Value> {
        let bytes = self.read(name, MAX_TEXT_ENTRY.min(self.text_left))?;
        self.text_left = self.text_left.saturating_sub(bytes.len() as u64);
        serde_json::from_slice(&bytes).map_err(|error| invalid(format!("'{}' is no valid JSON: {error}", clip(name))))
    }

    /// Reads and types an entry; `None` when it has another id than its name says.
    fn typed(&mut self, name: &str, rule: &Rule, id: Uuid) -> Outcome<Option<Transit>> {
        let value = schema::decode(rule, &self.json(name)?)?;
        Ok(Some(value).filter(|value| value.get("id").and_then(Transit::as_uuid) == Some(id)))
    }
}

/// Entry names of one file, by kind.
#[derive(Default)]
struct FileEntries {
    single: HashSet<String>,
    pages: Vec<(Uuid, String)>,
    shapes: HashMap<Uuid, Vec<(Uuid, String)>>,
    media: Vec<(Uuid, String)>,
    colors: Vec<(Uuid, String)>,
    components: Vec<(Uuid, String)>,
    typographies: Vec<(Uuid, String)>,
    thumbnails: Vec<String>,
}

fn index_entries(archive: &Archive) -> HashMap<Uuid, FileEntries> {
    let mut index: HashMap<Uuid, FileEntries> = HashMap::new();
    for name in archive.zip.file_names().flatten() {
        let name: &str = &name;
        let Some(path) = name.strip_prefix("files/").and_then(|path| path.strip_suffix(".json")) else { continue };
        let parts: Vec<&str> = path.split('/').collect();
        let id = |text: &str| Uuid::parse_str(text).ok();
        let Some(file_id) = parts.first().and_then(|text| id(text)) else { continue };
        let entries = index.entry(file_id).or_default();
        let last = parts.last().and_then(|text| id(text));
        match (parts.as_slice(), last) {
            ([_, single], None) => {
                entries.single.insert((*single).to_owned());
            }
            ([_, "pages", _], Some(id)) => entries.pages.push((id, name.to_owned())),
            ([_, "media", _], Some(id)) => entries.media.push((id, name.to_owned())),
            ([_, "colors", _], Some(id)) => entries.colors.push((id, name.to_owned())),
            ([_, "components", _], Some(id)) => entries.components.push((id, name.to_owned())),
            ([_, "typographies", _], Some(id)) => entries.typographies.push((id, name.to_owned())),
            ([_, "thumbnails", _, _, _], Some(_)) => entries.thumbnails.push(name.to_owned()),
            ([_, "pages", page, _], Some(shape_id)) => {
                if let Some(page_id) = id(page) {
                    entries.shapes.entry(page_id).or_default().push((shape_id, name.to_owned()));
                }
            }
            _ => {}
        }
    }
    index
}

struct Manifest {
    /// Id and name.
    files: Vec<(Uuid, String)>,
    relations: Vec<(Uuid, Uuid)>,
    external: Vec<ExternalLibrary>,
}

struct ExternalLibrary {
    id: Uuid,
    slug: String,
    used_by: Vec<Uuid>,
}

fn json_uuid(value: Option<&Value>) -> Option<Uuid> {
    value.and_then(Value::as_str).and_then(|text| Uuid::parse_str(text).ok())
}

fn json_items(value: Option<&Value>) -> impl Iterator<Item = &Value> {
    value.and_then(Value::as_array).into_iter().flatten()
}

fn json_names(value: Option<&Value>) -> Vec<String> {
    json_items(value).filter_map(Value::as_str).map(str::to_owned).collect()
}

fn read_manifest(archive: &mut Archive) -> Outcome<Manifest> {
    if archive.zip.index_for_name("manifest.json").is_none() {
        let hint = "This is not a .penpot file of a current Penpot version: it has no manifest.";
        return Err(Fault::validation("invalid-binfile-v3-manifest", hint));
    }
    let source = archive.json("manifest.json")?;
    let wrong = |text: &str| Fault::validation("invalid-binfile-v3-manifest", text);
    if source.get("type").and_then(Value::as_str) != Some("penpot/export-files") {
        return Err(wrong("the archive holds no Penpot files"));
    }
    let mut files = Vec::new();
    for file in json_items(source.get("files")) {
        let id = json_uuid(file.get("id")).ok_or_else(|| wrong("the manifest names a file without a valid id"))?;
        let name = file.get("name").and_then(Value::as_str).unwrap_or_default().trim();
        let name = if name.is_empty() { "Imported file" } else { name };
        if files.iter().all(|(known, _)| *known != id) {
            files.push((id, name.chars().take(250).collect()));
        }
    }
    if files.is_empty() {
        return Err(wrong("the archive holds no files"));
    }
    let mut relations: Vec<(Uuid, Uuid)> = json_items(source.get("relations"))
        .filter_map(|pair| Some((json_uuid(pair.get(0))?, json_uuid(pair.get(1))?)))
        .collect();
    // Penpot adds them in this order too; the first link wins when two would form a circle.
    relations.sort_unstable();
    let external = json_items(source.get("externalLibraries"))
        .filter_map(|library| {
            Some(ExternalLibrary {
                id: json_uuid(library.get("id"))?,
                slug: library.get("slug").and_then(Value::as_str).filter(|slug| !slug.is_empty())?.to_owned(),
                used_by: json_items(library.get("usedBy")).filter_map(|id| json_uuid(Some(id))).collect(),
            })
        })
        .collect();
    Ok(Manifest { files, relations, external })
}

struct Thumbnail {
    tag: String,
    page_id: Uuid,
    frame_id: Uuid,
    media_id: Uuid,
}

/// One file of the archive; all ids are still the old ones.
struct Parsed {
    row: FileRow,
    tokens_source: Option<Uuid>,
    data: Transit,
    media: Vec<MediaRow>,
    thumbnails: Vec<Thumbnail>,
}

/// Imports every file of the archive into a project. Either all of them arrive or none.
pub fn import(engine: &Engine, path: &Path, project_id: Uuid) -> Outcome<Vec<ImportedFile>> {
    let mut archive = Archive::open(path)?;
    let manifest = read_manifest(&mut archive)?;
    let mut index = index_entries(&archive);
    let mut libraries: HashMap<Uuid, Option<Transit>> = HashMap::new();
    for (id, name) in &manifest.files {
        let entries = index.get(id).filter(|_| archive.zip.index_for_name(&format!("files/{id}.json")).is_some());
        let entries = entries.ok_or_else(|| invalid(format!("the archive lacks the file '{}'", clip(name))))?;
        let library = if entries.single.contains("tokens") {
            Some(tokens::import(&archive.json(&format!("files/{id}/tokens.json"))?)?)
        } else {
            None
        };
        libraries.insert(*id, library);
    }
    let mut parsed = Vec::new();
    for (id, name) in &manifest.files {
        let entries = index.remove(id).unwrap_or_default();
        parsed.push(read_file(&mut archive, *id, name, project_id, entries, &libraries)?);
    }
    engine.store.write(|tx| store_import(engine, tx, &mut archive, &manifest, parsed, project_id))
}

fn read_file(
    archive: &mut Archive,
    id: Uuid,
    name: &str,
    project_id: Uuid,
    entries: FileEntries,
    libraries: &HashMap<Uuid, Option<Transit>>,
) -> Outcome<Parsed> {
    let head = archive.json(&format!("files/{id}.json"))?;
    let features = json_names(head.get("features"));
    if let Some(unknown) = features.iter().find(|feature| !KNOWN_FEATURES.contains(&feature.as_str())) {
        let hint = format!("'{name}' needs the feature '{}', which this version does not have", clip(unknown));
        return Err(Fault::validation("feature-not-supported", hint));
    }
    let version = head.get("version").and_then(Value::as_i64).unwrap_or(1);
    let mut migrations = json_names(head.get("migrations"));
    check_migrations(name, version, &features, &migrations)?;

    let mut data = Transit::map([("id", Transit::Uuid(id))]);
    let (pages, index) = read_pages(archive, name, &entries)?;
    data.set("pages", Transit::Vector(pages));
    data.set("pages-index", Transit::Map(index));
    let groups = [
        ("colors", &schema::COLOR, &entries.colors),
        ("typographies", &schema::TYPOGRAPHY, &entries.typographies),
        ("components", &schema::COMPONENT, &entries.components),
    ];
    for (key, rule, names) in groups {
        let mut assets = Vec::new();
        for (asset_id, entry) in names {
            if let Some(asset) = archive.typed(entry, rule, *asset_id)? {
                assets.push((Transit::Uuid(*asset_id), asset));
            }
        }
        if !assets.is_empty() {
            data.set(key, Transit::Map(assets));
        }
    }
    if let Some(options) = head.get("options").filter(|options| options.is_object()) {
        data.set("options", schema::decode(&Rule::Keep, options)?);
    }
    let tokens_source = json_uuid(head.get("tokensSource")).filter(|source| *source != id);
    if let Some(library) = libraries.get(&id).and_then(Option::as_ref) {
        data.set("tokens-lib", library.clone());
    }
    if entries.single.contains("tokens-status") {
        let status = archive.json(&format!("files/{id}/tokens-status.json"))?;
        let library = libraries.get(&tokens_source.unwrap_or(id)).and_then(Option::as_ref);
        data.set("tokens-status", tokens::import_status(&status, library));
    }
    if entries.single.contains("plugin-data") {
        let plugin_data = archive.json(&format!("files/{id}/plugin-data.json"))?;
        data.set("plugin-data", schema::decode(&schema::PLUGIN_DATA, &plugin_data)?);
    }
    migrate(&mut data, &mut migrations);
    for key in ["pages-index", "components"] {
        for (_, container) in data.get(key).and_then(Transit::entries).into_iter().flatten() {
            check_shapes(name, container)?;
        }
    }

    let now = now_millis();
    let mut media = Vec::new();
    for (media_id, entry) in &entries.media {
        if let Some(object) = archive.typed(entry, &schema::MEDIA, *media_id)? {
            media.push(read_media(&object, id, *media_id, now)?);
        }
    }
    let mut thumbnails = Vec::new();
    for entry in &entries.thumbnails {
        let source = archive.json(entry)?;
        let tag = source.get("tag").and_then(Value::as_str).unwrap_or_default();
        let ids = ["pageId", "frameId", "mediaId"].map(|key| json_uuid(source.get(key)));
        if let ([Some(page_id), Some(frame_id), Some(media_id)], "frame" | "component") = (ids, tag) {
            thumbnails.push(Thumbnail { tag: tag.to_owned(), page_id, frame_id, media_id });
        }
    }

    let stored = features.iter().map(String::as_str).chain(["fdata/shape-data-type", "fdata/path-data"]);
    let row = FileRow {
        id,
        project_id,
        name: name.to_owned(),
        revn: head.get("revn").and_then(Value::as_i64).unwrap_or(1).max(0),
        vern: 0,
        version: FILE_VERSION,
        features: files::storable_features(stored),
        migrations,
        is_shared: head.get("isShared").and_then(Value::as_bool).unwrap_or(false),
        // The libraries arrive together with the file, so nothing is out of date yet.
        ignore_sync_until: Some(now + 5000),
        created_at: now,
        modified_at: now,
        deleted_at: None,
        thumbnail_id: None,
    };
    Ok(Parsed { row, tokens_source, data, media, thumbnails })
}

/// Refuses files that need conversions which only the Penpot backend can make.
fn check_migrations(name: &str, version: i64, features: &[String], done: &[String]) -> Outcome<()> {
    if version > FILE_VERSION {
        let hint = format!("'{name}' was written by a newer version of Penpot");
        return Err(Fault::validation("file-version-not-supported", hint));
    }
    let required = FILE_MIGRATIONS.iter().take_while(|migration| **migration != FIRST_OPTIONAL_MIGRATION);
    let mut missing = required
        .filter(|migration| !COVERED_MIGRATIONS.contains(migration))
        .filter(|migration| !done.iter().any(|known| known == *migration));
    if missing.next().is_some() || !features.iter().any(|feature| feature == "components/v2") {
        let hint = format!(
            "'{name}' was written by an older version of Penpot and has to be converted first: \
             import it into Penpot 2.20 and export it again."
        );
        return Err(Fault::validation("file-needs-migration", hint));
    }
    Ok(())
}

type Entries = Vec<(Transit, Transit)>;

/// Page ids in order, and the pages by id.
fn read_pages(archive: &mut Archive, name: &str, entries: &FileEntries) -> Outcome<(Vec<Transit>, Entries)> {
    let mut pages = Vec::new();
    for (page_id, entry) in &entries.pages {
        let Some(mut page) = archive.typed(entry, &schema::PAGE, *page_id)? else { continue };
        let mut objects = Vec::new();
        for (shape_id, entry) in entries.shapes.get(page_id).into_iter().flatten() {
            if let Some(shape) = archive.typed(entry, &schema::SHAPE, *shape_id)? {
                objects.push((Transit::Uuid(*shape_id), shape));
            }
        }
        page.remove("options");
        let position = page.remove("index").and_then(|index| index.as_i64()).unwrap_or(i64::MAX);
        page.set("objects", Transit::Map(objects));
        pages.push((position, *page_id, page));
    }
    if pages.is_empty() {
        return Err(invalid(format!("'{name}' has no pages")));
    }
    pages.sort_by_key(|(position, _, _)| *position);
    let order = pages.iter().map(|(_, id, _)| Transit::Uuid(*id)).collect();
    Ok((order, pages.into_iter().map(|(_, id, page)| (Transit::Uuid(id), page)).collect()))
}

fn read_media(object: &Transit, file_id: Uuid, id: Uuid, now: i64) -> Outcome<MediaRow> {
    let wrong = || invalid(format!("the image {id} has incomplete data"));
    let text = |key: &str| object.get(key).and_then(Transit::as_str);
    let size = |key: &str| object.get(key).and_then(Transit::as_i64).filter(|size| *size >= 0).ok_or_else(wrong);
    Ok(MediaRow {
        id,
        file_id,
        is_local: true,
        name: text("name").unwrap_or("image").to_owned(),
        media_id: object.get("media-id").and_then(Transit::as_uuid).ok_or_else(wrong)?,
        thumbnail_id: object.get("thumbnail-id").and_then(Transit::as_uuid),
        width: size("width")?,
        height: size("height")?,
        mtype: text("mtype").filter(|mtype| extension(mtype).is_some()).ok_or_else(wrong)?.to_owned(),
        created_at: now,
    })
}

/// Every shape needs the fields that the editor reads without asking.
fn check_shapes(file: &str, container: &Transit) -> Outcome<()> {
    let page = container.get("name").and_then(Transit::as_str).unwrap_or_default();
    for (id, shape) in container.get("objects").and_then(Transit::entries).into_iter().flatten() {
        let numbers = |value: Option<&Transit>, keys: &[&str]| {
            value.is_some_and(|value| keys.iter().all(|key| value.get(key).and_then(Transit::as_f64).is_some()))
        };
        let is_uuid = |key: &str| shape.get(key).and_then(Transit::as_uuid).is_some();
        let points = shape.get("points").and_then(Transit::items);
        let problem = if !shape.get("type").and_then(Transit::as_kw).is_some_and(|kind| SHAPE_TYPES.contains(&kind)) {
            "an unknown type"
        } else if !is_uuid("id") || !is_uuid("parent-id") || !is_uuid("frame-id") {
            "no valid parent"
        } else if !numbers(shape.get("selrect"), &["x", "y", "width", "height", "x1", "y1", "x2", "y2"])
            || !points.is_some_and(|points| points.iter().all(|point| numbers(Some(point), &["x", "y"])))
        {
            "no valid position"
        } else if !["transform", "transform-inverse"]
            .iter()
            .all(|key| numbers(shape.get(key), &["a", "b", "c", "d", "e", "f"]))
        {
            "no valid transformation"
        } else {
            continue;
        };
        let id = id.as_uuid().unwrap_or_default();
        return Err(invalid(format!("the shape {id} on '{}' in '{file}' has {problem}", clip(page))));
    }
    Ok(())
}

// --- repairs

/// Runs the migrations that this server knows and adds their names. The list keeps the gaps for the others, so a
/// Penpot server runs them when the file goes back there.
fn migrate(data: &mut Transit, done: &mut Vec<String>) {
    let mut missing = |name: &str| {
        let missing = !done.iter().any(|known| known == name);
        if missing {
            done.push(name.to_owned());
        }
        missing
    };
    if missing("0027-separate-tokens-status")
        && data.get_some("tokens-status").is_none()
        && let Some(status) = data.get_some("tokens-lib").map(tokens::status_from_library)
    {
        data.set("tokens-status", status);
    }
    let (blur, sides, stroke_token) = (
        missing("0029-move-background-blur-out-of-blur"),
        missing("0030-remove-stroke-per-side-attr"),
        missing("0031-migrate-stroke-width-token-attr"),
    );
    // `normalize` makes the repairs of these.
    for name in ["0003-fix-root-shape", "0032-fix-children-not-in-parent", "0035-fix-dangling-children", "0036-clear-nil-keys-in-objects"] {
        missing(name);
    }
    for container in containers(data, "pages-index") {
        normalize(container);
    }
    for key in ["pages-index", "components"] {
        let shapes = containers(data, key).flat_map(|container| containers(container, "objects"));
        for shape in shapes {
            if blur && shape.get_in(&["blur", "type"]).is_some_and(|kind| kind.is_kw("background-blur")) {
                let value = shape.remove("blur").unwrap_or(Transit::Nil);
                if shape.get("background-blur").is_none() {
                    shape.set("background-blur", value);
                }
            }
            if sides {
                for stroke in shape.get_mut("strokes").and_then(Transit::items_mut).into_iter().flatten() {
                    stroke.remove("stroke-per-side");
                }
            }
            if stroke_token {
                split_stroke_token(shape);
            }
        }
    }
}

fn split_stroke_token(shape: &mut Transit) {
    let Some(applied) = shape.get_mut("applied-tokens") else { return };
    let Some(token) = applied.remove("stroke-width").filter(|token| !token.is_nil()) else { return };
    for side in ["stroke-width-top", "stroke-width-right", "stroke-width-bottom", "stroke-width-left"] {
        if applied.get(side).is_none() {
            applied.set(side, token.clone());
        }
    }
}

const ROOT_PLACE: &[&str] = &[
    "id",
    "parent-id",
    "frame-id",
    "shapes",
    "x",
    "y",
    "width",
    "height",
    "rotation",
    "selrect",
    "points",
    "transform",
    "transform-inverse",
];

/// Makes the shapes of a page one tree below the root frame: children lists, parent ids and frame ids agree, every
/// id exists, and nothing is out of reach.
fn normalize(page: &mut Transit) {
    let root = Uuid::nil();
    let Some(objects) = page.get_mut("objects").and_then(Transit::entries_mut) else { return };
    let mut parents: HashMap<Uuid, Uuid> = HashMap::with_capacity(objects.len());
    let mut frames: HashSet<Uuid> = HashSet::from([root]);
    let mut holders: HashSet<Uuid> = HashSet::from([root]);
    for (id, shape) in objects.iter() {
        let Some(id) = id.as_uuid().filter(|id| *id != root) else { continue };
        parents.insert(id, shape.get("parent-id").and_then(Transit::as_uuid).unwrap_or(root));
        let kind = shape.get("type").and_then(Transit::as_kw);
        if kind == Some("frame") {
            frames.insert(id);
        }
        if matches!(kind, Some("frame" | "group" | "bool" | "svg-raw")) {
            holders.insert(id);
        }
    }
    // A parent that does not exist, that cannot have children, or that is a descendant: the shape moves to the root.
    let ids: Vec<Uuid> = parents.keys().copied().collect();
    let mut safe: HashSet<Uuid> = HashSet::from([root]);
    for id in ids {
        let (mut path, mut current) = (HashSet::new(), id);
        while !safe.contains(&current) {
            path.insert(current);
            let parent = parents.get(&current).copied().filter(|id| holders.contains(id) && !path.contains(id));
            let parent = parent.unwrap_or(root);
            parents.insert(current, parent);
            current = parent;
        }
        safe.extend(path);
    }
    let frame_of = |id: Uuid| {
        let mut current = parents.get(&id).copied().unwrap_or(root);
        while !frames.contains(&current) {
            current = parents.get(&current).copied().unwrap_or(root);
        }
        current
    };

    // Children keep their order. Forgotten ones go below the others, as in Penpot.
    let mut children: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
    let mut listed: HashSet<Uuid> = HashSet::new();
    for (id, shape) in objects.iter() {
        let Some(id) = id.as_uuid() else { continue };
        let known = shape.get("shapes").and_then(Transit::items).into_iter().flatten().filter_map(Transit::as_uuid);
        let known = known.filter(|child| parents.get(child) == Some(&id) && listed.insert(*child)).collect();
        children.insert(id, known);
    }
    let mut forgotten: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
    for (id, _) in objects.iter() {
        if let Some((id, parent)) = id.as_uuid().and_then(|id| Some((id, *parents.get(&id)?)))
            && !listed.contains(&id)
        {
            forgotten.entry(parent).or_default().push(id);
        }
    }
    let mut children_of = |id: Uuid| -> Vec<Transit> {
        let known = children.remove(&id).unwrap_or_default();
        forgotten.remove(&id).unwrap_or_default().into_iter().chain(known).map(Transit::Uuid).collect()
    };

    let old_root = objects.iter().position(|(id, _)| id.as_uuid() == Some(root)).map(|index| objects.remove(index).1);
    let mut new_root = schema::root_shape(children_of(root));
    if let Some(mut kept) = old_root.filter(|shape| shape.get("type").is_some_and(|kind| kind.is_kw("frame"))) {
        // Its place is fixed; everything else, like the background, stays.
        for key in ROOT_PLACE {
            if let Some(value) = new_root.remove(key) {
                kept.set(key, value);
            }
        }
        new_root = kept;
    }
    for (id, shape) in objects.iter_mut() {
        let Some(id) = id.as_uuid() else { continue };
        shape.set("parent-id", parents.get(&id).copied().unwrap_or(root));
        shape.set("frame-id", frame_of(id));
        if holders.contains(&id) {
            shape.set("shapes", Transit::Vector(children_of(id)));
        }
    }
    objects.push((Transit::Uuid(root), new_root));
}

// --- storing an import

fn store_import(
    engine: &Engine,
    tx: &Transaction<'_>,
    archive: &mut Archive,
    manifest: &Manifest,
    parsed: Vec<Parsed>,
    project_id: Uuid,
) -> Outcome<Vec<ImportedFile>> {
    store::live_project(tx, project_id)?;
    let mut index: HashMap<Uuid, Uuid> = HashMap::new();
    let file_ids: Vec<(Uuid, Uuid)> = manifest.files.iter().map(|(id, _)| (*id, Uuid::new_v4())).collect();
    index.extend(file_ids.iter().copied());

    // Libraries that are not in the archive are linked when exactly one local library has the name.
    let shared = store::list_files(tx, &store::FileFilter::Shared)?;
    let mut external_links = Vec::new();
    for library in &manifest.external {
        let mut found = shared.iter().filter(|file| slug(&file.name) == library.slug);
        if let (Some(file), None) = (found.next(), found.next()) {
            index.insert(library.id, file.id);
            external_links.extend(library.used_by.iter().map(|user| (*user, library.id)));
        }
    }

    let mut objects: HashMap<Uuid, Uuid> = HashMap::new();
    let mut imported = Vec::new();
    for mut file in parsed {
        file.row.id = index.get(&file.row.id).copied().unwrap_or(file.row.id);
        for media in &file.media {
            index.insert(media.id, Uuid::new_v4());
        }
        relink(&mut file.data, &index);
        file.data.set("id", file.row.id);
        if let Some(source) = file.tokens_source {
            // Without its library the file cannot resolve the tokens.
            match index.get(&source) {
                Some(source) => {
                    file.data.set("tokens-source", *source);
                }
                None => detach_tokens(&mut file.data),
            }
        }
        store::insert_file(tx, &file.row, &file.data)?;
        for media in file.media {
            let mut object = |id: Uuid| store_object(engine, tx, archive, &mut objects, id);
            let row = MediaRow {
                id: index.get(&media.id).copied().unwrap_or(media.id),
                file_id: file.row.id,
                media_id: object(media.media_id)?,
                thumbnail_id: media.thumbnail_id.map(&mut object).transpose()?,
                ..media
            };
            store::insert_media(tx, &row)?;
        }
        for thumbnail in file.thumbnails {
            let Thumbnail { tag, page_id, frame_id, media_id } = thumbnail;
            let object = store_object(engine, tx, archive, &mut objects, media_id)?;
            tx.execute(
                "INSERT INTO file_object_thumbnail (file_id, object_id, tag, media_id) VALUES (?1, ?2, ?3, ?4) \
                 ON CONFLICT DO NOTHING",
                params![
                    file.row.id.to_string(),
                    format!("{}/{page_id}/{frame_id}/{tag}", file.row.id),
                    tag,
                    object.to_string()
                ],
            )?;
        }
        imported.push(ImportedFile { file_id: file.row.id, name: file.row.name });
    }
    for (file_id, library_id) in manifest.relations.iter().chain(&external_links) {
        let known = |id: &Uuid| index.get(id).copied();
        let is_user = file_ids.iter().any(|(id, _)| id == file_id);
        if let (true, Some(file_id), Some(library_id)) = (is_user, known(file_id), known(library_id))
            && let Err(fault) = store::link_library(tx, file_id, library_id)
        {
            tracing::warn!(%file_id, %library_id, error = %fault, "library link of an imported file was skipped");
        }
    }
    Ok(imported)
}

/// Copies an image out of the archive, once.
fn store_object(
    engine: &Engine,
    tx: &Transaction<'_>,
    archive: &mut Archive,
    stored: &mut HashMap<Uuid, Uuid>,
    id: Uuid,
) -> Outcome<Uuid> {
    if let Some(known) = stored.get(&id) {
        return Ok(*known);
    }
    let head = archive.json(&format!("objects/{id}.json"))?;
    let content_type = head.get("contentType").and_then(Value::as_str).unwrap_or_default();
    let content_type = content_type.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
    let extension = extension(&content_type)
        .ok_or_else(|| invalid(format!("the image {id} has the unknown type '{}'", clip(&content_type))))?;
    let bytes = archive.read(&format!("objects/{id}{extension}"), MAX_BINARY_ENTRY)?;
    // `hash` is BLAKE2; the CRC of the ZIP entry already covers damage.
    if head.get("size").and_then(Value::as_u64) != Some(bytes.len() as u64) {
        return Err(Fault::validation("inconsistent-penpot-file", format!("the image {id} has the wrong size")));
    }
    let bucket = match head.get("bucket").and_then(Value::as_str) {
        Some("file-object-thumbnail") => "file-object-thumbnail",
        _ => "file-media-object",
    };
    let object = engine.store.put_object(tx, bucket, &content_type, &bytes)?;
    stored.insert(id, object);
    Ok(object)
}

/// The file uses its own tokens again, with the status that was kept aside for them.
fn detach_tokens(data: &mut Transit) {
    data.remove("tokens-source");
    match data.remove("own-tokens-status").filter(|status| !status.is_nil()) {
        Some(status) => data.set("tokens-status", status),
        None => data.remove("tokens-status"),
    };
}

/// Letters that `slug` replaces, in pairs with their replacements.
const SLUG_FROM: &str = "ąàáäâãåæăćčĉęèéëêĝĥìíïîĵłľńňòóöőôõðøśșšŝťțŭùúüűûñÿýçżźž";
const SLUG_TO: &str = "aaaaaaaaaccceeeeeghiiiijllnnoooooooossssttuuuuuunyyczzz";

/// `cuerdas.core/slug`, by which Penpot recognizes a library that is not in the archive.
fn slug(name: &str) -> String {
    let mut slug = String::with_capacity(name.len());
    let mut gap = false;
    for char in name.to_lowercase().chars() {
        let plain = SLUG_FROM.chars().zip(SLUG_TO.chars()).find(|(from, _)| *from == char).map_or(char, |(_, to)| to);
        if plain.is_ascii_whitespace() {
            gap = true;
        } else if plain.is_ascii_alphanumeric() || plain == '_' {
            if std::mem::take(&mut gap) {
                slug.push('-');
            }
            slug.push(plain);
        }
    }
    if gap {
        slug.push('-');
    }
    slug
}

// --- export

type Writer = ZipWriter<BufWriter<File>>;

fn zip_fault(error: ZipError) -> Fault {
    match error {
        ZipError::Io(error) => error.into(),
        other => Fault::internal(format!("cannot write the archive: {other}")),
    }
}

fn write_json(writer: &mut Writer, name: String, value: &Value) -> Outcome<()> {
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    writer.start_file(name, options).map_err(zip_fault)?;
    serde_json::to_writer(&mut *writer, value).map_err(|error| Fault::internal(error.to_string()))
}

pub fn export(engine: &Engine, ids: &[Uuid], mode: ExportMode, target: &Path) -> Outcome<()> {
    let mut writer = ZipWriter::new(BufWriter::new(File::create(target)?));
    let (order, relations) = engine.store.read(|connection| {
        let mut order = ids.to_vec();
        if mode == ExportMode::Include {
            for id in ids {
                order.extend(store::file_libraries(connection, *id)?.iter().map(|library| library.file.id));
            }
        }
        let mut seen = HashSet::new();
        order.retain(|id| seen.insert(*id));
        let mut relations = Vec::new();
        for id in &order {
            relations.extend(store::direct_libraries(connection, *id)?.into_iter().map(|library| (*id, library)));
        }
        Ok((order, relations))
    })?;

    let (mut manifest_files, mut objects) = (Vec::new(), Vec::new());
    for id in &order {
        manifest_files.push(export_file(engine, &mut writer, *id, mode, &mut objects)?);
    }
    export_objects(engine, &mut writer, &objects)?;

    let mut manifest = json!({
        "type": "penpot/export-files",
        "version": 1,
        "generatedBy": concat!("nxt-g-creative-studio/", env!("CARGO_PKG_VERSION")),
        "referer": "penpot",
        "files": manifest_files,
        "relations": if mode == ExportMode::Include {
            relations.iter().map(|(file, library)| json!([file, library])).collect()
        } else {
            Vec::new()
        },
    });
    if mode == ExportMode::LinkLater {
        let external = external_libraries(engine, &relations)?;
        if !external.is_empty() {
            manifest["externalLibraries"] = Value::Array(external);
        }
    }
    write_json(&mut writer, "manifest.json".into(), &manifest)?;
    let mut file = writer.finish().map_err(zip_fault)?;
    file.flush()?;
    file.get_ref().sync_all()?;
    Ok(())
}

fn external_libraries(engine: &Engine, relations: &[(Uuid, Uuid)]) -> Outcome<Vec<Value>> {
    let mut libraries: Vec<Uuid> = relations.iter().map(|(_, library)| *library).collect();
    libraries.sort_unstable();
    libraries.dedup();
    engine.store.read(|connection| {
        let mut external = Vec::new();
        for id in libraries {
            let Some(file) = store::find_file(connection, id)? else { continue };
            let slug = slug(&file.name);
            if !slug.is_empty() {
                let users: Vec<Uuid> = relations.iter().filter(|(_, library)| *library == id).map(|(file, _)| *file).collect();
                external.push(json!({"id": id, "name": file.name, "slug": slug, "usedBy": users}));
            }
        }
        Ok(external)
    })
}

/// Writes the entries of one file, collects its images in `objects`, and returns its entry for the manifest.
fn export_file(
    engine: &Engine,
    writer: &mut Writer,
    id: Uuid,
    mode: ExportMode,
    objects: &mut Vec<Uuid>,
) -> Outcome<Value> {
    let (file, mut data, tokens_library) = engine.store.read(|connection| {
        let file = store::readable_file(connection, id)?;
        let mut data = Transit::clone(&*engine.store.file_data(connection, &file)?);
        match mode {
            ExportMode::Detach => detach(&mut data, id),
            ExportMode::Merge => check_mergeable(connection, &file, &mut data)?,
            ExportMode::Include | ExportMode::LinkLater => own_tokens(engine, connection, &mut data, id)?,
        }
        // The names in the status belong to the library that the tokens come from.
        let source = data.get("tokens-source").and_then(Transit::as_uuid).filter(|source| *source != id);
        let library = match source.map(|source| store::find_file(connection, source)).transpose()?.flatten() {
            Some(library) => engine.store.file_data(connection, &library)?.get_some("tokens-lib").cloned(),
            None => data.get_some("tokens-lib").cloned(),
        };
        Ok((file, data, library))
    })?;

    let folder = format!("files/{id}");
    let time = |millis: i64| rfc3339(millis).map_or(Value::Null, Value::from);
    let mut head = json!({
        "id": id,
        "name": file.name,
        "revn": file.revn,
        "vern": file.vern,
        "version": file.version,
        "features": file.features,
        "migrations": file.migrations,
        "isShared": file.is_shared,
        "createdAt": time(file.created_at),
        "modifiedAt": time(file.modified_at),
    });
    for (key, name) in [("options", "options"), ("tokens-source", "tokensSource")] {
        if let Some(value) = data.get_some(key) {
            head[name] = schema::encode(value);
        }
    }
    write_json(writer, format!("{folder}.json"), &head)?;
    for (index, page_id) in data.get("pages").and_then(Transit::items).into_iter().flatten().enumerate() {
        let Some(page) = data.get("pages-index").and_then(|pages| pages.get_key(page_id)) else { continue };
        let Some(page_id) = page_id.as_uuid() else { continue };
        export_page(writer, &folder, index, page_id, page)?;
    }
    for key in ["components", "colors", "typographies"] {
        for (asset_id, asset) in data.get(key).and_then(Transit::entries).into_iter().flatten() {
            let Some(asset_id) = asset_id.as_uuid() else { continue };
            write_json(writer, format!("{folder}/{key}/{asset_id}.json"), &export_asset(key, asset))?;
        }
    }
    if let Some(document) = data.get_some("tokens-lib").and_then(tokens::export) {
        write_json(writer, format!("{folder}/tokens.json"), &document)?;
    }
    if let Some(status) = data.get_some("tokens-status") {
        let names = tokens::export_status(status, tokens_library.as_ref());
        write_json(writer, format!("{folder}/tokens-status.json"), &names)?;
    }
    if let Some(plugin_data) = data.get_some("plugin-data") {
        write_json(writer, format!("{folder}/plugin-data.json"), &schema::encode_plugin_data(plugin_data))?;
    }

    let used = used_media(&mut data);
    let (media, thumbnails) = engine.store.read(|connection| {
        let mut media = Vec::new();
        for id in used {
            media.extend(store::find_media(connection, id)?);
        }
        Ok((media, object_thumbnails(connection, id)?))
    })?;
    for media in media {
        let mut entry = json!({
            "id": media.id,
            "name": media.name,
            "width": media.width,
            "height": media.height,
            "mtype": media.mtype,
            "mediaId": media.media_id,
            "isLocal": media.is_local,
            "createdAt": time(media.created_at),
        });
        if let Some(thumbnail) = media.thumbnail_id {
            entry["thumbnailId"] = json!(thumbnail);
        }
        write_json(writer, format!("{folder}/media/{}.json", media.id), &entry)?;
        objects.extend([Some(media.media_id), media.thumbnail_id].into_iter().flatten());
    }
    for Thumbnail { tag, page_id, frame_id, media_id } in thumbnails {
        let entry = json!({"fileId": id, "pageId": page_id, "frameId": frame_id, "tag": tag, "mediaId": media_id});
        write_json(writer, format!("{folder}/thumbnails/{tag}/{page_id}/{frame_id}.json"), &entry)?;
        objects.push(media_id);
    }
    Ok(json!({"id": id, "name": file.name, "features": file.features}))
}

fn export_page(writer: &mut Writer, folder: &str, index: usize, page_id: Uuid, page: &Transit) -> Outcome<()> {
    let mut head = Map::new();
    for (key, value) in page.entries().into_iter().flatten().filter(|(key, _)| !key.is_kw("objects")) {
        if let Value::Object(entry) = schema::encode(&Transit::Map(vec![(key.clone(), value.clone())])) {
            head.extend(entry);
        }
    }
    head.insert("index".into(), json!(index));
    write_json(writer, format!("{folder}/pages/{page_id}.json"), &Value::Object(head))?;
    for (shape_id, shape) in page.get("objects").and_then(Transit::entries).into_iter().flatten() {
        let Some(shape_id) = shape_id.as_uuid() else { continue };
        let mut entry = schema::encode(shape);
        entry["pageId"] = json!(page_id);
        write_json(writer, format!("{folder}/pages/{page_id}/{shape_id}.json"), &entry)?;
    }
    Ok(())
}

fn export_asset(key: &str, asset: &Transit) -> Value {
    let mut entry = schema::encode(asset);
    if let ("colors", Value::Object(color)) = (key, &mut entry) {
        color.remove("fileId");
        if color.get("path").and_then(Value::as_str) == Some("") {
            color.remove("path");
        }
    }
    entry
}

fn object_thumbnails(connection: &Connection, file_id: Uuid) -> Outcome<Vec<Thumbnail>> {
    let mut statement = connection.prepare("SELECT object_id, tag, media_id FROM file_object_thumbnail WHERE file_id = ?1")?;
    let rows = statement
        .query_map([file_id.to_string()], |row| Ok((row.get(0)?, row.get(1)?, store::uuid_at(row, 2)?)))?
        .collect::<rusqlite::Result<Vec<(String, String, Uuid)>>>()?;
    let parsed = rows.into_iter().filter_map(|(object_id, tag, media_id)| {
        let mut parts = object_id.split('/').skip(1).map(|part| Uuid::parse_str(part).ok());
        Some(Thumbnail { tag, page_id: parts.next()??, frame_id: parts.next()??, media_id })
    });
    Ok(parsed.collect())
}

fn export_objects(engine: &Engine, writer: &mut Writer, ids: &[Uuid]) -> Outcome<()> {
    let mut written = HashSet::new();
    for id in ids.iter().filter(|id| written.insert(**id)) {
        let found = engine.store.read(|connection| engine.store.object(connection, *id))?;
        let object = found.ok_or_else(|| Fault::not_found("image", *id))?;
        let extension = extension(&object.content_type)
            .ok_or_else(|| Fault::internal(format!("the image {id} has the type {}", object.content_type)))?;
        let head = json!({"id": id, "size": object.size, "contentType": object.content_type, "bucket": object.bucket});
        write_json(writer, format!("objects/{id}.json"), &head)?;
        // Images are compressed already.
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        writer.start_file(format!("objects/{id}{extension}"), options).map_err(zip_fault)?;
        std::io::copy(&mut File::open(engine.store.object_path(&object))?, writer)?;
    }
    Ok(())
}

/// A tokens source that is no linked library (any more) is copied into the file.
fn own_tokens(engine: &Engine, connection: &Connection, data: &mut Transit, id: Uuid) -> Outcome<()> {
    let Some(source) = data.get("tokens-source").and_then(Transit::as_uuid).filter(|source| *source != id) else {
        data.remove("tokens-source");
        return Ok(());
    };
    if store::file_libraries(connection, id)?.iter().any(|library| library.file.id == source) {
        return Ok(());
    }
    let library = store::find_file(connection, source)?;
    let library = library.map(|file| engine.store.file_data(connection, &file)).transpose()?;
    match library.as_ref().and_then(|library| Some((library, library.get_some("tokens-lib")?))) {
        Some((library, tokens)) => {
            data.set("tokens-lib", tokens.clone());
            data.remove("tokens-source");
            data.remove("own-tokens-status");
            if let (None, Some(status)) = (data.get_some("tokens-status"), library.get_some("tokens-status")) {
                data.set("tokens-status", status.clone());
            }
        }
        None => detach_tokens(data),
    }
    Ok(())
}

const LINKS: &[(&str, &str)] = &[
    ("fill-color-ref-file", "fill-color-ref-id"),
    ("stroke-color-ref-file", "stroke-color-ref-id"),
    ("typography-ref-file", "typography-ref-id"),
    ("ref-file", "ref-id"),
];

/// Removes every link to another file; copies of components become plain shapes.
fn detach(data: &mut Transit, id: Uuid) {
    let foreign = |value: Option<&Transit>| value.and_then(Transit::as_uuid).is_some_and(|file| file != id);
    walk_maps(data, &mut |map| {
        for (file, asset) in LINKS {
            if foreign(map.get(file)) {
                map.remove(file);
                map.remove(asset);
            }
        }
    });
    for page in containers(data, "pages-index") {
        let Some(objects) = page.get_mut("objects").and_then(Transit::entries_mut) else { continue };
        // Only the head of a copy names the file of its component; the shapes inside inherit it.
        let links: HashMap<Uuid, (Option<Uuid>, Option<Uuid>, bool)> = objects
            .iter()
            .filter_map(|(id, shape)| {
                let uuid = |key: &str| shape.get(key).and_then(Transit::as_uuid);
                let link = (uuid("component-file"), uuid("parent-id"), uuid("shape-ref").is_some());
                Some((id.as_uuid()?, link))
            })
            .collect();
        let component_file = |shape_id: Uuid| {
            let mut current = shape_id;
            // The tree cannot be deeper than it has shapes.
            for _ in 0..links.len() {
                match links.get(&current)? {
                    (Some(file), _, _) => return Some(*file),
                    (None, Some(parent), true) if *parent != current => current = *parent,
                    _ => return None,
                }
            }
            None
        };
        for (shape_id, shape) in objects.iter_mut() {
            if shape_id.as_uuid().and_then(component_file).is_some_and(|file| file != id) {
                for key in ["component-id", "component-file", "shape-ref", "component-root"] {
                    shape.remove(key);
                }
            }
        }
    }
    if data.get("tokens-source").and_then(Transit::as_uuid).is_some_and(|source| source != id) {
        detach_tokens(data);
    }
}

/// Copying library assets into a file needs the component engine of the Penpot backend, so it only works for files
/// that use no library.
fn check_mergeable(connection: &Connection, file: &FileRow, data: &mut Transit) -> Outcome<()> {
    let libraries: Vec<Uuid> = store::file_libraries(connection, file.id)?.iter().map(|row| row.file.id).collect();
    let mut used = data.get("tokens-source").and_then(Transit::as_uuid).is_some_and(|id| libraries.contains(&id));
    walk_maps(data, &mut |map| {
        let mut links = LINKS.iter().map(|(file, _)| *file).chain(["component-file"]);
        used |= links.any(|key| map.get(key).and_then(Transit::as_uuid).is_some_and(|id| libraries.contains(&id)));
    });
    if used {
        let hint = format!(
            "'{}' uses shared libraries. Copying them into the file is not available offline; \
             export the libraries along with the file, or detach them.",
            file.name
        );
        return Err(Fault::new(501, "restriction", "merge-libraries-not-supported-offline", hint));
    }
    Ok(())
}

// --- copies

pub fn duplicate(engine: &Engine, id: Uuid, project: Option<Uuid>, name: Option<String>) -> Outcome<Uuid> {
    engine.store.write(|tx| {
        let copy = Uuid::new_v4();
        let mut index = HashMap::from([(id, copy)]);
        let mut row = FileRow { is_shared: false, ..store::live_file(tx, id)? };
        row.project_id = project.unwrap_or(row.project_id);
        row.name = name.unwrap_or(row.name);
        copy_file(engine, tx, id, row, &mut index)?;
        copy_links(tx, id, &index)?;
        Ok(copy)
    })
}

/// Copies the current data of `source` into the new file that `index` names. `index` gets the ids of the images.
fn copy_file(
    engine: &Engine,
    tx: &Transaction<'_>,
    source: Uuid,
    row: FileRow,
    index: &mut HashMap<Uuid, Uuid>,
) -> Outcome<()> {
    let copy = index.get(&source).copied().unwrap_or_else(Uuid::new_v4);
    let mut data = Transit::clone(&*engine.store.file_data(tx, &row)?);
    let mut media = Vec::new();
    for id in used_media(&mut data) {
        if let Some(found) = store::find_media(tx, id)? {
            index.insert(id, Uuid::new_v4());
            media.push(found);
        }
    }
    relink(&mut data, index);
    data.set("id", copy);
    if let Some(source) = data.get("tokens-source").and_then(Transit::as_uuid).and_then(|id| index.get(&id)) {
        data.set("tokens-source", *source);
    }
    let now = now_millis();
    let row = FileRow { id: copy, vern: 0, created_at: now, modified_at: now, ..row };
    store::insert_file(tx, &row, &data)?;
    for found in media {
        let id = index.get(&found.id).copied().unwrap_or_else(Uuid::new_v4);
        store::insert_media(tx, &MediaRow { id, file_id: copy, created_at: now, ..found })?;
    }
    Ok(())
}

fn copy_links(tx: &Transaction<'_>, source: Uuid, index: &HashMap<Uuid, Uuid>) -> Outcome<()> {
    let copy = index.get(&source).copied().unwrap_or(source);
    for library in store::direct_libraries(tx, source)? {
        store::link_library(tx, copy, index.get(&library).copied().unwrap_or(library))?;
    }
    Ok(())
}

pub fn duplicate_project(engine: &Engine, id: Uuid, name: Option<String>) -> Outcome<ProjectRow> {
    engine.store.write(|tx| {
        let source = store::live_project(tx, id)?;
        let project = store::insert_project(tx, name.as_deref().unwrap_or(&source.name))?;
        let files = store::list_files(tx, &store::FileFilter::Project(id))?;
        let mut index: HashMap<Uuid, Uuid> = files.iter().map(|file| (file.id, Uuid::new_v4())).collect();
        for file in &files {
            copy_file(engine, tx, file.id, FileRow { project_id: project.id, ..file.clone() }, &mut index)?;
        }
        files.iter().try_for_each(|file| copy_links(tx, file.id, &index))?;
        Ok(project)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(number: u128) -> Uuid {
        Uuid::from_u128(number)
    }

    fn shape(number: u128, kind: &str, parent: u128, children: &[u128]) -> (Transit, Transit) {
        let shape = Transit::map([
            ("id", Transit::Uuid(id(number))),
            ("type", Transit::kw(kind)),
            ("parent-id", id(parent).into()),
            ("frame-id", id(parent).into()),
            ("shapes", Transit::vector(children.iter().map(|child| id(*child)))),
        ]);
        (id(number).into(), shape)
    }

    fn page(shapes: Vec<(Transit, Transit)>) -> Transit {
        Transit::map([("objects", Transit::Map(shapes))])
    }

    fn at(page: &Transit, number: u128) -> &Transit {
        page.get("objects").unwrap().get_key(&id(number).into()).unwrap()
    }

    fn children(page: &Transit, number: u128) -> Vec<u128> {
        let children = at(page, number).get("shapes").unwrap().items().unwrap();
        children.iter().map(|child| child.as_uuid().unwrap().as_u128()).collect()
    }

    #[test]
    fn damaged_trees_become_whole() {
        let mut damaged = page(vec![
            shape(1, "frame", 0, &[2, 2, 99]),
            shape(2, "group", 1, &[]),
            shape(3, "rect", 2, &[]),
            shape(4, "rect", 77, &[]),
            shape(5, "group", 6, &[6]),
            shape(6, "group", 5, &[5]),
            shape(7, "rect", 3, &[]),
        ]);
        normalize(&mut damaged);
        assert_eq!(children(&damaged, 1), [2], "no duplicates and no missing shapes");
        assert_eq!(children(&damaged, 2), [3], "a forgotten child is listed again");
        assert_eq!(at(&damaged, 3).get("frame-id").and_then(Transit::as_uuid), Some(id(1)), "nearest board");
        for lost in [4, 7] {
            assert!(children(&damaged, 0).contains(&lost), "{lost} has no usable parent");
        }
        // One of the two shapes in the circle moves to the root and keeps the other one.
        let roots = children(&damaged, 0);
        assert!(roots.contains(&5) != roots.contains(&6));
        let all: usize = [0, 1, 2, 5, 6].iter().map(|number| children(&damaged, *number).len()).sum();
        assert_eq!(all, 7, "every shape has exactly one place");
    }

    #[test]
    fn small_migrations_run_once_and_are_remembered() {
        let (key, mut old) = shape(1, "rect", 0, &[]);
        old.set("blur", Transit::map([("type", Transit::kw("background-blur"))]));
        old.set("strokes", Transit::Vector(vec![Transit::map([("stroke-per-side", true)])]));
        old.set("applied-tokens", Transit::map([("stroke-width", "border")]));
        let mut data = Transit::map([("pages-index", Transit::Map(vec![(id(9).into(), page(vec![(key, old)]))]))]);
        let mut done = vec!["0030-remove-stroke-per-side-attr".to_owned()];
        migrate(&mut data, &mut done);
        let shape = at(data.get("pages-index").unwrap().get_key(&id(9).into()).unwrap(), 1);
        assert!(shape.get("blur").is_none() && shape.get("background-blur").is_some());
        assert!(shape.get("strokes").unwrap().items().unwrap()[0].get("stroke-per-side").is_some(), "already done before");
        let tokens = shape.get("applied-tokens").unwrap();
        assert!(tokens.get("stroke-width").is_none());
        assert_eq!(tokens.get("stroke-width-left").and_then(Transit::as_str), Some("border"));
        assert!(done.iter().any(|name| name == "0031-migrate-stroke-width-token-attr"));
        assert!(!done.iter().any(|name| name == "0002-clean-shape-interactions"), "left to a Penpot server");
    }

    #[test]
    fn slugs_match_those_of_penpot() {
        for (name, expected) in [("Design System", "design-system"), ("Été & Co. 2", "ete-co-2"), ("a_b-c ", "a_bc-")] {
            assert_eq!(slug(name), expected);
        }
    }
}
