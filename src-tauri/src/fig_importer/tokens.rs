//! Figma variables: resolving them for a node, and exporting them as Penpot design tokens
//! with one token set and one theme per mode.
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    rc::Rc,
};

use serde_json::{Map, Value as Json, json};

use super::{
    doc::{Doc, Guid, View, guid_of, short},
    geometry::num_text,
    kiwi::Value,
    mapper::Size,
    text::font,
};
use crate::error::Result;

/// Variable set -> mode chosen by a layer or one of its parents.
pub type Modes = Rc<HashMap<Guid, Guid>>;

const MAX_ALIAS_STEPS: usize = 32;
/// Groups become nested objects, which are walked recursively here and in Penpot.
const MAX_GROUPS: usize = 30;
const MAX_NAME: usize = 250;
/// What a token takes in `tokens.json` besides its name, type, value and description.
const FRAME: usize = r#""":{"$value":,"$type":"","$description":},"#.len();
/// A new group in `tokens.json`. Its memory counts here, which is far more than its text.
const NEW_GROUP: usize = 100;

#[derive(Debug, Clone, PartialEq)]
pub enum Literal {
    Color([f64; 4]),
    Number(f64),
    Text(String),
    Bool(bool),
}

#[derive(Debug, Clone)]
enum Stored {
    Literal(Literal),
    Alias(Guid),
}

struct Variable {
    set: Guid,
    description: String,
    values: HashMap<Guid, Stored>,
    /// Token name, and the token types it is exported as. More than one type makes `name` a
    /// group with one token per type.
    name: String,
    types: Vec<&'static str>,
}

struct Set {
    name: String,
    /// Mode id and name; the first one is the default.
    modes: Vec<(Guid, String)>,
}

pub struct Resolved {
    pub literal: Literal,
    /// The variable the layer is bound to, when a token can stand for the value: a token follows
    /// the active theme, so it is not applied where a layer picks another mode.
    pub variable: Option<Guid>,
}

#[derive(Default)]
pub struct Tokens {
    variables: HashMap<Guid, Variable>,
    order: Vec<Guid>,
    sets: HashMap<Guid, Set>,
    set_order: Vec<Guid>,
    pub skipped_booleans: usize,
    /// Effect styles as shadow tokens: token name and value.
    shadows: Vec<(String, Json, String)>,
    shadows_size: Size,
    /// Full names of all tokens, and the groups that some of them are in.
    names: HashSet<String>,
    groups: HashSet<String>,
    /// How often a name was asked for, so that thousands of equal ones do not take forever.
    repeats: HashMap<String, usize>,
}

pub fn read_color(v: &Value) -> Option<[f64; 4]> {
    let part = |k| v.num(k).map(|n| n.clamp(0.0, 1.0));
    Some([part("r")?, part("g")?, part("b")?, part("a").unwrap_or(1.0)])
}

pub fn hex([r, g, b, _]: [f64; 4]) -> String {
    let byte = |c: f64| (c * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", byte(r), byte(g), byte(b))
}

fn color_text(c: [f64; 4]) -> String {
    if c[3] >= 0.9995 {
        return hex(c);
    }
    let byte = |c: f64| (c * 255.0).round() as u8;
    format!("rgba({}, {}, {}, {})", byte(c[0]), byte(c[1]), byte(c[2]), num_text(c[3]))
}

/// Penpot names: letters, digits, `$`, `_`, `-`, with dots between groups.
fn token_name(name: &str) -> String {
    let clean = |part: &str| -> String {
        let part = part.trim().replace(' ', "-");
        part.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '$' | '_' | '-')).collect()
    };
    let parts: Vec<String> = short(name).split(['/', '.']).map(clean).filter(|p| !p.is_empty()).collect();
    let mut out = parts[..parts.len().min(MAX_GROUPS)].join(".");
    for part in parts.iter().skip(MAX_GROUPS) {
        out.push('-');
        out.push_str(part);
    }
    // Only ASCII is left. A cut name stays unique, see `reserve`.
    out.truncate(MAX_NAME);
    out.truncate(out.trim_end_matches('.').len());
    if out.starts_with('$') {
        out.replace_range(0..1, "S");
    }
    if out.is_empty() { "unnamed".into() } else { out }
}

fn shadow_name(style: &str) -> String {
    format!("shadow.{}", token_name(style))
}

/// The groups a token is in: "a" and "a.b" for "a.b.c".
fn groups_of(name: &str) -> impl Iterator<Item = String> + '_ {
    name.match_indices('.').map(|(i, _)| name[..i].to_owned())
}

/// Token types that Penpot can apply where Figma allows the variable.
fn number_types(scopes: &[Value], used: Option<&BTreeSet<&str>>) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    let mut add = |t| {
        if !out.contains(&t) {
            out.push(t);
        }
    };
    let mut all = scopes.is_empty();
    for scope in scopes.iter().filter_map(Value::as_str) {
        match scope {
            "ALL_SCOPES" => all = true,
            "CORNER_RADIUS" => add("borderRadius"),
            "WIDTH_HEIGHT" => add("sizing"),
            "GAP" => add("spacing"),
            "STROKE_FLOAT" => add("borderWidth"),
            "OPACITY" => add("opacity"),
            "FONT_STYLE" => add("fontWeights"),
            "FONT_SIZE" => add("fontSizes"),
            "LETTER_SPACING" => add("letterSpacing"),
            "TRANSFORM" => add("rotation"),
            _ => {}
        }
    }
    for field in used.into_iter().flatten() {
        if let Some(t) = field_type(field)
            && !(all && DIMENSION_TYPES.contains(&t))
        {
            add(t);
        }
    }
    if all || out.is_empty() {
        out.insert(0, "dimension");
    }
    out
}

/// `dimension` tokens fit every one of these.
const DIMENSION_TYPES: &[&str] = &["borderRadius", "sizing", "spacing", "borderWidth"];

fn field_type(field: &str) -> Option<&'static str> {
    Some(match field {
        "CORNER_RADIUS" | "RECTANGLE_TOP_LEFT_CORNER_RADIUS" | "RECTANGLE_TOP_RIGHT_CORNER_RADIUS" => "borderRadius",
        "RECTANGLE_BOTTOM_LEFT_CORNER_RADIUS" | "RECTANGLE_BOTTOM_RIGHT_CORNER_RADIUS" => "borderRadius",
        "STROKE_WEIGHT" | "BORDER_TOP_WEIGHT" | "BORDER_BOTTOM_WEIGHT" | "BORDER_LEFT_WEIGHT" | "BORDER_RIGHT_WEIGHT" => "borderWidth",
        "STACK_SPACING" | "STACK_COUNTER_SPACING" | "GRID_ROW_GAP" | "GRID_COLUMN_GAP" => "spacing",
        "STACK_PADDING_LEFT" | "STACK_PADDING_TOP" | "STACK_PADDING_RIGHT" | "STACK_PADDING_BOTTOM" => "spacing",
        "WIDTH" | "HEIGHT" | "MIN_WIDTH" | "MAX_WIDTH" | "MIN_HEIGHT" | "MAX_HEIGHT" => "sizing",
        "OPACITY" => "opacity",
        "FONT_SIZE" => "fontSizes",
        "LETTER_SPACING" => "letterSpacing",
        "FONT_STYLE" => "fontWeights",
        "FONT_FAMILY" => "fontFamilies",
        "ROTATION" => "rotation",
        _ => return None,
    })
}

/// Variable field -> the Penpot attributes a token is applied to.
const BINDINGS: &[(&str, &[&str])] = &[
    ("CORNER_RADIUS", &["r1", "r2", "r3", "r4"]),
    ("RECTANGLE_TOP_LEFT_CORNER_RADIUS", &["r1"]),
    ("RECTANGLE_TOP_RIGHT_CORNER_RADIUS", &["r2"]),
    ("RECTANGLE_BOTTOM_RIGHT_CORNER_RADIUS", &["r3"]),
    ("RECTANGLE_BOTTOM_LEFT_CORNER_RADIUS", &["r4"]),
    ("STROKE_WEIGHT", &["strokeWidthTop", "strokeWidthRight", "strokeWidthBottom", "strokeWidthLeft"]),
    ("BORDER_TOP_WEIGHT", &["strokeWidthTop"]),
    ("BORDER_RIGHT_WEIGHT", &["strokeWidthRight"]),
    ("BORDER_BOTTOM_WEIGHT", &["strokeWidthBottom"]),
    ("BORDER_LEFT_WEIGHT", &["strokeWidthLeft"]),
    ("STACK_PADDING_TOP", &["p1"]),
    ("STACK_PADDING_RIGHT", &["p2"]),
    ("STACK_PADDING_BOTTOM", &["p3"]),
    ("STACK_PADDING_LEFT", &["p4"]),
    ("GRID_ROW_GAP", &["rowGap"]),
    ("GRID_COLUMN_GAP", &["columnGap"]),
    ("WIDTH", &["width"]),
    ("HEIGHT", &["height"]),
    ("MIN_WIDTH", &["layoutItemMinW"]),
    ("MAX_WIDTH", &["layoutItemMaxW"]),
    ("MIN_HEIGHT", &["layoutItemMinH"]),
    ("MAX_HEIGHT", &["layoutItemMaxH"]),
    ("OPACITY", &["opacity"]),
    ("FONT_SIZE", &["fontSize"]),
    ("LETTER_SPACING", &["letterSpacing"]),
    ("FONT_STYLE", &["fontWeight"]),
    ("FONT_FAMILY", &["fontFamily"]),
];

fn entries<'v>(node: &'v Value, key: &str) -> &'v [Value] {
    node.path(&[key, "entries"]).map_or(&[], Value::as_items)
}

impl Tokens {
    pub fn new(doc: &Doc) -> Self {
        let mut out = Self::default();
        for guid in &doc.variable_sets {
            let Some(node) = doc.node(*guid) else { continue };
            let mut modes: Vec<_> = node.items("variableSetModes").iter().collect();
            modes.sort_by(|a, b| a.str("sortPosition").cmp(&b.str("sortPosition")));
            let read = |m: &Value| Some((guid_of(m, "id")?, m.str("name").unwrap_or("Mode").to_owned()));
            let modes: Vec<_> = modes.into_iter().filter_map(read).collect();
            if !modes.is_empty() {
                out.sets.insert(*guid, Set { name: node.str("name").unwrap_or("Variables").to_owned(), modes });
                out.set_order.push(*guid);
            }
        }
        for guid in &doc.variables {
            let Some(node) = doc.node(*guid) else { continue };
            let Some(set) = node.get("variableSetID").and_then(|r| doc.asset(r)).filter(|s| out.sets.contains_key(s)) else { continue };
            let mut values = HashMap::new();
            for entry in entries(node, "variableDataValues") {
                let value = entry.path(&["variableData", "value"]).and_then(|v| stored(doc, v));
                if let (Some(mode), Some(value)) = (guid_of(entry, "modeID"), value) {
                    values.insert(mode, value);
                }
            }
            let description = node.str("description").unwrap_or("").to_owned();
            out.variables.insert(*guid, Variable { set, description, values, name: String::new(), types: Vec::new() });
            out.order.push(*guid);
        }
        out
    }

    /// Chooses names and types. `used` tells which fields each variable is bound to.
    pub fn assign_names(&mut self, doc: &Doc, used: &HashMap<Guid, BTreeSet<&str>>) {
        let mut wanted = Vec::new();
        for guid in &self.order {
            let Some(node) = doc.node(*guid) else { continue };
            let scopes = node.items("variableScopes");
            let types = match node.str("variableResolvedType") {
                Some("COLOR") => vec!["color"],
                Some("FLOAT") => number_types(scopes, used.get(guid)),
                Some("STRING") => {
                    let has = |s: &str, f: &str| {
                        scopes.iter().any(|v| v.as_str() == Some(s)) || used.get(guid).is_some_and(|u| u.contains(f))
                    };
                    let kinds = [("FONT_FAMILY", "fontFamilies"), ("FONT_STYLE", "fontWeights")];
                    let mut types: Vec<_> = kinds.iter().filter(|(k, _)| has(k, k)).map(|(_, t)| *t).collect();
                    if types.is_empty() {
                        types.push("string");
                    }
                    types
                }
                _ => {
                    self.skipped_booleans += 1;
                    continue;
                }
            };
            wanted.push((*guid, token_name(node.str("name").unwrap_or("")), types));
        }
        // In the token file a name cannot be a token and a group at once ("red" and "red.100").
        let effects = doc.styles.iter().filter_map(|g| doc.node(*g)).filter(|n| n.str("styleType") == Some("EFFECT"));
        for name in effects.map(|n| shadow_name(n.str("name").unwrap_or(""))) {
            self.groups.extend(groups_of(&name));
        }
        for (_, name, types) in &wanted {
            self.groups.extend(groups_of(name));
            if types.len() > 1 {
                self.groups.insert(name.clone());
            }
        }
        for (guid, name, types) in wanted {
            let unique = self.reserve(name, &types);
            if let Some(v) = self.variables.get_mut(&guid) {
                (v.name, v.types) = (unique, types);
            }
        }
    }

    /// Finds a free name. With several `types` it is a group that holds one token for each.
    fn reserve(&mut self, wanted: String, types: &[&str]) -> String {
        let several = types.len() > 1;
        let base = if !several && self.groups.contains(&wanted) { format!("{wanted}.base") } else { wanted };
        let mut n = self.repeats.get(&base).copied().unwrap_or(0);
        loop {
            let name = if n == 0 { base.clone() } else { format!("{base}-{n}") };
            n += 1;
            let tokens: Vec<String> = if several { types.iter().map(|t| format!("{name}.{t}")).collect() } else { vec![name.clone()] };
            let taken = |t: &String| self.names.contains(t) || self.groups.contains(t);
            if tokens.iter().any(taken) || (several && self.names.contains(&name)) {
                continue;
            }
            self.names.extend(tokens);
            if several {
                self.groups.insert(name.clone());
            }
            self.groups.extend(groups_of(&name));
            self.repeats.insert(base, n);
            return name;
        }
    }

    pub fn add_shadow(&mut self, name: &str, value: Json, description: &str) -> Result<String> {
        let name = self.reserve(shadow_name(name), &["shadow"]);
        self.shadows_size.grow(FRAME + name.len())?;
        self.shadows_size.add(&(&value, description), 1)?;
        self.shadows.push((name.clone(), value, description.to_owned()));
        Ok(name)
    }

    pub fn count(&self) -> usize {
        self.variables.values().map(|v| v.types.len()).sum::<usize>() + self.shadows.len()
    }

    /// Follows aliases with the modes that apply at this layer.
    pub fn resolve(&self, start: Guid, modes: &HashMap<Guid, Guid>) -> Option<Resolved> {
        let mut at = start;
        let mut default = true;
        for _ in 0..MAX_ALIAS_STEPS {
            let variable = self.variables.get(&at)?;
            let first = self.sets.get(&variable.set)?.modes.first()?.0;
            let mode = modes.get(&variable.set).copied().unwrap_or(first);
            let value = match variable.values.get(&mode) {
                Some(v) => {
                    default &= mode == first;
                    v
                }
                None => variable.values.get(&first)?,
            };
            match value {
                Stored::Literal(literal) => return Some(Resolved { literal: literal.clone(), variable: default.then_some(start) }),
                Stored::Alias(next) => at = *next,
            }
        }
        None
    }

    /// Token of `variable` that fits a use of the given type.
    fn token_for(&self, variable: Guid, kind: &str) -> Option<String> {
        let v = self.variables.get(&variable).filter(|v| !v.name.is_empty())?;
        let fits = |t: &&&str| **t == kind || (**t == "dimension" && DIMENSION_TYPES.contains(&kind));
        let found = v.types.iter().find(fits)?;
        Some(if v.types.len() == 1 { v.name.clone() } else { format!("{}.{found}", v.name) })
    }

    /// Token for a paint bound to a color variable.
    pub fn color_token(&self, variable: Guid) -> Option<String> {
        self.token_for(variable, "color")
    }

    /// Tokens for the numbers and texts of a node that are bound to variables.
    pub fn applied(&self, doc: &Doc, view: &View, modes: &HashMap<Guid, Guid>) -> Map<String, Json> {
        let mut out = Map::new();
        for (field, variable) in bindings(doc, view.get("variableConsumptionMap")) {
            let Some(kind) = field_type(field) else { continue };
            if self.resolve(variable, modes).and_then(|r| r.variable).is_none() {
                continue;
            }
            let Some(token) = self.token_for(variable, kind) else { continue };
            let mut attributes = BINDINGS.iter().find(|(f, _)| *f == field).map_or(&[][..], |(_, a)| a);
            // The two spacings swap places with the direction of the layout.
            let vertical = view.str("stackMode") == Some("VERTICAL");
            match (field, vertical) {
                ("STACK_SPACING", true) | ("STACK_COUNTER_SPACING", false) => attributes = &["rowGap"],
                ("STACK_SPACING", false) | ("STACK_COUNTER_SPACING", true) => attributes = &["columnGap"],
                _ => {}
            }
            for a in attributes {
                out.insert((*a).to_owned(), token.clone().into());
            }
        }
        out
    }

    /// Number of a node field, taken from its variable when the field is bound.
    pub fn number(&self, doc: &Doc, view: &View, field: &str, modes: &HashMap<Guid, Guid>) -> Option<f64> {
        let bound = bindings(doc, view.get("variableConsumptionMap")).into_iter().find(|(f, _)| *f == field)?;
        match self.resolve(bound.1, modes)?.literal {
            Literal::Number(n) => Some(n),
            _ => None,
        }
    }

    /// Contents of `tokens.json` and `tokens-status.json`.
    pub fn export(&self) -> Result<Option<(Json, Json)>> {
        if self.count() == 0 {
            return Ok(None);
        }
        // Every mode repeats every variable of its set, with the description.
        let mut size = self.shadows_size;
        let mut file = Map::new();
        let (mut order, mut themes) = (Vec::new(), Vec::new());
        let (mut active_sets, mut active_themes) = (Vec::new(), Vec::new());
        // "/" separates groups in the names of sets and themes.
        let plain = |s: &str| {
            let s = s.replace('/', "-");
            let s = s.trim();
            if s.is_empty() || s.starts_with('$') { format!("Set {s}") } else { s.to_owned() }
        };
        let mut groups = HashMap::new();
        for guid in &self.set_order {
            let Some(set) = self.sets.get(guid) else { continue };
            let members: Vec<_> = self.order.iter().filter_map(|v| self.variables.get(v)).filter(|v| v.set == *guid && !v.name.is_empty()).collect();
            if members.is_empty() {
                continue;
            }
            let group = unique(&mut groups, plain(&set.name));
            let mut names = HashMap::new();
            for (i, (mode, name)) in set.modes.iter().enumerate() {
                let name = unique(&mut names, plain(name));
                let set_name = format!("{group}/{name}");
                let mut tokens = Json::Object(Map::new());
                for v in &members {
                    for kind in &v.types {
                        size.grow(FRAME + v.name.len() + kind.len())?;
                        size.add(&v.description, 1)?;
                        let value = v.values.get(mode).or_else(|| v.values.get(&set.modes[0].0));
                        let Some(value) = value.and_then(|s| self.token_value(s, kind, *mode, *guid)) else { continue };
                        let path = if v.types.len() == 1 { v.name.clone() } else { format!("{}.{kind}", v.name) };
                        size.add(&value, 1)?;
                        let made = insert(&mut tokens, &path, json!({ "$value": value, "$type": kind, "$description": v.description }));
                        size.grow(made * NEW_GROUP)?;
                    }
                }
                let theme = format!("{group}/{name}");
                themes.push(json!({
                    "name": name, "group": group, "description": "", "isSource": false,
                    "selectedTokenSets": { set_name.clone(): "enabled" }
                }));
                size.grow(NEW_GROUP)?;
                size.add(&set_name, 6)?;
                if i == 0 {
                    active_sets.push(set_name.clone());
                    active_themes.push(theme);
                }
                order.push(set_name.clone());
                file.insert(set_name, tokens);
            }
        }
        if !self.shadows.is_empty() {
            let group = unique(&mut groups, "Figma styles".to_owned());
            let set_name = format!("{group}/Effects");
            let mut tokens = Json::Object(Map::new());
            for (name, value, description) in &self.shadows {
                let made = insert(&mut tokens, name, json!({ "$value": value, "$type": "shadow", "$description": description }));
                size.grow(made * NEW_GROUP)?;
            }
            themes.push(json!({
                "name": "Effects", "group": group, "description": "", "isSource": false,
                "selectedTokenSets": { set_name.clone(): "enabled" }
            }));
            active_sets.push(set_name.clone());
            active_themes.push(set_name.clone());
            order.push(set_name.clone());
            file.insert(set_name, tokens);
        }
        let status = json!({ "activeThemes": active_themes, "activeSets": active_sets });
        file.insert("$themes".into(), themes.into());
        file.insert("$metadata".into(), json!({ "tokenSetOrder": order, "activeThemes": active_themes, "activeSets": active_sets }));
        Ok(Some((Json::Object(file), status)))
    }

    /// Font families in the variables of every mode, also of those that no layer uses now.
    pub fn font_families(&self) -> impl Iterator<Item = &str> {
        let families = self.variables.values().filter(|v| v.types.contains(&"fontFamilies"));
        families.flat_map(|v| v.values.values()).filter_map(|value| match value {
            Stored::Literal(Literal::Text(name)) => Some(name.as_str()),
            _ => None,
        })
    }

    fn token_value(&self, stored: &Stored, kind: &str, mode: Guid, set: Guid) -> Option<Json> {
        if let Stored::Alias(target) = stored
            && let Some(name) = self.token_for(*target, kind)
        {
            return Some(format!("{{{name}}}").into());
        }
        // No token can stand for the target: write the value it has now.
        let literal = match stored {
            Stored::Literal(l) => l.clone(),
            Stored::Alias(target) => self.resolve(*target, &HashMap::from([(set, mode)]))?.literal,
        };
        Some(match (literal, kind) {
            (Literal::Color(c), "color") => color_text(c).into(),
            (Literal::Number(n), "opacity") => num_text((n / 100.0).clamp(0.0, 1.0)).into(),
            (Literal::Number(n), "fontWeights") => num_text((n / 100.0).round().clamp(1.0, 9.0) * 100.0).into(),
            (Literal::Number(n), _) => num_text(n).into(),
            // Penpot finds the font by this name when it applies the token.
            (Literal::Text(t), "fontFamilies") if !t.trim().is_empty() => json!([font(&t, "", None, None).family]),
            (Literal::Text(t), "fontWeights") => t.into(),
            (Literal::Text(t), _) if !t.trim().is_empty() => t.into(),
            _ => return None,
        })
    }
}

fn stored(doc: &Doc, v: &Value) -> Option<Stored> {
    if let Some(alias) = v.get("alias") {
        return doc.asset(alias).map(Stored::Alias);
    }
    let literal = if let Some(c) = v.get("colorValue") {
        Literal::Color(read_color(c)?)
    } else if let Some(n) = v.num("floatValue") {
        Literal::Number(n)
    } else if let Some(t) = v.str("textValue") {
        Literal::Text(t.to_owned())
    } else {
        Literal::Bool(v.bool("boolValue")?)
    };
    Some(Stored::Literal(literal))
}

/// Bound fields of a node with the variable each one points to.
pub fn bindings<'v>(doc: &Doc, map: Option<&'v Value>) -> Vec<(&'v str, Guid)> {
    let entries = map.map_or(&[][..], |m| m.items("entries"));
    let read = |e: &'v Value| {
        let variable = doc.asset(e.path(&["variableData", "value", "alias"])?)?;
        Some((e.str("variableField")?, variable))
    };
    entries.iter().filter_map(read).collect()
}

/// Modes that apply below a layer.
pub fn enter_modes(doc: &Doc, modes: &Modes, view: &View) -> Modes {
    let entries = view.get("variableModeBySetMap").map_or(&[][..], |m| m.items("entries"));
    if entries.is_empty() {
        return modes.clone();
    }
    let mut next = HashMap::clone(modes);
    for e in entries {
        if let (Some(set), Some(mode)) = (e.get("variableSetID").and_then(|r| doc.asset(r)), guid_of(e, "variableModeID")) {
            next.insert(set, mode);
        }
    }
    Rc::new(next)
}

/// Adds a number to names that are taken. `taken` keeps the last number of each, so that
/// thousands of equal names do not take forever.
fn unique(taken: &mut HashMap<String, usize>, base: String) -> String {
    let mut n = taken.get(&base).copied().unwrap_or(1);
    let mut name = base.clone();
    while taken.contains_key(&name) {
        n += 1;
        name = format!("{base} {n}");
    }
    taken.insert(base, n);
    taken.entry(name.clone()).or_insert(1);
    name
}

/// Puts a token into its groups and returns how many of them are new.
fn insert(tree: &mut Json, path: &str, token: Json) -> usize {
    let mut at = tree;
    let mut made = 0usize;
    for part in path.split('.') {
        let Json::Object(map) = at else { return 0 };
        at = map.entry(part).or_insert_with(|| {
            made += 1;
            Json::Object(Map::new())
        });
    }
    *at = token;
    // The last one is the token itself.
    made.saturating_sub(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_names_follow_penpot_rules() {
        assert_eq!(token_name("Color / Brand/500"), "Color.Brand.500");
        assert_eq!(token_name("$size/(big) one"), "Ssize.big-one");
        assert_eq!(token_name("///"), "unnamed");
        assert_eq!(token_name("spacing.x..y."), "spacing.x.y");
        let deep = token_name(&"a/".repeat(100_000));
        assert_eq!((deep.len(), deep.matches('.').count()), (MAX_NAME, MAX_GROUPS - 1));
        let cut = token_name(&format!("{}/b", "x".repeat(MAX_NAME - 1)));
        assert_eq!(cut, "x".repeat(MAX_NAME - 1), "no dot at the end");
    }

    #[test]
    fn equal_names_get_numbers() {
        let mut taken = HashMap::new();
        let names = ["A", "A 2", "A", "A", "B", "A 2"].map(|n| unique(&mut taken, n.to_owned()));
        assert_eq!(names, ["A", "A 2", "A 3", "A 4", "B", "A 2 2"]);
    }

    #[test]
    fn colors_keep_their_alpha() {
        assert_eq!(color_text([1.0, 0.0, 0.0, 1.0]), "#ff0000");
        assert_eq!(color_text([0.0, 0.0, 0.0, 0.25]), "rgba(0, 0, 0, 0.25)");
    }
}
