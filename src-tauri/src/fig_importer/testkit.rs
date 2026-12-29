//! Builds `.fig` files for the tests: a Kiwi encoder and a small document builder. There are no
//! real Figma files in this repository. `testkit.kiwi` names only the messages, fields and values
//! that the tests write; a real file brings its own schema.
use std::{collections::HashMap, io::Write};

use serde_json::{Map, Value as Json, json};
use sha2::{Digest, Sha256};

pub const SCHEMA: &str = include_str!("testkit.kiwi");

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Enum,
    Struct,
    Message,
}

struct Field {
    name: String,
    kind: String,
    array: bool,
    value: u32,
}

struct Definition {
    name: String,
    kind: Kind,
    fields: Vec<Field>,
}

pub struct Encoder {
    definitions: Vec<Definition>,
    index: HashMap<String, usize>,
}

const PRIMITIVES: [&str; 8] = ["bool", "byte", "int", "uint", "float", "string", "int64", "uint64"];

fn varuint(out: &mut Vec<u8>, mut n: u64) {
    while n > 127 {
        out.push(n as u8 & 127 | 128);
        n >>= 7;
    }
    out.push(n as u8);
}

fn varint(out: &mut Vec<u8>, n: i64) {
    varuint(out, (n << 1 ^ n >> 63) as u64);
}

fn text(out: &mut Vec<u8>, s: &str) {
    out.extend(s.as_bytes());
    out.push(0);
}

fn float(out: &mut Vec<u8>, n: f32) {
    let bits = n.to_bits().rotate_right(23);
    if bits & 255 == 0 { out.push(0) } else { out.extend(bits.to_le_bytes()) }
}

impl Encoder {
    /// Reads the text form of a Kiwi schema.
    pub fn new(schema: &str) -> Self {
        let mut definitions: Vec<Definition> = Vec::new();
        for line in schema.lines().map(|l| l.split("//").next().unwrap().trim()).filter(|l| !l.is_empty() && *l != "}") {
            let words: Vec<&str> = line.trim_end_matches(['{', ';']).split_whitespace().filter(|w| *w != "=").collect();
            let kind = match words[0] {
                "enum" if line.ends_with('{') => Kind::Enum,
                "struct" if line.ends_with('{') => Kind::Struct,
                "message" if line.ends_with('{') => Kind::Message,
                "package" => continue,
                _ => {
                    let current = definitions.last_mut().unwrap();
                    let last = words.last().unwrap().parse().unwrap_or(current.fields.len() as u32 + 1);
                    let (kind, name) = if current.kind == Kind::Enum { ("", words[0]) } else { (words[0], words[1]) };
                    let array = kind.ends_with("[]");
                    current.fields.push(Field { name: name.into(), kind: kind.trim_end_matches("[]").into(), array, value: last });
                    continue;
                }
            };
            definitions.push(Definition { name: words[1].into(), kind, fields: Vec::new() });
        }
        let index = definitions.iter().enumerate().map(|(i, d)| (d.name.clone(), i)).collect();
        Self { definitions, index }
    }

    pub fn schema(&self) -> Vec<u8> {
        let mut out = Vec::new();
        varuint(&mut out, self.definitions.len() as u64);
        for d in &self.definitions {
            text(&mut out, &d.name);
            out.push(d.kind as u8);
            varuint(&mut out, d.fields.len() as u64);
            for f in &d.fields {
                text(&mut out, &f.name);
                let primitive = PRIMITIVES.iter().position(|p| *p == f.kind).map(|p| !(p as i64));
                varint(&mut out, if d.kind == Kind::Enum { 0 } else { primitive.unwrap_or_else(|| self.index[&f.kind] as i64) });
                out.push(u8::from(f.array));
                varuint(&mut out, u64::from(f.value));
            }
        }
        out
    }

    pub fn encode(&self, kind: &str, value: &Json) -> Vec<u8> {
        let mut out = Vec::new();
        self.value(&mut out, kind, value, kind);
        out
    }

    fn value(&self, out: &mut Vec<u8>, kind: &str, value: &Json, at: &str) {
        let number = || value.as_f64().unwrap_or_else(|| panic!("{at}: expected a number, got {value}"));
        match kind {
            "bool" => out.push(u8::from(value.as_bool().unwrap_or_else(|| panic!("{at}: expected a bool, got {value}")))),
            "byte" => out.push(number() as u8),
            "int" | "int64" => varint(out, number() as i64),
            "uint" | "uint64" => varuint(out, number() as u64),
            "float" => float(out, number() as f32),
            "string" => text(out, value.as_str().unwrap_or_else(|| panic!("{at}: expected text, got {value}"))),
            _ => self.composite(out, kind, value, at),
        }
    }

    fn composite(&self, out: &mut Vec<u8>, kind: &str, value: &Json, at: &str) {
        let d = &self.definitions[*self.index.get(kind).unwrap_or_else(|| panic!("{at}: no type {kind}"))];
        if d.kind == Kind::Enum {
            let name = value.as_str().unwrap_or_else(|| panic!("{at}: expected a name, got {value}"));
            let field = d.fields.iter().find(|f| f.name == name).unwrap_or_else(|| panic!("{at}: {kind} has no {name}"));
            return varuint(out, u64::from(field.value));
        }
        let object = value.as_object().unwrap_or_else(|| panic!("{at}: expected an object, got {value}"));
        if let Some(unknown) = object.keys().find(|k| !d.fields.iter().any(|f| f.name == **k)) {
            panic!("{at}: {kind} has no field {unknown}");
        }
        for f in &d.fields {
            let at = format!("{at}.{}", f.name);
            let Some(v) = object.get(&f.name) else {
                assert!(d.kind == Kind::Message, "{at}: missing in struct");
                continue;
            };
            if d.kind == Kind::Message {
                varuint(out, u64::from(f.value));
            }
            if f.array {
                let items = v.as_array().unwrap_or_else(|| panic!("{at}: expected a list, got {v}"));
                varuint(out, items.len() as u64);
                items.iter().for_each(|i| self.value(out, &f.kind, i, &at));
            } else {
                self.value(out, &f.kind, v, &at);
            }
        }
        if d.kind == Kind::Message {
            out.push(0);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Packing {
    Deflate,
    Zstd,
}

pub fn deflate(bytes: &[u8]) -> Vec<u8> {
    let mut out = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
    out.write_all(bytes).unwrap();
    out.finish().unwrap()
}

/// The `canvas.fig` container.
pub fn container(schema: &[u8], message: &[u8], packing: Packing) -> Vec<u8> {
    let message = match packing {
        Packing::Deflate => deflate(message),
        Packing::Zstd => zstd::encode_all(message, 3).unwrap(),
    };
    let mut out = b"fig-kiwi".to_vec();
    out.extend(106u32.to_le_bytes());
    for chunk in [deflate(schema), message] {
        out.extend((chunk.len() as u32).to_le_bytes());
        out.extend(chunk);
    }
    out
}

pub fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in entries {
        zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// Session of all nodes the builder makes.
const SESSION: u32 = 1;

pub fn g(id: u32) -> Json {
    json!({ "sessionID": SESSION, "localID": id })
}

pub fn rgba(hex: u32, a: f64) -> Json {
    let part = |shift: u32| f64::from(hex >> shift & 255) / 255.0;
    json!({ "r": part(16), "g": part(8), "b": part(0), "a": a })
}

pub fn solid(hex: u32) -> Json {
    json!({ "type": "SOLID", "color": rgba(hex, 1.0), "opacity": 1.0, "visible": true, "blendMode": "NORMAL" })
}

/// Placement and size, merged with other fields.
pub fn at(x: f64, y: f64, w: f64, h: f64, more: Json) -> Json {
    let mut out = json!({
        "size": { "x": w, "y": h },
        "transform": { "m00": 1, "m01": 0, "m02": x, "m10": 0, "m11": 1, "m12": y },
    });
    merge(&mut out, more);
    out
}

/// Like `at`, turned by `degrees` around the upper left corner.
pub fn turned(x: f64, y: f64, w: f64, h: f64, degrees: f64, more: Json) -> Json {
    let (s, c) = degrees.to_radians().sin_cos();
    let mut out = at(x, y, w, h, more);
    out["transform"] = json!({ "m00": c, "m01": -s, "m02": x, "m10": s, "m11": c, "m12": y });
    out
}

pub fn merge(into: &mut Json, more: Json) {
    if let (Json::Object(into), Json::Object(more)) = (into, more) {
        into.extend(more);
    }
}

#[derive(Default)]
pub struct Fig {
    pub name: String,
    nodes: Vec<Json>,
    blobs: Vec<Json>,
    images: Vec<(String, Vec<u8>)>,
}

impl Fig {
    pub fn new(name: &str) -> Self {
        let mut out = Self { name: name.into(), ..Self::default() };
        out.nodes.push(json!({ "guid": { "sessionID": 0, "localID": 0 }, "phase": "CREATED", "type": "DOCUMENT", "name": "Document" }));
        out
    }

    pub fn page(&mut self, id: u32, name: &str, more: Json) {
        let mut node = json!({ "type": "CANVAS", "name": name, "backgroundColor": rgba(0xf5f5f5, 1.0), "backgroundEnabled": true });
        merge(&mut node, more);
        self.push(id, json!({ "sessionID": 0, "localID": 0 }), node);
    }

    pub fn add(&mut self, id: u32, parent: u32, kind: &str, name: &str, more: Json) {
        let mut node = json!({ "type": kind, "name": name });
        merge(&mut node, more);
        self.push(id, g(parent), node);
    }

    fn push(&mut self, id: u32, parent: Json, mut node: Json) {
        let position = format!("{:06}", self.nodes.len());
        let Json::Object(fields) = &mut node else { return };
        fields.insert("guid".into(), g(id));
        fields.insert("phase".into(), "CREATED".into());
        fields.insert("parentIndex".into(), json!({ "guid": parent, "position": position }));
        self.nodes.push(node);
    }

    pub fn edit(&mut self, id: u32, more: Json) {
        merge(self.nodes.iter_mut().find(|n| n["guid"] == g(id)).unwrap(), more);
    }

    pub fn blob(&mut self, bytes: Vec<u8>) -> usize {
        self.blobs.push(json!({ "bytes": bytes }));
        self.blobs.len() - 1
    }

    /// Adds a picture. The name of a real one is its SHA-1; any 20 bytes will do.
    pub fn image(&mut self, bytes: Vec<u8>) -> Json {
        let hash = &Sha256::digest(&bytes)[..20];
        let name: String = hash.iter().map(|b| format!("{b:02x}")).collect();
        self.images.push((name, bytes));
        json!({ "hash": hash })
    }

    pub fn message(&self) -> Json {
        json!({ "type": "NODE_CHANGES", "sessionID": 0, "ackID": 0, "nodeChanges": self.nodes, "blobs": self.blobs })
    }

    pub fn canvas(&self, packing: Packing) -> Vec<u8> {
        let encoder = Encoder::new(&std::env::var("FIG_KIWI_SCHEMA").map_or_else(|_| SCHEMA.into(), |p| std::fs::read_to_string(p).unwrap()));
        container(&encoder.schema(), &encoder.encode("Message", &self.message()), packing)
    }

    pub fn build(&self, packing: Packing) -> Vec<u8> {
        let canvas = self.canvas(packing);
        let meta = json!({ "client_meta": { "background_color": rgba(0xf5f5f5, 1.0) }, "file_name": self.name }).to_string();
        let images: Vec<_> = self.images.iter().map(|(n, b)| (format!("images/{n}"), b)).collect();
        let mut entries: Vec<(&str, &[u8])> = vec![("canvas.fig", &canvas), ("meta.json", meta.as_bytes()), ("thumbnail.png", b"")];
        entries.extend(images.iter().map(|(n, b)| (n.as_str(), b.as_slice())));
        zip(&entries)
    }
}

/// A path in the binary form of `commandsBlob`: letters with their coordinates.
pub fn commands(list: &[(char, &[f32])]) -> Vec<u8> {
    let mut out = Vec::new();
    for (letter, numbers) in list {
        out.push(match letter {
            'Z' => 0,
            'M' => 1,
            'L' => 2,
            'Q' => 3,
            _ => 4,
        });
        out.extend(numbers.iter().flat_map(|n| n.to_le_bytes()));
    }
    out
}

/// A vector network: vertices (x, y), segments (start, tangent, end, tangent) and regions
/// (style, loops of segments).
pub fn network(vertices: &[(u32, f32, f32)], segments: &[(u32, [f32; 2], u32, [f32; 2])], regions: &[(u32, &[&[u32]])]) -> Vec<u8> {
    let mut out: Vec<u8> = [vertices.len(), segments.len(), regions.len()].iter().flat_map(|n| (*n as u32).to_le_bytes()).collect();
    let mut put = |bytes: [u8; 4]| out.extend(bytes);
    for (style, x, y) in vertices {
        put(style.to_le_bytes());
        put(x.to_le_bytes());
        put(y.to_le_bytes());
    }
    for (start, a, end, b) in segments {
        put(0u32.to_le_bytes());
        put(start.to_le_bytes());
        a.iter().for_each(|n| put(n.to_le_bytes()));
        put(end.to_le_bytes());
        b.iter().for_each(|n| put(n.to_le_bytes()));
    }
    for (style, loops) in regions {
        // The lowest bit is the winding rule, 1 for "nonzero".
        put((style << 1 | 1).to_le_bytes());
        put((loops.len() as u32).to_le_bytes());
        for segments in *loops {
            put((segments.len() as u32).to_le_bytes());
            segments.iter().for_each(|s| put(s.to_le_bytes()));
        }
    }
    out
}

/// A PNG with four coloured quarters, so its orientation can be seen.
pub fn picture(w: u32, h: u32) -> Vec<u8> {
    let mut raw = Vec::new();
    for y in 0..h {
        raw.push(0);
        for x in 0..w {
            raw.extend(match (x * 2 < w, y * 2 < h) {
                (true, true) => [230u8, 60, 60],
                (false, true) => [60, 160, 230],
                (true, false) => [250, 200, 60],
                (false, false) => [60, 180, 110],
            });
        }
    }
    let mut zlib = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    zlib.write_all(&raw).unwrap();
    let mut header = Vec::new();
    header.extend(w.to_be_bytes());
    header.extend(h.to_be_bytes());
    header.extend([8, 2, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    for (kind, data) in [(b"IHDR", header), (b"IDAT", zlib.finish().unwrap()), (b"IEND", Vec::new())] {
        out.extend((data.len() as u32).to_be_bytes());
        let body = [kind.as_slice(), &data].concat();
        let mut crc = flate2::Crc::new();
        crc.update(&body);
        out.extend(body);
        out.extend(crc.sum().to_be_bytes());
    }
    out
}

/// Fields of a text layer. `runs` are texts with the fields that differ from the layer.
pub fn text_data(runs: &[(&str, Json)]) -> Json {
    let (mut characters, mut ids, mut table) = (String::new(), Vec::new(), Vec::new());
    for (i, (part, style)) in runs.iter().enumerate() {
        let plain = style.as_object().is_none_or(Map::is_empty);
        let id = if plain { 0 } else { i + 1 };
        characters.push_str(part);
        ids.extend(std::iter::repeat_n(id, part.encode_utf16().count()));
        if !plain {
            let mut style = style.clone();
            merge(&mut style, json!({ "styleID": id }));
            table.push(style);
        }
    }
    json!({ "characters": characters, "characterStyleIDs": ids, "styleOverrideTable": table })
}

pub fn font(family: &str, style: &str) -> Json {
    json!({ "family": family, "style": style, "postscript": "" })
}
