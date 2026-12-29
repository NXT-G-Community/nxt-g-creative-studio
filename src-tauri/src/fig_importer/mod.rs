//! Figma `.fig` -> Penpot `.penpot` (archive format 3, Penpot 2.20).
//!
//! `parser` opens the file, `kiwi` decodes its binary format, `doc` indexes the nodes, `mapper`
//! turns them into Penpot shapes with the help of `paint`, `text`, `layout`, `tokens` and
//! `geometry`, and `writer` builds the archive.
mod doc;
mod geometry;
pub mod kiwi;
mod layout;
pub mod mapper;
mod paint;
pub mod parser;
pub mod relinker;
#[cfg(test)]
pub mod fixtures;
#[cfg(test)]
pub mod testkit;
#[cfg(test)]
mod tests;
mod text;
mod tokens;
mod writer;

pub use writer::remove_unfinished;

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    path::{Path, PathBuf},
};

use serde::Serialize;
use uuid::Uuid;

use self::{
    doc::{Doc, Guid, Scope, StyleLink, View, is_style, kind, short},
    kiwi::Value,
    mapper::{ID_SPACE, Mapper, component_id, is_main, style_id, uuid5},
    parser::FigDocument,
    writer::Archive,
};
use crate::error::{Result, StudioError};

/// Preview shown before a conversion.
#[derive(Debug, Clone, Serialize)]
pub struct FigAnalysis {
    pub file_name: String,
    pub pages: Vec<PageSummary>,
    pub node_count: usize,
    pub local_components: usize,
    pub component_sets: usize,
    pub instances: usize,
    pub variables: usize,
    pub images: usize,
    pub external_libraries: Vec<ExternalLibrary>,
    /// Instances whose main component is not in this file.
    pub orphaned_instances: usize,
    /// Of the text layers.
    pub fonts: Vec<String>,
    /// Those that neither Penpot nor Google Fonts has.
    pub missing_fonts: Vec<String>,
    /// Things that will be simplified or skipped.
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PageSummary {
    pub name: String,
    pub node_count: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExternalLibrary {
    pub library_key: String,
    /// Known only when the file mentions it.
    pub name: Option<String>,
    pub components: Vec<ExternalComponent>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExternalComponent {
    pub component_key: String,
    pub name: String,
    pub instance_count: usize,
    /// The file holds a hidden copy, so the component can be restored without the library file.
    pub recoverable: bool,
}

#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct ImportReport {
    pub output_path: PathBuf,
    /// File id inside the archive. Penpot assigns a new one on import; shape and component ids survive.
    pub file_id: Uuid,
    pub file_name: String,
    pub pages: usize,
    pub shapes: usize,
    pub components: usize,
    pub tokens: usize,
    pub images: usize,
    pub orphans: Vec<OrphanRecord>,
    /// Fonts that neither Penpot nor Google Fonts has.
    pub missing_fonts: Vec<String>,
    /// What could not be converted exactly, with counts.
    pub simplified: Vec<SimplifiedNote>,
}

#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct OrphanRecord {
    /// Shape id of the instance, unchanged after the import into Penpot.
    pub node_id: Uuid,
    pub name: String,
    pub page_name: String,
    /// Deterministic id: the same component gets the same id when its library is converted.
    pub component_id: Uuid,
    pub component_key: String,
    pub library_key: String,
}

#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct SimplifiedNote {
    pub kind: String,
    pub count: usize,
    pub detail: String,
}

/// Shapes inside shapes are walked recursively, deeper than the stack of a worker thread allows.
fn with_large_stack<T: Send>(work: impl FnOnce() -> Result<T> + Send) -> Result<T> {
    std::thread::scope(|scope| {
        let thread = std::thread::Builder::new().name("fig-import".into()).stack_size(STACK).spawn_scoped(scope, work)?;
        thread.join().unwrap_or_else(|_| Err(StudioError::Fig("the converter stopped at an unexpected structure in this file".into())))
    })
}

const STACK: usize = 256 * 1024 * 1024;

pub fn analyze(path: &Path) -> Result<FigAnalysis> {
    with_large_stack(|| analyze_document(parser::open(path)?, &stem(path)))
}

/// Converts `path` and writes `<name>.penpot` into `output_dir` (default: next to the source).
/// Libraries that were converted into one of these two folders before are linked.
/// `progress` gets the share that is done, 0 to 1, and what happens now.
pub fn import(path: &Path, output_dir: Option<&Path>, progress: &(dyn Fn(f64, &str) + Sync)) -> Result<ImportReport> {
    let source = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let target = output_dir.unwrap_or(source);
    with_large_stack(|| {
        progress(0.0, "Reading the file");
        let fig = parser::open(path)?;
        import_document(fig, &stem(path), source, target, progress)
    })
}

fn stem(path: &Path) -> String {
    path.file_stem().map_or_else(|| "design".to_owned(), |s| s.to_string_lossy().into_owned())
}

fn file_name(fig: &FigDocument, stem: &str) -> String {
    fig.name.as_deref().map(str::trim).filter(|n| !n.is_empty()).unwrap_or(stem).to_owned()
}

fn file_id(fig: &FigDocument) -> Uuid {
    let digest: String = fig.digest.iter().map(|b| format!("{b:02x}")).collect();
    uuid5(&ID_SPACE, &format!("file:{digest}"))
}

fn import_document(mut fig: FigDocument, stem: &str, source: &Path, target: &Path, progress: &(dyn Fn(f64, &str) + Sync)) -> Result<ImportReport> {
    if !target.is_dir() {
        return Err(StudioError::InvalidInput(format!("{} is not a folder", target.display())));
    }
    let id = file_id(&fig);
    let name = file_name(&fig, stem);
    let images = std::mem::take(&mut fig.images);
    let doc = Doc::new(&fig);
    let external = External::collect(&doc);
    progress(0.12, "Looking for libraries");
    let libraries = relinker::find_libraries(&[target, source], id, &external.component_ids(), &external.styles);
    let shared = is_published(&doc);
    let pages = doc.pages().len();
    let on_page = |index: usize, count: usize| progress(0.18 + 0.74 * index as f64 / count.max(1) as f64, &format!("Page {} of {count}", index + 1));
    let mut mapper = Mapper::new(doc, images, Archive::create(target, id)?, id, libraries);
    mapper.on_page = Some(&on_page);
    mapper.run()?;
    progress(0.94, "Saving");
    let linked = mapper.external_files();
    let mut report = ImportReport {
        output_path: PathBuf::new(),
        file_id: id,
        file_name: name.clone(),
        pages,
        shapes: mapper.out.shapes,
        components: mapper.components,
        tokens: mapper.tokens.count(),
        images: mapper.out.images,
        orphans: std::mem::take(&mut mapper.orphans),
        missing_fonts: std::mem::take(&mut mapper.missing_fonts).into_iter().collect(),
        simplified: std::mem::take(&mut mapper.notes).into_list(),
    };
    report.output_path = mapper.out.finish(target, stem, &name, shared, &linked)?;
    Ok(report)
}

fn analyze_document(mut fig: FigDocument, stem: &str) -> Result<FigAnalysis> {
    let id = file_id(&fig);
    let images = std::mem::take(&mut fig.images);
    let doc = Doc::new(&fig);
    let external = External::collect(&doc);
    let mut fonts = BTreeSet::new();
    let (mut sets, mut instances) = (0, 0);
    let mut per_page: HashMap<Guid, usize> = HashMap::new();
    for (guid, node) in doc.entries() {
        if is_style(node) {
            continue;
        }
        // Copies of library components are on a hidden page, but their fonts are needed too.
        if kind(node) == "TEXT" {
            let styles = node.path(&["textData", "styleOverrideTable"]).map_or(&[][..], Value::as_items);
            let families = std::iter::once(node).chain(styles).filter_map(|text| {
                let get = |key: &str| text.get(key).or_else(|| node.get(key));
                let style = doc.style(StyleLink::Text, &get).and_then(|(_, style)| style.get("fontName"));
                style.or_else(|| get("fontName"))?.str("family")
            });
            fonts.extend(families.filter(|f| !f.is_empty()).map(str::to_owned));
        }
        if doc.is_hidden(guid) {
            continue;
        }
        if let Some(page) = doc.page_of(guid).filter(|p| *p != guid) {
            *per_page.entry(page).or_default() += 1;
        }
        instances += usize::from(kind(node) == "INSTANCE");
        sets += usize::from(node.flag("isStateGroup"));
    }
    let pages = doc.pages().iter().filter_map(|p| {
        let name = doc.node(*p)?.str("name").unwrap_or("Page").to_owned();
        Some(PageSummary { name, node_count: per_page.get(p).copied().unwrap_or(0) })
    });
    let mut analysis = FigAnalysis {
        file_name: file_name(&fig, stem),
        pages: pages.collect(),
        node_count: doc.node_count(),
        local_components: doc.symbols.iter().filter(|s| is_main(&doc, **s)).count(),
        component_sets: sets,
        instances,
        variables: doc.variables.len(),
        images: images.len(),
        orphaned_instances: external.components.values().map(|c| c.2).sum(),
        external_libraries: external.libraries(),
        fonts: fonts.into_iter().collect(),
        missing_fonts: Vec::new(),
        warnings: Vec::new(),
    };
    // The conversion itself knows best what it cannot keep, so it runs once without writing.
    let mut mapper = Mapper::new(doc, images, Archive::dry_run(id), id, Vec::new());
    mapper.run()?;
    analysis.missing_fonts = std::mem::take(&mut mapper.missing_fonts).into_iter().collect();
    let notes = std::mem::take(&mut mapper.notes).into_list();
    analysis.warnings = notes.into_iter().map(|n| format!("{} ({}x)", n.detail, n.count)).collect();
    Ok(analysis)
}

/// Whether this file is a published library itself.
fn is_published(doc: &Doc) -> bool {
    let marked = |guid: &Guid| {
        let node = doc.node(*guid);
        ["publishedVersion", "sharedSymbolVersion"].iter().any(|k| node.and_then(|n| n.str(k)).is_some_and(|v| !v.is_empty()))
    };
    doc.symbols.iter().chain(&doc.styles).any(|g| !doc.is_hidden(*g) && marked(g))
}

/// Assets of other files that this one uses.
#[derive(Default)]
struct External {
    /// Component key -> library key, name, number of instances on visible pages (0 when only
    /// other library components use it), and whether a copy is in the file.
    components: BTreeMap<String, (String, String, usize, bool)>,
    styles: HashSet<Uuid>,
}

impl External {
    fn collect(doc: &Doc) -> Self {
        let local: HashSet<String> = doc.symbols.iter().filter(|s| is_main(doc, **s)).map(|s| doc.component_key(*s)).collect();
        let mut out = Self::default();
        for (guid, node) in doc.entries() {
            if kind(node) != "INSTANCE" {
                continue;
            }
            let Some(target) = Scope::target(&View::plain(node)) else { continue };
            let key = doc.component_key(target);
            if local.contains(&key) {
                continue;
            }
            let copy = doc.node(target).filter(|n| kind(n) == "SYMBOL");
            let set = doc.state_group(target).and_then(|g| doc.node(g)?.str("name")).map(short);
            let name = short(copy.and_then(|n| n.str("name")).or_else(|| node.str("name")).unwrap_or(""));
            let name = set.map_or_else(|| name.to_owned(), |set| format!("{set} / {name}"));
            let entry = out.components.entry(key).or_insert_with(|| (doc.library_key(target), name, 0, copy.is_some()));
            entry.2 += usize::from(!doc.is_hidden(guid));
        }
        for guid in &doc.styles {
            let key = doc.node(*guid).filter(|n| n.str("sourceLibraryKey").is_some_and(|k| !k.is_empty())).and_then(|n| n.str("key"));
            out.styles.extend(key.map(style_id));
        }
        out
    }

    fn component_ids(&self) -> HashSet<Uuid> {
        self.components.keys().map(|k| component_id(k)).collect()
    }

    fn libraries(&self) -> Vec<ExternalLibrary> {
        let mut out: BTreeMap<&str, Vec<ExternalComponent>> = BTreeMap::new();
        for (key, (library, name, instance_count, recoverable)) in self.components.iter().filter(|(_, c)| c.2 > 0) {
            out.entry(library).or_default().push(ExternalComponent {
                component_key: key.clone(),
                name: name.clone(),
                instance_count: *instance_count,
                recoverable: *recoverable,
            });
        }
        let name = |key: &str| key.is_empty().then(|| "(deleted or not named in this file)".to_owned());
        out.into_iter().map(|(key, components)| ExternalLibrary { library_key: key.to_owned(), name: name(key), components }).collect()
    }
}
