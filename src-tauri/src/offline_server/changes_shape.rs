// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not
// distributed with this file, You can obtain one at http://mozilla.org/MPL/2.0/. Copyright (c) KALEIDOS SUBSIDIARY SL
// Rewritten in Rust after Penpot 2.20.0, common/src/app/common/types/{container,component,text,token}.cljc.

//! Changes of a single shape: attributes with the "touched" logic of component copies, and the forms of incoming
//! values (`common/types/container.cljc`, `component.cljc`, `text.cljc` and `token.cljc` of Penpot 2.20.0).

use std::collections::BTreeSet;

use super::super::transit::Transit;
use super::geom::{Point, plus};
use super::path;

/// Attributes that every shape has, also when they are nil. All others disappear when they are removed.
const RECORD_FIELDS: [&str; 16] = [
    "id", "name", "type", "x", "y", "width", "height", "rotation", "selrect", "points", "transform",
    "transform-inverse", "parent-id", "frame-id", "flip-x", "flip-y",
];

/// Attributes with a keyword as value, for changes that come from the JSON API.
const KEYWORD_ATTRS: [&str; 24] = [
    "type", "blend-mode", "constraints-h", "constraints-v", "grow-type", "bool-type", "layout", "layout-flex-dir",
    "layout-gap-type", "layout-wrap-type", "layout-padding-type", "layout-align-items", "layout-align-content",
    "layout-justify-items", "layout-justify-content", "layout-grid-dir", "layout-item-margin-type",
    "layout-item-h-sizing", "layout-item-v-sizing", "layout-item-align-self", "grid-type", "object-type", "fix",
    "variant-error-kind",
];

const UUID_ATTRS: [&str; 8] =
    ["id", "parent-id", "frame-id", "component-id", "component-file", "shape-ref", "variant-id", "main-instance-id"];

const TOKEN_ATTRS: [&str; 39] = [
    "x", "y", "r1", "r2", "r3", "r4", "fill", "stroke-color", "width", "height", "layout-item-min-w",
    "layout-item-max-w", "layout-item-min-h", "layout-item-max-h", "row-gap", "column-gap", "p1", "p2", "p3", "p4",
    "m1", "m2", "m3", "m4", "stroke-width-top", "stroke-width-right", "stroke-width-bottom", "stroke-width-left",
    "line-height", "rotation", "opacity", "shadow", "font-family", "font-size", "font-weight", "letter-spacing",
    "text-case", "text-decoration", "typography",
];

const TOKEN_ATTRS_IN_TEXT: [&str; 9] = [
    "fill", "line-height", "font-family", "font-size", "font-weight", "letter-spacing", "text-case",
    "text-decoration", "typography",
];

/// Attributes of text nodes that count as a difference, with their default values.
const TEXT_ATTRS: [(&str, Option<&str>); 13] = [
    ("typography-ref-id", None),
    ("typography-ref-file", None),
    ("font-id", Some("sourcesanspro")),
    ("font-family", Some("sourcesanspro")),
    ("font-variant-id", Some("regular")),
    ("font-size", Some("14")),
    ("font-weight", Some("400")),
    ("font-style", Some("normal")),
    ("line-height", Some("1.2")),
    ("letter-spacing", Some("0")),
    ("text-decoration", Some("none")),
    ("text-transform", Some("none")),
    ("fills", None),
];

#[derive(Clone, Copy, Default)]
pub struct Ignore {
    pub touched: bool,
    pub geometry: bool,
}

impl Ignore {
    pub fn read(operation: &Transit) -> Self {
        Self { touched: truthy(operation, "ignore-touched"), geometry: truthy(operation, "ignore-geometry") }
    }
}

pub fn truthy(value: &Transit, key: &str) -> bool {
    value.get(key).is_some_and(Transit::is_truthy)
}

pub fn is_kind(shape: &Transit, kind: &str) -> bool {
    shape.get("type").is_some_and(|value| value.is_kw(kind))
}

/// Whether the shape belongs to a copy of a component.
pub fn in_copy(shape: &Transit) -> bool {
    shape.get_some("shape-ref").is_some()
}

pub fn remove_attr(shape: &mut Transit, attr: &str) {
    if RECORD_FIELDS.contains(&attr) {
        shape.set(attr, Transit::Nil);
    } else {
        shape.remove(attr);
    }
}

/// `ctk/sync-attrs`: attributes of one group are synchronized with the main component together.
fn sync_group(shape: &Transit, attr: &str) -> Option<&'static str> {
    Some(match attr {
        "name" => "name-group",
        "fills" | "hide-fill-on-export" | "fill-color" | "fill-opacity" => "fill-group",
        "content" if is_kind(shape, "path") => "geometry-group",
        "content" if is_kind(shape, "text") => "content-group",
        "position-data" | "bool-type" | "bool-content" => "content-group",
        "hidden" => "visibility-group",
        "blocked" => "modifiable-group",
        "grow-type" | "font-family" | "font-size" | "font-style" | "font-weight" => "text-font-group",
        "letter-spacing" | "line-height" | "text-align" => "text-display-group",
        "strokes" | "stroke-width" => "stroke-group",
        "r1" | "r2" | "r3" | "r4" => "radius-group",
        "type" | "selrect" | "points" | "locked" | "proportion" | "proportion-lock" | "x" | "y" | "width"
        | "height" | "rotation" | "transform" | "transform-inverse" => "geometry-group",
        "opacity" | "blend-mode" => "layer-effects-group",
        "shadow" => "shadow-group",
        "blur" | "background-blur" => "blur-group",
        "masked-group" => "mask-group",
        "constraints-h" | "constraints-v" | "fixed-scroll" => "constraints-group",
        "exports" => "exports-group",
        "grids" => "grids-group",
        "show-content" => "show-content",
        "layout" => "layout-container",
        "layout-align-content" => "layout-align-content",
        "layout-align-items" => "layout-align-items",
        "layout-flex-dir" => "layout-flex-dir",
        "layout-gap" | "layout-gap-type" => "layout-gap",
        "layout-justify-content" => "layout-justify-content",
        "layout-justify-items" => "layout-justify-items",
        "layout-wrap-type" => "layout-wrap-type",
        "layout-padding" | "layout-padding-type" => "layout-padding",
        "layout-grid-dir" => "layout-grid-dir",
        "layout-grid-rows" => "layout-grid-rows",
        "layout-grid-columns" => "layout-grid-columns",
        "layout-grid-cells" => "layout-grid-cells",
        "layout-item-margin" | "layout-item-margin-type" => "layout-item-margin",
        "layout-item-h-sizing" => "layout-item-h-sizing",
        "layout-item-v-sizing" => "layout-item-v-sizing",
        "layout-item-max-h" => "layout-item-max-h",
        "layout-item-min-h" => "layout-item-min-h",
        "layout-item-max-w" => "layout-item-max-w",
        "layout-item-min-w" => "layout-item-min-w",
        "layout-item-absolute" => "layout-item-absolute",
        "layout-item-z-index" => "layout-item-z-index",
        "layout-item-align-self" => "layout-item-align-self",
        _ => return None,
    })
}

fn same(a: Option<&Transit>, b: Option<&Transit>) -> bool {
    a.unwrap_or(&Transit::Nil).equals(b.unwrap_or(&Transit::Nil))
}

fn items(value: Option<&Transit>) -> &[Transit] {
    value.and_then(Transit::items).map(Vec::as_slice).unwrap_or_default()
}

/// `gsh/close-attrs?`: equal, or nearly equal for numbers and geometry.
fn close_attrs(attr: &str, a: &Transit, b: &Transit, precision: f64) -> bool {
    let close = |a: Option<&Transit>, b: Option<&Transit>| match (a.and_then(Transit::as_f64), b.and_then(Transit::as_f64)) {
        (Some(a), Some(b)) => (a - b).abs() < precision,
        _ => false,
    };
    if a.as_f64().is_some() && b.as_f64().is_some() {
        return close(Some(a), Some(b));
    }
    match attr {
        "selrect" => {
            ["x", "y", "x1", "y1", "x2", "y2", "width", "height"].iter().all(|key| close(a.get(key), b.get(key)))
        }
        "points" | "position-data" => {
            let near = |(a, b): (&Transit, &Transit)| ["x", "y"].iter().all(|key| close(a.get(key), b.get(key)));
            items(Some(a)).iter().zip(items(Some(b))).all(near)
        }
        _ => a.equals(b),
    }
}

fn token_groups(shape: &Transit, tokens: &Transit) -> BTreeSet<&'static str> {
    let old = shape.get("applied-tokens").unwrap_or(&Transit::Nil);
    let changed: Vec<&str> =
        TOKEN_ATTRS.iter().copied().filter(|attr| !same(old.get(attr), tokens.get(attr))).collect();
    let shape_attr = |attr: &'static str| match attr {
        "fill" => "fills",
        "stroke-color" | "stroke-width-top" | "stroke-width-right" | "stroke-width-bottom" | "stroke-width-left" => {
            "strokes"
        }
        other => other,
    };
    let mut groups: BTreeSet<_> = changed.iter().filter_map(|attr| sync_group(shape, shape_attr(attr))).collect();
    let in_text = changed.iter().any(|attr| TOKEN_ATTRS_IN_TEXT.contains(attr));
    if is_kind(shape, "text") && !groups.is_empty() && in_text {
        groups.extend(["content-group", "text-content-attribute"]);
    }
    groups
}

fn text_attr_differs(attr: &str, a: Option<&Transit>, b: Option<&Transit>) -> bool {
    let Some((_, default)) = TEXT_ATTRS.iter().find(|(name, _)| *name == attr) else { return false };
    let normal = |value: Option<&Transit>| {
        let value = match value? {
            Transit::Nil => return None,
            Transit::Int(number) => Transit::Str(number.to_string()),
            Transit::Float(number) => Transit::Str(format!("{number:?}")),
            other => other.clone(),
        };
        let empty = value.as_str() == Some("")
            || value.items().is_some_and(Vec::is_empty)
            || value.entries().is_some_and(Vec::is_empty);
        (!empty && (default.is_none() || value.as_str() != *default)).then_some(value)
    };
    let (a, b) = (normal(a), normal(b));
    if same(a.as_ref(), b.as_ref()) {
        return false;
    }
    let number = |value: &Option<Transit>| value.as_ref()?.as_str()?.trim().parse::<f64>().ok().filter(|n| !n.is_nan());
    match (number(&a), number(&b)) {
        (Some(a), Some(b)) => (a - b).abs() > 0.001,
        _ => true,
    }
}

/// `get-diff-type`: what is different between two text contents.
fn text_diff(a: &Transit, b: &Transit) -> BTreeSet<&'static str> {
    if a.equals(b) {
        return BTreeSet::new();
    }
    let (Some(old), Some(new)) = (a.entries(), b.entries()) else {
        return BTreeSet::from(["text-content-structure"]);
    };
    let mut result = BTreeSet::new();
    let added = new.iter().filter(|(key, _)| a.get_key(key).is_none());
    for (key, _) in old.iter().chain(added) {
        let (left, right) = (a.get_key(key), b.get_key(key));
        match key.as_kw() {
            Some("key") | None => {}
            Some("children") => {
                let (left, right) = (items(left), items(right));
                if left.len() != right.len() {
                    result = BTreeSet::from(["text-content-structure"]);
                } else {
                    result.extend(left.iter().zip(right).flat_map(|(left, right)| text_diff(left, right)));
                }
            }
            Some("text") => {
                if !same(left, right) {
                    result.insert("text-content-text");
                }
            }
            Some(attr) => {
                if text_attr_differs(attr, left, right) {
                    result.insert("text-content-attribute");
                }
            }
        }
    }
    result
}

/// `set-shape-attr`: sets or (with nil) removes an attribute. A real change of a copy marks its group as touched.
/// Returns whether the attribute counts as touched, which also updates the time of a main component.
pub fn set_attr(shape: &mut Transit, attr: &str, value: Transit, ignore: Ignore) -> bool {
    let group = sync_group(shape, attr);
    let geometry = group == Some("geometry-group") || group == Some("content-group") && is_kind(shape, "path");
    let geometry = geometry && attr != "width" && attr != "height";
    let old = shape.get(attr).unwrap_or(&Transit::Nil);
    // Geometry changes a bit on its own, for example when it is rounded to pixels.
    let equal = close_attrs(attr, &value, old, if geometry { 1.0 } else { 0.001 });
    let ignored = ignore.geometry && geometry;

    if in_copy(shape) && !ignored && !ignore.touched && attr != "position-data" {
        let mut groups = if attr == "applied-tokens" { token_groups(shape, &value) } else { BTreeSet::new() };
        if let (Some(group), false) = (group, equal) {
            groups.insert(group);
            if attr == "content" && is_kind(shape, "text") {
                groups.extend(text_diff(old, &value));
            }
        }
        if !groups.is_empty() {
            let mut touched = shape.get("touched").and_then(Transit::items).cloned().unwrap_or_default();
            for group in groups {
                let group = Transit::kw(group);
                if !touched.contains(&group) {
                    touched.push(group);
                }
            }
            shape.set("touched", Transit::Set(touched));
            shape.remove("remote-synced");
        }
    }
    if value.is_nil() {
        remove_attr(shape, attr);
    } else {
        shape.set(attr, value);
    }
    group.is_some() && !equal && !ignored
}

/// `:set-touched`.
pub fn set_touched(shape: &mut Transit, touched: Option<&Transit>) {
    match touched.and_then(Transit::items) {
        Some(items) if in_copy(shape) && !items.is_empty() => {
            let items = items.iter().filter_map(Transit::as_name).map(Transit::kw).collect();
            shape.set("touched", Transit::Set(items));
        }
        _ => {
            shape.remove("touched");
        }
    }
}

/// `:set-remote-synced`.
pub fn set_remote_synced(shape: &mut Transit, synced: bool) {
    if synced && in_copy(shape) {
        shape.set("remote-synced", true);
    } else {
        shape.remove("remote-synced");
    }
}

// --- incoming values

/// Brings a value into the form that the backend has after it read a change: matrices have floating point members,
/// fills are plain vectors and path contents are binary.
pub fn normalize(value: Transit) -> Transit {
    match value {
        Transit::Tagged(tag, inner) => match (tag.as_str(), *inner) {
            ("matrix", mut inner) => {
                for (_, member) in inner.entries_mut().into_iter().flatten() {
                    if let Transit::Int(number) = member {
                        *member = Transit::Float(*number as f64);
                    }
                }
                Transit::Tagged(tag, Box::new(inner))
            }
            ("penpot/fills", inner) => normalize(inner),
            ("shape", inner) => normalize_shape(inner),
            (_, inner) => Transit::Tagged(tag, Box::new(normalize(inner))),
        },
        Transit::Map(entries) => Transit::Map(entries.into_iter().map(|(key, value)| (key, normalize(value))).collect()),
        Transit::Vector(items) => Transit::Vector(items.into_iter().map(normalize).collect()),
        Transit::List(items) => Transit::List(items.into_iter().map(normalize).collect()),
        Transit::Set(items) => Transit::Set(items.into_iter().map(normalize).collect()),
        other => other,
    }
}

/// A complete shape from a map or a tagged shape.
pub fn normalize_shape(shape: Transit) -> Transit {
    let mut entries = Vec::new();
    if let Some(source) = shape.entries() {
        entries.reserve(source.len() + 4);
    }
    let kind = shape.get("type").and_then(Transit::as_name).unwrap_or_default().to_owned();
    let source = match shape {
        Transit::Tagged(_, inner) => *inner,
        other => other,
    };
    if let Transit::Map(source) = source {
        entries.extend(source.into_iter().map(|(key, value)| {
            let value = match key.as_kw() {
                Some(attr) => normalize_attr(&kind, attr, value),
                None => normalize(value),
            };
            (key, value)
        }));
    }
    let mut shape = Transit::Map(entries);
    for attr in RECORD_FIELDS {
        if shape.get(attr).is_none() {
            shape.set(attr, Transit::Nil);
        }
    }
    Transit::tagged("shape", shape)
}

/// Normalizes the value of a shape attribute. Also understands the untagged values of the JSON API.
pub fn normalize_attr(kind: &str, attr: &str, value: Transit) -> Transit {
    let value = normalize(value);
    let tag = |tag: &str, value: Transit| normalize(Transit::tagged(tag, value));
    match (attr, value) {
        ("selrect", value @ Transit::Map(_)) => tag("rect", value),
        ("transform" | "transform-inverse", value @ Transit::Map(_)) => tag("matrix", value),
        ("points", Transit::Vector(items)) => {
            let point = |item| if matches!(item, Transit::Map(_)) { tag("point", item) } else { item };
            Transit::Vector(items.into_iter().map(point).collect())
        }
        ("content", value @ (Transit::Vector(_) | Transit::List(_))) if kind == "path" || kind == "bool" => {
            path::pack(&value).unwrap_or(value)
        }
        ("touched", Transit::Vector(items)) => {
            Transit::Set(items.iter().filter_map(Transit::as_name).map(Transit::kw).collect())
        }
        (attr, Transit::Str(text)) if KEYWORD_ATTRS.contains(&attr) => Transit::Keyword(super::super::transit::kebab(&text)),
        (attr, value @ Transit::Str(_)) if UUID_ATTRS.contains(&attr) => {
            value.as_uuid().map_or(value, Transit::Uuid)
        }
        ("shapes", Transit::Vector(items)) => {
            Transit::Vector(items.into_iter().map(|item| item.as_uuid().map_or(item, Transit::Uuid)).collect())
        }
        (_, value) => value,
    }
}

// --- moving

/// `gsh/move`. Numbers keep their type, as in Clojure.
pub fn move_shape(shape: &mut Transit, delta: Option<&Transit>) {
    let finite = |value: Option<&Transit>| value.filter(|value| value.as_f64().is_some_and(f64::is_finite)).cloned();
    let zero = Transit::Int(0);
    let [dx, dy] = ["x", "y"].map(|key| finite(delta.and_then(|delta| delta.get(key))).unwrap_or(zero.clone()));

    if let Some(rect) = shape.get_some("selrect") {
        let get = |key: &str| rect.get(key).cloned().unwrap_or(Transit::Nil);
        let numbers = ["x", "y", "width", "height"].map(|key| finite(rect.get(key)));
        let moved = if let [Some(x), Some(y), Some(w), Some(h)] = numbers {
            let at_least = |size: Transit| if size.as_f64() > Some(0.01) { size } else { Transit::Float(0.01) };
            let (x, y, w, h) = (plus(&x, &dx), plus(&y, &dy), at_least(w), at_least(h));
            let (x2, y2) = (plus(&x, &w), plus(&y, &h));
            let entries = [("x", x.clone()), ("y", y.clone()), ("width", w), ("height", h), ("x1", x), ("y1", y), ("x2", x2), ("y2", y2)];
            Transit::tagged("rect", Transit::map(entries))
        } else {
            Transit::tagged("rect", Transit::map([("x", get("x")), ("y", get("y")), ("width", get("width")), ("height", get("height"))]))
        };
        shape.set("selrect", moved);
    }
    let shift = |item: &mut Transit| {
        for (key, delta) in [("x", &dx), ("y", &dy)] {
            if let Some(value) = item.get_mut(key) {
                *value = plus(value, delta);
            }
        }
    };
    if shape.get_some("points").is_none() {
        shape.set("points", Transit::Vector(Vec::new()));
    }
    for list in ["points", "position-data"] {
        shape.get_mut(list).and_then(Transit::items_mut).into_iter().flatten().for_each(shift);
    }
    shift(shape);
    if is_kind(shape, "path") || is_kind(shape, "bool") {
        let by = Point::new(dx.as_f64().unwrap_or(0.0), dy.as_f64().unwrap_or(0.0));
        if let Some(content) = shape.get_mut("content") {
            path::move_content(content, by);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn copy(kind: &str) -> Transit {
        normalize_shape(Transit::map([
            ("type", Transit::kw(kind)),
            ("shape-ref", Transit::Uuid(uuid::Uuid::from_u128(1))),
            ("name", Transit::str("a")),
            ("x", Transit::Int(10)),
            ("remote-synced", Transit::Bool(true)),
        ]))
    }

    fn touched(shape: &Transit) -> Vec<&str> {
        let mut names: Vec<_> = shape.get("touched").and_then(Transit::items).into_iter().flatten().filter_map(Transit::as_kw).collect();
        names.sort_unstable();
        names
    }

    #[test]
    fn copies_remember_touched_groups() {
        let mut shape = copy("rect");
        assert!(!set_attr(&mut shape, "x", Transit::Float(10.5), Ignore::default()));
        assert!(touched(&shape).is_empty() && truthy(&shape, "remote-synced"));
        assert!(set_attr(&mut shape, "x", Transit::Int(20), Ignore { touched: true, geometry: false }));
        assert!(touched(&shape).is_empty());
        assert!(!set_attr(&mut shape, "x", Transit::Int(40), Ignore { touched: false, geometry: true }));
        assert!(set_attr(&mut shape, "x", Transit::Int(60), Ignore::default()));
        assert!(set_attr(&mut shape, "fills", Transit::vector([Transit::Nil]), Ignore::default()));
        assert_eq!(touched(&shape), ["fill-group", "geometry-group"]);
        assert!(shape.get("remote-synced").is_none());
        set_attr(&mut shape, "fills", Transit::Nil, Ignore::default());
        set_attr(&mut shape, "x", Transit::Nil, Ignore::default());
        assert!(shape.get("fills").is_none() && shape.get("x").is_some_and(Transit::is_nil));
    }

    #[test]
    fn text_differences() {
        let text = |text: &str, size: &str| {
            let leaf = Transit::map([("text", text), ("font-size", size)]);
            Transit::map([("type", Transit::str("root")), ("children", Transit::vector([leaf]))])
        };
        let mut shape = copy("text");
        set_attr(&mut shape, "content", text("a", "20"), Ignore { touched: true, geometry: false });
        set_attr(&mut shape, "content", text("b", "20.0001"), Ignore::default());
        assert_eq!(touched(&shape), ["content-group", "text-content-text"]);
        assert_eq!(text_diff(&text("a", "14"), &text("a", "")), BTreeSet::new());
        assert_eq!(text_diff(&text("a", "14"), &text("a", "15")), BTreeSet::from(["text-content-attribute"]));
        assert_eq!(text_diff(&text("a", "14"), &Transit::Nil), BTreeSet::from(["text-content-structure"]));
    }

    #[test]
    fn tokens_touch_the_groups_of_their_attributes() {
        let mut shape = copy("text");
        set_attr(&mut shape, "applied-tokens", Transit::map([("fill", "brand")]), Ignore::default());
        assert_eq!(touched(&shape), ["content-group", "fill-group", "text-content-attribute"]);
        let before = shape.clone();
        set_attr(&mut shape, "applied-tokens", Transit::map([("fill", "brand")]), Ignore::default());
        assert!(shape.equals(&before));
    }

    #[test]
    fn matrices_have_floats() {
        let matrix = |one: Transit| Transit::tagged("matrix", Transit::map([("a", one)]));
        assert_eq!(normalize(matrix(Transit::Int(1))), matrix(Transit::Float(1.0)));
    }
}
