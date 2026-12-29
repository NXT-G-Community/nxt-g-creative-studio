// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not
// distributed with this file, You can obtain one at http://mozilla.org/MPL/2.0/. Copyright (c) KALEIDOS SUBSIDIARY SL
// Rewritten in Rust after Penpot 2.20.0, the schemas in common/src/app/common/types.

//! JSON of `.penpot` archives to typed file data and back.
//!
//! JSON has no keywords, UUIDs, sets or geometry records, so reading needs to know the type of every field. The rules
//! follow the schemas in `common/types` of Penpot 2.20.0; a field without a rule keeps its JSON type.
use serde_json::{Map, Value};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use super::fault::{Fault, Outcome};
use super::transit::{Transit, camel, kebab};

/// How deep imported JSON may nest. Real files stay below 40.
const MAX_DEPTH: usize = 200;
/// Bytes of one segment in `penpot/path-data`.
const SEGMENT: usize = 28;

pub enum Rule {
    Keep,
    Keyword,
    Uuid,
    Instant,
    Vector(&'static Rule),
    Set(&'static Rule),
    /// Known fields of a map; the others are kept as they are.
    Record(&'static [(&'static str, &'static Rule)]),
    /// A map with UUID keys.
    ById(&'static Rule),
    /// A map whose keys are text written by people or plugins.
    ByName(&'static Rule),
    /// `{plugin: {key: value}}`: keywords outside, text inside.
    PluginData,
    /// `point`, `matrix` or `rect`.
    Geometry(&'static str),
    Path,
    Shape,
}

use Rule::{ById, ByName, Geometry, Keep, Keyword, PluginData, Record, Set, Vector};

static UUID: Rule = Rule::Uuid;
static INSTANT: Rule = Rule::Instant;
static UUIDS: Rule = Vector(&UUID);
static POINT: Rule = Geometry("point");
static MATRIX: Rule = Geometry("matrix");

static GRADIENT: Rule = Record(&[("type", &Keyword)]);
static IMAGE: Rule = Record(&[("id", &UUID)]);
static FILL: Rule = Record(&[
    ("fill-color-ref-file", &UUID),
    ("fill-color-ref-id", &UUID),
    ("fill-color-gradient", &GRADIENT),
    ("fill-image", &IMAGE),
]);
static FILLS: Rule = Vector(&FILL);
static STROKE: Rule = Record(&[
    ("stroke-color-ref-file", &UUID),
    ("stroke-color-ref-id", &UUID),
    ("stroke-style", &Keyword),
    ("stroke-alignment", &Keyword),
    ("stroke-cap-start", &Keyword),
    ("stroke-cap-end", &Keyword),
    ("stroke-color-gradient", &GRADIENT),
    ("stroke-image", &IMAGE),
]);
static SHADOW_COLOR: Rule =
    Record(&[("ref-id", &UUID), ("ref-file", &UUID), ("gradient", &GRADIENT), ("image", &IMAGE)]);
static SHADOW: Rule = Record(&[("id", &UUID), ("style", &Keyword), ("color", &SHADOW_COLOR)]);
static BLUR: Rule = Record(&[("id", &UUID), ("type", &Keyword)]);
static EXPORT: Rule = Record(&[("type", &Keyword)]);
static GRID_COLOR: Rule = Record(&[("id", &UUID), ("file-id", &UUID)]);
static GRID_PARAMS: Rule = Record(&[("type", &Keyword), ("color", &GRID_COLOR)]);
static GRID: Rule = Record(&[("type", &Keyword), ("params", &GRID_PARAMS)]);
static GRID_CELL: Rule = Record(&[
    ("id", &UUID),
    ("position", &Keyword),
    ("align-self", &Keyword),
    ("justify-self", &Keyword),
    ("shapes", &UUIDS),
]);
static GRID_TRACK: Rule = Record(&[("type", &Keyword)]);
static ANIMATION: Rule =
    Record(&[("animation-type", &Keyword), ("easing", &Keyword), ("way", &Keyword), ("direction", &Keyword)]);
static INTERACTION: Rule = Record(&[
    ("action-type", &Keyword),
    ("event-type", &Keyword),
    ("destination", &UUID),
    ("animation", &ANIMATION),
    ("overlay-position", &POINT),
    ("overlay-pos-type", &Keyword),
    ("position-relative-to", &UUID),
]);
/// Every level of a text shape: root, paragraph set, paragraph and text run.
static TEXT: Rule = Record(&[
    ("children", &Vector(&TEXT)),
    ("fills", &FILLS),
    ("fill-color-ref-file", &UUID),
    ("fill-color-ref-id", &UUID),
    ("fill-color-gradient", &GRADIENT),
    ("typography-ref-id", &UUID),
    ("typography-ref-file", &UUID),
]);
static SVG_NODE: Rule = Record(&[("tag", &Keyword), ("content", &Vector(&SVG_NODE))]);

static SHAPE_FIELDS: &[(&str, &Rule)] = &[
    ("id", &UUID),
    ("type", &Keyword),
    ("parent-id", &UUID),
    ("frame-id", &UUID),
    ("page-id", &UUID),
    ("selrect", &Geometry("rect")),
    ("points", &Vector(&POINT)),
    ("transform", &MATRIX),
    ("transform-inverse", &MATRIX),
    ("svg-transform", &MATRIX),
    ("svg-defs", &ByName(&SVG_NODE)),
    ("shapes", &UUIDS),
    ("component-id", &UUID),
    ("component-file", &UUID),
    ("shape-ref", &UUID),
    ("variant-id", &UUID),
    ("touched", &Set(&Keyword)),
    ("fills", &FILLS),
    ("fill-color-ref-file", &UUID),
    ("fill-color-ref-id", &UUID),
    ("fill-color-gradient", &GRADIENT),
    ("fill-image", &IMAGE),
    ("strokes", &Vector(&STROKE)),
    ("shadow", &Vector(&SHADOW)),
    ("blur", &BLUR),
    ("background-blur", &BLUR),
    ("exports", &Vector(&EXPORT)),
    ("grids", &Vector(&GRID)),
    ("interactions", &Vector(&INTERACTION)),
    ("metadata", &IMAGE),
    ("position-data", &Vector(&Record(&[("fills", &FILLS), ("fill-color-gradient", &GRADIENT)]))),
    ("plugin-data", &PluginData),
    ("bool-type", &Keyword),
    ("constraints-h", &Keyword),
    ("constraints-v", &Keyword),
    ("blend-mode", &Keyword),
    ("grow-type", &Keyword),
    ("layout", &Keyword),
    ("layout-flex-dir", &Keyword),
    ("layout-gap-type", &Keyword),
    ("layout-wrap-type", &Keyword),
    ("layout-padding-type", &Keyword),
    ("layout-justify-content", &Keyword),
    ("layout-justify-items", &Keyword),
    ("layout-align-content", &Keyword),
    ("layout-align-items", &Keyword),
    ("layout-grid-dir", &Keyword),
    ("layout-grid-rows", &Vector(&GRID_TRACK)),
    ("layout-grid-columns", &Vector(&GRID_TRACK)),
    ("layout-grid-cells", &ById(&GRID_CELL)),
    ("layout-item-margin-type", &Keyword),
    ("layout-item-h-sizing", &Keyword),
    ("layout-item-v-sizing", &Keyword),
    ("layout-item-align-self", &Keyword),
];

/// A page without its shapes; `index` is the position in the file.
pub static PAGE: Rule = Record(&[
    ("id", &UUID),
    ("flows", &ById(&Record(&[("id", &UUID), ("starting-frame", &UUID)]))),
    ("guides", &ById(&Record(&[("id", &UUID), ("axis", &Keyword), ("frame-id", &UUID)]))),
    ("default-grids", &Record(&[("square", &GRID_PARAMS), ("row", &GRID_PARAMS), ("column", &GRID_PARAMS)])),
    ("comment-thread-positions", &ById(&Record(&[("frame-id", &UUID), ("position", &POINT)]))),
    ("plugin-data", &PluginData),
]);
pub static SHAPE: Rule = Rule::Shape;
pub static COMPONENT: Rule = Record(&[
    ("id", &UUID),
    ("modified-at", &INSTANT),
    ("main-instance-id", &UUID),
    ("main-instance-page", &UUID),
    ("variant-id", &UUID),
    ("objects", &ById(&SHAPE)),
    ("plugin-data", &PluginData),
]);
pub static COLOR: Rule = Record(&[
    ("id", &UUID),
    ("ref-id", &UUID),
    ("ref-file", &UUID),
    ("modified-at", &INSTANT),
    ("gradient", &GRADIENT),
    ("image", &IMAGE),
    ("plugin-data", &PluginData),
]);
pub static TYPOGRAPHY: Rule = Record(&[("id", &UUID), ("modified-at", &INSTANT), ("plugin-data", &PluginData)]);
pub static MEDIA: Rule =
    Record(&[("id", &UUID), ("media-id", &UUID), ("thumbnail-id", &UUID), ("created-at", &INSTANT)]);
pub static PLUGIN_DATA: Rule = PluginData;

pub fn invalid(text: impl Into<String>) -> Fault {
    Fault::validation("invalid-binfile-v3", text)
}

pub fn decode(rule: &Rule, value: &Value) -> Outcome<Transit> {
    decode_at(rule, value, 0)
}

fn decode_at(rule: &Rule, value: &Value, depth: usize) -> Outcome<Transit> {
    if depth > MAX_DEPTH {
        return Err(invalid("the file contains data that is nested too deep"));
    }
    Ok(match (rule, value) {
        (Keyword, Value::String(text)) => Transit::kw(text.as_str()),
        (Rule::Uuid, Value::String(text)) => Uuid::parse_str(text).map_or_else(|_| Transit::str(text.as_str()), Transit::Uuid),
        (Rule::Instant, Value::String(text)) => instant(text).map_or_else(|| Transit::str(text.as_str()), Transit::Instant),
        (Vector(item), Value::Array(items)) => Transit::Vector(decode_all(item, items, depth)?),
        (Set(item), Value::Array(items)) => {
            let mut unique: Vec<Transit> = Vec::with_capacity(items.len());
            for value in decode_all(item, items, depth)? {
                if !unique.contains(&value) {
                    unique.push(value);
                }
            }
            Transit::Set(unique)
        }
        (Record(fields), Value::Object(entries)) => record(fields, entries, depth)?,
        (ById(item), Value::Object(entries)) => map(entries, item, depth, |key| {
            Uuid::parse_str(key).map(Transit::Uuid).map_err(|_| invalid(format!("'{}' is no valid id", clip(key))))
        })?,
        (ByName(item), Value::Object(entries)) => map(entries, item, depth, |key| Ok(Transit::str(key)))?,
        (PluginData, Value::Object(entries)) => map(entries, &ByName(&Keep), depth, |key| Ok(Transit::kw(key)))?,
        (Geometry(tag), Value::Object(entries)) => Transit::tagged(*tag, record(&[], entries, depth)?),
        (Geometry(tag), Value::String(text)) => geometry_text(tag, text)?,
        (Rule::Path, Value::String(text)) => path_data(&parse_svg_path(text)?),
        (Rule::Path, Value::Array(items)) => path_data(&items.iter().map(plain_segment).collect::<Outcome<Vec<_>>>()?),
        (Rule::Shape, Value::Object(entries)) => shape(entries, depth)?,
        (_, Value::Array(items)) => Transit::Vector(decode_all(&Keep, items, depth)?),
        (_, Value::Object(entries)) => record(&[], entries, depth)?,
        (_, plain) => Transit::from_json(plain),
    })
}

fn decode_all(rule: &Rule, items: &[Value], depth: usize) -> Outcome<Vec<Transit>> {
    items.iter().map(|item| decode_at(rule, item, depth + 1)).collect()
}

fn record(fields: &[(&str, &'static Rule)], entries: &Map<String, Value>, depth: usize) -> Outcome<Transit> {
    let mut result = Vec::with_capacity(entries.len());
    for (key, value) in entries {
        // Keys with a slash are names, not fields, and stay text.
        let name = (!key.contains('/')).then(|| kebab(key));
        let rule = fields.iter().find(|(field, _)| name.as_deref() == Some(*field)).map_or(&Keep, |(_, rule)| *rule);
        let key = name.map_or_else(|| Transit::str(key.as_str()), Transit::Keyword);
        result.push((key, decode_at(rule, value, depth + 1)?));
    }
    Ok(Transit::Map(result))
}

fn map(
    entries: &Map<String, Value>,
    item: &Rule,
    depth: usize,
    key: impl Fn(&str) -> Outcome<Transit>,
) -> Outcome<Transit> {
    let decoded = entries.iter().map(|(name, value)| Ok((key(name)?, decode_at(item, value, depth + 1)?)));
    Ok(Transit::Map(decoded.collect::<Outcome<Vec<_>>>()?))
}

pub fn instant(text: &str) -> Option<i64> {
    let time = OffsetDateTime::parse(text, &Rfc3339).ok()?;
    i64::try_from(time.unix_timestamp_nanos() / 1_000_000).ok()
}

/// Shortens foreign text for an error message.
pub fn clip(text: &str) -> String {
    text.chars().take(80).collect()
}

/// The text form `1,0,0,1,0,0` of older exports.
fn geometry_text(tag: &str, text: &str) -> Outcome<Transit> {
    let numbers: Vec<f64> = numbers(text)?;
    let keys: &[&str] = if tag == "matrix" { &["a", "b", "c", "d", "e", "f"] } else { &["x", "y"] };
    if tag == "rect" || numbers.len() != keys.len() {
        return Err(invalid(format!("'{}' is no valid {tag}", clip(text))));
    }
    Ok(Transit::tagged(tag, Transit::map(keys.iter().copied().zip(numbers))))
}

fn numbers(text: &str) -> Outcome<Vec<f64>> {
    let digits = text.trim().trim_start_matches("matrix").trim_matches(['(', ')']);
    digits
        .split([',', ' '])
        .filter(|part| !part.is_empty())
        .map(|part| part.parse().map_err(|_| invalid(format!("'{}' is no number", clip(part)))))
        .collect()
}

// --- shapes

/// Reads a shape with the same repairs as the Penpot importer (`binfile/cleaner.clj`).
fn shape(entries: &Map<String, Value>, depth: usize) -> Outcome<Transit> {
    let mut entries = entries.clone();
    let kind = entries.get("type").and_then(Value::as_str).unwrap_or_default().to_owned();
    if kind == "bool"
        && let Some(content) = entries.remove("boolContent")
    {
        entries.insert("content".into(), content);
    }
    if let Some(Value::Array(shadows)) = entries.get_mut("shadow") {
        shadows.iter_mut().filter_map(|shadow| shadow.get_mut("color")).for_each(clean_shadow_color);
    }
    let content = entries.remove("content");
    let mut shape = record(SHAPE_FIELDS, &entries, depth)?;
    if let Some(content) = content {
        let rule = match kind.as_str() {
            "path" | "bool" => &Rule::Path,
            "text" => &TEXT,
            "svg-raw" => &SVG_NODE,
            _ => &Keep,
        };
        shape.set("content", decode_at(rule, &content, depth + 1)?);
    }
    let direction = match shape.get("layout-flex-dir").and_then(Transit::as_kw) {
        Some("reverse-row") => Some("row-reverse"),
        Some("reverse-column") => Some("column-reverse"),
        _ => None,
    };
    if let Some(direction) = direction {
        shape.set("layout-flex-dir", Transit::kw(direction));
    }
    Ok(Transit::tagged("shape", shape))
}

fn clean_shadow_color(color: &mut Value) {
    let Value::Object(entries) = color else { return };
    for (old, new) in [("id", "refId"), ("fileId", "refFile")] {
        if let Some(value) = entries.remove(old).filter(|value| !value.is_null()) {
            entries.insert(new.into(), value);
        }
    }
    entries.retain(|key, _| matches!(key.as_str(), "opacity" | "color" | "gradient" | "image" | "refId" | "refFile"));
}

/// A new root frame around `children`.
pub fn root_shape(children: Vec<Transit>) -> Transit {
    let point = |x: f64, y: f64| Transit::tagged("point", Transit::map([("x", x), ("y", y)]));
    let matrix = || {
        let cells = [("a", 1.0), ("b", 0.0), ("c", 0.0), ("d", 1.0), ("e", 0.0), ("f", 0.0)];
        Transit::tagged("matrix", Transit::map(cells))
    };
    let size = 0.01;
    let rect = [("x", 0.0), ("y", 0.0), ("width", size), ("height", size), ("x1", 0.0), ("y1", 0.0), ("x2", size), ("y2", size)];
    let fill = Transit::map([("fill-color", Transit::str("#FFFFFF")), ("fill-opacity", Transit::Int(1))]);
    let mut shape = Transit::map([
        ("id", Transit::Uuid(Uuid::nil())),
        ("name", Transit::str("Root Frame")),
        ("type", Transit::kw("frame")),
        ("parent-id", Transit::Uuid(Uuid::nil())),
        ("frame-id", Transit::Uuid(Uuid::nil())),
        ("transform", matrix()),
        ("transform-inverse", matrix()),
        ("selrect", Transit::tagged("rect", Transit::map(rect))),
        ("points", Transit::Vector(vec![point(0.0, 0.0), point(size, 0.0), point(size, size), point(0.0, size)])),
        ("flip-x", Transit::Nil),
        ("flip-y", Transit::Nil),
        ("hide-fill-on-export", Transit::Bool(false)),
        ("proportion-lock", Transit::Bool(false)),
        ("strokes", Transit::Vector(Vec::new())),
        ("fills", Transit::Vector(vec![fill])),
        ("shapes", Transit::Vector(children)),
    ]);
    for (key, value) in [("x", 0.0), ("y", 0.0), ("width", size), ("height", size)] {
        shape.set(key, value);
    }
    for (key, value) in [("rotation", 0), ("r1", 0), ("r2", 0), ("r3", 0), ("r4", 0), ("proportion", 1)] {
        shape.set(key, Transit::Int(value));
    }
    Transit::tagged("shape", shape)
}

// --- paths

type Segment = (u16, [f32; 6]);

const MOVE: u16 = 1;
const LINE: u16 = 2;
const CURVE: u16 = 3;
const CLOSE: u16 = 4;

fn path_data(segments: &[Segment]) -> Transit {
    let mut bytes = Vec::with_capacity(segments.len() * SEGMENT);
    for (command, numbers) in segments {
        bytes.extend_from_slice(&command.to_le_bytes());
        bytes.extend_from_slice(&[0, 0]);
        numbers.iter().for_each(|number| bytes.extend_from_slice(&number.to_le_bytes()));
    }
    Transit::tagged("penpot/path-data", Transit::Bytes(bytes))
}

fn plain_segment(value: &Value) -> Outcome<Segment> {
    let command = value.get("command").and_then(Value::as_str).unwrap_or_default();
    let number = |key: &str| value.get("params").and_then(|params| params.get(key)).and_then(Value::as_f64);
    let required = |key: &str| number(key).ok_or_else(|| invalid("a path segment has no end point"));
    if command == "close-path" {
        return Ok((CLOSE, [0.0; 6]));
    }
    let (x, y) = (required("x")?, required("y")?);
    match command {
        "move-to" => Ok((MOVE, end_point(x, y))),
        "line-to" => Ok((LINE, end_point(x, y))),
        "curve-to" => {
            let handle = |key: &str, default: f64| number(key).unwrap_or(default) as f32;
            Ok((CURVE, [handle("c1x", x), handle("c1y", y), handle("c2x", x), handle("c2y", y), x as f32, y as f32]))
        }
        other => Err(invalid(format!("unknown path command '{}'", clip(other)))),
    }
}

fn end_point(x: f64, y: f64) -> [f32; 6] {
    [0.0, 0.0, 0.0, 0.0, x as f32, y as f32]
}

/// SVG path text. Penpot writes absolute `M`, `L`, `C` and `Z`; other tools may use the short forms.
fn parse_svg_path(text: &str) -> Outcome<Vec<Segment>> {
    let mut reader = PathReader { rest: text };
    let mut segments = Vec::new();
    let (mut x, mut y, mut start) = (0.0_f64, 0.0_f64, (0.0_f64, 0.0_f64));
    let mut command = None;
    // Last control point and whether it came from a cubic curve, for the shorthands S and T.
    let mut control: Option<(bool, f64, f64)> = None;
    loop {
        match reader.command() {
            Some(next) => command = Some(next),
            None if reader.is_empty() => return Ok(segments),
            // Repeated arguments: after a move they are lines.
            None => {
                command = command.map(|last: char| match last {
                    'M' => 'L',
                    'm' => 'l',
                    other => other,
                });
            }
        }
        let Some(current) = command else { return Err(invalid("a path does not start with a command")) };
        let (dx, dy) = if current.is_ascii_lowercase() { (x, y) } else { (0.0, 0.0) };
        let mut curve = |c1: (f64, f64), c2: (f64, f64), end: (f64, f64)| {
            let numbers = [c1.0, c1.1, c2.0, c2.1, end.0, end.1].map(|number| number as f32);
            segments.push((CURVE, numbers));
        };
        let mut next_control = None;
        match current.to_ascii_uppercase() {
            'M' => {
                (x, y) = (reader.number()? + dx, reader.number()? + dy);
                start = (x, y);
                segments.push((MOVE, end_point(x, y)));
            }
            'L' => {
                (x, y) = (reader.number()? + dx, reader.number()? + dy);
                segments.push((LINE, end_point(x, y)));
            }
            'H' => {
                x = reader.number()? + dx;
                segments.push((LINE, end_point(x, y)));
            }
            'V' => {
                y = reader.number()? + dy;
                segments.push((LINE, end_point(x, y)));
            }
            kind @ ('C' | 'S') => {
                let c1 = match (kind, control) {
                    ('C', _) => (reader.number()? + dx, reader.number()? + dy),
                    (_, Some((true, cx, cy))) => (2.0 * x - cx, 2.0 * y - cy),
                    _ => (x, y),
                };
                let c2 = (reader.number()? + dx, reader.number()? + dy);
                (x, y) = (reader.number()? + dx, reader.number()? + dy);
                curve(c1, c2, (x, y));
                next_control = Some((true, c2.0, c2.1));
            }
            kind @ ('Q' | 'T') => {
                let c = match (kind, control) {
                    ('Q', _) => (reader.number()? + dx, reader.number()? + dy),
                    (_, Some((false, cx, cy))) => (2.0 * x - cx, 2.0 * y - cy),
                    _ => (x, y),
                };
                let from = (x, y);
                (x, y) = (reader.number()? + dx, reader.number()? + dy);
                let toward = |a: f64, b: f64| a + (b - a) * 2.0 / 3.0;
                let c1 = (toward(from.0, c.0), toward(from.1, c.1));
                curve(c1, (toward(x, c.0), toward(y, c.1)), (x, y));
                next_control = Some((false, c.0, c.1));
            }
            'Z' => {
                (x, y) = start;
                segments.push((CLOSE, [0.0; 6]));
                // Numbers directly after Z would repeat it forever.
                command = None;
            }
            other => return Err(invalid(format!("the path command '{other}' is not supported"))),
        }
        control = next_control;
    }
}

struct PathReader<'a> {
    rest: &'a str,
}

impl PathReader<'_> {
    fn skip(&mut self) {
        self.rest = self.rest.trim_start_matches(|char: char| char.is_whitespace() || char == ',');
    }

    fn is_empty(&mut self) -> bool {
        self.skip();
        self.rest.is_empty()
    }

    fn command(&mut self) -> Option<char> {
        self.skip();
        let first = self.rest.chars().next().filter(char::is_ascii_alphabetic)?;
        self.rest = &self.rest[1..];
        Some(first)
    }

    fn number(&mut self) -> Outcome<f64> {
        self.skip();
        let bytes = self.rest.as_bytes();
        let (mut end, mut dot, mut exponent) = (0, false, false);
        while let Some(byte) = bytes.get(end) {
            let previous = end.checked_sub(1).map(|index| bytes[index]);
            match byte {
                b'0'..=b'9' => {}
                b'+' | b'-' if end == 0 || matches!(previous, Some(b'e' | b'E')) => {}
                b'.' if !dot && !exponent => dot = true,
                b'e' | b'E' if !exponent && end > 0 => exponent = true,
                _ => break,
            }
            end += 1;
        }
        let number = self.rest[..end].parse().ok().filter(|number: &f64| number.is_finite());
        let number = number.ok_or_else(|| invalid(format!("'{}' is no path number", clip(self.rest))))?;
        self.rest = &self.rest[end..];
        Ok(number)
    }
}

/// Text form of `penpot/path-data`, like `PathData.toString`.
fn path_text(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut text = String::with_capacity(bytes.len());
    for segment in bytes.as_chunks::<SEGMENT>().0 {
        let number = |index: usize| {
            let at = 4 + index * 4;
            f32::from_le_bytes([segment[at], segment[at + 1], segment[at + 2], segment[at + 3]])
        };
        // Writing to a String cannot fail.
        let _ = match u16::from_le_bytes([segment[0], segment[1]]) {
            MOVE => write!(text, "M{},{}", number(4), number(5)),
            LINE => write!(text, "L{},{}", number(4), number(5)),
            CURVE => write!(
                text,
                "C{},{},{},{},{},{}",
                number(0),
                number(1),
                number(2),
                number(3),
                number(4),
                number(5)
            ),
            CLOSE => write!(text, "Z"),
            _ => Ok(()),
        };
    }
    text
}

// --- writing

/// JSON for an archive entry: camelCase keys; keywords, UUIDs and times as text.
pub fn encode(value: &Transit) -> Value {
    match value {
        Transit::Map(entries) => object(entries),
        Transit::List(items) | Transit::Vector(items) | Transit::Set(items) => items.iter().map(encode).collect(),
        Transit::Tagged(tag, inner) => match (tag.as_str(), inner.as_ref()) {
            ("penpot/path-data", Transit::Bytes(bytes)) => Value::from(path_text(bytes)),
            ("ordered-map", _) => value.to_json(),
            (_, inner) => encode(inner),
        },
        plain => plain.to_json(),
    }
}

fn object(entries: &[(Transit, Transit)]) -> Value {
    let encoded = entries.iter().map(|(key, value)| match key {
        Transit::Keyword(name) if name == "plugin-data" => ("pluginData".to_owned(), encode_plugin_data(value)),
        Transit::Keyword(name) | Transit::Symbol(name) => (camel(name), encode(value)),
        other => (key_text(other), encode(value)),
    });
    Value::Object(encoded.collect())
}

/// Plugin names and their keys are written as they are: camelCase would lose the dashes of an id.
pub fn encode_plugin_data(value: &Transit) -> Value {
    let by_name = |value: &Transit, encode: &dyn Fn(&Transit) -> Value| match value.entries() {
        Some(entries) => {
            Value::Object(entries.iter().map(|(key, value)| (key_text(key), encode(value))).collect())
        }
        None => value.to_json(),
    };
    by_name(value, &|plugin| by_name(plugin, &encode))
}

fn key_text(key: &Transit) -> String {
    match key {
        Transit::Uuid(id) => id.to_string(),
        other => other.as_name().map(str::to_owned).unwrap_or_else(|| other.to_json().to_string()),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn reads_and_writes_a_shape() {
        let id = "00000000-0000-0000-0000-000000000007";
        let source = json!({
            "id": id, "type": "path", "name": "line", "touched": ["geometry-group"],
            "selrect": {"x": 1, "y": 2.5, "width": 3, "height": 4, "x1": 1, "y1": 2.5, "x2": 4, "y2": 6.5},
            "content": "M1,2.5L4,6.5C0,0,1,1,2,2Z",
            "fills": [{"fillColor": "#ff0000", "fillColorRefFile": id, "fillColorGradient": {"type": "linear"}}],
            "layoutGridCells": {id: {"id": id, "shapes": [id]}},
            "pluginData": {"some-plugin": {"myKey": "v"}},
            "layoutFlexDir": "reverse-row"
        });
        let shape = decode(&SHAPE, &source).expect("shape");
        let uuid = Transit::Uuid(Uuid::from_u128(7));
        assert_eq!(shape.tag(), Some("shape"));
        assert!(shape.get("type").is_some_and(|kind| kind.is_kw("path")));
        assert_eq!(shape.get("selrect").and_then(Transit::tag), Some("rect"));
        assert_eq!(shape.get("touched"), Some(&Transit::Set(vec![Transit::kw("geometry-group")])));
        let fill = &shape.get("fills").and_then(Transit::items).expect("fills")[0];
        assert_eq!(fill.get("fill-color-ref-file"), Some(&uuid));
        assert!(fill.get_in(&["fill-color-gradient", "type"]).is_some_and(|kind| kind.is_kw("linear")));
        let cells = shape.get("layout-grid-cells").expect("cells");
        assert_eq!(cells.get_key(&uuid).and_then(|cell| cell.get("shapes")), Some(&Transit::Vector(vec![uuid.clone()])));

        let written = encode(&shape);
        let mut expected = source;
        expected["layoutFlexDir"] = json!("row-reverse");
        assert_eq!(written, expected);
    }

    #[test]
    fn reads_short_svg_paths() {
        let path = |text: &str| match decode(&Rule::Path, &json!(text)).expect("path") {
            Transit::Tagged(_, inner) => path_text(inner.as_bytes().expect("bytes")),
            other => panic!("{other:?}"),
        };
        assert_eq!(path("m1 1 2-2h3v.5z"), "M1,1L3,-1L6,-1L6,-0.5Z");
        assert_eq!(path("M0,0C1,1,2,2,3,3S5,5,6,6"), "M0,0C1,1,2,2,3,3C4,4,5,5,6,6");
        assert_eq!(path("M0 0Q3 3 6 0"), "M0,0C2,2,4,2,6,0");
        assert!(decode(&Rule::Path, &json!("M0 0A1 1 0 0 0 2 2")).is_err());
        assert!(decode(&Rule::Path, &json!("M0")).is_err());
        assert!(decode(&Rule::Path, &json!("M0,0Z1")).is_err());
    }

    #[test]
    fn text_and_segments_keep_their_types() {
        let id = Uuid::from_u128(9);
        let text = json!({"id": id.to_string(), "type": "text", "content": {"type": "root", "children": [
            {"type": "paragraph-set", "children": [{"type": "paragraph", "typographyRefFile": id.to_string()}]}]}});
        let shape = decode(&SHAPE, &text).expect("text");
        let first = |node: &Transit| node.get("children").and_then(Transit::items).map(|items| items[0].clone());
        let paragraph = shape.get("content").and_then(first).as_ref().and_then(first).expect("paragraph");
        assert_eq!(paragraph.get("typography-ref-file"), Some(&Transit::Uuid(id)));
        assert_eq!(paragraph.get("type"), Some(&Transit::str("paragraph")));

        let segments = json!([{"command": "move-to", "params": {"x": 1, "y": 2}}, {"command": "close-path"}]);
        let path = decode(&Rule::Path, &segments).expect("segments");
        assert_eq!(encode(&path), json!("M1,2Z"));
    }

    #[test]
    fn rejects_deep_nesting() {
        let mut value = json!(1);
        for _ in 0..=MAX_DEPTH {
            value = Value::Array(vec![value]);
        }
        assert!(decode(&Keep, &value).is_err());
    }
}
