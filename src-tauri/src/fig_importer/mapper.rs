//! Walks the Figma tree and writes the matching Penpot shapes.
//!
//! Components: the main of a component gets ids derived from its Figma key, and every instance
//! on a page is written out as a Penpot copy whose shapes point (`shapeRef`) at those ids. A
//! library and a file that uses it can therefore be converted separately and still fit together.
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet, hash_map::Entry},
    rc::Rc,
};

use serde_json::{Map, Value as Json, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

use super::{
    OrphanRecord, SimplifiedNote,
    doc::{Doc, Guid, Scope, StyleLink, View, child_key, guid_of, is_style, kind, short},
    geometry::{Matrix, Path, Rect, Room, arc, commands, network, pt, round, star},
    kiwi::Value,
    layout::{Layout, Placed, container_sizing},
    paint::{Canvas, MAX_SHADOWS, Media},
    parser::ImageStore,
    relinker::{Library, RESTORED},
    text::{NO_NAME, font},
    tokens::{Modes, Tokens, bindings, enter_modes, hex, read_color},
    writer::{Archive, MAX_TEXT_ENTRY, put_box, put_geometry},
};
use crate::error::{Result, StudioError};

/// Root of every deterministic id. Changing it breaks the link between converted libraries and
/// the files that were converted before.
pub const ID_SPACE: Uuid = Uuid::from_u128(0x6f1c_0a52_9b0e_5d3e_8a47_f16b_1e2d_70c4);

/// Penpot and the browser walk the layer tree recursively.
const MAX_DEPTH: usize = 200;

/// A small file can describe an endless number of layers with components inside components.
const MAX_VISITS: usize = if cfg!(test) { 20_000 } else { 2_000_000 };
/// Overrides and text styles that are read again for every instance. Large real files have a few
/// hundred per instance.
const MAX_WORK: usize = if cfg!(test) { 200_000 } else { 200_000_000 };

pub fn too_large() -> StudioError {
    StudioError::Fig("the design is larger than what Penpot can import in one file".into())
}

/// Running size of an object as JSON.
#[derive(Default, Clone, Copy)]
pub struct Size(usize);

impl Size {
    pub fn grow(&mut self, bytes: usize) -> Result<()> {
        self.0 = self.0.saturating_add(bytes);
        if self.0 > MAX_TEXT_ENTRY { Err(too_large()) } else { Ok(()) }
    }
    /// Adds the length of `value` as JSON, `times` over.
    pub fn add(&mut self, value: &impl serde::Serialize, times: usize) -> Result<()> {
        struct Counter(usize);
        impl std::io::Write for Counter {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                self.0 += bytes.len();
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let mut counter = Counter(0);
        serde_json::to_writer(&mut counter, value)?;
        self.grow(counter.0.saturating_mul(times))
    }
}

pub fn uuid5(space: &Uuid, name: &str) -> Uuid {
    Uuid::new_v5(space, name.as_bytes())
}

pub fn component_id(key: &str) -> Uuid {
    uuid5(&ID_SPACE, &format!("component:{key}"))
}

/// File id for a library that is only known by its key.
pub fn library_id(key: &str) -> Uuid {
    uuid5(&ID_SPACE, &format!("library:{key}"))
}

pub fn style_id(key: &str) -> Uuid {
    uuid5(&ID_SPACE, &format!("style:{key}"))
}

/// Shape inside the main of a component. `path` leads through nested instances.
fn main_shape_id(component: &str, path: &[Guid]) -> Uuid {
    let path: Vec<String> = path.iter().map(Guid::to_string).collect();
    uuid5(&ID_SPACE, &format!("shape:{component}:{}", path.join("/")))
}

/// Counts what could not be converted exactly.
#[derive(Default)]
pub struct Notes(BTreeMap<String, (usize, String)>);

impl Notes {
    pub fn add(&mut self, kind: &str, detail: &str) {
        match self.0.get_mut(kind) {
            Some(n) => n.0 += 1,
            None => {
                self.0.insert(kind.to_owned(), (1, detail.to_owned()));
            }
        }
    }
    pub fn add_many(&mut self, kind: &str, count: usize, detail: &str) {
        if count > 0 {
            self.0.entry(kind.to_owned()).or_insert((0, detail.to_owned())).0 += count;
        }
    }
    pub fn into_list(self) -> Vec<SimplifiedNote> {
        self.0.into_iter().map(|(kind, (count, detail))| SimplifiedNote { kind, count, detail }).collect()
    }
}

/// `one / two / three`, the way Penpot writes paths. Never empty.
fn clean_path(name: &str) -> String {
    let parts: Vec<&str> = short(name).split('/').map(str::trim).filter(|p| !p.is_empty()).collect();
    if parts.is_empty() { "Component".to_owned() } else { parts.join(" / ") }
}

fn split_path(name: &str) -> (&str, &str) {
    name.rsplit_once(" / ").unwrap_or(("", name))
}

pub struct Component {
    pub key: Rc<str>,
    pub id: Uuid,
    /// File that holds the main: this one, or a library.
    file: Uuid,
    /// Path and name, as the main shape shows it.
    name: String,
    /// Library key when the main is not on a page of this file.
    external: Option<String>,
    /// The main will be found in a converted library.
    linked: bool,
}

type Variant = Vec<(String, String)>;

/// The component that a copy is compared with and points to.
#[derive(Clone)]
struct Near<'a> {
    key: Rc<str>,
    /// Position inside that component, without the instances outside of it.
    scope: Scope<'a>,
}

#[derive(Clone)]
struct Ctx<'a> {
    page: Uuid,
    page_name: Rc<str>,
    parent: Uuid,
    frame: Uuid,
    abs: Matrix,
    scope: Scope<'a>,
    /// Key of the component whose main is being written.
    owner: Option<Rc<str>>,
    /// The page instance that is being written.
    instance: Option<Guid>,
    near: Option<Near<'a>>,
    modes: Modes,
    layout: Layout,
    /// The parent is a board, so constraints apply.
    in_board: bool,
    /// Components that are open right now, to stop a component that contains itself.
    open: Vec<Guid>,
    depth: usize,
}

/// What a layer is and where it goes.
struct Item<'a> {
    guid: Guid,
    key: Guid,
    id: Uuid,
    view: View<'a>,
    /// The same layer as the near main shows it.
    main: Option<View<'a>>,
    reference: Option<Uuid>,
}

/// One filled or stroked outline of a vector layer.
struct Part<'a> {
    path: Path,
    even_odd: bool,
    fills: Option<&'a [Value]>,
    filled: bool,
    ends: (Option<String>, Option<String>),
}

pub struct Mapper<'a> {
    pub doc: Doc<'a>,
    pub images: ImageStore,
    pub out: Archive,
    pub notes: Notes,
    pub missing_fonts: BTreeSet<String>,
    pub tokens: Tokens,
    pub file_id: Uuid,
    pub media: HashMap<String, Option<Media>>,
    pub components: usize,
    pub orphans: Vec<OrphanRecord>,
    /// Libraries that instances or styles really link to.
    pub used_libraries: BTreeSet<Uuid>,
    /// Called before each page with its number, from 0, and the number of pages.
    pub on_page: Option<&'a dyn Fn(usize, usize)>,
    libraries: Vec<Library>,
    local: HashMap<Guid, Rc<Component>>,
    local_keys: HashMap<Rc<str>, Guid>,
    external: HashMap<Guid, Rc<Component>>,
    /// Keys of the components in `external`.
    external_keys: HashSet<Rc<str>>,
    restore: Vec<Guid>,
    variants: HashMap<Guid, Variant>,
    colors: HashMap<Guid, Option<(Uuid, Uuid)>>,
    typographies: HashMap<Guid, Option<(Uuid, Uuid)>>,
    effect_tokens: HashMap<Guid, Option<String>>,
    /// Kind and id of the styles that were written.
    written_styles: HashSet<(&'static str, Uuid)>,
    /// An error of a place that cannot return one; `node` and `run` stop at it.
    failed: Option<StudioError>,
    used_ids: HashSet<Uuid>,
    visited: usize,
    work: usize,
    /// Size of every node that was visited.
    weights: HashMap<Guid, usize>,
    now: String,
}

impl<'a> Mapper<'a> {
    pub fn new(doc: Doc<'a>, images: ImageStore, out: Archive, file_id: Uuid, libraries: Vec<Library>) -> Self {
        let now = OffsetDateTime::now_utc();
        let now = now.replace_nanosecond(0).unwrap_or(now).format(&Rfc3339).unwrap_or_default();
        let mut tokens = Tokens::new(&doc);
        tokens.assign_names(&doc, &used_fields(&doc));
        let mut this = Self {
            images,
            out,
            notes: Notes::default(),
            missing_fonts: BTreeSet::new(),
            tokens,
            file_id,
            media: HashMap::new(),
            components: 0,
            orphans: Vec::new(),
            used_libraries: BTreeSet::new(),
            on_page: None,
            libraries,
            local: HashMap::new(),
            local_keys: HashMap::new(),
            external: HashMap::new(),
            external_keys: HashSet::new(),
            restore: Vec::new(),
            variants: HashMap::new(),
            colors: HashMap::new(),
            typographies: HashMap::new(),
            effect_tokens: HashMap::new(),
            written_styles: HashSet::new(),
            failed: None,
            used_ids: HashSet::new(),
            visited: 0,
            work: 0,
            weights: HashMap::new(),
            now,
            doc,
        };
        for guid in this.doc.symbols.clone() {
            if is_main(&this.doc, guid) {
                this.register_local(guid);
            }
        }
        this
    }

    fn register_local(&mut self, guid: Guid) {
        let mut key: Rc<str> = self.doc.component_key(guid).into();
        if self.local_keys.contains_key(&key) {
            key = format!("{key}#{guid}").into();
        }
        let own_name = self.doc.node(guid).and_then(|n| n.str("name")).unwrap_or("");
        let set = self.doc.state_group(guid).and_then(|g| self.doc.node(g)).and_then(|n| n.str("name"));
        let component = Component { id: component_id(&key), file: self.file_id, name: clean_path(set.unwrap_or(own_name)), external: None, linked: false, key: key.clone() };
        self.local_keys.insert(key, guid);
        self.local.insert(guid, Rc::new(component));
    }

    /// The component behind an instance. `symbol` may be missing from the file.
    fn component(&mut self, symbol: Guid) -> Rc<Component> {
        if let Some(c) = self.local.get(&symbol).or_else(|| self.external.get(&symbol)) {
            return c.clone();
        }
        let key: Rc<str> = self.doc.component_key(symbol).into();
        // A file can hold a hidden copy of a component it defines itself.
        if let Some(c) = self.local_keys.get(&key).and_then(|g| self.local.get(g)) {
            return c.clone();
        }
        let node = self.doc.node(symbol).filter(|n| kind(n) == "SYMBOL");
        let library_key = self.doc.library_key(symbol);
        let library = self.libraries.iter().find(|l| l.components.contains(&component_id(&key))).map(|l| l.id);
        // After an update of the library, instances that were not updated keep a copy of the older
        // version. Its layers can differ, so it is restored as a component of its own: instances
        // whose main lacks a layer are errors for Penpot, and nothing may change its look.
        let key = if library.is_none() && self.external_keys.contains(&key) {
            self.notes.add("component-version", "library components that are in this file in several versions were restored once for each");
            format!("{key}#{symbol}").into()
        } else {
            key
        };
        let id = component_id(&key);
        let name = node.and_then(|n| n.str("name")).unwrap_or("Missing component");
        let set = self.doc.state_group(symbol).and_then(|g| self.doc.node(g)).and_then(|n| n.str("name"));
        let name = match set {
            Some(set) => format!("{} {RESTORED} / {}", clean_path(set), clean_path(name)),
            None => format!("{} {RESTORED}", clean_path(name)),
        };
        let file = match (library, node) {
            (Some(file), _) => {
                self.used_libraries.insert(file);
                file
            }
            (None, Some(_)) => {
                self.restore.push(symbol);
                self.file_id
            }
            (None, None) => library_id(&library_key),
        };
        self.external_keys.insert(key.clone());
        let component = Rc::new(Component { key, id, file, name, external: Some(library_key), linked: library.is_some() });
        self.external.insert(symbol, component.clone());
        component
    }

    pub fn run(&mut self) -> Result<()> {
        if self.doc.pages().is_empty() {
            return Err(StudioError::Fig("the document has no pages".into()));
        }
        for style in self.doc.styles.clone() {
            let library = self.doc.node(style).and_then(|n| n.str("sourceLibraryKey")).is_some_and(|k| !k.is_empty());
            let deleted = self.doc.node(style).is_some_and(|n| n.flag("isSoftDeletedStyle") || n.flag("isSoftDeleted"));
            if !library && !deleted {
                self.color_style(style);
                self.typography(style);
                self.effect_token(style);
            }
        }
        let pages = self.doc.pages().to_vec();
        for (index, guid) in pages.iter().enumerate() {
            if let Some(on_page) = self.on_page {
                on_page(index, pages.len());
            }
            self.page(*guid, index)?;
        }
        self.restored_page(pages.len())?;
        self.behavior();
        if let Some(error) = self.failed.take() {
            return Err(error);
        }
        self.notes.add_many("boolean-variable", self.tokens.skipped_booleans, "Penpot has no boolean tokens; the current value is kept on the layers");
        if let Some((tokens, status)) = self.tokens.export()? {
            self.out.tokens(&tokens, &status)?;
        }
        let unknown = self.tokens.font_families().map(|name| font(name, "", None, None)).filter(|font| !font.known);
        self.missing_fonts.extend(unknown.map(|font| font.family));
        self.missing_fonts.remove(NO_NAME);
        Ok(())
    }

    /// Counts what layers do rather than how they look. None of it is converted, and each layer
    /// counts once however many instances repeat it.
    fn behavior(&mut self) {
        for (guid, node) in self.doc.entries() {
            if self.doc.is_hidden(guid) {
                continue;
            }
            let links = node.items("prototypeInteractions").iter().filter(|i| !i.flag("isDeleted") && !i.items("actions").is_empty());
            self.notes.add_many("interaction", links.count(), "prototype links and animations were left out");
            if matches!(node.str("scrollDirection"), Some("HORIZONTAL" | "VERTICAL" | "BOTH")) {
                self.notes.add("scrolling", "Penpot has no frames that scroll; they show their first part");
            }
            self.notes.add_many("export-setting", node.items("exportSettings").len(), "export settings of layers were left out");
            self.notes.add_many("annotation", node.items("annotations").len(), "annotations for developers were left out");
        }
    }

    fn page_ctx(&self, page: Uuid, name: &str) -> Ctx<'a> {
        Ctx {
            page,
            page_name: name.into(),
            parent: Uuid::nil(),
            frame: Uuid::nil(),
            abs: Matrix::IDENTITY,
            scope: Scope::default(),
            owner: None,
            instance: None,
            near: None,
            modes: Modes::default(),
            layout: Layout::None,
            in_board: false,
            open: Vec::new(),
            depth: 0,
        }
    }

    fn page(&mut self, guid: Guid, index: usize) -> Result<()> {
        let Some(node) = self.doc.node(guid) else { return Ok(()) };
        let name = node.str("name").filter(|n| !n.trim().is_empty()).unwrap_or("Page");
        let id = uuid5(&self.file_id, &format!("page:{guid}"));
        let mut ctx = self.page_ctx(id, name);
        ctx.modes = enter_modes(&self.doc, &ctx.modes, &View::plain(node));
        let children = self.children(guid, &ctx)?;
        let background = node.get("backgroundColor").and_then(read_color).filter(|_| node.bool("backgroundEnabled") != Some(false));
        let ids: Vec<Uuid> = children.iter().map(|c| c.id).collect();
        self.out.page(&id, name, index, background.map(hex), &ids)
    }

    /// Mains of library components that exist only as hidden copies.
    fn restored_page(&mut self, index: usize) -> Result<()> {
        if self.restore.is_empty() {
            return Ok(());
        }
        const NAME: &str = "Restored components";
        const GAP: f64 = 80.0;
        const ROW: f64 = 4000.0;
        let page = uuid5(&self.file_id, "page:restored");
        let ctx = self.page_ctx(page, NAME);
        let (mut x, mut y, mut tallest, mut next) = (0.0, 0.0, 0.0f64, 0);
        let mut ids = Vec::new();
        // The list grows while it is worked off: a restored component can contain others.
        while let Some(symbol) = self.restore.get(next).copied() {
            next += 1;
            let (Some(node), Some(component)) = (self.doc.node(symbol), self.external.get(&symbol).cloned()) else { continue };
            let (w, h) = size(&View::plain(node));
            if x > 0.0 && x + w > ROW {
                (x, y, tallest) = (0.0, y + tallest + GAP, 0.0);
            }
            let at = Matrix { e: x, f: y, ..Matrix::IDENTITY };
            if let Some(placed) = self.main(symbol, node, &component, None, at, &ctx)? {
                ids.push(placed.id);
            }
            x += w + GAP;
            tallest = tallest.max(h);
        }
        self.out.page(&page, NAME, index, None, &ids)
    }

    /// Counts work that grows with the file and not with the number of layers.
    pub fn spend(&mut self, amount: usize) -> Result<()> {
        self.work = self.work.saturating_add(amount);
        if self.work > MAX_WORK {
            return Err(StudioError::Fig("the design is too large: its instances repeat too much content".into()));
        }
        Ok(())
    }

    /// Converts the children of `parent`, and puts a masked group around masks and what they cover.
    fn children(&mut self, parent: Guid, ctx: &Ctx<'a>) -> Result<Vec<Placed>> {
        let list = self.doc.children(parent).to_vec();
        let mut out = Vec::new();
        let mut at = 0;
        while let Some(guid) = list.get(at).copied() {
            at += 1;
            if !self.is_mask(guid, ctx) {
                out.extend(self.node(guid, ctx)?);
                continue;
            }
            if ctx.layout != Layout::None {
                self.notes.add("mask-in-layout", "masks inside an auto layout are left out and their content is not clipped");
                continue;
            }
            let end = (at..list.len()).find(|i| self.is_mask(list[*i], ctx)).unwrap_or(list.len());
            out.extend(self.masked(guid, &list[at..end], ctx)?);
            at = end;
        }
        Ok(out)
    }

    fn is_mask(&self, guid: Guid, ctx: &Ctx<'a>) -> bool {
        self.item(guid, ctx).is_some_and(|i| i.view.flag("mask") && i.view.visible())
    }

    fn masked(&mut self, mask: Guid, covered: &[Guid], ctx: &Ctx<'a>) -> Result<Vec<Placed>> {
        let Some(item) = self.item(mask, ctx) else { return Ok(Vec::new()) };
        if item.view.str("maskType") == Some("LUMINANCE") {
            self.notes.add("luminance-mask", "luminance masks use the opacity of the mask");
        }
        let id = self.unique(uuid5(&item.id, "mask-group"));
        let mut inner = ctx.clone();
        (inner.parent, inner.in_board) = (id, false);
        inner.depth += 1;
        let Some(first) = self.node(mask, &inner)? else {
            let mut plain = Vec::new();
            for guid in covered {
                plain.extend(self.node(*guid, ctx)?);
            }
            return Ok(plain);
        };
        let mut ids = vec![first.id];
        for guid in covered {
            ids.extend(self.node(*guid, &inner)?.map(|p| p.id));
        }
        let mut shape = self.header(id, "Mask group", "group", ctx);
        if let Some(reference) = item.reference {
            shape.insert("shapeRef".into(), json!(uuid5(&reference, "mask-group")));
        }
        put_geometry(&mut shape, &first.rect, &first.turn);
        shape.insert("maskedGroup".into(), true.into());
        shape.insert("shapes".into(), json!(ids));
        shape.insert("fills".into(), json!([]));
        shape.insert("strokes".into(), json!([]));
        self.out.shape(&ctx.page, shape)?;
        Ok(vec![Placed::new(id, first.rect, first.turn)])
    }

    fn unique(&mut self, id: Uuid) -> Uuid {
        let mut id = id;
        while !self.used_ids.insert(id) {
            id = uuid5(&id, "again");
        }
        id
    }

    fn item(&self, guid: Guid, ctx: &Ctx<'a>) -> Option<Item<'a>> {
        let own = self.doc.node(guid)?;
        let inside = ctx.owner.is_some() || !ctx.scope.frames.is_empty();
        let key = if inside { child_key(guid, own) } else { guid };
        let view = ctx.scope.view(&self.doc, key, own);
        let main = ctx.near.as_ref().map(|n| n.scope.view(&self.doc, key, own));
        let mut path = ctx.scope.chain.clone();
        path.push(key);
        let id = match &ctx.owner {
            Some(owner) => main_shape_id(owner, &path),
            None => {
                path.splice(0..0, ctx.instance);
                let path: Vec<String> = path.iter().map(Guid::to_string).collect();
                uuid5(&self.file_id, &format!("node:{}", path.join("/")))
            }
        };
        let reference = ctx.near.as_ref().map(|n| {
            let mut path = n.scope.chain.clone();
            path.push(key);
            main_shape_id(&n.key, &path)
        });
        Some(Item { guid, key, id, view, main, reference })
    }

    fn node(&mut self, guid: Guid, ctx: &Ctx<'a>) -> Result<Option<Placed>> {
        self.visited += 1;
        if self.visited > MAX_VISITS {
            return Err(StudioError::Fig("the design is too large: its components contain each other too many times".into()));
        }
        if let Some(error) = self.failed.take() {
            return Err(error);
        }
        let Some(mut item) = self.item(guid, ctx) else { return Ok(None) };
        // A layer with endless effects, fills or the like is read again in every instance.
        let weight = *self.weights.entry(guid).or_insert_with(|| item.view.own.weight());
        self.spend(weight / 16)?;
        if is_style(item.view.own) {
            return Ok(None);
        }
        if ctx.depth > MAX_DEPTH {
            self.notes.add("nesting", "layers nested more than 200 levels deep were left out");
            return Ok(None);
        }
        let kind = item.view.kind();
        match kind {
            "SYMBOL" if ctx.owner.is_none() && ctx.scope.frames.is_empty() => {
                if let Some(component) = self.local.get(&guid).cloned() {
                    let at = ctx.abs.then(&transform(&item.view));
                    return self.main(guid, item.view.own, &component, Some(item.view), at, ctx);
                }
            }
            "NONE" | "VARIABLE" | "VARIABLE_SET" | "VARIABLE_OVERRIDE" | "DOCUMENT" | "CANVAS" => return Ok(None),
            "SLICE" => {
                self.notes.add("slice", "export slices were left out");
                return Ok(None);
            }
            _ => {}
        }
        item.id = self.unique(item.id);
        match kind {
            "GROUP" => self.group(&item, ctx),
            "FRAME" if is_group(&self.doc, &item.view) => self.group(&item, ctx),
            "FRAME" if item.view.flag("isStateGroup") && ctx.owner.is_none() && ctx.scope.frames.is_empty() => self.component_set(&item, ctx),
            "FRAME" | "SECTION" | "SYMBOL" => {
                let shape = self.shape(&item, "frame", ctx);
                let at = ctx.abs.then(&transform(&item.view));
                self.board(&item, shape, guid, at, ctx.clone(), ctx).map(Some)
            }
            "INSTANCE" => self.instance(item, ctx).map(Some),
            "RECTANGLE" | "ROUNDED_RECTANGLE" => self.simple(&item, "rect", ctx).map(Some),
            "ELLIPSE" => self.ellipse(&item, ctx),
            "TEXT" | "TEXT_PATH" => self.text_layer(&item, ctx).map(Some),
            "BOOLEAN_OPERATION" => self.boolean(&item, ctx),
            "VECTOR" | "STAR" | "REGULAR_POLYGON" | "LINE" => self.vector(&item, ctx),
            other => {
                self.notes.add(&format!("layer-{}", other.to_lowercase()), &format!("layers of type {other} have no Penpot counterpart and were left out"));
                Ok(None)
            }
        }
    }

    /// Fields every shape has.
    fn header(&self, id: Uuid, name: &str, kind: &str, ctx: &Ctx<'a>) -> Map<String, Json> {
        let mut shape = Map::new();
        let name = if name.trim().is_empty() { "Layer" } else { name };
        for (key, value) in [
            ("id", json!(id)),
            ("name", name.into()),
            ("type", kind.into()),
            ("parentId", json!(ctx.parent)),
            ("frameId", json!(ctx.frame)),
            ("pageId", json!(ctx.page)),
            ("rotation", 0.into()),
            ("proportion", 1.into()),
            ("proportionLock", false.into()),
        ] {
            shape.insert(key.into(), value);
        }
        shape
    }

    /// Header plus what follows from the layer itself, its parent and its main component.
    fn shape(&mut self, item: &Item<'a>, kind: &str, ctx: &Ctx<'a>) -> Map<String, Json> {
        let view = &item.view;
        let mut shape = self.header(item.id, view.str("name").unwrap_or(""), kind, ctx);
        if !view.visible() {
            shape.insert("hidden".into(), true.into());
        }
        if view.flag("locked") {
            shape.insert("blocked".into(), true.into());
        }
        if view.flag("proportionsConstrained") {
            shape.insert("proportionLock".into(), true.into());
        }
        let absolute = view.str("stackPositioning") == Some("ABSOLUTE");
        if ctx.in_board && (ctx.layout == Layout::None || absolute) {
            let side = |c: Option<&str>, names: [&'static str; 5]| match c {
                Some("MAX" | "FIXED_MAX") => names[1],
                Some("CENTER") => names[2],
                Some("STRETCH") => names[3],
                Some("SCALE") => names[4],
                _ => names[0],
            };
            let h = side(view.str("horizontalConstraint"), ["left", "right", "center", "leftright", "scale"]);
            let v = side(view.str("verticalConstraint"), ["top", "bottom", "center", "topbottom", "scale"]);
            shape.insert("constraintsH".into(), h.into());
            shape.insert("constraintsV".into(), v.into());
        }
        self.layout_item(&mut shape, view, ctx.layout, kind);
        if let Some(reference) = item.reference {
            shape.insert("shapeRef".into(), json!(reference));
        }
        if let Some(main) = &item.main {
            put_touched(&mut shape, touched(&self.doc, view, main, ctx.layout));
        }
        shape
    }

    /// Fills, strokes, corners, effects and tokens of a box-like shape.
    fn decorate(&mut self, shape: &mut Map<String, Json>, item: &Item<'a>, canvas: &Canvas, modes: &Modes) -> Result<()> {
        let view = &item.view;
        let mut applied = self.tokens.applied(&self.doc, view, modes);
        let own = view.get("fillPaints").or_else(|| view.get("backgroundPaints"));
        let (paints, style) = self.linked_paints(StyleLink::Fill, &|key| view.get(key), own);
        let fills = self.paints(paints, canvas, modes, style)?;
        shape.insert("fills".into(), fills.fills.into());
        let strokes = self.strokes(view, canvas, modes, (None, None))?;
        shape.insert("strokes".into(), strokes.fills.into());
        for (key, token) in [("fill", fills.token), ("strokeColor", strokes.token)] {
            if let Some(token) = token {
                applied.insert(key.into(), token.into());
            }
        }
        self.corners(shape, view, modes);
        self.finish(shape, item, applied, modes);
        Ok(())
    }

    /// Effects and tokens, the last step for every kind of shape.
    fn finish(&mut self, shape: &mut Map<String, Json>, item: &Item<'a>, mut applied: Map<String, Json>, modes: &Modes) {
        let spent = self.spend(self.doc.effects(&item.view).len() / 4);
        self.checked(spent);
        self.effects(shape, &item.view, &item.id, modes);
        let style = self.doc.style(StyleLink::Effect, &|key| item.view.get(key));
        if let Some(token) = style.and_then(|(guid, _)| self.effect_token(guid)) {
            applied.insert("shadow".into(), token.into());
        }
        if !applied.is_empty() {
            shape.insert("appliedTokens".into(), applied.into());
        }
        if !item.view.items("layoutGrids").is_empty() {
            self.notes.add("layout-guides", "column and row guides of frames were left out");
        }
    }

    fn corners(&mut self, shape: &mut Map<String, Json>, view: &View<'a>, modes: &Modes) {
        let all = self.tokens.number(&self.doc, view, "CORNER_RADIUS", modes).or_else(|| view.num("cornerRadius")).unwrap_or(0.0);
        for (key, field, variable) in [
            ("r1", "rectangleTopLeftCornerRadius", "RECTANGLE_TOP_LEFT_CORNER_RADIUS"),
            ("r2", "rectangleTopRightCornerRadius", "RECTANGLE_TOP_RIGHT_CORNER_RADIUS"),
            ("r3", "rectangleBottomRightCornerRadius", "RECTANGLE_BOTTOM_RIGHT_CORNER_RADIUS"),
            ("r4", "rectangleBottomLeftCornerRadius", "RECTANGLE_BOTTOM_LEFT_CORNER_RADIUS"),
        ] {
            let own = self.tokens.number(&self.doc, view, variable, modes).or_else(|| view.num(field));
            shape.insert(key.into(), json!(round((own.unwrap_or(all) * view.scale).max(0.0))));
        }
        if view.num("cornerSmoothing").is_some_and(|s| s > 0.0) {
            self.notes.add("corner-smoothing", "smooth (iOS style) corners became round corners");
        }
    }

    /// Writes a board and everything in it. `source` is the node whose children it shows, and
    /// `inner` the surroundings for them, apart from position.
    fn board(&mut self, item: &Item<'a>, mut shape: Map<String, Json>, source: Guid, abs: Matrix, mut inner: Ctx<'a>, ctx: &Ctx<'a>) -> Result<Placed> {
        let view = &item.view;
        let (w, h) = size(view);
        let (rect, turn) = place(&mut shape, &abs, w, h);
        let modes = enter_modes(&self.doc, &ctx.modes, view);
        self.decorate(&mut shape, item, &Canvas { w, h, baked: None }, &modes)?;
        let open = view.flag("frameMaskDisabled") || view.kind() == "SECTION";
        shape.insert("showContent".into(), open.into());
        shape.insert("hideFillOnExport".into(), false.into());
        let layout = self.layout_container(&mut shape, view, &modes, (w, h));
        (inner.parent, inner.frame, inner.abs, inner.modes, inner.layout, inner.in_board) = (item.id, item.id, abs, modes, layout, true);
        inner.depth = ctx.depth + 1;
        let mut children = self.children(source, &inner)?;
        container_sizing(&mut shape, view, ctx.layout, layout, (w, h), &children);
        if layout == Layout::Grid {
            self.grid_cells(&mut shape, view, &item.id, &children);
        }
        if layout != Layout::None && view.flag("stackReverseZIndex") {
            children.reverse();
        }
        shape.insert("shapes".into(), children.iter().map(|c| json!(c.id)).collect());
        self.out.shape(&ctx.page, shape)?;
        Ok(Placed::of(item.id, rect, turn, view))
    }

    fn group(&mut self, item: &Item<'a>, ctx: &Ctx<'a>) -> Result<Option<Placed>> {
        let mut shape = self.shape(item, "group", ctx);
        let (w, h) = size(&item.view);
        let abs = ctx.abs.then(&transform(&item.view));
        let (rect, turn) = place(&mut shape, &abs, w, h);
        let mut inner = ctx.clone();
        (inner.parent, inner.abs, inner.layout, inner.in_board) = (item.id, abs, Layout::None, false);
        inner.modes = enter_modes(&self.doc, &ctx.modes, &item.view);
        inner.depth += 1;
        let children = self.children(item.guid, &inner)?;
        // Penpot has no empty groups.
        if children.is_empty() {
            return Ok(None);
        }
        shape.insert("fills".into(), json!([]));
        shape.insert("strokes".into(), json!([]));
        shape.insert("shapes".into(), children.iter().map(|c| json!(c.id)).collect());
        self.finish(&mut shape, item, Map::new(), &ctx.modes);
        self.out.shape(&ctx.page, shape)?;
        Ok(Some(Placed::of(item.id, rect, turn, &item.view)))
    }

    /// A component set becomes a variant container.
    fn component_set(&mut self, item: &Item<'a>, ctx: &Ctx<'a>) -> Result<Option<Placed>> {
        let members: Vec<Guid> = self.doc.children(item.guid).iter().copied().filter(|g| self.local.contains_key(g)).collect();
        let mut shape = self.shape(item, "frame", ctx);
        if !members.is_empty() {
            let properties = variant_properties(&self.doc, item.view.own, &members);
            self.variants.extend(members.iter().copied().zip(properties));
            shape.insert("isVariantContainer".into(), true.into());
            shape.insert("name".into(), clean_path(item.view.str("name").unwrap_or("")).into());
        }
        let at = ctx.abs.then(&transform(&item.view));
        self.board(item, shape, item.guid, at, ctx.clone(), ctx).map(Some)
    }

    /// Writes the main of a component and its entry in the library.
    fn main(&mut self, symbol: Guid, node: &'a Value, component: &Rc<Component>, view: Option<View<'a>>, at: Matrix, ctx: &Ctx<'a>) -> Result<Option<Placed>> {
        let id = self.unique(main_shape_id(&component.key, &[]));
        let item = Item { guid: symbol, key: symbol, id, view: view.unwrap_or_else(|| View::plain(node)), main: None, reference: None };
        let mut shape = self.shape(&item, "frame", ctx);
        let (path, name) = split_path(&component.name);
        let mut entry = json!({
            "id": component.id, "name": name, "path": path, "modifiedAt": self.now,
            "mainInstanceId": id, "mainInstancePage": ctx.page,
        });
        for (key, value) in [
            ("name", component.name.clone().into()),
            ("componentId", json!(component.id)),
            ("componentFile", json!(self.file_id)),
            ("componentRoot", true.into()),
            ("mainInstance", true.into()),
        ] {
            shape.insert(key.into(), value);
        }
        if let Some(properties) = self.variants.remove(&symbol) {
            let values: Vec<&str> = properties.iter().map(|(_, v)| v.as_str()).filter(|v| !v.is_empty()).collect();
            shape.insert("variantId".into(), json!(ctx.parent));
            shape.insert("variantName".into(), values.join(", ").into());
            entry["variantId"] = json!(ctx.parent);
            entry["variantProperties"] = properties.iter().map(|(n, v)| json!({ "name": n, "value": v })).collect();
        }
        self.out.component(&component.id, &entry)?;
        self.components += 1;
        let mut inner = ctx.clone();
        inner.owner = Some(component.key.clone());
        inner.open.push(symbol);
        self.board(&item, shape, symbol, at, inner, ctx).map(Some)
    }

    /// Writes an instance as a Penpot copy with all its layers.
    fn instance(&mut self, item: Item<'a>, ctx: &Ctx<'a>) -> Result<Placed> {
        let Item { guid, key, id, view, main, mut reference } = item;
        let target = Scope::target(&view);
        let symbol = target.and_then(|t| Some((t, self.doc.node(t).filter(|n| kind(n) == "SYMBOL")?)));
        let at = ctx.abs.then(&transform(&view));
        let looped = target.is_some_and(|t| ctx.open.contains(&t));
        let Some(target) = target.filter(|_| !looped) else {
            self.notes.add("instance-broken", "instances without a usable component became plain boards");
            let item = Item { guid, key, id, view, main, reference };
            let shape = self.shape(&item, "frame", ctx);
            return self.board(&item, shape, item.guid, at, ctx.clone(), ctx);
        };
        let component = self.component(target);
        let top = ctx.owner.is_none() && ctx.scope.frames.is_empty();
        let nested = (!top).then_some(key);

        // Where the shapes of this copy point: into the main around it, or, for an instance of
        // its own or one that was swapped, into the main of its component.
        let mut swapped = None;
        let mut near = Near { key: component.key.clone(), scope: Scope::default() };
        let mut shown = symbol.map(|(_, node)| View::plain(node));
        if let (Some(around), Some(main)) = (&ctx.near, main) {
            let before = Scope::target(&main);
            if before.map(|b| self.component(b).id) == Some(component.id) {
                near.key = around.key.clone();
                shown = Some(main.clone());
                if let Some((t, node)) = symbol {
                    self.spend(Scope::cost(&main))?;
                    let (view, scope) = around.scope.enter(&self.doc, Some(key), main, t, node);
                    (shown, near.scope) = (Some(view), scope);
                }
            } else {
                swapped = reference;
                reference = Some(main_shape_id(&component.key, &[]));
            }
        } else {
            reference = Some(main_shape_id(&component.key, &[]));
        }

        let mut inner = ctx.clone();
        let mut view = view;
        if let Some((t, node)) = symbol {
            self.spend(Scope::cost(&view))?;
            (view, inner.scope) = ctx.scope.enter(&self.doc, nested, view, t, node);
        } else {
            self.notes.add("instance-missing", "the file does not contain the component of an instance; an empty copy keeps its place and size");
        }
        inner.near = Some(near);
        inner.open.push(target);
        if top {
            inner.instance = Some(guid);
        }

        // Layers inside of copies and of restored components follow the component around them.
        let own = ctx.scope.frames.is_empty() && ctx.owner.as_ref().is_none_or(|o| self.local_keys.contains_key(o));
        if let Some(library_key) = component.external.as_ref().filter(|_| own && !component.linked) {
            // The names by which the library knows it, also for an older version.
            let component_key = self.doc.component_key(target);
            self.orphans.push(OrphanRecord {
                node_id: id,
                name: short(view.str("name").unwrap_or("")).to_owned(),
                page_name: short(&ctx.page_name).to_owned(),
                component_id: component_id(&component_key),
                component_key,
                library_key: library_key.clone(),
            });
        }

        let same_name = clean_path(view.str("name").unwrap_or("")) == clean_path(&component.name.replace(RESTORED, ""));
        let item = Item { guid, key, id, view, main: shown, reference };
        let mut shape = self.shape(&item, "frame", ctx);
        let mut groups = item.main.as_ref().map(|m| touched(&self.doc, &item.view, m, ctx.layout)).unwrap_or_default();
        if nested.is_none() || swapped.is_some() {
            // The main is named after the component, not after the node it came from.
            groups.remove("name-group");
            if !same_name {
                groups.insert("name-group".into());
            }
        }
        if let Some(slot) = swapped {
            groups.insert(format!("swap-slot-{slot}"));
        }
        put_touched(&mut shape, groups);
        shape.insert("componentId".into(), json!(component.id));
        shape.insert("componentFile".into(), json!(component.file));
        if top {
            shape.insert("componentRoot".into(), true.into());
        }
        // Without its component an instance has no children in the file.
        let source = symbol.map_or(item.guid, |(t, _)| t);
        self.board(&item, shape, source, at, inner, ctx)
    }

    fn simple(&mut self, item: &Item<'a>, kind: &str, ctx: &Ctx<'a>) -> Result<Placed> {
        let mut shape = self.shape(item, kind, ctx);
        let (w, h) = size(&item.view);
        let abs = ctx.abs.then(&transform(&item.view));
        let (rect, turn) = place(&mut shape, &abs, w, h);
        self.decorate(&mut shape, item, &Canvas { w, h, baked: None }, &ctx.modes)?;
        self.out.shape(&ctx.page, shape)?;
        Ok(Placed::of(item.id, rect, turn, &item.view))
    }

    fn ellipse(&mut self, item: &Item<'a>, ctx: &Ctx<'a>) -> Result<Option<Placed>> {
        let data = item.view.get("arcData");
        let read = |key, default| data.and_then(|d| d.num(key)).unwrap_or(default);
        let (start, end) = (read("startingAngle", 0.0), read("endingAngle", std::f64::consts::TAU));
        let inner = read("innerRadius", 0.0).clamp(0.0, 1.0);
        if (end - start).abs() > std::f64::consts::TAU - 1e-3 && inner == 0.0 {
            return self.simple(item, "circle", ctx).map(Some);
        }
        self.notes.add("arc", "pie and ring shapes became paths; their angles can no longer be edited as an ellipse");
        let (w, h) = size(&item.view);
        let part = Part { path: arc(w, h, start, end, inner), even_odd: false, fills: None, filled: true, ends: (None, None) };
        self.paths(item, vec![part], ctx)
    }

    fn text_layer(&mut self, item: &Item<'a>, ctx: &Ctx<'a>) -> Result<Placed> {
        if item.view.kind() == "TEXT_PATH" {
            self.notes.add("text-on-path", "text on a path became straight text");
        }
        let mut shape = self.shape(item, "text", ctx);
        let (w, h) = size(&item.view);
        let abs = ctx.abs.then(&transform(&item.view));
        let (rect, turn) = place(&mut shape, &abs, w, h);
        let canvas = Canvas { w, h, baked: None };
        let mut applied = self.tokens.applied(&self.doc, &item.view, &ctx.modes);
        let style = self.doc.style(StyleLink::Text, &|key| item.view.get(key));
        if style.is_some_and(|(_, style)| style.get("fontName").is_some()) {
            // The style decides about these. The variables can be from before the text was linked to it.
            applied.retain(|key, _| !["fontFamily", "fontWeight", "fontSize", "letterSpacing"].contains(&key.as_str()));
        }
        let text = self.text(&item.view, &canvas, &ctx.modes)?;
        shape.insert("content".into(), text.content);
        shape.insert("growType".into(), text.grow.into());
        shape.insert("fills".into(), json!([]));
        let strokes = self.strokes(&item.view, &canvas, &ctx.modes, (None, None))?;
        shape.insert("strokes".into(), strokes.fills.into());
        for (key, token) in [("fill", text.fill_token), ("strokeColor", strokes.token)] {
            if let Some(token) = token {
                applied.insert(key.into(), token.into());
            }
        }
        self.finish(&mut shape, item, applied, &ctx.modes);
        self.out.shape(&ctx.page, shape)?;
        Ok(Placed::of(item.id, rect, turn, &item.view))
    }

    /// Outlines Figma computed for a layer: all parts with the same style in one path.
    fn geometry(&mut self, view: &View<'a>, key: &str, room: &mut Room) -> Result<Vec<(u32, bool, Path)>> {
        let mut out: Vec<(u32, bool, Path)> = Vec::new();
        let mut places: HashMap<(u32, bool), usize> = HashMap::new();
        for entry in view.items(key) {
            // Any number of entries can name the same blob.
            let Some(path) = self.outline(entry.num("commandsBlob"), room, commands)?.filter(|p| !p.is_empty()) else { continue };
            let style = entry.num("styleID").unwrap_or(0.0) as u32;
            let even_odd = matches!(entry.str("windingRule"), Some("ODD" | "EVENODD"));
            match places.entry((style, even_odd)) {
                Entry::Occupied(place) => out[*place.get()].2.0.extend(path.0),
                Entry::Vacant(place) => {
                    place.insert(out.len());
                    out.push((style, even_odd, path));
                }
            }
        }
        Ok(out)
    }

    /// Decodes one of the binary outlines; `None` when there is none or it is damaged.
    fn outline<T>(&mut self, blob: Option<f64>, room: &mut Room, decode: fn(&[u8], &mut Room) -> Option<T>) -> Result<Option<T>> {
        let Some(blob) = self.doc.blob(blob) else { return Ok(None) };
        self.spend(blob.len() / 16 + 1)?;
        let out = decode(blob, room);
        if room.is_full() { Err(too_large()) } else { Ok(out) }
    }

    fn vector(&mut self, item: &Item<'a>, ctx: &Ctx<'a>) -> Result<Option<Placed>> {
        let view = &item.view;
        let (w, h) = size(view);
        let cap = view.str("strokeCap").map(str::to_owned);
        if view.kind() == "LINE" {
            let path = Path(vec![super::geometry::Segment::Move(pt(0.0, 0.0)), super::geometry::Segment::Line(pt(w, 0.0))]);
            let part = Part { path, even_odd: false, fills: None, filled: false, ends: (cap.clone(), cap) };
            return self.paths(item, vec![part], ctx);
        }
        let data = view.get("vectorData");
        let table = data.map_or(&[][..], |d| d.items("styleOverrideTable"));
        let style = |id: u32| table.iter().find(|s| id != 0 && s.num("styleID") == Some(f64::from(id)));
        let mut painted: HashMap<u32, &'a [Value]> = HashMap::new();
        for part in table {
            let style = self.doc.style(StyleLink::Fill, &|key| part.get(key)).and_then(|(_, node)| node.get("fillPaints"));
            if let (Some(id), Some(paints)) = (part.num("styleID").filter(|id| *id != 0.0), style.or_else(|| part.get("fillPaints"))) {
                painted.entry(id as u32).or_insert(paints.as_items());
            }
        }
        let fills = |id: u32| painted.get(&id).copied();
        let rounded = view.num("cornerRadius").is_some_and(|r| r > 0.0) || table.iter().any(|s| s.num("cornerRadius").is_some_and(|r| r > 0.0));

        let mut parts = Vec::new();
        let mut room = Room::default();
        if let Some(net) = self.outline(data.and_then(|d| d.num("vectorNetworkBlob")), &mut room, network)? {
            let unit = data.and_then(|d| d.get("normalizedSize"));
            let ratio = |size: f64, key| match unit.and_then(|u| u.num(key)) {
                Some(n) if n.abs() > 1e-9 => size / n,
                _ => 1.0,
            };
            let fit = Matrix::scale(ratio(w, "x"), ratio(h, "y"));
            let mut places: HashMap<(u32, bool), usize> = HashMap::new();
            for region in &net.regions {
                let path = region.path.transform(&fit);
                let even_odd = region.even_odd;
                let place = match places.get(&(region.style, even_odd)) {
                    Some(place) => *place,
                    None => {
                        // Styles with other numbers can look the same.
                        let fills = fills(region.style);
                        self.spend(table.len() + parts.len() + fills.map_or(0, <[Value]>::len) / 4)?;
                        parts.iter().position(|p: &Part| p.even_odd == even_odd && p.fills == fills).unwrap_or_else(|| {
                            parts.push(Part { path: Path::default(), even_odd, fills, filled: true, ends: (None, None) });
                            parts.len() - 1
                        })
                    }
                };
                places.insert((region.style, even_odd), place);
                parts[place].path.0.extend(path.0);
            }
            if !net.open.is_empty() {
                let end = |id: u32| style(id).and_then(|s| s.str("strokeCap")).map(str::to_owned).or_else(|| cap.clone());
                let ends = net.ends.map_or((None, None), |(a, b)| (end(a), end(b)));
                parts.push(Part { path: net.open.transform(&fit), even_odd: false, fills: None, filled: false, ends });
            }
        }
        // Figma's outline already has rounded corners, which a vector network does not.
        if parts.is_empty() || (rounded && parts.iter().all(|p| p.filled)) {
            let outlines = self.geometry(view, "fillGeometry", &mut room)?;
            if !outlines.is_empty() {
                let part = |(id, even_odd, path)| Part { path, even_odd, fills: fills(id), filled: true, ends: (None, None) };
                parts = outlines.into_iter().map(part).collect();
            }
        }
        if parts.is_empty() && matches!(view.kind(), "STAR" | "REGULAR_POLYGON") {
            let count = view.num("count").unwrap_or(if view.kind() == "STAR" { 5.0 } else { 3.0 }) as usize;
            let inner = (view.kind() == "STAR").then(|| view.num("starInnerScale").unwrap_or(0.382));
            let path = Path::polygon(&star(count, inner), w, h);
            parts.push(Part { path, even_odd: false, fills: None, filled: true, ends: (None, None) });
        }
        if parts.is_empty() {
            // Only the outline of the stroke is left: draw it as a filled shape.
            let (paints, _) = self.linked_paints(StyleLink::Stroke, &|key| view.get(key), view.get("strokePaints"));
            let part = |(_, even_odd, path)| Part { path, even_odd, fills: Some(paints), filled: true, ends: (None, None) };
            parts = self.geometry(view, "strokeGeometry", &mut room)?.into_iter().map(part).collect();
            if !parts.is_empty() {
                self.notes.add("outlined-stroke", "strokes without an editable line became filled outlines");
                return self.outlines(item, parts, false, ctx);
            }
            self.notes.add("empty-vector", "vector layers without any outline were left out");
            return Ok(None);
        }
        self.paths(item, parts, ctx)
    }

    fn paths(&mut self, item: &Item<'a>, parts: Vec<Part<'a>>, ctx: &Ctx<'a>) -> Result<Option<Placed>> {
        self.outlines(item, parts, true, ctx)
    }

    /// One path, or a group of paths when parts of a vector are painted differently.
    fn outlines(&mut self, item: &Item<'a>, parts: Vec<Part<'a>>, stroked: bool, ctx: &Ctx<'a>) -> Result<Option<Placed>> {
        let abs = ctx.abs.then(&transform(&item.view));
        if parts.len() == 1 {
            let shape = self.shape(item, "path", ctx);
            return match parts.into_iter().next() {
                Some(part) => self.path(item, shape, part, &abs, stroked, ctx),
                None => Ok(None),
            };
        }
        self.notes.add("vector-parts", "vectors with differently painted parts became groups of paths");
        let mut inner = ctx.clone();
        (inner.parent, inner.layout, inner.in_board) = (item.id, Layout::None, false);
        let mut children = Vec::new();
        for (i, part) in parts.into_iter().enumerate() {
            let id = self.unique(uuid5(&item.id, &format!("part:{i}")));
            let reference = item.reference.map(|r| uuid5(&r, &format!("part:{i}")));
            let view = item.view.clone().without_layer_effects();
            let piece = Item { guid: item.guid, key: item.key, id, view, main: item.main.clone(), reference };
            let mut shape = self.header(id, &format!("Part {}", i + 1), "path", &inner);
            if let Some(reference) = reference {
                shape.insert("shapeRef".into(), json!(reference));
            }
            children.extend(self.path(&piece, shape, part, &abs, stroked, &inner)?);
        }
        let Some(rect) = Rect::around(children.iter().flat_map(|c| c.rect.corners())) else { return Ok(None) };
        let mut shape = self.shape(item, "group", ctx);
        put_box(&mut shape, &rect);
        shape.insert("fills".into(), json!([]));
        shape.insert("strokes".into(), json!([]));
        shape.insert("shapes".into(), children.iter().map(|c| json!(c.id)).collect());
        self.finish(&mut shape, item, Map::new(), &ctx.modes);
        self.out.shape(&ctx.page, shape)?;
        Ok(Some(Placed::of(item.id, rect, Matrix::IDENTITY, &item.view)))
    }

    /// Penpot stores paths with their final coordinates, so rotation goes into the points.
    fn path(&mut self, item: &Item<'a>, mut shape: Map<String, Json>, part: Part<'a>, abs: &Matrix, stroked: bool, ctx: &Ctx<'a>) -> Result<Option<Placed>> {
        let path = part.path.transform(abs);
        let content = path.to_svg(MAX_TEXT_ENTRY).ok_or_else(too_large)?;
        let Some(rect) = path.bounds() else { return Ok(None) };
        let rect = at_least(rect);
        put_box(&mut shape, &rect);
        shape.insert("content".into(), content.into());
        if part.even_odd {
            shape.insert("svgAttrs".into(), json!({ "fillRule": "evenodd" }));
        }
        let view = &item.view;
        let (w, h) = size(view);
        let canvas = Canvas { w, h, baked: Some((*abs, rect)) };
        let mut applied = self.tokens.applied(&self.doc, view, &ctx.modes);
        let fills = if part.filled {
            let (linked, style) = match &part.fills {
                Some(own) => (*own, None),
                None => self.linked_paints(StyleLink::Fill, &|key| view.get(key), view.get("fillPaints")),
            };
            self.paints(linked, &canvas, &ctx.modes, style)?
        } else {
            super::paint::Paints::default()
        };
        shape.insert("fills".into(), fills.fills.into());
        let strokes = if stroked {
            self.strokes(view, &canvas, &ctx.modes, (part.ends.0.as_deref(), part.ends.1.as_deref()))?
        } else {
            super::paint::Paints::default()
        };
        shape.insert("strokes".into(), strokes.fills.into());
        for (key, token) in [("fill", fills.token), ("strokeColor", strokes.token)] {
            if let Some(token) = token {
                applied.insert(key.into(), token.into());
            }
        }
        self.finish(&mut shape, item, applied, &ctx.modes);
        self.out.shape(&ctx.page, shape)?;
        Ok(Some(Placed::of(item.id, rect, Matrix::IDENTITY, view)))
    }

    fn boolean(&mut self, item: &Item<'a>, ctx: &Ctx<'a>) -> Result<Option<Placed>> {
        let outlines = self.geometry(&item.view, "fillGeometry", &mut Room::default())?;
        let editable = self.can_combine(item.guid, 0);
        if outlines.is_empty() && !editable {
            self.notes.add("empty-vector", "vector layers without any outline were left out");
            return Ok(None);
        }
        if !editable {
            self.notes.add("boolean-flattened", "boolean operations with text, frames or instances became one path");
            let parts = outlines.into_iter().map(|(_, even_odd, path)| Part { path, even_odd, fills: None, filled: true, ends: (None, None) });
            return self.paths(item, parts.collect(), ctx);
        }
        let abs = ctx.abs.then(&transform(&item.view));
        let mut shape = self.shape(item, "bool", ctx);
        let even_odd = outlines.iter().any(|o| o.1);
        let path = Path(outlines.into_iter().flat_map(|o| o.2.0).collect()).transform(&abs);
        let content = path.to_svg(MAX_TEXT_ENTRY).ok_or_else(too_large)?;
        let (w, h) = size(&item.view);
        let rect = path.bounds().or_else(|| Rect::around(Rect { x: 0.0, y: 0.0, w, h }.corners().map(|p| abs.apply(p))));
        let rect = at_least(rect.unwrap_or(Rect { x: abs.e, y: abs.f, w, h }));
        put_box(&mut shape, &rect);
        let operation = match item.view.str("booleanOperation") {
            Some("INTERSECT") => "intersection",
            Some("SUBTRACT") => "difference",
            Some("XOR") => "exclude",
            _ => "union",
        };
        shape.insert("boolType".into(), operation.into());
        shape.insert("content".into(), content.into());
        if even_odd {
            shape.insert("svgAttrs".into(), json!({ "fillRule": "evenodd" }));
        }
        let mut inner = ctx.clone();
        (inner.parent, inner.abs, inner.layout, inner.in_board) = (item.id, abs, Layout::None, false);
        inner.depth += 1;
        let children = self.children(item.guid, &inner)?;
        if children.is_empty() {
            return Ok(None);
        }
        shape.insert("shapes".into(), children.iter().map(|c| json!(c.id)).collect());
        self.decorate(&mut shape, item, &Canvas { w, h, baked: Some((abs, rect)) }, &ctx.modes)?;
        self.out.shape(&ctx.page, shape)?;
        Ok(Some(Placed::of(item.id, rect, Matrix::IDENTITY, &item.view)))
    }

    /// Penpot combines plain shapes only.
    fn can_combine(&self, guid: Guid, depth: usize) -> bool {
        let children = self.doc.children(guid);
        !children.is_empty()
            && depth < 20
            && children.iter().all(|c| match self.doc.node(*c).map(kind) {
                Some("BOOLEAN_OPERATION") => self.can_combine(*c, depth + 1),
                Some("RECTANGLE" | "ROUNDED_RECTANGLE" | "ELLIPSE" | "VECTOR" | "STAR" | "REGULAR_POLYGON") => true,
                _ => false,
            })
    }

    /// Library color for a fill style: its id and the file that holds it.
    pub fn color_style(&mut self, guid: Guid) -> Option<(Uuid, Uuid)> {
        if let Some(known) = self.colors.get(&guid) {
            return *known;
        }
        let made = self.make_color(guid);
        let made = self.checked(made);
        self.colors.insert(guid, made);
        made
    }

    /// Keeps an error for the next place that can return it.
    fn checked<T: Default>(&mut self, made: Result<T>) -> T {
        made.unwrap_or_else(|e| {
            self.failed.get_or_insert(e);
            T::default()
        })
    }

    fn make_color(&mut self, guid: Guid) -> Result<Option<(Uuid, Uuid)>> {
        let Some(node) = self.doc.node(guid).filter(|n| matches!(n.str("styleType"), Some("FILL" | "STROKE"))) else { return Ok(None) };
        let id = style_id(node.str("key").filter(|k| !k.is_empty()).unwrap_or(&format!("guid:{guid}")));
        if let Some(found) = self.linked_style(id, |l| &l.colors) {
            return Ok(Some(found));
        }
        let [paint] = node.items("fillPaints") else {
            self.notes.add("color-style", "color styles with several fills have no Penpot counterpart; layers keep the fills");
            return Ok(None);
        };
        let canvas = Canvas { w: 1.0, h: 1.0, baked: None };
        let Some((mut fill, _)) = self.paint(paint, &canvas, &Modes::default())? else { return Ok(None) };
        let mut color = library_entry(id, node);
        color.insert("opacity".into(), fill.remove("fillOpacity").unwrap_or(json!(1)));
        for (from, to) in [("fillColor", "color"), ("fillColorGradient", "gradient"), ("fillImage", "image")] {
            if let Some(v) = fill.remove(from) {
                color.insert(to.into(), v);
            }
        }
        // A file can hold several versions of a library style. The layers have the values anyway.
        if self.written_styles.insert(("color", id)) {
            self.out.color(&id, &Json::Object(color))?;
            self.note_copied_style(node);
        }
        Ok(Some((id, self.file_id)))
    }

    pub fn typography(&mut self, guid: Guid) -> Option<(Uuid, Uuid)> {
        if let Some(known) = self.typographies.get(&guid) {
            return *known;
        }
        let made = self.make_typography(guid);
        let made = self.checked(made);
        self.typographies.insert(guid, made);
        made
    }

    fn make_typography(&mut self, guid: Guid) -> Result<Option<(Uuid, Uuid)>> {
        let Some(node) = self.doc.node(guid).filter(|n| n.str("styleType") == Some("TEXT")) else { return Ok(None) };
        let id = style_id(node.str("key").filter(|k| !k.is_empty()).unwrap_or(&format!("guid:{guid}")));
        if let Some(found) = self.linked_style(id, |l| &l.typographies) {
            return Ok(Some(found));
        }
        let view = View::plain(node);
        let mut entry = self.type_attributes(&|k| node.get(k), &view, 1.0, &Modes::default());
        entry.remove("textDecoration");
        entry.extend(library_entry(id, node));
        if self.written_styles.insert(("typography", id)) {
            self.out.typography(&id, &Json::Object(entry))?;
            self.note_copied_style(node);
        }
        Ok(Some((id, self.file_id)))
    }

    fn linked_style(&mut self, id: Uuid, list: impl Fn(&Library) -> &HashSet<Uuid>) -> Option<(Uuid, Uuid)> {
        let file = self.libraries.iter().find(|l| list(l).contains(&id))?.id;
        self.used_libraries.insert(file);
        Some((id, file))
    }

    fn note_copied_style(&mut self, node: &Value) {
        if node.str("sourceLibraryKey").is_some_and(|k| !k.is_empty()) {
            self.notes.add("library-style", "colors and text styles of external libraries were copied into this file");
        }
    }

    /// Token for an effect style made of shadows only.
    fn effect_token(&mut self, guid: Guid) -> Option<String> {
        if let Some(known) = self.effect_tokens.get(&guid) {
            return known.clone();
        }
        let node = self.doc.node(guid).filter(|n| n.str("styleType") == Some("EFFECT"))?;
        let mut shadows = Vec::new();
        for effect in node.items("effects").iter().rev().take(MAX_SHADOWS) {
            let kind = effect.str("type").filter(|k| matches!(*k, "DROP_SHADOW" | "INNER_SHADOW"));
            let shadow = kind.filter(|_| effect.bool("visible") != Some(false)).and_then(|k| self.shadow(effect, k, 1.0, &Modes::default()));
            // Tokens hold visible shadows without negative spread; other styles stay on the layers.
            let Some(shadow) = shadow.filter(|s| s["spread"].as_f64().is_some_and(|n| n >= 0.0)) else {
                shadows.clear();
                break;
            };
            let color = &shadow["color"];
            let text = |k: &str| super::geometry::num_text(shadow[k].as_f64().unwrap_or(0.0));
            shadows.push(json!({
                "offsetX": text("offsetX"), "offsetY": text("offsetY"), "blur": text("blur"), "spread": text("spread"),
                "color": rgba(color["color"].as_str().unwrap_or("#000000"), color["opacity"].as_f64().unwrap_or(1.0)),
                "inset": shadow["style"] == "inner-shadow",
            }));
        }
        let token = if shadows.is_empty() {
            None
        } else {
            let added = self.tokens.add_shadow(node.str("name").unwrap_or("effect"), shadows.into(), node.str("description").unwrap_or(""));
            self.checked(added.map(Some))
        };
        self.effect_tokens.insert(guid, token.clone());
        token
    }

    pub fn external_files(&self) -> Vec<super::writer::ExternalFile> {
        let used = self.libraries.iter().filter(|l| self.used_libraries.contains(&l.id));
        used.map(|l| super::writer::ExternalFile { id: l.id, name: l.name.clone() }).collect()
    }
}

fn rgba(hex: &str, alpha: f64) -> String {
    if alpha >= 0.9995 {
        return hex.to_owned();
    }
    let byte = |i: usize| hex.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok()).unwrap_or(0);
    format!("rgba({}, {}, {}, {})", byte(1), byte(3), byte(5), super::geometry::num_text(alpha))
}

/// Id, name and path of a color or typography.
fn library_entry(id: Uuid, node: &Value) -> Map<String, Json> {
    let name = clean_path(node.str("name").unwrap_or("Style"));
    let (path, name) = split_path(&name);
    let mut out = Map::new();
    out.insert("id".into(), json!(id));
    out.insert("name".into(), name.into());
    out.insert("path".into(), path.into());
    out
}

/// A component on a visible page that is not itself inside another component.
pub fn is_main(doc: &Doc, guid: Guid) -> bool {
    if doc.is_hidden(guid) {
        return false;
    }
    let mut at = guid;
    for _ in 0..1000 {
        match doc.parent(at) {
            Some(parent) => at = parent,
            None => return true,
        }
        if doc.node(at).is_some_and(|n| matches!(kind(n), "SYMBOL" | "INSTANCE")) {
            return false;
        }
    }
    false
}

/// Which node fields every variable is bound to.
fn used_fields<'a>(doc: &Doc<'a>) -> HashMap<Guid, BTreeSet<&'a str>> {
    let mut out: HashMap<Guid, BTreeSet<&str>> = HashMap::new();
    for (_, node) in doc.entries() {
        let overrides = node.path(&["symbolData", "symbolOverrides"]).map_or(&[][..], Value::as_items);
        for node in std::iter::once(node).chain(overrides) {
            for (field, variable) in bindings(doc, node.get("variableConsumptionMap")) {
                out.entry(variable).or_default().insert(field);
            }
        }
    }
    out
}

/// Groups in Figma are frames that do not clip, fit their content and paint nothing.
fn is_group<'a>(doc: &Doc<'a>, view: &View<'a>) -> bool {
    let styled = |link| doc.style(link, &|key| view.get(key)).is_some();
    let paints = ["fillPaints", "strokePaints", "backgroundPaints"].iter().any(|k| !view.items(k).is_empty())
        || styled(StyleLink::Fill)
        || styled(StyleLink::Stroke);
    let layout = !matches!(view.str("stackMode"), None | Some("NONE"));
    view.bool("frameMaskDisabled") == Some(false) && view.flag("resizeToFit") && !paints && !layout
}

fn size(view: &View) -> (f64, f64) {
    let read = |k| view.get("size").and_then(|s| s.num(k)).unwrap_or(0.0).abs();
    let k = view.factor("size");
    (read("x") * k, read("y") * k)
}

fn transform(view: &View) -> Matrix {
    let mut m = Matrix::read(view.get("transform"));
    let k = view.factor("transform");
    (m.e, m.f) = (m.e * k, m.f * k);
    m
}

fn at_least(r: Rect) -> Rect {
    Rect { w: r.w.max(0.01), h: r.h.max(0.01), ..r }
}

/// Fills in the geometry of a box with the absolute matrix `m`. Returns the box before its
/// rotation, and the rotation.
fn place(shape: &mut Map<String, Json>, m: &Matrix, w: f64, h: f64) -> (Rect, Matrix) {
    let (sx, sy) = (m.a.hypot(m.b), m.c.hypot(m.d));
    let turn = if sx > 1e-9 && sy > 1e-9 {
        Matrix { a: m.a / sx, b: m.b / sx, c: m.c / sy, d: m.d / sy, e: 0.0, f: 0.0 }
    } else {
        Matrix::IDENTITY
    };
    let c = m.apply(pt(w / 2.0, h / 2.0));
    let (w, h) = ((w * sx).max(0.01), (h * sy).max(0.01));
    let rect = Rect { x: c.x - w / 2.0, y: c.y - h / 2.0, w, h };
    put_geometry(shape, &rect, &turn);
    let flipped = turn.a * turn.d - turn.b * turn.c < 0.0;
    // Mirrored layers: read the angle after undoing the mirror.
    let across = flipped && turn.a < 0.0;
    let plain = if across { Matrix { a: -turn.a, b: -turn.b, ..turn } } else { turn };
    shape.insert("rotation".into(), json!(round(plain.degrees())));
    if across {
        shape.insert("flipX".into(), true.into());
    } else if flipped {
        shape.insert("flipY".into(), true.into());
    }
    (rect, turn)
}

fn put_touched(shape: &mut Map<String, Json>, groups: BTreeSet<String>) {
    if groups.is_empty() {
        shape.remove("touched");
    } else {
        shape.insert("touched".into(), json!(groups));
    }
}

/// Penpot's groups of attributes in which a copy differs from its main. Changes of the main do
/// not overwrite them later.
fn touched<'a>(doc: &Doc<'a>, view: &View<'a>, main: &View<'a>, parent: Layout) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let differs = |keys: &[&str]| keys.iter().any(|k| view.get(k) != main.get(k));
    let text = matches!(view.kind(), "TEXT" | "TEXT_PATH");
    let mut add = |on: bool, groups: &[&str]| {
        if on {
            out.extend(groups.iter().map(|g| (*g).to_owned()));
        }
    };
    let fills = differs(&["fillPaints", "styleIdForFill", "inheritFillStyleID", "backgroundPaints"]);
    add(fills && !text, &["fill-group"]);
    if text {
        let characters = |v: &View| v.get("textData").and_then(|d| d.str("characters")).unwrap_or("").to_owned();
        let (now, before) = (characters(view), characters(main));
        // The order of the styled ranges, without their lengths.
        let styles = |v: &View| {
            let data = v.get("textData")?;
            let mut runs = data.items("characterStyleIDs").to_vec();
            runs.dedup();
            if runs.iter().all(|id| id.as_num() == Some(0.0)) {
                runs.clear();
            }
            Some((runs, data.items("styleOverrideTable").to_vec()))
        };
        let look = fills
            || differs(&["fontName", "fontSize", "lineHeight", "letterSpacing", "textCase", "textDecoration", "styleIdForText"])
            || differs(&["textAlignHorizontal", "textAlignVertical", "inheritTextStyleID"]);
        add(now != before, &["content-group", "text-content-text"]);
        add(look, &["content-group", "text-content-attribute"]);
        add(now.lines().count() != before.lines().count() || styles(view) != styles(main), &["content-group", "text-content-structure"]);
        add(differs(&["textAutoResize"]), &["text-font-group"]);
    }
    add(
        differs(&["strokePaints", "strokeWeight", "strokeAlign", "dashPattern", "strokeCap", "styleIdForStrokeFill"])
            || differs(&["borderTopWeight", "borderRightWeight", "borderBottomWeight", "borderLeftWeight"])
            || differs(&["inheritFillStyleIDForStroke"]),
        &["stroke-group"],
    );
    add(
        differs(&["cornerRadius", "rectangleTopLeftCornerRadius", "rectangleTopRightCornerRadius"])
            || differs(&["rectangleBottomLeftCornerRadius", "rectangleBottomRightCornerRadius"]),
        &["radius-group"],
    );
    let effects = |v: &View<'a>, blur: bool| -> Vec<Value> {
        let is_blur = |e: &&Value| e.str("type").is_some_and(|t| t.ends_with("_BLUR")) == blur;
        doc.effects(v).iter().filter(is_blur).cloned().collect()
    };
    add(effects(view, false) != effects(main, false), &["shadow-group"]);
    add(effects(view, true) != effects(main, true), &["blur-group"]);
    add(differs(&["opacity", "blendMode"]), &["layer-effects-group"]);
    add(view.visible() != main.visible(), &["visibility-group"]);
    add(view.flag("locked") != main.flag("locked"), &["modifiable-group"]);
    add(view.str("name") != main.str("name"), &["name-group"]);
    add(view.flag("frameMaskDisabled") != main.flag("frameMaskDisabled"), &["show-content"]);
    let far = |a: f64, b: f64| (a - b).abs() > 0.05;
    let ((w, h), (mw, mh)) = (size(view), size(main));
    let (t, mt) = (transform(view), transform(main));
    let turned = far(t.a * 100.0, mt.a * 100.0) || far(t.b * 100.0, mt.b * 100.0);
    // The place of an instance on its page, or of a child in a layout, is not a change.
    let moved = main.kind() != "SYMBOL" && parent == Layout::None && (far(t.e, mt.e) || far(t.f, mt.f));
    add(far(w, mw) || far(h, mh) || moved || (turned && main.kind() != "SYMBOL"), &["geometry-group"]);
    add(differs(&["stackMode"]), &["layout-container", "layout-flex-dir"]);
    add(differs(&["stackSpacing", "stackCounterSpacing", "gridRowGap", "gridColumnGap"]), &["layout-gap"]);
    add(differs(&["stackHorizontalPadding", "stackVerticalPadding", "stackPaddingRight", "stackPaddingBottom"]), &["layout-padding"]);
    add(differs(&["stackPrimaryAlignItems"]), &["layout-justify-content"]);
    add(differs(&["stackCounterAlignItems"]), &["layout-align-items"]);
    add(differs(&["stackWrap"]), &["layout-wrap-type"]);
    if main.kind() != "SYMBOL" {
        add(differs(&["horizontalConstraint", "verticalConstraint"]), &["constraints-group"]);
        add(
            differs(&["stackChildPrimaryGrow", "stackChildAlignSelf", "stackPrimarySizing", "stackCounterSizing"]),
            &["layout-item-h-sizing", "layout-item-v-sizing"],
        );
    }
    out
}

/// Properties of the variants of one set: same names in the same order, unique combinations.
fn variant_properties(doc: &Doc, group: &Value, members: &[Guid]) -> Vec<Variant> {
    const MAX: usize = 60;
    // Every variant gets every property of the set.
    const MAX_PROPERTIES: usize = 50;
    let clean = |s: &str| -> String {
        let s: String = s.chars().filter(|c| !matches!(c, ',' | '=')).collect();
        s.trim().chars().take(MAX).collect::<String>().trim().to_owned()
    };
    let definitions = group.items("componentPropDefs");
    let read = |guid: &Guid| -> Variant {
        let Some(node) = doc.node(*guid) else { return vec![("Property 1".into(), String::new())] };
        let name = node.str("name").unwrap_or("");
        let from_name: Option<Variant> = name.split(',').take(MAX_PROPERTIES).map(|p| p.split_once('=').map(|(k, v)| (clean(k), clean(v)))).collect();
        if let Some(found) = from_name.filter(|p| p.iter().all(|(k, _)| !k.is_empty())) {
            return found;
        }
        let from_specs = node.items("variantPropSpecs").iter().filter_map(|s| {
            let id = guid_of(s, "propDefId")?;
            let def = definitions.iter().find(|d| guid_of(d, "id") == Some(id))?;
            Some((clean(def.str("name")?), clean(s.str("value")?)))
        });
        let from_specs: Variant = from_specs.filter(|(k, _)| !k.is_empty()).collect();
        if from_specs.is_empty() { vec![("Property 1".into(), clean(name))] } else { from_specs }
    };
    let found: Vec<Variant> = members.iter().map(read).collect();
    let mut names: Vec<String> = Vec::new();
    let ordered = group.items("stateGroupPropertyValueOrders").iter().filter_map(|o| o.str("property")).map(clean);
    let present: HashSet<&String> = found.iter().flatten().map(|(k, _)| k).collect();
    let ordered: Vec<String> = ordered.filter(|n| present.contains(n)).collect();
    for name in ordered.into_iter().chain(found.iter().flatten().map(|(k, _)| k.clone())) {
        if names.len() < MAX_PROPERTIES && !names.contains(&name) {
            names.push(name);
        }
    }
    let mut taken: HashSet<Vec<String>> = HashSet::new();
    // The last number that was tried, for sets in which many variants have the same name.
    let mut numbers: HashMap<Vec<String>, usize> = HashMap::new();
    let mut out = Vec::new();
    for properties in &found {
        let value = |n: &String| properties.iter().find(|(k, _)| k == n).map(|(_, v)| v.clone()).unwrap_or_default();
        let base: Vec<String> = names.iter().map(value).collect();
        let slot = base.iter().rposition(|v| !v.is_empty()).unwrap_or(0);
        let mut values = base.clone();
        let n = numbers.entry(base.clone()).or_insert(1);
        while !taken.insert(values.clone()) {
            *n += 1;
            let suffix = format!("({n})");
            let head: String = base[slot].chars().take(MAX - suffix.len() - 1).collect();
            values[slot] = format!("{} {suffix}", head.trim()).trim().to_owned();
        }
        out.push(names.iter().cloned().zip(values).collect());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mirrored_and_turned_boxes() {
        let mut shape = Map::new();
        let turn = Matrix { a: 0.0, b: 1.0, c: -1.0, d: 0.0, e: 100.0, f: 0.0 };
        let (rect, _) = place(&mut shape, &turn, 40.0, 20.0);
        assert_eq!((rect.x, rect.y, rect.w, rect.h), (70.0, 10.0, 40.0, 20.0));
        assert_eq!(shape["rotation"], json!(90.0));
        assert_eq!(shape["points"][0], json!({ "x": 100.0, "y": 0.0 }));
        let mirror = Matrix { a: -1.0, e: 40.0, ..Matrix::IDENTITY };
        let mut shape = Map::new();
        place(&mut shape, &mirror, 40.0, 20.0);
        assert_eq!((&shape["flipX"], &shape["rotation"], &shape["x"]), (&json!(true), &json!(0.0), &json!(0.0)));
    }

    #[test]
    fn paths_follow_penpot_rules() {
        assert_eq!(clean_path(" Forms /Button/ "), "Forms / Button");
        assert_eq!(clean_path(" / "), "Component");
        assert_eq!(split_path("Forms / Button"), ("Forms", "Button"));
    }
}
