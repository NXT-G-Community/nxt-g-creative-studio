//! Design tokens of an archive: the DTCG document `tokens.json` and the names in `tokens-status.json`.
//!
//! In a file the library is a tree of ordered maps (`penpot/tokens-lib`). Set groups carry the key prefix `G-`, sets
//! the prefix `S-`; themes are grouped by name. The order of the sets decides which token wins.
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::fault::{Fault, Outcome};
use super::schema;
use super::transit::Transit;

const HIDDEN_THEME: &str = "__PENPOT__HIDDEN__TOKEN__THEME__";

/// Penpot type and its name in DTCG files.
const TYPES: &[(&str, &str)] = &[
    ("boolean", "boolean"),
    ("border-radius", "borderRadius"),
    ("color", "color"),
    ("dimensions", "dimension"),
    ("font-family", "fontFamilies"),
    ("font-size", "fontSizes"),
    ("font-weight", "fontWeights"),
    ("letter-spacing", "letterSpacing"),
    ("number", "number"),
    ("opacity", "opacity"),
    ("other", "other"),
    ("rotation", "rotation"),
    ("shadow", "shadow"),
    ("sizing", "sizing"),
    ("spacing", "spacing"),
    ("string", "string"),
    ("stroke-width", "borderWidth"),
    ("text-case", "textCase"),
    ("text-decoration", "textDecoration"),
    ("typography", "typography"),
    // Older names, only read.
    ("font-weight", "fontWeight"),
    ("font-size", "fontSize"),
    ("font-family", "fontFamily"),
    ("shadow", "boxShadow"),
];
/// Parts of a typography token; the line height is no token type of its own.
const TYPOGRAPHY: &[(&str, &str)] = &[
    ("font-family", "fontFamilies"),
    ("font-size", "fontSizes"),
    ("font-weight", "fontWeights"),
    ("letter-spacing", "letterSpacing"),
    ("line-height", "lineHeights"),
    ("text-case", "textCase"),
    ("text-decoration", "textDecoration"),
    ("font-family", "fontFamily"),
    ("font-size", "fontSize"),
    ("font-weight", "fontWeight"),
    ("line-height", "lineHeight"),
];
const SHADOW: &[(&str, &str)] = &[
    ("offset-x", "offsetX"),
    ("offset-y", "offsetY"),
    ("blur", "blur"),
    ("spread", "spread"),
    ("color", "color"),
    ("inset", "inset"),
    ("offset-x", "x"),
    ("offset-y", "y"),
];

fn exported<'a>(names: &[(&str, &'a str)], name: &str) -> Option<&'a str> {
    names.iter().find(|(own, _)| *own == name).map(|(_, foreign)| *foreign)
}

fn imported<'a>(names: &[(&'a str, &str)], name: &str) -> Option<&'a str> {
    names.iter().find(|(_, foreign)| *foreign == name).map(|(own, _)| *own)
}

// --- reading the library

/// Entries of an `ordered-map` (key-value pairs) or of a plain map.
fn ordered(value: &Transit) -> Vec<(&str, &Transit)> {
    match value {
        Transit::Tagged(tag, inner) if tag == "ordered-map" => inner
            .items()
            .into_iter()
            .flatten()
            .filter_map(|pair| match pair.items().map(Vec::as_slice) {
                Some([key, value]) => Some((key.as_name()?, value)),
                _ => None,
            })
            .collect(),
        _ => value.entries().into_iter().flatten().filter_map(|(key, value)| Some((key.as_name()?, value))).collect(),
    }
}

fn text<'a>(value: &'a Transit, key: &str) -> &'a str {
    value.get(key).and_then(Transit::as_str).unwrap_or_default()
}

fn names(value: Option<&Transit>) -> impl Iterator<Item = &str> {
    value.and_then(Transit::items).into_iter().flatten().filter_map(Transit::as_str)
}

/// Every set in the order of the library.
fn sets(library: &Transit) -> Vec<&Transit> {
    fn collect<'a>(node: &'a Transit, found: &mut Vec<&'a Transit>) {
        for (_, child) in ordered(node) {
            if child.tag() == Some("penpot/token-set") { found.push(child) } else { collect(child, found) }
        }
    }
    let mut found = Vec::new();
    if let Some(tree) = library.get("sets") {
        collect(tree, &mut found);
    }
    found
}

/// Every theme, also the hidden one that holds the sets which are active without a theme.
fn themes(library: &Transit) -> Vec<&Transit> {
    let groups = library.get("themes").map(ordered).unwrap_or_default();
    groups.into_iter().flat_map(|(_, group)| ordered(group)).map(|(_, theme)| theme).collect()
}

fn theme_path(theme: &Transit) -> String {
    format!("{}/{}", text(theme, "group"), text(theme, "name"))
}

fn is_hidden(theme: &Transit) -> bool {
    text(theme, "group").is_empty() && text(theme, "name") == HIDDEN_THEME
}

#[derive(Default)]
pub struct Counts {
    pub tokens: i64,
    pub sets: i64,
    pub themes: i64,
}

pub fn counts(library: &Transit) -> Counts {
    let sets = sets(library);
    let tokens: usize = sets.iter().filter_map(|set| set.get("tokens")).map(|tokens| ordered(tokens).len()).sum();
    let themes = themes(library).into_iter().filter(|theme| !is_hidden(theme)).count();
    Counts { tokens: tokens as i64, sets: sets.len() as i64, themes: themes as i64 }
}

// --- DTCG

/// `None` for a library without sets and themes.
pub fn export(library: &Transit) -> Option<Value> {
    let (sets, themes) = (sets(library), themes(library));
    let visible: Vec<&&Transit> = themes.iter().filter(|theme| !is_hidden(theme)).collect();
    if sets.is_empty() && visible.is_empty() {
        return None;
    }
    let active: Vec<&str> = names(library.get("active-themes")).collect();
    let mut active_sets: Vec<&str> = Vec::new();
    for theme in themes.iter().filter(|theme| active.contains(&theme_path(theme).as_str())) {
        for name in names(theme.get("sets")) {
            if !active_sets.contains(&name) {
                active_sets.push(name);
            }
        }
    }
    let hidden = format!("/{HIDDEN_THEME}");
    let mut document = Map::new();
    for set in &sets {
        document.insert(text(set, "name").to_owned(), token_tree(set));
    }
    document.insert("$themes".into(), visible.iter().map(|theme| export_theme(theme)).collect());
    document.insert(
        "$metadata".into(),
        json!({
            "tokenSetOrder": sets.iter().map(|set| text(set, "name")).collect::<Vec<_>>(),
            "activeThemes": active.iter().filter(|path| **path != hidden).collect::<Vec<_>>(),
            "activeSets": active_sets,
        }),
    );
    Some(Value::Object(document))
}

fn export_theme(theme: &Transit) -> Value {
    let mut entry = Map::new();
    let fields =
        [("id", "external-id"), ("name", "name"), ("group", "group"), ("description", "description"), ("isSource", "is-source")];
    for (foreign, own) in fields {
        if let Some(value) = theme.get_some(own) {
            entry.insert(foreign.into(), schema::encode(value));
        }
    }
    let sets: Map<String, Value> = names(theme.get("sets")).map(|name| (name.to_owned(), json!("enabled"))).collect();
    entry.insert("selectedTokenSets".into(), Value::Object(sets));
    Value::Object(entry)
}

/// Tokens nested by the parts of their dotted names.
fn token_tree(set: &Transit) -> Value {
    let mut root = json!({});
    for (name, token) in set.get("tokens").map(ordered).unwrap_or_default() {
        let parts: Vec<&str> = name.split('.').map(str::trim).filter(|part| !part.is_empty()).collect();
        let Some((last, groups)) = parts.split_last() else { continue };
        let mut node = &mut root;
        for group in groups {
            // Indexing an object adds a missing key.
            node = &mut node[*group];
            if !node.is_object() {
                *node = json!({});
            }
        }
        let Value::Object(token) = export_token(token) else { continue };
        // A token may have the name of a group; then its fields join the group.
        match &mut node[*last] {
            Value::Object(entry) => entry.extend(token),
            other => *other = Value::Object(token),
        }
    }
    root
}

fn export_token(token: &Transit) -> Value {
    let kind = token.get("type").and_then(Transit::as_name).unwrap_or_default();
    let value = token.get("value").unwrap_or(&Transit::Nil);
    let part = |value: &Transit, fields: &[(&str, &str)]| match value.entries() {
        Some(entries) => entries
            .iter()
            .filter_map(|(key, value)| Some((exported(fields, key.as_name()?)?.to_owned(), schema::encode(value))))
            .collect::<Map<_, _>>()
            .into(),
        None => schema::encode(value),
    };
    let value = match (kind, value.items()) {
        ("typography", _) => part(value, TYPOGRAPHY),
        ("shadow", Some(shadows)) => shadows.iter().map(|shadow| part(shadow, SHADOW)).collect(),
        _ => schema::encode(value),
    };
    let mut entry = Map::new();
    entry.insert("$value".into(), value);
    entry.insert("$type".into(), Value::from(exported(TYPES, kind).unwrap_or(kind)));
    if let Some(description) = token.get_some("description") {
        entry.insert("$description".into(), schema::encode(description));
    }
    Value::Object(entry)
}

fn invalid(text: impl std::fmt::Display) -> Fault {
    schema::invalid(format!("design tokens: {text}"))
}

fn split(name: &str) -> impl Iterator<Item = &str> {
    name.split('/').map(str::trim).filter(|part| !part.is_empty())
}

fn normalize(name: &str) -> String {
    split(name).collect::<Vec<_>>().join("/")
}

fn string_list(value: Option<&Value>) -> Vec<&str> {
    value.and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect()
}

fn ordered_map(entries: Vec<(String, Transit)>) -> Transit {
    let pairs = entries.into_iter().map(|(key, value)| Transit::Vector(vec![Transit::Str(key), value]));
    Transit::tagged("ordered-map", Transit::Vector(pairs.collect()))
}

pub fn import(document: &Value) -> Outcome<Transit> {
    let document = document.as_object().ok_or_else(|| invalid("the document is no object"))?;
    let metadata = document.get("$metadata");
    let sources: Vec<(String, &Value)> =
        document.iter().filter(|(name, _)| !name.starts_with('$')).map(|(name, set)| (normalize(name), set)).collect();

    let mut order: Vec<String> = Vec::new();
    let listed = string_list(metadata.and_then(|metadata| metadata.get("tokenSetOrder"))).into_iter().map(normalize);
    for name in listed.chain(sources.iter().map(|(name, _)| name.clone())) {
        if !name.is_empty() && !order.contains(&name) && sources.iter().any(|(known, _)| *known == name) {
            order.push(name);
        }
    }

    let mut tree: Vec<Node> = Vec::new();
    for name in &order {
        let Some((_, source)) = sources.iter().find(|(known, _)| known == name) else { continue };
        let mut tokens = Vec::new();
        flatten(source, "", None, &mut tokens, 0)?;
        let set = Transit::map([
            ("id", Transit::Uuid(Uuid::new_v4())),
            ("name", Transit::str(name.as_str())),
            ("description", Transit::str("")),
            ("modified-at", Transit::now()),
            ("tokens", ordered_map(tokens)),
        ]);
        insert(&mut tree, name, Transit::tagged("penpot/token-set", set));
    }

    let known = |name: &String| order.contains(name);
    let active_sets = string_list(metadata.and_then(|metadata| metadata.get("activeSets")));
    let hidden = theme(Uuid::nil(), HIDDEN_THEME, "", "", false, active_sets.into_iter().map(normalize).filter(known));
    let mut groups: Vec<(String, Vec<(String, Transit)>)> = vec![(String::new(), vec![(HIDDEN_THEME.into(), hidden)])];
    for source in document.get("$themes").and_then(Value::as_array).into_iter().flatten() {
        let field = |key: &str| source.get(key).and_then(Value::as_str).unwrap_or_default();
        let (name, group, external) = (field("name").trim(), field("group").trim(), field("id"));
        if name.is_empty() {
            return Err(invalid("a theme has no name"));
        }
        let id = Uuid::parse_str(external).ok().filter(|id| !id.is_nil()).unwrap_or_else(Uuid::new_v4);
        let fallback = id.to_string();
        let external = if external.is_empty() { &fallback } else { external };
        let is_source = ["isSource", "is-source"].iter().any(|key| source.get(key).and_then(Value::as_bool) == Some(true));
        let selected = source.get("selectedTokenSets").and_then(Value::as_object);
        let selected = selected.into_iter().flat_map(|sets| sets.keys().map(|name| normalize(name))).filter(known);
        let entry = (name.to_owned(), theme(id, name, group, external, is_source, selected));
        match groups.iter_mut().find(|(known, _)| known == group) {
            Some((_, themes)) => {
                themes.retain(|(known, _)| known != name);
                themes.push(entry);
            }
            None => groups.push((group.to_owned(), vec![entry])),
        }
    }

    // One active theme per group; without one the sets of the hidden theme are active.
    let hidden_path = format!("/{HIDDEN_THEME}");
    let mut active: Vec<(String, String)> = Vec::new();
    for path in string_list(metadata.and_then(|metadata| metadata.get("activeThemes"))) {
        for (group, themes) in &groups {
            if themes.iter().any(|(_, theme)| theme_path(theme) == path) {
                active.retain(|(known, _)| known != group);
                active.push((group.clone(), path.to_owned()));
            }
        }
    }
    if active.is_empty() {
        active.push((String::new(), hidden_path));
    }

    let themes = groups.into_iter().map(|(group, themes)| (group, ordered_map(themes))).collect();
    Ok(Transit::tagged(
        "penpot/tokens-lib",
        Transit::map([
            ("sets", tree_value(tree)),
            ("themes", ordered_map(themes)),
            ("active-themes", Transit::set_of(active.into_iter().map(|(_, path)| path))),
        ]),
    ))
}

fn theme(
    id: Uuid,
    name: &str,
    group: &str,
    external: &str,
    is_source: bool,
    sets: impl Iterator<Item = String>,
) -> Transit {
    let mut unique: Vec<String> = sets.collect();
    unique.sort();
    unique.dedup();
    let fields = Transit::map([
        ("id", Transit::Uuid(id)),
        ("name", Transit::str(name)),
        ("group", Transit::str(group)),
        ("description", Transit::str("")),
        ("is-source", Transit::Bool(is_source)),
        ("external-id", Transit::str(external)),
        ("modified-at", Transit::now()),
        ("sets", Transit::set_of(unique)),
    ]);
    Transit::tagged("penpot/token-theme", fields)
}

enum Node {
    Set(String, Transit),
    Group(String, Vec<Node>),
}

/// Adds a set below the groups in its name.
fn insert(tree: &mut Vec<Node>, name: &str, set: Transit) {
    let parts: Vec<&str> = split(name).collect();
    let Some((last, groups)) = parts.split_last() else { return };
    let mut level = tree;
    for group in groups {
        let found = level.iter().position(|node| matches!(node, Node::Group(known, _) if known == group));
        let index = found.unwrap_or_else(|| {
            level.push(Node::Group((*group).to_owned(), Vec::new()));
            level.len() - 1
        });
        let Node::Group(_, children) = &mut level[index] else { return };
        level = children;
    }
    level.push(Node::Set((*last).to_owned(), set));
}

fn tree_value(nodes: Vec<Node>) -> Transit {
    let entries = nodes.into_iter().map(|node| match node {
        Node::Set(name, set) => (format!("S-{name}"), set),
        Node::Group(name, children) => (format!("G-{name}"), tree_value(children)),
    });
    ordered_map(entries.collect())
}

/// Collects the tokens below `node`. A group may give its type to the tokens inside.
fn flatten(
    node: &Value,
    path: &str,
    inherited: Option<&str>,
    tokens: &mut Vec<(String, Transit)>,
    depth: usize,
) -> Outcome<()> {
    if depth > 100 {
        return Err(invalid("the groups are nested too deep"));
    }
    for (name, child) in node.as_object().into_iter().flatten() {
        let Some(fields) = child.as_object() else { continue };
        let path = if path.is_empty() { name.clone() } else { format!("{path}.{name}") };
        let kind = fields.get("$type").and_then(Value::as_str).or(inherited);
        let Some(value) = fields.get("$value") else {
            flatten(child, &path, kind, tokens, depth + 1)?;
            continue;
        };
        // Tokens of an unknown type are skipped, as in Penpot.
        let Some(kind) = kind.and_then(|kind| imported(TYPES, kind)) else { continue };
        let valid = |part: &str| !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || "$_-".contains(c));
        if path.starts_with('$') || !path.split('.').all(valid) {
            return Err(invalid(format!("'{}' is no valid token name", schema::clip(&path))));
        }
        let token = Transit::map([
            ("id", Transit::Uuid(Uuid::new_v4())),
            ("name", Transit::str(path.as_str())),
            ("type", Transit::kw(kind)),
            ("value", import_value(kind, value)?),
            ("description", Transit::str(fields.get("$description").and_then(Value::as_str).unwrap_or_default())),
            ("modified-at", Transit::now()),
        ]);
        tokens.retain(|(known, _)| *known != path);
        tokens.push((path, Transit::tagged("penpot/token", token)));
    }
    Ok(())
}

fn import_value(kind: &str, value: &Value) -> Outcome<Transit> {
    let plain = |value: &Value| schema::decode(&schema::Rule::Keep, value);
    match (kind, value) {
        ("font-family", Value::String(families)) => Ok(font_families(families)),
        ("typography", Value::Object(parts)) => {
            let mut result = Transit::Map(Vec::new());
            for (name, value) in parts {
                let Some(own) = imported(TYPOGRAPHY, name) else { continue };
                let value = match (own, value) {
                    ("font-family", Value::String(families)) => font_families(families),
                    _ => plain(value)?,
                };
                result.set(own, value);
            }
            Ok(result)
        }
        ("shadow", Value::Object(_)) => Ok(Transit::Vector(vec![import_shadow(value)?])),
        ("shadow", Value::Array(shadows)) => {
            Ok(Transit::Vector(shadows.iter().map(import_shadow).collect::<Outcome<Vec<_>>>()?))
        }
        _ => plain(value),
    }
}

fn font_families(text: &str) -> Transit {
    Transit::vector(text.split(',').map(str::trim).filter(|family| !family.is_empty()))
}

fn import_shadow(value: &Value) -> Outcome<Transit> {
    let Value::Object(parts) = value else { return schema::decode(&schema::Rule::Keep, value) };
    let mut shadow = Transit::Map(Vec::new());
    for (name, value) in parts {
        if let Some(own) = imported(SHADOW, name) {
            shadow.set(own, schema::decode(&schema::Rule::Keep, value)?);
        }
    }
    let inset = match parts.get("inset") {
        Some(Value::Bool(inset)) => *inset,
        Some(Value::String(inset)) if inset == "true" || inset == "false" => inset == "true",
        _ => parts.get("type").and_then(Value::as_str) == Some("innerShadow"),
    };
    shadow.set("inset", inset);
    Ok(shadow)
}

// --- status

fn status(theme_ids: Vec<Transit>, set_ids: Vec<Transit>) -> Transit {
    let fields = [("active-theme-ids", Transit::Set(theme_ids)), ("active-set-ids", Transit::Set(set_ids))];
    Transit::tagged("penpot/tokens-status", Transit::map(fields))
}

fn ids<'a>(entries: impl Iterator<Item = &'a Transit>) -> Vec<Transit> {
    entries.filter_map(|entry| entry.get("id").cloned()).collect()
}

/// `tokens-status.json`: names instead of ids, because an import gives new ids to the sets.
pub fn export_status(status: &Transit, library: Option<&Transit>) -> Value {
    let Some(library) = library else { return json!({"activeThemes": [], "activeSets": []}) };
    let active = |key: &str, id: Option<&Transit>| {
        id.is_some_and(|id| status.get(key).and_then(Transit::items).is_some_and(|ids| ids.contains(id)))
    };
    let themes = themes(library).into_iter().filter(|theme| active("active-theme-ids", theme.get("id")));
    let sets = sets(library).into_iter().filter(|set| active("active-set-ids", set.get("id")));
    json!({
        "activeThemes": themes.map(theme_path).collect::<Vec<_>>(),
        "activeSets": sets.map(|set| text(set, "name")).collect::<Vec<_>>(),
    })
}

pub fn import_status(document: &Value, library: Option<&Transit>) -> Transit {
    let Some(library) = library else { return status(Vec::new(), Vec::new()) };
    let (paths, set_names) = (string_list(document.get("activeThemes")), string_list(document.get("activeSets")));
    status(
        ids(themes(library).into_iter().filter(|theme| paths.contains(&theme_path(theme).as_str()))),
        ids(sets(library).into_iter().filter(|set| set_names.contains(&text(set, "name")))),
    )
}

/// The status that older files keep inside the library (migration `0027-separate-tokens-status`).
pub fn status_from_library(library: &Transit) -> Transit {
    let active: Vec<&str> = names(library.get("active-themes")).collect();
    let active: Vec<&Transit> =
        themes(library).into_iter().filter(|theme| active.contains(&theme_path(theme).as_str())).collect();
    let set_names: Vec<&str> = active.iter().flat_map(|theme| names(theme.get("sets"))).collect();
    status(
        ids(active.iter().copied().filter(|theme| !is_hidden(theme))),
        ids(sets(library).into_iter().filter(|set| set_names.contains(&text(set, "name")))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn document() -> Value {
        json!({
            "global": {"color": {"$type": "color", "red": {"$value": "#f00"}, "blue": {"$value": "{color.red}"}}},
            "theme/dark": {
                "card": {"$value": [{"offsetX": "1", "offsetY": "2", "blur": "3", "spread": "0", "color": "#000", "inset": true}],
                         "$type": "shadow", "$description": "depth"},
                "body": {"$value": {"fontFamilies": ["Inter", "sans"], "lineHeights": "1.2"}, "$type": "typography"},
                "odd": {"$value": 1, "$type": "unknown"}
            },
            "$themes": [{"id": "ext", "name": "Dark", "group": "Mode", "description": "", "isSource": false,
                         "selectedTokenSets": {"theme/dark": "enabled", "missing": "enabled"}}],
            "$metadata": {"tokenSetOrder": ["theme/dark", "global"], "activeThemes": ["Mode/Dark"], "activeSets": ["global"]}
        })
    }

    #[test]
    fn round_trip() {
        let library = import(&document()).expect("import");
        let written = export(&library).expect("export");
        assert_eq!(written["$metadata"]["tokenSetOrder"], json!(["theme/dark", "global"]));
        assert_eq!(written["$metadata"]["activeThemes"], json!(["Mode/Dark"]));
        assert_eq!(written["global"]["color"]["blue"], json!({"$value": "{color.red}", "$type": "color", "$description": ""}));
        assert_eq!(written["theme/dark"]["card"], document()["theme/dark"]["card"]);
        assert_eq!(written["theme/dark"]["body"]["$value"], document()["theme/dark"]["body"]["$value"]);
        assert!(written["theme/dark"].get("odd").is_none());
        assert_eq!(written["$themes"][0]["selectedTokenSets"], json!({"theme/dark": "enabled"}));
        assert_eq!(written["$themes"][0]["id"], json!("ext"));
        let counts = counts(&library);
        assert_eq!((counts.tokens, counts.sets, counts.themes), (4, 2, 1));
        let again = export(&import(&written).expect("second import")).expect("second export");
        assert_eq!(again, written);
    }

    #[test]
    fn status_uses_names() {
        let library = import(&document()).expect("import");
        let status = status_from_library(&library);
        let written = export_status(&status, Some(&library));
        assert_eq!(written, json!({"activeThemes": ["Mode/Dark"], "activeSets": ["theme/dark"]}));
        assert_eq!(import_status(&written, Some(&library)), status);
        assert_eq!(export_status(&status, None), json!({"activeThemes": [], "activeSets": []}));
    }

    #[test]
    fn empty_and_invalid_documents() {
        assert!(export(&import(&json!({})).expect("empty")).is_none());
        assert!(import(&json!({"set": {"bad name": {"$value": 1, "$type": "number"}}})).is_err());
        assert!(import(&json!([])).is_err());
    }
}
