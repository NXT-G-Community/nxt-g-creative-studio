//! Index over the flat node list of a Figma document, and layered views that show a node of a
//! component as one particular instance sees it.
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
};

use super::{
    kiwi::Value,
    parser::FigDocument,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Guid(pub u32, pub u32);

impl std::fmt::Display for Guid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.0, self.1)
    }
}

impl Guid {
    pub fn read(value: &Value) -> Option<Self> {
        let part = |key| value.num(key).and_then(|n| u32::try_from(n as i64).ok());
        Some(Self(part("sessionID")?, part("localID")?))
    }
}

/// What a style gives to a layer.
#[derive(Debug, Clone, Copy)]
pub enum StyleLink {
    Fill,
    Stroke,
    Text,
    Effect,
}

/// Stands for a style whose version is not in the file.
static NO_VALUES: Value = Value::Array(Vec::new());

/// Steps allowed when walking up parents or along references, so loops in a file end.
const MAX_WALK: usize = 1000;

pub struct Doc<'a> {
    nodes: HashMap<Guid, &'a Value>,
    children: HashMap<Guid, Vec<Guid>>,
    blobs: &'a [Value],
    /// Styles and variables by their publish key.
    by_key: HashMap<&'a str, Guid>,
    /// The same with the version, because a file can hold several versions of a library style.
    by_version: HashMap<(&'a str, &'a str), Guid>,
    /// Keys that several nodes have.
    repeated: HashSet<&'a str>,
    /// Component property definition -> the definition it inherits from.
    prop_parents: HashMap<Guid, Guid>,
    pages: Vec<Guid>,
    hidden_pages: HashSet<Guid>,
    pub symbols: Vec<Guid>,
    pub styles: Vec<Guid>,
    pub variables: Vec<Guid>,
    pub variable_sets: Vec<Guid>,
}

pub fn kind(node: &Value) -> &str {
    node.str("type").unwrap_or("NONE")
}

fn position(node: &Value) -> &str {
    node.path(&["parentIndex", "position"]).and_then(Value::as_str).unwrap_or("")
}

impl<'a> Doc<'a> {
    pub fn new(fig: &'a FigDocument) -> Self {
        Self::from_message(&fig.message)
    }

    pub fn from_message(message: &'a Value) -> Self {
        let mut doc = Self {
            nodes: HashMap::new(),
            children: HashMap::new(),
            blobs: message.items("blobs"),
            by_key: HashMap::new(),
            by_version: HashMap::new(),
            repeated: HashSet::new(),
            prop_parents: HashMap::new(),
            pages: Vec::new(),
            hidden_pages: HashSet::new(),
            symbols: Vec::new(),
            styles: Vec::new(),
            variables: Vec::new(),
            variable_sets: Vec::new(),
        };
        for node in message.items("nodeChanges") {
            let Some(guid) = node.get("guid").and_then(Guid::read) else { continue };
            if node.str("phase") == Some("REMOVED") {
                doc.nodes.remove(&guid);
            } else {
                doc.nodes.insert(guid, node);
            }
        }
        let mut order: Vec<_> = doc.nodes.iter().map(|(g, n)| (*g, *n)).collect();
        order.sort_by(|(ga, a), (gb, b)| position(a).cmp(position(b)).then_with(|| ga.cmp(gb)));
        for (guid, node) in order {
            if let Some(parent) = node.path(&["parentIndex", "guid"]).and_then(Guid::read)
                && parent != guid
            {
                doc.children.entry(parent).or_default().push(guid);
            }
            for def in node.items("componentPropDefs") {
                if let (Some(id), Some(parent)) = (guid_of(def, "id"), guid_of(def, "parentPropDefId")) {
                    doc.prop_parents.insert(id, parent);
                }
            }
            match kind(node) {
                "CANVAS" if node.flag("internalOnly") => {
                    doc.hidden_pages.insert(guid);
                }
                "CANVAS" => doc.pages.push(guid),
                "SYMBOL" => doc.symbols.push(guid),
                "VARIABLE" => doc.variables.push(guid),
                "VARIABLE_SET" => doc.variable_sets.push(guid),
                _ => {}
            }
            if is_style(node) {
                doc.styles.push(guid);
            }
            if let Some(key) = node.str("key").filter(|k| !k.is_empty()) {
                if doc.by_key.insert(key, guid).is_some() {
                    doc.repeated.insert(key);
                }
                if let Some(version) = node.str("version") {
                    doc.by_version.insert((key, version), guid);
                }
            }
        }
        doc
    }

    pub fn node(&self, guid: Guid) -> Option<&'a Value> {
        self.nodes.get(&guid).copied()
    }
    pub fn entries(&self) -> impl Iterator<Item = (Guid, &'a Value)> + '_ {
        self.nodes.iter().map(|(g, n)| (*g, *n))
    }
    pub fn children(&self, guid: Guid) -> &[Guid] {
        self.children.get(&guid).map_or(&[], Vec::as_slice)
    }
    /// Visible pages, in the order of the Figma page list.
    pub fn pages(&self) -> &[Guid] {
        &self.pages
    }
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    pub fn blob(&self, index: Option<f64>) -> Option<&'a [u8]> {
        let blob = self.blobs.get(usize::try_from(index? as i64).ok()?)?;
        match blob.get("bytes")? {
            Value::Bytes(b) => Some(b),
            _ => None,
        }
    }

    /// Resolves `{ guid }` or `{ assetRef: { key, version } }`, the two ways styles and variables are referenced.
    pub fn asset(&self, reference: &Value) -> Option<Guid> {
        if let Some(guid) = guid_of(reference, "guid").filter(|g| self.nodes.contains_key(g)) {
            return Some(guid);
        }
        self.by_key.get(reference.path(&["assetRef", "key"])?.as_str()?).copied()
    }

    /// Like `asset`, but tells versions of a style apart. False if it is unknown which of them is meant.
    fn style_version(&self, reference: &Value) -> Option<(Guid, bool)> {
        let library = reference.get("assetRef");
        let part = |name| library.and_then(|l| l.str(name)).unwrap_or("");
        let key = part("key");
        let known = guid_of(reference, "guid").filter(|g| self.nodes.contains_key(g));
        match known.or_else(|| self.by_version.get(&(key, part("version"))).copied()) {
            Some(guid) => Some((guid, true)),
            None => Some((*self.by_key.get(key)?, !self.repeated.contains(key))),
        }
    }

    /// The style that a layer or a range of text is linked to. Figma shows the values of the style: the layer can still
    /// have the ones from before it was linked, and an instance often stores nothing but the link. The values are empty
    /// if the file has other versions of the style only: then the ones of the layer are the best there is.
    pub fn style(&self, link: StyleLink, get: &dyn Fn(&str) -> Option<&'a Value>) -> Option<(Guid, &'a Value)> {
        let (field, old_field, types): (_, _, &[&str]) = match link {
            StyleLink::Fill => ("styleIdForFill", "inheritFillStyleID", &["FILL", "STROKE"]),
            StyleLink::Stroke => ("styleIdForStrokeFill", "inheritFillStyleIDForStroke", &["FILL", "STROKE"]),
            StyleLink::Text => ("styleIdForText", "inheritTextStyleID", &["TEXT"]),
            StyleLink::Effect => ("styleIdForEffect", "inheritEffectStyleID", &["EFFECT"]),
        };
        // Without a style, the field has an id that no node has. That also ends a link of the component.
        let (guid, exact) = match get(field) {
            Some(reference) => self.style_version(reference)?,
            None => (get(old_field).and_then(Guid::read)?, true),
        };
        let node = self.node(guid).filter(|n| n.str("styleType").is_some_and(|t| types.contains(&t)))?;
        Some((guid, if exact { node } else { &NO_VALUES }))
    }

    /// Shadows and blurs of a layer, from its style if it has one.
    pub fn effects(&self, view: &View<'a>) -> &'a [Value] {
        let style = self.style(StyleLink::Effect, &|key| view.get(key)).and_then(|(_, node)| node.get("effects"));
        style.or_else(|| view.get("effects")).map_or(&[], Value::as_items)
    }

    pub fn parent(&self, guid: Guid) -> Option<Guid> {
        self.node(guid)?.path(&["parentIndex", "guid"]).and_then(Guid::read)
    }

    /// The page that holds `guid`, whether visible or hidden.
    pub fn page_of(&self, guid: Guid) -> Option<Guid> {
        let mut at = guid;
        for _ in 0..MAX_WALK {
            if self.node(at).is_some_and(|n| kind(n) == "CANVAS") {
                return Some(at);
            }
            at = self.parent(at)?;
        }
        None
    }

    /// True for nodes on the hidden page where Figma keeps copies of library assets.
    pub fn is_hidden(&self, guid: Guid) -> bool {
        self.page_of(guid).is_none_or(|p| self.hidden_pages.contains(&p))
    }

    /// The component set around a component, if any.
    pub fn state_group(&self, symbol: Guid) -> Option<Guid> {
        self.parent(symbol).filter(|p| self.node(*p).is_some_and(|n| n.flag("isStateGroup")))
    }

    /// Identity of a component that is the same in its library file and in every file that uses it.
    pub fn component_key(&self, symbol: Guid) -> String {
        let Some(node) = self.node(symbol) else { return format!("guid:{symbol}") };
        let shared = node.path(&["sharedSymbolReference", "componentKey"]).and_then(Value::as_str);
        let key = [node.str("componentKey"), shared, node.str("key")].into_iter().flatten().find(|k| !k.is_empty());
        key.map_or_else(|| format!("guid:{}", child_key(symbol, node)), |k| short(k).to_owned())
    }

    /// Key of the library an asset was copied from; empty when the file does not say.
    pub fn library_key(&self, guid: Guid) -> String {
        let of = |node: &'a Value| {
            let shared = node.path(&["sharedSymbolReference", "fileKey"]).and_then(Value::as_str);
            [node.str("sourceLibraryKey"), shared, node.str("publishFile")].into_iter().flatten().find(|k| !k.is_empty())
        };
        let own = self.node(guid).and_then(of);
        short(own.or_else(|| self.node(self.state_group(guid)?).and_then(of)).unwrap_or("")).to_owned()
    }

    /// Follows a component property definition to the one it inherits from.
    pub fn canonical_prop(&self, mut def: Guid) -> Guid {
        for _ in 0..8 {
            match self.prop_parents.get(&def) {
                Some(parent) if *parent != def => def = *parent,
                _ => break,
            }
        }
        def
    }
}

pub fn guid_of(value: &Value, key: &str) -> Option<Guid> {
    value.get(key).and_then(Guid::read)
}

/// Style definitions are TEXT, RECTANGLE or similar nodes that carry a `styleType`.
pub fn is_style(node: &Value) -> bool {
    matches!(node.str("styleType"), Some("FILL" | "STROKE" | "TEXT" | "EFFECT" | "GRID" | "EXPORT"))
}

/// The start of a name or key. Layers repeat the ones of their page, set or library, so a single
/// text of megabytes would be copied a million times.
pub fn short(text: &str) -> &str {
    const MAX: usize = 500;
    text.char_indices().nth(MAX).map_or(text, |(end, _)| &text[..end])
}

/// The id by which overrides address a node inside a component.
pub fn child_key(guid: Guid, node: &Value) -> Guid {
    guid_of(node, "overrideKey").unwrap_or(guid)
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum LayerKind {
    /// The node itself, an override, or the result of Figma's own layout for an instance.
    Direct,
    /// The component an instance points to: gives everything the instance does not say itself.
    Component,
}

#[derive(Debug, Clone, Copy)]
struct Layer<'a> {
    value: &'a Value,
    kind: LayerKind,
}

/// Fields that belong to the instance and are never inherited from its component.
const IDENTITY: &[&str] = &[
    "componentPropRefs",
    "gridChildHorizontalAlign",
    "gridChildVerticalAlign",
    "gridColumnAnchor",
    "gridColumnSpan",
    "gridRowAnchor",
    "gridRowSpan",
    "guid",
    "horizontalConstraint",
    "key",
    "locked",
    "mask",
    "maskType",
    "name",
    "overrideKey",
    "parentIndex",
    "stackChildAlignSelf",
    "stackChildPrimaryGrow",
    "stackPositioning",
    "symbolData",
    "transform",
    "type",
    "verticalConstraint",
    "visible",
];

/// A node with every override applied. Reading a field takes the first layer that has it.
#[derive(Debug, Clone)]
pub struct View<'a> {
    pub own: &'a Value,
    layers: Vec<Layer<'a>>,
    visible: Option<bool>,
    text: Option<&'a Value>,
    pub swap: Option<Guid>,
    /// Product of the scale factors of the instances around this node, and of its own.
    pub scale: f64,
    /// The same without its own.
    outer: f64,
    /// Effects, opacity and the like were moved to a group around this layer.
    plain_layer: bool,
}

/// Fields that act on a layer as a whole.
const LAYER_FIELDS: &[&str] = &["effects", "opacity", "blendMode", "styleIdForEffect", "inheritEffectStyleID", "layoutGrids"];

impl<'a> View<'a> {
    pub fn plain(own: &'a Value) -> Self {
        let layers = vec![Layer { value: own, kind: LayerKind::Direct }];
        Self { own, layers, visible: None, text: None, swap: None, scale: 1.0, outer: 1.0, plain_layer: false }
    }

    pub fn kind(&self) -> &'a str {
        kind(self.own)
    }

    pub fn get(&self, key: &str) -> Option<&'a Value> {
        if key == "textData" && self.text.is_some() {
            return self.text;
        }
        if self.plain_layer && LAYER_FIELDS.contains(&key) {
            return None;
        }
        let identity = IDENTITY.contains(&key);
        let layers = self.layers.iter().filter(|l| !(identity && l.kind == LayerKind::Component));
        layers.into_iter().find_map(|l| l.value.get(key))
    }
    pub fn str(&self, key: &str) -> Option<&'a str> {
        self.get(key)?.as_str()
    }
    pub fn num(&self, key: &str) -> Option<f64> {
        self.get(key)?.as_num()
    }
    pub fn flag(&self, key: &str) -> bool {
        matches!(self.get(key), Some(Value::Bool(true)))
    }
    pub fn bool(&self, key: &str) -> Option<bool> {
        match self.get(key)? {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }
    pub fn items(&self, key: &str) -> &'a [Value] {
        self.get(key).map_or(&[], Value::as_items)
    }
    /// Leaves effects and opacity to a group around this layer.
    pub fn without_layer_effects(mut self) -> Self {
        self.plain_layer = true;
        self
    }
    /// What a position or size field has to be multiplied with. Values Figma computed for one
    /// particular instance are final; the ones of the component are not.
    pub fn factor(&self, key: &str) -> f64 {
        match self.layers.iter().find(|l| l.value.get(key).is_some()) {
            Some(l) if l.kind == LayerKind::Component => self.scale,
            Some(l) if std::ptr::eq(l.value, self.own) => self.outer,
            _ => 1.0,
        }
    }
    pub fn visible(&self) -> bool {
        self.visible.or_else(|| self.bool("visible")).unwrap_or(true)
    }

    /// Puts the component `symbol` below the fields of this instance, and `root`, the overrides
    /// that address the component itself, above them.
    fn with_component(mut self, symbol: &'a Value, root: &[&'a Value]) -> Self {
        let direct = root.iter().map(|value| Layer { value, kind: LayerKind::Direct });
        self.layers.splice(0..0, direct);
        self.layers.push(Layer { value: symbol, kind: LayerKind::Component });
        self
    }
}

#[derive(Debug, Default)]
struct Entry<'a> {
    derived: Vec<&'a Value>,
    overrides: Vec<&'a Value>,
}

/// One instance on the way from the page to the current node.
#[derive(Debug, Clone)]
pub struct Frame<'a> {
    /// Where the paths of this instance start in `Scope::chain`.
    start: usize,
    entries: Rc<HashMap<Vec<Guid>, Entry<'a>>>,
    props: Rc<HashMap<Guid, &'a Value>>,
    scale: f64,
}

/// Position inside nested instances: their overrides, outermost first, and the keys that lead here.
#[derive(Debug, Clone, Default)]
pub struct Scope<'a> {
    pub frames: Vec<Frame<'a>>,
    pub chain: Vec<Guid>,
}

impl<'a> Scope<'a> {
    /// `node` as seen here. `key` is its id inside the component that contains it.
    pub fn view(&self, doc: &Doc<'a>, key: Guid, node: &'a Value) -> View<'a> {
        let mut view = View::plain(node);
        let Some(innermost) = self.frames.last() else { return view };
        let mut layers = Vec::new();
        for frame in &self.frames {
            let mut path = self.chain[frame.start..].to_vec();
            path.push(key);
            let Some(entry) = frame.entries.get(&path) else { continue };
            let values = entry.derived.iter().chain(&entry.overrides);
            layers.extend(values.map(|value| Layer { value, kind: LayerKind::Direct }));
        }
        layers.append(&mut view.layers);
        view.layers = layers;
        (view.scale, view.outer) = (innermost.scale, innermost.scale);

        for reference in view.items("componentPropRefs") {
            if reference.flag("isDeleted") {
                continue;
            }
            let def = guid_of(reference, "defID").map(|d| doc.canonical_prop(d));
            let Some(assigned) = def.and_then(|d| innermost.props.get(&d)) else { continue };
            let value = assigned.get("value");
            let bound = assigned.path(&["varValue", "value"]);
            match reference.str("componentPropNodeField") {
                Some("VISIBLE") => {
                    let read = |v: Option<&Value>| v.and_then(|v| v.bool("boolValue"));
                    view.visible = read(value).or_else(|| read(bound));
                }
                Some("TEXT_DATA") => {
                    let direct = value.and_then(|v| v.get("textValue"));
                    view.text = direct.or_else(|| bound.and_then(|v| v.get("textDataValue")));
                }
                Some("OVERRIDDEN_SYMBOL_ID") => {
                    let direct = value.and_then(|v| guid_of(v, "guidValue"));
                    view.swap = direct.or_else(|| guid_of(bound?.get("symbolIdValue")?, "guid"));
                }
                _ => {}
            }
        }
        if view.swap.is_none() {
            view.swap = view.get("overriddenSymbolID").and_then(Guid::read);
        }
        view
    }

    /// The component an instance shows, after swaps.
    pub fn target(view: &View<'a>) -> Option<Guid> {
        view.swap.or_else(|| view.get("symbolData").and_then(|d| guid_of(d, "symbolID")))
    }

    /// How many overrides `enter` has to read for this instance.
    pub fn cost(view: &View) -> usize {
        let count = |l: &Layer| {
            let overrides = l.value.path(&["symbolData", "symbolOverrides"]).map_or(0, |v| v.as_items().len());
            overrides + l.value.items("derivedSymbolData").len() + l.value.items("componentPropAssignments").len()
        };
        view.layers.iter().map(count).sum()
    }

    /// Enters an instance: returns its view completed with the component, and the scope for the
    /// children of that component. `key` is `None` for an instance that is not itself in one.
    pub fn enter(&self, doc: &Doc<'a>, key: Option<Guid>, view: View<'a>, symbol_id: Guid, symbol: &'a Value) -> (View<'a>, Scope<'a>) {
        let mut inner = self.clone();
        inner.chain.extend(key);
        let start = inner.chain.len();

        let mut entries: HashMap<Vec<Guid>, Entry<'a>> = HashMap::new();
        let path_of = |v: &Value| -> Option<Vec<Guid>> { v.path(&["guidPath", "guids"])?.as_items().iter().map(Guid::read).collect() };
        // Every layer may bring overrides; the ones of outer instances come first and win.
        for layer in &view.layers {
            for value in layer.value.path(&["symbolData", "symbolOverrides"]).map_or(&[][..], Value::as_items) {
                if let Some(path) = path_of(value) {
                    entries.entry(path).or_default().overrides.push(value);
                }
            }
            for value in layer.value.items("derivedSymbolData") {
                if let Some(path) = path_of(value) {
                    entries.entry(path).or_default().derived.push(value);
                }
            }
        }
        let mut root = Vec::new();
        for path in [vec![], vec![symbol_id], vec![child_key(symbol_id, symbol)]] {
            root.extend(entries.remove(&path).map(|e| e.overrides).unwrap_or_default());
        }

        let mut props = HashMap::new();
        for layer in view.layers.iter().rev() {
            for assigned in layer.value.items("componentPropAssignments") {
                if let Some(def) = guid_of(assigned, "defID") {
                    props.insert(doc.canonical_prop(def), assigned);
                }
            }
        }
        let own_scale = view.get("symbolData").and_then(|d| d.num("uniformScaleFactor")).filter(|s| *s > 0.0).unwrap_or(1.0);
        let scale = view.scale * own_scale;
        inner.frames.push(Frame { start, entries: Rc::new(entries), props: Rc::new(props), scale });
        let mut view = view.with_component(symbol, &root);
        view.scale = scale;
        (view, inner)
    }
}
