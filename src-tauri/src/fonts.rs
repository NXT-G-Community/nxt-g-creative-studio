//! Local fonts for every workspace, without a separate daemon.
//!
//! A scan keeps names and paths only; a font file is read when a page asks for it. Pages get faces
//! as single font files, also those that are stored in a collection.
//!
//! A variable font is listed once, as its default instance: Penpot's canvas cannot set variation
//! axes, so promising other weights would draw the wrong text.
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    thread,
};

use fontdb::{Database, FaceInfo, Source, Stretch, Style};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Ids are stored in designs, so these two values must never change.
const FONT_IDS: Uuid = Uuid::from_u128(0x2c0b51a4_9a7e_4c3b_8f55_0f3b7a61d8c2);
const FAMILY_IDS: Uuid = Uuid::from_u128(0x7d1f4e06_52b9_4b0a_a3c7_91e2c85f6b34);

const MAX_FOLDER_DEPTH: usize = 8;
/// The largest collections in use (all CJK faces in one file) hold about 70.
const MAX_FACES: u32 = 1024;
const MAX_TABLES: u16 = 256;

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct LocalFont {
    /// Stable between runs: UUIDv5 of the PostScript name.
    pub font_id: Uuid,
    /// Same for every variant of one family.
    pub family_id: Uuid,
    pub family: String,
    pub post_script_name: String,
    /// `normal`, `italic` or `oblique`.
    pub style: String,
    /// 100, 200, ... 900. Penpot fails on any other value, so weights in between are rounded.
    pub weight: u16,
    /// CSS keyword, for example `normal` or `condensed`.
    pub stretch: String,
    pub monospaced: bool,
    /// `ttf`, `otf` or `ttc`.
    pub format: String,
    /// Whether Penpot's WASM renderer can draw this font.
    pub canvas_compatible: bool,
}

#[derive(Default)]
pub struct FontRegistry {
    fonts: Vec<LocalFont>,
    sources: HashMap<Uuid, FaceSource>,
}

struct FaceSource {
    path: PathBuf,
    index: u32,
}

impl FontRegistry {
    /// Scans the font folders of the operating system. Call from a blocking thread.
    pub fn scan() -> Self {
        Self::scan_folders(&font_folders())
    }

    fn scan_folders(folders: &[PathBuf]) -> Self {
        let mut files = Vec::new();
        for folder in folders {
            collect_font_files(folder, 0, &mut files);
        }
        // Most of the time is spent waiting for the disk, so several files are read at once.
        let threads = thread::available_parallelism().map_or(4, |n| n.get().clamp(4, 16));
        let faces = thread::scope(|scope| {
            let scans: Vec<_> = files.chunks(files.len().div_ceil(threads).max(1)).map(|part| scope.spawn(|| read_faces(part))).collect();
            scans.into_iter().flat_map(|scan| scan.join().unwrap_or_default()).collect()
        });
        Self::from_faces(faces)
    }

    fn from_faces(mut faces: Vec<Face>) -> Self {
        // The order decides which of two similar faces keeps the plain name and id, so it may only
        // depend on the fonts: never on the order of the folder listing.
        faces.sort_by_cached_key(|f| {
            let name = (f.post_script_name.len(), f.post_script_name.clone());
            let file = (f.kind.format_rank(), f.path.clone(), f.index);
            (f.stretch != "normal", f.family.clone(), !f.kind.canvas_compatible, f.weight_error, name, f.weight, f.style, file)
        });

        let mut registry = Self::default();
        let mut installed_twice = HashSet::new();
        let mut taken_slots = HashSet::new();
        for face in faces {
            let identity = format!("{}|{}|{}|{}|{}", face.post_script_name, face.family, face.weight, face.style, face.stretch);
            if !installed_twice.insert(identity.clone()) {
                continue;
            }
            // Penpot addresses a variant by family, weight and italic. A second face in the same slot
            // could never be chosen, so it becomes a family of its own.
            let slot = |family: &str| (family.to_lowercase(), face.weight, face.style != "normal");
            let names = [face.family.clone(), face.distinct_family(), format!("{} {}", face.family, face.post_script_name)];
            let Some(family) = names.into_iter().find(|name| taken_slots.insert(slot(name))) else { continue };

            let mut font_id = Uuid::new_v5(&FONT_IDS, face.post_script_name.as_bytes());
            if registry.sources.contains_key(&font_id) {
                font_id = Uuid::new_v5(&FONT_IDS, identity.as_bytes());
            }
            registry.sources.insert(font_id, FaceSource { path: face.path, index: face.index });
            registry.fonts.push(LocalFont {
                font_id,
                family_id: Uuid::new_v5(&FAMILY_IDS, family.to_lowercase().as_bytes()),
                family,
                post_script_name: face.post_script_name,
                style: face.style.into(),
                weight: face.weight,
                stretch: face.stretch.into(),
                monospaced: face.monospaced,
                format: face.kind.format.into(),
                canvas_compatible: face.kind.canvas_compatible,
            });
        }
        registry.fonts.sort_by_cached_key(|f| (f.family.to_lowercase(), f.weight, f.style != "normal", f.post_script_name.clone()));
        registry
    }

    pub fn list(&self) -> &[LocalFont] {
        &self.fonts
    }

    /// Only ids from our own list are accepted, never a path.
    pub fn file(&self, font_id: Uuid) -> Option<Vec<u8>> {
        let source = self.sources.get(&font_id)?;
        read_face(&source.path, source.index)
            .inspect_err(|error| tracing::warn!(path = %source.path.display(), %error, "font cannot be read"))
            .ok()
    }
}

fn read_faces(files: &[PathBuf]) -> Vec<Face> {
    let mut db = Database::new();
    let mut kinds = HashMap::new();
    for path in files {
        // Checked before `fontdb` sees the file, because it trusts the face count of a collection.
        let loaded = face_kinds(path).and_then(|found| {
            db.load_font_file(path)?;
            Ok(found)
        });
        match loaded {
            Ok(found) => {
                kinds.insert(path.as_path(), found);
            }
            Err(error) => tracing::debug!(path = %path.display(), %error, "font file skipped"),
        }
    }
    let faces = db.faces().filter_map(|info| {
        let Source::File(path) = &info.source else { return None };
        let kind = kinds.get(path.as_path())?.get(usize::try_from(info.index).ok()?)?.as_ref()?;
        Face::new(info, path, *kind)
    });
    faces.collect()
}

// ---------- names ----------

struct Face {
    path: PathBuf,
    index: u32,
    kind: FaceKind,
    family: String,
    post_script_name: String,
    style: &'static str,
    weight: u16,
    /// How far `weight` is from the weight in the font file.
    weight_error: u16,
    stretch: &'static str,
    monospaced: bool,
}

impl Face {
    fn new(info: &FaceInfo, path: &Path, kind: FaceKind) -> Option<Self> {
        let family = clean_name(&info.families.first()?.0);
        if family.is_empty() {
            return None;
        }
        let style = match info.style {
            Style::Normal => "normal",
            Style::Italic => "italic",
            Style::Oblique => "oblique",
        };
        let exact_weight = match info.weight.0 {
            0 => 400,
            // Old fonts count from 1 to 9.
            step @ 1..=9 => step * 100,
            weight => weight.clamp(100, 900),
        };
        let weight = (exact_weight + 50) / 100 * 100;
        let mut post_script_name = clean_name(&info.post_script_name);
        if post_script_name.is_empty() {
            post_script_name = format!("{}-{weight}{style}", family.replace(' ', ""));
        }
        let mut face = Self {
            path: path.to_owned(),
            index: info.index,
            kind,
            family,
            post_script_name,
            style,
            weight,
            weight_error: weight.abs_diff(exact_weight),
            stretch: stretch_keyword(info.stretch),
            monospaced: info.monospaced,
        };
        // Penpot has no font width, so a condensed face must not hide in the family of the normal one.
        if let Some(width) = face.unnamed_width() {
            face.family = format!("{} {width}", face.family);
        }
        Some(face)
    }

    /// What the PostScript name says beyond the family: `Condensed-Bold` for `DejaVuSansCondensed-Bold`.
    fn name_rest(&self) -> &str {
        let mut rest = self.post_script_name.char_indices();
        for expected in self.family.chars().filter(|c| c.is_alphanumeric()) {
            match rest.by_ref().find(|(_, c)| c.is_alphanumeric()) {
                Some((_, c)) if c.to_lowercase().eq(expected.to_lowercase()) => {}
                _ => return &self.post_script_name,
            }
        }
        rest.as_str()
    }

    /// The width of a face whose family name does not mention it.
    ///
    /// The stretch value alone is not enough: families that exist in one width only, such as Impact,
    /// are marked as condensed too and must keep their name.
    fn unnamed_width(&self) -> Option<String> {
        const WORDS: [&str; 7] = ["condensed", "compressed", "narrow", "extracond", "expanded", "extended", "wide"];
        const SHORT: [&str; 5] = ["cond", "cn", "comp", "ext", "exp"];
        let rest = self.name_rest().to_lowercase();
        let says_width = WORDS.iter().any(|w| rest.contains(w)) || (self.stretch != "normal" && SHORT.iter().any(|w| rest.contains(w)));
        if !says_width {
            return None;
        }
        Some(match self.stretch {
            "normal" => WORDS.iter().find(|w| rest.contains(*w)).map(|w| capitalized(w))?,
            keyword => keyword.split('-').map(capitalized).collect::<Vec<_>>().join(" "),
        })
    }

    /// `FuturaPT-Book` in the family `Futura PT` becomes `Futura PT Book`.
    fn distinct_family(&self) -> String {
        let mut words = String::new();
        let mut previous = ' ';
        for c in self.name_rest().chars() {
            if !c.is_alphanumeric() {
                previous = ' ';
                continue;
            }
            if previous == ' ' || (previous.is_lowercase() && c.is_uppercase()) {
                words.push(' ');
            }
            words.push(c);
            previous = c;
        }
        format!("{}{words}", self.family)
    }
}

fn capitalized(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// Names end up in CSS rules that Penpot writes without escaping.
fn clean_name(name: &str) -> String {
    let safe: String = name.chars().map(|c| if c.is_control() { ' ' } else { c }).filter(|c| !matches!(c, '"' | '\\' | '{' | '}' | '<' | '>')).collect();
    safe.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(250).collect()
}

fn stretch_keyword(stretch: Stretch) -> &'static str {
    match stretch {
        Stretch::UltraCondensed => "ultra-condensed",
        Stretch::ExtraCondensed => "extra-condensed",
        Stretch::Condensed => "condensed",
        Stretch::SemiCondensed => "semi-condensed",
        Stretch::Normal => "normal",
        Stretch::SemiExpanded => "semi-expanded",
        Stretch::Expanded => "expanded",
        Stretch::ExtraExpanded => "extra-expanded",
        Stretch::UltraExpanded => "ultra-expanded",
    }
}

// ---------- files ----------

fn font_folders() -> Vec<PathBuf> {
    if cfg!(windows) {
        let windows = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from("C:\\Windows"), PathBuf::from);
        // "Install for me only" is the default of Windows, and needs no administrator.
        let personal = [dirs::data_local_dir(), dirs::data_dir()].into_iter().flatten().map(|dir| dir.join("Microsoft").join("Windows").join("Fonts"));
        std::iter::once(windows.join("Fonts")).chain(personal).collect()
    } else {
        let personal = [dirs::data_dir().map(|dir| dir.join("fonts")), dirs::home_dir().map(|dir| dir.join(".fonts"))];
        ["/usr/share/fonts", "/usr/local/share/fonts"].map(PathBuf::from).into_iter().chain(personal.into_iter().flatten()).collect()
    }
}

fn collect_font_files(folder: &Path, depth: usize, files: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(folder) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        // `file_type` does not follow links, so a linked folder cannot send us in circles.
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            if depth < MAX_FOLDER_DEPTH {
                collect_font_files(&path, depth + 1, files);
            }
        } else if path.extension().and_then(|e| e.to_str()).is_some_and(|e| ["ttf", "otf", "ttc", "otc"].iter().any(|known| e.eq_ignore_ascii_case(known))) {
            files.push(path);
        }
    }
}

#[derive(Clone, Copy)]
struct FaceKind {
    format: &'static str,
    canvas_compatible: bool,
}

impl FaceKind {
    /// Of the same font in several formats, the plain TrueType file is preferred.
    fn format_rank(self) -> u8 {
        match self.format {
            "ttf" => 0,
            "otf" => 1,
            _ => 2,
        }
    }
}

struct Table {
    /// Tag and checksum, copied as they are.
    head: [u8; 8],
    offset: u32,
    length: u32,
}

struct Directory {
    version: [u8; 4],
    tables: Vec<Table>,
}

impl Directory {
    fn has(&self, tag: &[u8; 4]) -> bool {
        self.tables.iter().any(|t| t.head.starts_with(tag))
    }

    fn is_open_type_cff(&self) -> bool {
        &self.version == b"OTTO"
    }
}

fn invalid(reason: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

fn read_array<const N: usize>(file: &mut impl Read) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    file.read_exact(&mut bytes)?;
    Ok(bytes)
}

/// Number of faces of a collection, `None` for a single font.
fn collection_size(file: &mut (impl Read + Seek)) -> io::Result<Option<u32>> {
    file.seek(SeekFrom::Start(0))?;
    if &read_array::<4>(file)? != b"ttcf" {
        return Ok(None);
    }
    read_array::<4>(file)?;
    match u32::from_be_bytes(read_array(file)?) {
        count @ 1..=MAX_FACES => Ok(Some(count)),
        _ => Err(invalid("implausible number of faces")),
    }
}

/// Reads the list of tables of one face. Every position in it comes from the file, so each is
/// checked against the real size before anything is allocated.
fn read_directory(file: &mut (impl Read + Seek), file_size: u64, collection: Option<u32>, index: u32) -> io::Result<Directory> {
    let start = match collection {
        Some(count) if index < count => {
            file.seek(SeekFrom::Start(12 + 4 * u64::from(index)))?;
            u32::from_be_bytes(read_array(file)?)
        }
        None if index == 0 => 0,
        _ => return Err(invalid("no such face")),
    };
    file.seek(SeekFrom::Start(start.into()))?;
    let version = read_array(file)?;
    if !matches!(&version, [0, 1, 0, 0] | b"true" | b"OTTO") {
        return Err(invalid("not a TrueType or OpenType font"));
    }
    let count = u16::from_be_bytes(read_array(file)?);
    if count > MAX_TABLES {
        return Err(invalid("implausible number of tables"));
    }
    read_array::<6>(file)?;
    let mut tables = Vec::with_capacity(count.into());
    let mut total = 0;
    for _ in 0..count {
        let table = Table { head: read_array(file)?, offset: u32::from_be_bytes(read_array(file)?), length: u32::from_be_bytes(read_array(file)?) };
        total += u64::from(table.length);
        if u64::from(table.offset) + u64::from(table.length) > file_size {
            return Err(invalid("a table ends after the end of the file"));
        }
        tables.push(table);
    }
    // Without this, 256 tables that all cover the whole file would multiply its size on extraction.
    if total > file_size {
        return Err(invalid("tables overlap"));
    }
    Ok(Directory { version, tables })
}

/// One entry per face; `None` for a face that is damaged while others in the file are fine.
fn face_kinds(path: &Path) -> io::Result<Vec<Option<FaceKind>>> {
    let mut file = io::BufReader::with_capacity(4096, File::open(path)?);
    let file_size = file.get_ref().metadata()?.len();
    let collection = collection_size(&mut file)?;
    let kinds: Vec<_> = (0..collection.unwrap_or(1))
        .map(|index| {
            let directory = read_directory(&mut file, file_size, collection, index).ok()?;
            let format = match collection {
                Some(_) => "ttc",
                None if directory.is_open_type_cff() => "otf",
                None => "ttf",
            };
            // Bitmap-only fonts and CFF2 have no outlines the canvas understands.
            let canvas_compatible = (directory.has(b"glyf") && directory.has(b"loca")) || directory.has(b"CFF ");
            Some(FaceKind { format, canvas_compatible })
        })
        .collect();
    if kinds.iter().all(Option::is_none) {
        return Err(invalid("no usable face"));
    }
    Ok(kinds)
}

fn read_face(path: &Path, index: u32) -> io::Result<Vec<u8>> {
    let mut file = File::open(path)?;
    let file_size = file.metadata()?.len();
    let collection = collection_size(&mut file)?;
    // The file may have been replaced since the scan.
    let directory = read_directory(&mut file, file_size, collection, index)?;
    if collection.is_some() { extract_face(&mut file, &directory) } else { fs::read(path) }
}

/// Copies one face of a collection into a font file of its own: neither the canvas nor the browser
/// can address a face inside a collection.
fn extract_face(file: &mut (impl Read + Seek), directory: &Directory) -> io::Result<Vec<u8>> {
    let count = u16::try_from(directory.tables.len()).map_err(|_| invalid("too many tables"))?;
    let selector = count.checked_ilog2().ok_or_else(|| invalid("no tables"))? as u16;
    let search_range = 16 << selector;
    let mut bytes = Vec::new();
    bytes.extend(directory.version);
    for field in [count, search_range, selector, count * 16 - search_range] {
        bytes.extend(field.to_be_bytes());
    }
    let mut position = 12 + 16 * u32::from(count);
    for table in &directory.tables {
        bytes.extend(table.head);
        bytes.extend(position.to_be_bytes());
        bytes.extend(table.length.to_be_bytes());
        position = table.length.checked_next_multiple_of(4).and_then(|size| position.checked_add(size)).ok_or_else(|| invalid("font is too large"))?;
    }
    for table in &directory.tables {
        file.seek(SeekFrom::Start(table.offset.into()))?;
        if file.take(table.length.into()).read_to_end(&mut bytes)? as u64 != u64::from(table.length) {
            return Err(invalid("a table is cut off"));
        }
        bytes.resize(bytes.len().next_multiple_of(4), 0);
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The smallest font the scanner accepts. It has no glyphs, only names and properties.
    struct Sample {
        family: &'static str,
        post_script_name: &'static str,
        weight: u16,
        width: u16,
        /// `fsSelection`: bit 0 is italic, bit 9 is oblique.
        selection: u16,
        outlines: &'static [u8; 4],
    }

    impl Sample {
        fn new(family: &'static str, post_script_name: &'static str, weight: u16) -> Self {
            Self { family, post_script_name, weight, width: 5, selection: 0, outlines: b"glyf" }
        }

        fn tables(&self) -> Vec<([u8; 4], Vec<u8>)> {
            let be = |values: &[u16]| values.iter().flat_map(|v| v.to_be_bytes()).collect::<Vec<u8>>();
            let mut os2 = vec![0; 96];
            os2[..2].copy_from_slice(&[0, 4]);
            os2[4..6].copy_from_slice(&self.weight.to_be_bytes());
            os2[6..8].copy_from_slice(&self.width.to_be_bytes());
            os2[62..64].copy_from_slice(&self.selection.to_be_bytes());

            let strings = [(1, self.family), (6, self.post_script_name)].map(|(id, text)| (id, text.encode_utf16().flat_map(u16::to_be_bytes).collect::<Vec<u8>>()));
            let mut name = be(&[0, 2, 6 + 2 * 12]);
            let mut offset = 0;
            for (id, text) in &strings {
                name.extend(be(&[3, 1, 0x409, *id, text.len() as u16, offset]));
                offset += text.len() as u16;
            }
            strings.iter().for_each(|(_, text)| name.extend(text));

            let mut head = vec![0; 54];
            head[..4].copy_from_slice(&[0, 1, 0, 0]);
            head[18..20].copy_from_slice(&1000u16.to_be_bytes());
            let mut hhea = vec![0; 36];
            hhea[35] = 1;
            let mut post = vec![0; 32];
            post[1] = 3;
            let mut tables = vec![
                (*b"OS/2", os2),
                (*self.outlines, vec![0; 8]),
                (*b"head", head),
                (*b"hhea", hhea),
                (*b"hmtx", vec![0; 4]),
                (*b"loca", vec![0; 4]),
                (*b"maxp", vec![0, 0, 0x50, 0, 0, 1]),
                (*b"name", name),
                (*b"post", post),
            ];
            tables.sort();
            tables
        }

        fn bytes(&self) -> Vec<u8> {
            collection(&[self], false)
        }
    }

    fn collection(samples: &[&Sample], is_collection: bool) -> Vec<u8> {
        let mut out = Vec::new();
        let header = if is_collection { 12 + 4 * samples.len() } else { 0 };
        let directories: Vec<_> = samples.iter().map(|s| (if s.outlines == b"CFF " { *b"OTTO" } else { [0, 1, 0, 0] }, s.tables())).collect();
        let mut starts = Vec::new();
        let mut data_at = header;
        for (_, tables) in &directories {
            starts.push(data_at as u32);
            data_at += 12 + 16 * tables.len();
        }
        if is_collection {
            out.extend(b"ttcf\0\x01\0\0");
            out.extend((samples.len() as u32).to_be_bytes());
            starts.iter().for_each(|s| out.extend(s.to_be_bytes()));
        }
        let mut data = Vec::new();
        for (version, tables) in &directories {
            out.extend(version);
            out.extend((tables.len() as u16).to_be_bytes());
            out.extend([0; 6]);
            for (tag, table) in tables {
                out.extend(tag);
                out.extend([0; 4]);
                out.extend(((data_at + data.len()) as u32).to_be_bytes());
                out.extend((table.len() as u32).to_be_bytes());
                data.extend(table);
                data.resize(data.len().next_multiple_of(4), 0);
            }
        }
        out.extend(data);
        out
    }

    fn scan(files: &[(&str, Vec<u8>)]) -> (tempfile::TempDir, FontRegistry) {
        let dir = tempfile::tempdir().unwrap();
        for (name, bytes) in files {
            let path = dir.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }
        let registry = FontRegistry::scan_folders(&[dir.path().to_owned()]);
        (dir, registry)
    }

    fn names(registry: &FontRegistry) -> Vec<(&str, u16, &str)> {
        registry.list().iter().map(|f| (f.family.as_str(), f.weight, f.style.as_str())).collect()
    }

    #[test]
    fn system_fonts_are_listed_with_stable_ids() {
        let (first, second) = (FontRegistry::scan(), FontRegistry::scan());
        let ids = |r: &FontRegistry| r.list().iter().map(|f| (f.font_id, f.family_id)).collect::<Vec<_>>();
        assert_eq!(ids(&first), ids(&second));
        assert_eq!(ids(&first).iter().map(|i| i.0).collect::<HashSet<_>>().len(), first.list().len());
        assert!(first.file(Uuid::nil()).is_none());

        // Which fonts exist depends on the computer; a build machine may have none.
        for font in first.list().iter().take(20) {
            let bytes = first.file(font.font_id).unwrap();
            let start = if font.format == "otf" { *b"OTTO" } else { [0, 1, 0, 0] };
            assert!(bytes.starts_with(&start) || bytes.starts_with(b"true"), "{}", font.post_script_name);
        }
    }

    #[test]
    fn broken_files_do_not_hide_good_ones() {
        let good = Sample::new("Good", "Good", 400).bytes();
        let two = [&Sample::new("One", "One", 400), &Sample::new("Two", "Two", 400)];
        let many_faces = [&b"ttcf\0\x01\0\0\xff\xff\xff\xff"[..], &[0; 40]].concat();
        let mut damaged_member = collection(&two, true);
        damaged_member[12..16].copy_from_slice(&u32::MAX.to_be_bytes());
        let mut table_outside = good.clone();
        table_outside[12 + 8..12 + 12].copy_from_slice(&u32::MAX.to_be_bytes());
        let mut files = vec![
            ("good.ttf", good.clone()),
            ("empty.ttf", vec![]),
            ("text.otf", b"this is not a font".to_vec()),
            ("many.ttc", many_faces),
            ("member.ttc", damaged_member),
            ("outside.ttf", table_outside),
            ("overlap.ttf", {
                let mut font = good.clone();
                for table in 0..9 {
                    let at = 12 + 16 * table;
                    font[at + 8..at + 12].copy_from_slice(&0u32.to_be_bytes());
                    font[at + 12..at + 16].copy_from_slice(&(good.len() as u32).to_be_bytes());
                }
                font
            }),
        ];
        let cut: Vec<_> = (0..good.len()).step_by(7).map(|size| (format!("cut/{size}.ttf"), good[..size].to_vec())).collect();
        files.extend(cut.iter().map(|(name, bytes)| (name.as_str(), bytes.clone())));
        let (_dir, registry) = scan(&files);
        assert_eq!(names(&registry), [("Good", 400, "normal"), ("Two", 400, "normal")]);
    }

    #[test]
    fn a_collection_member_is_served_as_a_single_font() {
        let samples = [&Sample::new("Pair", "Pair-Regular", 400), &Sample { outlines: b"CFF ", ..Sample::new("Pair", "Pair-Bold", 700) }];
        let (_dir, registry) = scan(&[("Pair.TTC", collection(&samples, true))]);
        assert_eq!(names(&registry), [("Pair", 400, "normal"), ("Pair", 700, "normal")]);
        assert!(registry.list().iter().all(|f| f.format == "ttc" && f.canvas_compatible));
        for (font, sample) in registry.list().iter().zip(samples) {
            let bytes = registry.file(font.font_id).unwrap();
            let mut db = Database::new();
            db.load_font_data(bytes.clone());
            let face = db.faces().next().unwrap();
            assert_eq!((face.post_script_name.as_str(), face.weight.0, face.index), (sample.post_script_name, sample.weight, 0));
            let mut reader = io::Cursor::new(&bytes);
            let directory = read_directory(&mut reader, bytes.len() as u64, None, 0).unwrap();
            for ((tag, data), table) in sample.tables().iter().zip(&directory.tables) {
                assert!(table.head.starts_with(tag));
                assert_eq!(&bytes[table.offset as usize..][..table.length as usize], data);
            }
        }
    }

    #[test]
    fn duplicates_are_resolved_the_same_way_in_any_folder_order() {
        let regular = Sample::new("Twice", "Twice", 400).bytes();
        let bold = Sample::new("Twice", "Twice", 700).bytes();
        let (_a, one) = scan(&[("a/twice.ttf", regular.clone()), ("b/twice.ttf", regular.clone()), ("c/bold.ttf", bold.clone())]);
        let (_b, two) = scan(&[("a/bold.ttf", bold), ("z/twice.ttf", regular)]);
        assert_eq!(names(&one), [("Twice", 400, "normal"), ("Twice", 700, "normal")]);
        let ids = |r: &FontRegistry| r.list().iter().map(|f| f.font_id).collect::<Vec<_>>();
        assert_eq!(ids(&one), ids(&two));
        assert_ne!(ids(&one)[0], ids(&one)[1]);
        assert_eq!(ids(&one)[0], Uuid::new_v5(&FONT_IDS, b"Twice"));
    }

    #[test]
    fn names_survive_missing_and_unsafe_values() {
        let (_dir, registry) = scan(&[
            ("none.ttf", Sample { selection: 1, ..Sample::new("No Name", " ", 7) }.bytes()),
            ("unsafe.ttf", Sample::new("A\u{0}{b}\"  c", "Abc", 1000).bytes()),
        ]);
        assert_eq!(names(&registry), [("A b c", 900, "normal"), ("No Name", 700, "italic")]);
        assert_eq!(registry.list()[1].post_script_name, "NoName-700italic");
    }

    #[test]
    fn every_face_stays_selectable_in_penpot() {
        let width = |family, name, width| Sample { width, ..Sample::new(family, name, 400) };
        let (_dir, registry) = scan(&[
            ("1.ttf", width("Sans", "Sans", 5).bytes()),
            ("2.ttf", width("Sans", "SansCondensed", 3).bytes()),
            ("3.ttf", width("Sans", "Sans-SemiCn", 4).bytes()),
            ("4.ttf", width("Impact", "Impact", 3).bytes()),
            ("5.ttf", width("Arial Narrow", "ArialNarrow", 3).bytes()),
            ("6.ttf", width("Mislabeled", "MislabeledCondensed-Bold", 5).bytes()),
            ("7.ttf", Sample::new("Futura PT", "FuturaPT-Book", 400).bytes()),
            ("8.ttf", Sample::new("Futura PT", "FuturaPT-MediumText", 400).bytes()),
            ("light.ttf", Sample::new("Segoe UI", "SegoeUI-Semilight", 350).bytes()),
            ("regular.ttf", Sample::new("Segoe UI", "SegoeUI-RegularText", 400).bytes()),
            ("9.ttf", Sample { selection: 1, ..Sample::new("Slant", "Slant-Italic", 400) }.bytes()),
            ("10.ttf", Sample { selection: 1 << 9, ..Sample::new("Slant", "Slant-Oblique", 400) }.bytes()),
        ]);
        assert_eq!(
            names(&registry),
            [
                ("Arial Narrow", 400, "normal"),
                ("Futura PT", 400, "normal"),
                ("Futura PT Medium Text", 400, "normal"),
                ("Impact", 400, "normal"),
                ("Mislabeled Condensed", 400, "normal"),
                ("Sans", 400, "normal"),
                ("Sans Condensed", 400, "normal"),
                ("Sans Semi Condensed", 400, "normal"),
                ("Segoe UI", 400, "normal"),
                ("Segoe UI Semilight", 400, "normal"),
                ("Slant", 400, "italic"),
                ("Slant Oblique", 400, "oblique"),
            ]
        );
        let families: HashSet<_> = registry.list().iter().map(|f| f.family_id).collect();
        assert_eq!(families.len(), registry.list().len());
        assert_eq!(registry.list()[0].stretch, "condensed");
    }

    #[test]
    fn a_removed_or_replaced_file_is_not_an_error() {
        let (dir, registry) = scan(&[("gone.ttf", Sample::new("Gone", "Gone", 400).bytes()), ("new.ttf", Sample::new("New", "New", 400).bytes())]);
        fs::remove_file(dir.path().join("gone.ttf")).unwrap();
        fs::write(dir.path().join("new.ttf"), b"<html>").unwrap();
        assert!(registry.list().iter().all(|f| registry.file(f.font_id).is_none()));
    }

    #[test]
    fn fonts_without_outlines_are_listed_but_not_offered_to_the_canvas() {
        let (_dir, registry) = scan(&[("bitmap.ttf", Sample { outlines: b"EBDT", ..Sample::new("Bitmap", "Bitmap", 400) }.bytes())]);
        assert!(!registry.list()[0].canvas_compatible);
        assert!(registry.file(registry.list()[0].font_id).is_some());
    }
}
