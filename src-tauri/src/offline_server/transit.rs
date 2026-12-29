//! Transit+JSON, the wire and storage format of Penpot.
//!
//! The reader takes every form Penpot produces: cached and verbose JSON, `["^ ", ...]` maps, composite keys and
//! tagged values. The writer produces the cached form that `transit-clj` and `transit-cljs` produce.
//! Unknown tags are kept as [`Transit::Tagged`], so data that this version does not know survives a round trip.
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde_json::Value;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use crate::error::{Result, StudioError};

/// Nesting deeper than this is refused, which also bounds the recursion of every other function here.
const MAX_DEPTH: usize = 256;
/// Largest document accepted by [`Transit::decode`].
const MAX_INPUT: usize = 512 * 1024 * 1024;
/// Two bytes of input can repeat a long cached string, so the size of all repeated strings is limited too.
const MAX_CACHE_EXPANSION: usize = 512 * 1024 * 1024;

const CACHE_CODE_BASE: usize = 44;
const CACHE_CODE_FIRST: usize = 48;
const MAX_CACHE_ENTRIES: usize = CACHE_CODE_BASE * CACHE_CODE_BASE;
const MIN_CACHEABLE_LEN: usize = 4;
/// Integers beyond this lose digits in JavaScript and travel as strings.
const MAX_SAFE_INTEGER: i64 = (1 << 53) - 1;

#[derive(Debug, Clone, Default, PartialEq)]
pub enum Transit {
    #[default]
    Nil,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    /// Without the leading colon: `page-id`, `penpot/path-data`.
    Keyword(String),
    Symbol(String),
    Uuid(Uuid),
    /// Milliseconds since the Unix epoch.
    Instant(i64),
    Uri(String),
    /// Binary data (`~b`), for example the content of a `penpot/path-data` value.
    Bytes(Vec<u8>),
    List(Vec<Transit>),
    Vector(Vec<Transit>),
    Set(Vec<Transit>),
    /// Insertion order is kept.
    Map(Vec<(Transit, Transit)>),
    /// Any other tag, for example `shape`, `rect`, `point`, `matrix`. One-letter tags hold the text of a scalar
    /// without its own variant (`n` and `f`: numbers of any size, `c`: character).
    Tagged(String, Box<Transit>),
}

fn invalid(text: impl std::fmt::Display) -> StudioError {
    StudioError::InvalidInput(format!("invalid Transit data: {text}"))
}

// --- construction and access

impl Transit {
    pub fn kw(name: impl Into<String>) -> Self {
        Self::Keyword(name.into())
    }

    pub fn str(text: impl Into<String>) -> Self {
        Self::Str(text.into())
    }

    /// A map with keyword keys.
    pub fn map<K: Into<String>, V: Into<Transit>>(entries: impl IntoIterator<Item = (K, V)>) -> Self {
        Self::Map(entries.into_iter().map(|(key, value)| (Self::kw(key), value.into())).collect())
    }

    pub fn vector<V: Into<Transit>>(items: impl IntoIterator<Item = V>) -> Self {
        Self::Vector(items.into_iter().map(Into::into).collect())
    }

    pub fn set_of<V: Into<Transit>>(items: impl IntoIterator<Item = V>) -> Self {
        Self::Set(items.into_iter().map(Into::into).collect())
    }

    pub fn tagged(tag: impl Into<String>, value: Transit) -> Self {
        Self::Tagged(tag.into(), Box::new(value))
    }

    /// The current time.
    pub fn now() -> Self {
        Self::Instant(OffsetDateTime::now_utc().unix_timestamp_nanos().div_euclid(1_000_000) as i64)
    }

    pub fn is_nil(&self) -> bool {
        matches!(self, Self::Nil)
    }

    /// Entries of a map; looks through a `Tagged` wrapper around a map.
    pub fn entries(&self) -> Option<&Vec<(Transit, Transit)>> {
        match self {
            Self::Map(entries) => Some(entries),
            Self::Tagged(_, inner) => match inner.as_ref() {
                Self::Map(entries) => Some(entries),
                _ => None,
            },
            _ => None,
        }
    }

    pub fn entries_mut(&mut self) -> Option<&mut Vec<(Transit, Transit)>> {
        match self {
            Self::Map(entries) => Some(entries),
            Self::Tagged(_, inner) => match inner.as_mut() {
                Self::Map(entries) => Some(entries),
                _ => None,
            },
            _ => None,
        }
    }

    /// Items of a list, vector or set.
    pub fn items(&self) -> Option<&Vec<Transit>> {
        match self {
            Self::List(items) | Self::Vector(items) | Self::Set(items) => Some(items),
            _ => None,
        }
    }

    pub fn items_mut(&mut self) -> Option<&mut Vec<Transit>> {
        match self {
            Self::List(items) | Self::Vector(items) | Self::Set(items) => Some(items),
            _ => None,
        }
    }

    pub fn into_items(self) -> Option<Vec<Transit>> {
        match self {
            Self::List(items) | Self::Vector(items) | Self::Set(items) => Some(items),
            _ => None,
        }
    }

    /// Value of a keyword key; looks through a `Tagged` wrapper around a map.
    pub fn get(&self, keyword: &str) -> Option<&Transit> {
        self.entries()?.iter().find(|(key, _)| key.is_kw(keyword)).map(|(_, value)| value)
    }

    pub fn get_mut(&mut self, keyword: &str) -> Option<&mut Transit> {
        self.entries_mut()?.iter_mut().find(|(key, _)| key.is_kw(keyword)).map(|(_, value)| value)
    }

    /// Like [`Transit::get`], but a `nil` value counts as absent.
    pub fn get_some(&self, keyword: &str) -> Option<&Transit> {
        self.get(keyword).filter(|value| !value.is_nil())
    }

    /// `get` through several keyword keys.
    pub fn get_in(&self, path: &[&str]) -> Option<&Transit> {
        path.iter().try_fold(self, |value, key| value.get(key))
    }

    /// Value of any key, for example a UUID in `pages-index`.
    pub fn get_key(&self, key: &Transit) -> Option<&Transit> {
        self.entries()?.iter().find(|(k, _)| k == key).map(|(_, value)| value)
    }

    pub fn get_key_mut(&mut self, key: &Transit) -> Option<&mut Transit> {
        self.entries_mut()?.iter_mut().find(|(k, _)| k == key).map(|(_, value)| value)
    }

    /// Sets a keyword key and returns the old value. `Nil` becomes a map first; other values that are no map stay
    /// unchanged.
    pub fn set(&mut self, keyword: &str, value: impl Into<Transit>) -> Option<Transit> {
        if let Some(slot) = self.get_mut(keyword) {
            return Some(std::mem::replace(slot, value.into()));
        }
        self.push_entry(Self::kw(keyword), value.into());
        None
    }

    pub fn set_key(&mut self, key: Transit, value: impl Into<Transit>) -> Option<Transit> {
        if let Some(slot) = self.get_key_mut(&key) {
            return Some(std::mem::replace(slot, value.into()));
        }
        self.push_entry(key, value.into());
        None
    }

    fn push_entry(&mut self, key: Transit, value: Transit) {
        if self.is_nil() {
            *self = Self::Map(Vec::new());
        }
        if let Some(entries) = self.entries_mut() {
            entries.push((key, value));
        }
    }

    pub fn remove(&mut self, keyword: &str) -> Option<Transit> {
        let entries = self.entries_mut()?;
        let index = entries.iter().position(|(key, _)| key.is_kw(keyword))?;
        Some(entries.remove(index).1)
    }

    pub fn remove_key(&mut self, key: &Transit) -> Option<Transit> {
        let entries = self.entries_mut()?;
        let index = entries.iter().position(|(k, _)| k == key)?;
        Some(entries.remove(index).1)
    }

    pub fn is_kw(&self, name: &str) -> bool {
        matches!(self, Self::Keyword(keyword) if keyword == name)
    }

    pub fn as_kw(&self) -> Option<&str> {
        match self {
            Self::Keyword(name) => Some(name),
            _ => None,
        }
    }

    /// Text of a string. Keywords are not strings: use [`Transit::as_kw`] or [`Transit::as_name`].
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(text) => Some(text),
            _ => None,
        }
    }

    /// Text of a string, keyword or symbol, without the namespace check that Clojure's `name` does.
    pub fn as_name(&self) -> Option<&str> {
        match self {
            Self::Str(text) | Self::Keyword(text) | Self::Symbol(text) => Some(text),
            _ => None,
        }
    }

    /// Also accepts the text form, which plugins and the JSON API send.
    pub fn as_uuid(&self) -> Option<Uuid> {
        match self {
            Self::Uuid(id) => Some(*id),
            Self::Str(text) => Uuid::try_parse(text).ok(),
            _ => None,
        }
    }

    /// Integers, and floats without a fraction.
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(value) => Some(*value),
            Self::Float(value) if value.fract() == 0.0 && value.abs() < 9.0e18 => Some(*value as i64),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Int(value) => Some(*value as f64),
            Self::Float(value) => Some(*value),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(value) => Some(*value),
            _ => None,
        }
    }

    /// Milliseconds since the Unix epoch.
    pub fn as_instant(&self) -> Option<i64> {
        match self {
            Self::Instant(value) => Some(*value),
            _ => None,
        }
    }

    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Self::Bytes(value) => Some(value),
            _ => None,
        }
    }

    pub fn tag(&self) -> Option<&str> {
        match self {
            Self::Tagged(tag, _) => Some(tag),
            _ => None,
        }
    }

    /// Clojure's truth: everything except `nil` and `false`.
    pub fn is_truthy(&self) -> bool {
        !matches!(self, Self::Nil | Self::Bool(false))
    }

    /// Clojure's `=`: the order of maps and sets does not matter, lists equal vectors, `1` differs from `1.0`.
    /// The derived `==` compares the exact representation instead.
    pub fn equals(&self, other: &Transit) -> bool {
        match (self, other) {
            (Self::Float(a), Self::Float(b)) => a == b,
            (Self::List(a) | Self::Vector(a), Self::List(b) | Self::Vector(b)) => {
                a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.equals(b))
            }
            (Self::Set(a), Self::Set(b)) => a.len() == b.len() && a.iter().all(|a| b.iter().any(|b| a.equals(b))),
            (Self::Map(a), Self::Map(b)) => a.len() == b.len() && equal_entries(a, b),
            (Self::Tagged(tag_a, a), Self::Tagged(tag_b, b)) => tag_a == tag_b && a.equals(b),
            _ => self == other,
        }
    }
}

fn equal_entries(a: &[(Transit, Transit)], b: &[(Transit, Transit)]) -> bool {
    // Entries usually have the same order; the index is only built when the maps are large and shuffled.
    if a.iter().zip(b).all(|((ka, va), (kb, vb))| ka == kb && va.equals(vb)) {
        return true;
    }
    if a.len() > 32 {
        let index: HashMap<KeyRef<'_>, &Transit> =
            b.iter().filter_map(|(key, value)| Some((KeyRef::new(key)?, value))).collect();
        if index.len() == b.len() {
            return a.iter().all(|(key, value)| {
                KeyRef::new(key).and_then(|key| index.get(&key)).is_some_and(|other| value.equals(other))
            });
        }
    }
    a.iter().all(|(ka, va)| b.iter().find(|(kb, _)| ka.equals(kb)).is_some_and(|(_, vb)| va.equals(vb)))
}

#[derive(PartialEq, Eq, Hash)]
enum KeyRef<'a> {
    Str(&'a str),
    Keyword(&'a str),
    Uuid(Uuid),
    Int(i64),
}

impl<'a> KeyRef<'a> {
    fn new(key: &'a Transit) -> Option<Self> {
        match key {
            Transit::Str(text) => Some(Self::Str(text)),
            Transit::Keyword(name) => Some(Self::Keyword(name)),
            Transit::Uuid(id) => Some(Self::Uuid(*id)),
            Transit::Int(value) => Some(Self::Int(*value)),
            _ => None,
        }
    }
}

impl From<bool> for Transit {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}
impl From<i32> for Transit {
    fn from(value: i32) -> Self {
        Self::Int(value.into())
    }
}
impl From<i64> for Transit {
    fn from(value: i64) -> Self {
        Self::Int(value)
    }
}
impl From<f64> for Transit {
    fn from(value: f64) -> Self {
        Self::Float(value)
    }
}
impl From<&str> for Transit {
    fn from(value: &str) -> Self {
        Self::Str(value.to_owned())
    }
}
impl From<String> for Transit {
    fn from(value: String) -> Self {
        Self::Str(value)
    }
}
impl From<Uuid> for Transit {
    fn from(value: Uuid) -> Self {
        Self::Uuid(value)
    }
}
impl From<Vec<Transit>> for Transit {
    fn from(value: Vec<Transit>) -> Self {
        Self::Vector(value)
    }
}
impl<T: Into<Transit>> From<Option<T>> for Transit {
    fn from(value: Option<T>) -> Self {
        value.map_or(Self::Nil, Into::into)
    }
}

// --- reader

impl Transit {
    /// Reads cached or verbose Transit+JSON.
    pub fn decode(json: &[u8]) -> Result<Self> {
        if json.len() > MAX_INPUT {
            return Err(invalid("the document is too large"));
        }
        let text = std::str::from_utf8(json).map_err(|_| invalid("not UTF-8"))?;
        let mut reader = Reader { text, pos: 0, cache: Vec::new(), expanded: 0 };
        let value = reader.value(0)?;
        reader.skip_space();
        if reader.pos != text.len() {
            return Err(reader.error("unexpected text after the document"));
        }
        Ok(value)
    }
}

#[derive(Clone)]
enum Atom {
    Tag(String),
    Value(Transit),
}

struct Reader<'a> {
    text: &'a str,
    pos: usize,
    cache: Vec<Atom>,
    expanded: usize,
}

impl Reader<'_> {
    fn error(&self, text: &str) -> StudioError {
        invalid(format_args!("{text} at byte {}", self.pos))
    }

    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.pos).copied()
    }

    fn skip_space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.pos += 1;
        }
    }

    fn take(&mut self, byte: u8) -> bool {
        self.skip_space();
        let found = self.peek() == Some(byte);
        if found {
            self.pos += 1;
        }
        found
    }

    fn expect(&mut self, byte: u8) -> Result<()> {
        if self.take(byte) { Ok(()) } else { Err(self.error(&format!("expected '{}'", byte as char))) }
    }

    /// Reads the separator between two items; false at the closing `end`.
    fn more(&mut self, end: u8) -> Result<bool> {
        if self.take(end) {
            return Ok(false);
        }
        self.expect(b',')?;
        Ok(true)
    }

    fn value(&mut self, depth: usize) -> Result<Transit> {
        if depth > MAX_DEPTH {
            return Err(self.error("nested too deeply"));
        }
        self.skip_space();
        match self.peek() {
            Some(b'"') => match self.atom(false)? {
                Atom::Value(value) => Ok(value),
                Atom::Tag(_) => Err(self.error("a tag outside of a tagged value")),
            },
            Some(b'[') => {
                self.pos += 1;
                self.array(depth)
            }
            Some(b'{') => {
                self.pos += 1;
                self.object(depth)
            }
            Some(b't') => self.literal("true", Transit::Bool(true)),
            Some(b'f') => self.literal("false", Transit::Bool(false)),
            Some(b'n') => self.literal("null", Transit::Nil),
            Some(b'-' | b'0'..=b'9') => self.number(),
            Some(_) => Err(self.error("unexpected character")),
            None => Err(self.error("unexpected end")),
        }
    }

    /// Everything after `[`.
    fn array(&mut self, depth: usize) -> Result<Transit> {
        if self.take(b']') {
            return Ok(Transit::Vector(Vec::new()));
        }
        self.skip_space();
        let first = if self.peek() == Some(b'"') {
            let start = self.pos;
            let raw = self.string()?;
            if raw == "^ " {
                return self.array_map(depth);
            }
            match self.resolve(raw, false)? {
                Atom::Tag(tag) => {
                    if !self.take(b',') {
                        self.pos = start;
                        return Err(self.error("a tag without a value"));
                    }
                    let value = self.value(depth + 1)?;
                    self.expect(b']')?;
                    return self.tagged(tag, value);
                }
                Atom::Value(value) => value,
            }
        } else {
            self.value(depth + 1)?
        };
        let mut items = vec![first];
        while self.more(b']')? {
            items.push(self.value(depth + 1)?);
        }
        Ok(Transit::Vector(items))
    }

    /// `["^ ", key, value, ...]` after the marker.
    fn array_map(&mut self, depth: usize) -> Result<Transit> {
        let mut entries = Vec::new();
        while self.more(b']')? {
            let key = self.map_key(depth)?;
            self.expect(b',')?;
            entries.push((key, self.value(depth + 1)?));
        }
        Ok(Transit::Map(unique(entries)))
    }

    fn map_key(&mut self, depth: usize) -> Result<Transit> {
        self.skip_space();
        if self.peek() != Some(b'"') {
            return self.value(depth + 1);
        }
        match self.atom(true)? {
            Atom::Value(key) => Ok(key),
            Atom::Tag(_) => Err(self.error("a tag as a map key")),
        }
    }

    /// Verbose form after `{`: a map, or one tagged value.
    fn object(&mut self, depth: usize) -> Result<Transit> {
        let mut entries = Vec::new();
        if self.take(b'}') {
            return Ok(Transit::Map(entries));
        }
        loop {
            self.skip_space();
            if self.peek() != Some(b'"') {
                return Err(self.error("expected a key"));
            }
            let key = self.atom(true)?;
            self.expect(b':')?;
            let value = self.value(depth + 1)?;
            match key {
                Atom::Value(key) => entries.push((key, value)),
                Atom::Tag(tag) if entries.is_empty() => {
                    self.expect(b'}')?;
                    return self.tagged(tag, value);
                }
                Atom::Tag(_) => return Err(self.error("a tag as a map key")),
            }
            if !self.more(b'}')? {
                return Ok(Transit::Map(unique(entries)));
            }
        }
    }

    fn tagged(&self, tag: String, value: Transit) -> Result<Transit> {
        Ok(match (tag.as_str(), value) {
            ("'", value) => value,
            ("set", Transit::Vector(items)) => Transit::Set(items),
            ("list", Transit::Vector(items)) => Transit::List(items),
            ("cmap", Transit::Vector(items)) => {
                if items.len() % 2 != 0 {
                    return Err(self.error("a composite map with an odd number of items"));
                }
                let mut entries = Vec::with_capacity(items.len() / 2);
                let mut items = items.into_iter();
                while let (Some(key), Some(value)) = (items.next(), items.next()) {
                    entries.push((key, value));
                }
                Transit::Map(unique(entries))
            }
            ("uri", Transit::Str(uri)) => Transit::Uri(uri),
            (tag, Transit::Str(text)) if tag.chars().count() == 1 => scalar(tag, &text)?,
            (_, value) => Transit::Tagged(tag, Box::new(value)),
        })
    }

    fn literal(&mut self, word: &str, value: Transit) -> Result<Transit> {
        if self.text.as_bytes()[self.pos..].starts_with(word.as_bytes()) {
            self.pos += word.len();
            Ok(value)
        } else {
            Err(self.error("unexpected word"))
        }
    }

    fn number(&mut self) -> Result<Transit> {
        let start = self.pos;
        while matches!(self.peek(), Some(b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9')) {
            self.pos += 1;
        }
        let text = &self.text[start..self.pos];
        let integer = !text.bytes().any(|byte| matches!(byte, b'.' | b'e' | b'E'));
        if integer && let Ok(value) = text.parse::<i64>() {
            return Ok(Transit::Int(value));
        }
        match text.parse::<f64>() {
            Ok(value) if value.is_finite() => Ok(Transit::Float(value)),
            _ => Err(self.error("invalid number")),
        }
    }

    fn atom(&mut self, as_map_key: bool) -> Result<Atom> {
        let raw = self.string()?;
        self.resolve(raw, as_map_key)
    }

    fn resolve(&mut self, raw: String, as_map_key: bool) -> Result<Atom> {
        if raw.starts_with('^') && raw != "^ " {
            let atom = cache_index(&raw)
                .and_then(|index| self.cache.get(index))
                .ok_or_else(|| self.error("unknown cache code"))?
                .clone();
            self.expanded += match &atom {
                Atom::Tag(text) => text.len(),
                Atom::Value(value) => value.as_name().map_or(0, str::len),
            };
            if self.expanded > MAX_CACHE_EXPANSION {
                return Err(self.error("the document expands to too much data"));
            }
            return Ok(atom);
        }
        let cacheable = is_cacheable(&raw, as_map_key);
        let atom = match raw.strip_prefix("~#") {
            Some(tag) => Atom::Tag(tag.to_owned()),
            None => Atom::Value(parse_text(raw)?),
        };
        if cacheable {
            if self.cache.len() == MAX_CACHE_ENTRIES {
                self.cache.clear();
            }
            self.cache.push(atom.clone());
        }
        Ok(atom)
    }

    /// A JSON string, starting at its opening quote.
    fn string(&mut self) -> Result<String> {
        self.pos += 1;
        let bytes = self.text.as_bytes();
        let mut out = String::new();
        let mut start = self.pos;
        loop {
            match bytes.get(self.pos) {
                Some(b'"') => {
                    out.push_str(&self.text[start..self.pos]);
                    self.pos += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    out.push_str(&self.text[start..self.pos]);
                    self.pos += 1;
                    self.escape(&mut out)?;
                    start = self.pos;
                }
                Some(0..=0x1f) => return Err(self.error("control character in a string")),
                Some(_) => self.pos += 1,
                None => return Err(self.error("unterminated string")),
            }
        }
    }

    fn escape(&mut self, out: &mut String) -> Result<()> {
        let byte = self.peek().ok_or_else(|| self.error("unterminated string"))?;
        self.pos += 1;
        out.push(match byte {
            b'"' => '"',
            b'\\' => '\\',
            b'/' => '/',
            b'b' => '\u{8}',
            b'f' => '\u{c}',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'u' => {
                let high = self.hex4()?;
                if (0xd800..0xdc00).contains(&high) && self.text.as_bytes()[self.pos..].starts_with(b"\\u") {
                    let before = self.pos;
                    self.pos += 2;
                    let low = self.hex4()?;
                    if (0xdc00..0xe000).contains(&low) {
                        char::from_u32(0x10000 + ((high - 0xd800) << 10) + (low - 0xdc00)).unwrap_or('\u{fffd}')
                    } else {
                        self.pos = before;
                        '\u{fffd}'
                    }
                } else {
                    // JavaScript strings can hold half of a surrogate pair, UTF-8 cannot.
                    char::from_u32(high).unwrap_or('\u{fffd}')
                }
            }
            _ => return Err(self.error("invalid escape")),
        });
        Ok(())
    }

    fn hex4(&mut self) -> Result<u32> {
        let digits = self.text.get(self.pos..self.pos + 4).filter(|text| text.bytes().all(|b| b.is_ascii_hexdigit()));
        let value = digits.and_then(|text| u32::from_str_radix(text, 16).ok());
        self.pos += 4;
        value.ok_or_else(|| self.error("invalid escape"))
    }
}

/// Later entries win, as in Clojure. Penpot never writes a key twice, so this is only a guard.
fn unique(entries: Vec<(Transit, Transit)>) -> Vec<(Transit, Transit)> {
    let duplicate = {
        let mut seen = HashSet::with_capacity(entries.len());
        entries.iter().any(|(key, _)| KeyRef::new(key).is_some_and(|key| !seen.insert(key)))
    };
    if !duplicate {
        return entries;
    }
    let mut seen = HashSet::new();
    let mut keep: Vec<bool> =
        entries.iter().rev().map(|(key, _)| KeyRef::new(key).is_none_or(|key| seen.insert(key))).collect();
    keep.reverse();
    entries.into_iter().zip(keep).filter_map(|(entry, keep)| keep.then_some(entry)).collect()
}

fn is_cacheable(text: &str, as_map_key: bool) -> bool {
    // The length is counted in UTF-16 units by both reference implementations.
    let long = text.len() >= MIN_CACHEABLE_LEN && text.encode_utf16().take(MIN_CACHEABLE_LEN).count() == MIN_CACHEABLE_LEN;
    long && (as_map_key || matches!(text.as_bytes(), [b'~', b':' | b'$' | b'#', ..]))
}

fn cache_index(code: &str) -> Option<usize> {
    let digit = |byte: u8| usize::from(byte).checked_sub(CACHE_CODE_FIRST).filter(|digit| *digit < CACHE_CODE_BASE);
    match code.as_bytes() {
        [b'^', low] => digit(*low),
        [b'^', high, low] => Some(digit(*high)? * CACHE_CODE_BASE + digit(*low)?),
        _ => None,
    }
}

fn parse_text(raw: String) -> Result<Transit> {
    let Some(rest) = raw.strip_prefix('~') else {
        return Ok(Transit::Str(raw));
    };
    let Some(kind) = rest.chars().next() else {
        return Err(invalid("a lone '~'"));
    };
    if matches!(kind, '~' | '^' | '`') {
        return Ok(Transit::Str(rest.to_owned()));
    }
    let (tag, text) = rest.split_at(kind.len_utf8());
    scalar(tag, text)
}

fn scalar(tag: &str, text: &str) -> Result<Transit> {
    let bad = || invalid(format_args!("cannot read the value ~{tag}{}", text.chars().take(64).collect::<String>()));
    Ok(match tag {
        ":" => Transit::Keyword(text.to_owned()),
        "$" => Transit::Symbol(text.to_owned()),
        "u" => Transit::Uuid(Uuid::try_parse(text).map_err(|_| bad())?),
        "m" => Transit::Instant(text.parse().map_err(|_| bad())?),
        "t" => {
            let time = OffsetDateTime::parse(text, &Rfc3339).map_err(|_| bad())?;
            Transit::Instant((time.unix_timestamp_nanos().div_euclid(1_000_000)) as i64)
        }
        "i" | "n" => match text.parse() {
            Ok(value) => Transit::Int(value),
            Err(_) if !text.is_empty() && text.trim_start_matches(['-', '+']).bytes().all(|b| b.is_ascii_digit()) => {
                Transit::Tagged("n".into(), Box::new(Transit::Str(text.to_owned())))
            }
            Err(_) => return Err(bad()),
        },
        "d" => Transit::Float(text.parse().map_err(|_| bad())?),
        "z" => Transit::Float(match text {
            "NaN" => f64::NAN,
            "INF" => f64::INFINITY,
            "-INF" => f64::NEG_INFINITY,
            _ => return Err(bad()),
        }),
        "_" => Transit::Nil,
        "?" => Transit::Bool(match text {
            "t" => true,
            "f" => false,
            _ => return Err(bad()),
        }),
        "r" => Transit::Uri(text.to_owned()),
        "b" => Transit::Bytes(BASE64.decode(text).map_err(|_| bad())?),
        "'" => Transit::Str(text.to_owned()),
        _ => Transit::Tagged(tag.to_owned(), Box::new(Transit::Str(text.to_owned()))),
    })
}

// --- writer

impl Transit {
    /// Writes cached Transit+JSON, the form both Penpot sides read.
    pub fn encode(&self) -> Vec<u8> {
        let mut writer = Writer { out: String::with_capacity(4096), cache: HashMap::new() };
        // A scalar document is quoted, because old JSON parsers only accept arrays and objects.
        if matches!(self, Self::List(_) | Self::Vector(_) | Self::Set(_) | Self::Map(_) | Self::Tagged(..)) {
            writer.value(self);
        } else {
            writer.out.push_str("[\"~#'\",");
            writer.value(self);
            writer.out.push(']');
        }
        writer.out.into_bytes()
    }

    /// Text of a scalar as a map key, or `None` when the key needs a composite map.
    fn key_text(&self) -> Option<String> {
        Some(match self {
            Self::Nil => "~_".into(),
            Self::Bool(value) => if *value { "~?t" } else { "~?f" }.into(),
            Self::Int(value) => format!("~i{value}"),
            Self::Float(value) if value.is_finite() => format!("~d{value:?}"),
            Self::Str(_)
            | Self::Float(_)
            | Self::Keyword(_)
            | Self::Symbol(_)
            | Self::Uuid(_)
            | Self::Instant(_)
            | Self::Bytes(_) => self.scalar_text()?,
            Self::Tagged(tag, value) if is_short(tag) => match value.as_ref() {
                Self::Str(text) => format!("~{tag}{text}"),
                _ => return None,
            },
            _ => return None,
        })
    }

    /// Text of a scalar that is written as a JSON string.
    fn scalar_text(&self) -> Option<String> {
        Some(match self {
            Self::Str(text) if text.starts_with(['~', '^', '`']) => format!("~{text}"),
            Self::Str(text) => text.clone(),
            Self::Keyword(name) => format!("~:{name}"),
            Self::Symbol(name) => format!("~${name}"),
            Self::Uuid(id) => format!("~u{id}"),
            Self::Instant(millis) => format!("~m{millis}"),
            Self::Bytes(bytes) => format!("~b{}", BASE64.encode(bytes)),
            Self::Int(value) => format!("~i{value}"),
            Self::Float(value) if value.is_nan() => "~zNaN".into(),
            Self::Float(value) if value.is_infinite() => if *value > 0.0 { "~zINF" } else { "~z-INF" }.into(),
            _ => return None,
        })
    }
}

fn is_short(tag: &str) -> bool {
    tag.chars().count() == 1
}

struct Writer {
    out: String,
    cache: HashMap<String, usize>,
}

impl Writer {
    fn value(&mut self, value: &Transit) {
        match value {
            Transit::Nil => self.out.push_str("null"),
            Transit::Bool(value) => self.out.push_str(if *value { "true" } else { "false" }),
            Transit::Int(number) if (-MAX_SAFE_INTEGER..=MAX_SAFE_INTEGER).contains(number) => {
                // Writing to a String cannot fail.
                let _ = write!(self.out, "{number}");
            }
            Transit::Float(number) if number.is_finite() => {
                let _ = write!(self.out, "{number:?}");
            }
            // The two most frequent texts of a file avoid the intermediate String.
            Transit::Str(text) if !text.starts_with(['~', '^', '`']) => self.json_string(text),
            Transit::Uuid(id) => {
                let _ = write!(self.out, "\"~u{id}\"");
            }
            Transit::List(items) => self.tagged("~#list", |writer| writer.items(items)),
            Transit::Vector(items) => self.items(items),
            Transit::Set(items) => self.tagged("~#set", |writer| writer.items(items)),
            Transit::Map(entries) => self.map(entries),
            Transit::Uri(uri) => self.tagged("~#uri", |writer| writer.value(&Transit::Str(uri.clone()))),
            Transit::Tagged(tag, inner) => match inner.as_ref() {
                Transit::Str(text) if is_short(tag) => self.json_string(&format!("~{tag}{text}")),
                inner => self.tagged(&format!("~#{tag}"), |writer| writer.value(inner)),
            },
            scalar => match scalar.scalar_text() {
                Some(text) => self.text(&text, false),
                None => self.out.push_str("null"),
            },
        }
    }

    fn items(&mut self, items: &[Transit]) {
        self.out.push('[');
        for (index, item) in items.iter().enumerate() {
            if index > 0 {
                self.out.push(',');
            }
            self.value(item);
        }
        self.out.push(']');
    }

    fn map(&mut self, entries: &[(Transit, Transit)]) {
        let keys: Option<Vec<String>> = entries.iter().map(|(key, _)| key.key_text()).collect();
        let Some(keys) = keys else {
            return self.tagged("~#cmap", |writer| {
                writer.out.push('[');
                for (index, (key, value)) in entries.iter().enumerate() {
                    if index > 0 {
                        writer.out.push(',');
                    }
                    writer.value(key);
                    writer.out.push(',');
                    writer.value(value);
                }
                writer.out.push(']');
            });
        };
        self.out.push_str("[\"^ \"");
        for (key, (_, value)) in keys.iter().zip(entries) {
            self.out.push(',');
            self.text(key, true);
            self.out.push(',');
            self.value(value);
        }
        self.out.push(']');
    }

    fn tagged(&mut self, tag: &str, value: impl FnOnce(&mut Self)) {
        self.out.push('[');
        self.text(tag, false);
        self.out.push(',');
        value(self);
        self.out.push(']');
    }

    fn text(&mut self, text: &str, as_map_key: bool) {
        if !is_cacheable(text, as_map_key) {
            return self.json_string(text);
        }
        if let Some(index) = self.cache.get(text) {
            let (high, low) = (index / CACHE_CODE_BASE, index % CACHE_CODE_BASE);
            self.out.push_str("\"^");
            for digit in [Some(high).filter(|high| *high > 0), Some(low)].into_iter().flatten() {
                self.json_char(char::from((digit + CACHE_CODE_FIRST) as u8));
            }
            return self.out.push('"');
        }
        if self.cache.len() == MAX_CACHE_ENTRIES {
            self.cache.clear();
        }
        self.cache.insert(text.to_owned(), self.cache.len());
        self.json_string(text);
    }

    fn json_string(&mut self, text: &str) {
        self.out.push('"');
        let mut start = 0;
        for (index, byte) in text.bytes().enumerate() {
            if matches!(byte, b'"' | b'\\' | 0..=0x1f) {
                self.out.push_str(&text[start..index]);
                self.json_char(char::from(byte));
                start = index + 1;
            }
        }
        self.out.push_str(&text[start..]);
        self.out.push('"');
    }

    fn json_char(&mut self, char: char) {
        match char {
            '"' => self.out.push_str("\\\""),
            '\\' => self.out.push_str("\\\\"),
            '\n' => self.out.push_str("\\n"),
            '\r' => self.out.push_str("\\r"),
            '\t' => self.out.push_str("\\t"),
            control @ '\0'..='\u{1f}' => {
                let _ = write!(self.out, "\\u{:04x}", u32::from(control));
            }
            other => self.out.push(other),
        }
    }
}

// --- plain JSON, as Penpot's JSON API converts it

impl Transit {
    /// JSON as the backend answers it to `Accept: application/json`: camelCase keys; keywords, UUIDs and times as text.
    pub fn to_json(&self) -> Value {
        match self {
            Self::Nil => Value::Null,
            Self::Bool(value) => Value::Bool(*value),
            Self::Int(value) => Value::from(*value),
            // JSON has no NaN and no infinity.
            Self::Float(value) => Value::from(*value),
            Self::Keyword(name) => Value::from(local_name(name)),
            Self::Str(text) | Self::Symbol(text) | Self::Uri(text) => Value::from(text.as_str()),
            Self::Uuid(id) => Value::from(id.to_string()),
            Self::Instant(millis) => rfc3339(*millis).map_or(Value::Null, Value::from),
            Self::Bytes(bytes) => Value::from(BASE64.encode(bytes)),
            Self::List(items) | Self::Vector(items) | Self::Set(items) => items.iter().map(Self::to_json).collect(),
            Self::Map(entries) => {
                Value::Object(entries.iter().map(|(key, value)| (key.json_key(), value.to_json())).collect())
            }
            Self::Tagged(tag, inner) => match (tag.as_str(), inner.as_ref()) {
                ("ordered-map", Self::Vector(pairs)) => Value::Object(
                    pairs
                        .iter()
                        .filter_map(|pair| match pair.items().map(Vec::as_slice) {
                            Some([key, value]) => Some((key.json_key(), value.to_json())),
                            _ => None,
                        })
                        .collect(),
                ),
                (_, inner) => inner.to_json(),
            },
        }
    }

    fn json_key(&self) -> String {
        match self {
            Self::Keyword(name) | Self::Symbol(name) => camel(local_name(name)),
            Self::Str(text) => text.clone(),
            Self::Uuid(id) => id.to_string(),
            other => match other.to_json() {
                Value::String(text) => text,
                value => value.to_string(),
            },
        }
    }

    /// JSON as the backend reads it from a request: keys become kebab-case keywords, every value keeps its JSON type.
    /// Keys that contain a slash stay strings.
    pub fn from_json(value: &Value) -> Self {
        match value {
            Value::Null => Self::Nil,
            Value::Bool(value) => Self::Bool(*value),
            Value::Number(number) => match number.as_i64() {
                Some(value) => Self::Int(value),
                None => number.as_f64().map_or(Self::Nil, Self::Float),
            },
            Value::String(text) => Self::Str(text.clone()),
            Value::Array(items) => Self::Vector(items.iter().map(Self::from_json).collect()),
            Value::Object(entries) => Self::Map(
                entries
                    .iter()
                    .map(|(key, value)| {
                        let key = if key.contains('/') { Self::Str(key.clone()) } else { Self::kw(kebab(key)) };
                        (key, Self::from_json(value))
                    })
                    .collect(),
            ),
        }
    }
}

fn local_name(name: &str) -> &str {
    match name.split_once('/') {
        Some((_, local)) if !local.is_empty() => local,
        _ => name,
    }
}

/// RFC 3339 text of milliseconds since the epoch, for example `2026-01-02T03:04:05.678Z`.
pub fn rfc3339(millis: i64) -> Option<String> {
    OffsetDateTime::from_unix_timestamp_nanos(i128::from(millis) * 1_000_000).ok()?.format(&Rfc3339).ok()
}

/// Splits at capital letters and at everything that is neither letter nor digit, like cuerdas.
fn words(text: &str) -> Vec<String> {
    let mut words = vec![String::new()];
    let mut previous_upper = false;
    for char in text.chars() {
        if !(char.is_alphanumeric() || matches!(char, '\'' | '?' | '!' | '(' | ')' | '[' | ']' | '{' | '}')) {
            words.push(String::new());
            previous_upper = false;
            continue;
        }
        if char.is_uppercase() && !previous_upper {
            words.push(String::new());
        }
        previous_upper = char.is_uppercase();
        if let Some(word) = words.last_mut() {
            word.extend(char.to_lowercase());
        }
    }
    words.retain(|word| !word.is_empty());
    words
}

/// `fillColor` -> `fill-color`
pub fn kebab(text: &str) -> String {
    words(text).join("-")
}

/// `fill-color` -> `fillColor`
pub fn camel(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (index, word) in words(text).iter().enumerate() {
        let mut chars = word.chars();
        match chars.next() {
            Some(first) if index > 0 => {
                out.extend(first.to_uppercase());
                out.push_str(chars.as_str());
            }
            _ => out.push_str(word),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Transit {
        Transit::decode(text.as_bytes()).unwrap_or_else(|error| panic!("{text}: {error}"))
    }

    fn written(value: &Transit) -> String {
        String::from_utf8(value.encode()).expect("UTF-8")
    }

    fn round(value: &Transit) {
        assert_eq!(&read(&written(value)), value);
    }

    #[test]
    fn reads_scalars_and_escapes() {
        let id = Uuid::from_u128(7);
        let cases = [
            (r#""~:page-id""#, Transit::kw("page-id")),
            (r#""~$sym""#, Transit::Symbol("sym".into())),
            (r#""~u00000000-0000-0000-0000-000000000007""#, id.into()),
            (r#""~m1700000000123""#, Transit::Instant(1_700_000_000_123)),
            (r#""~t2023-11-14T22:13:20.123Z""#, Transit::Instant(1_700_000_000_123)),
            (r#""~i9007199254740993""#, Transit::Int(9_007_199_254_740_993)),
            (r#""~n12""#, Transit::Int(12)),
            (r#""~n123456789012345678901""#, Transit::tagged("n", "123456789012345678901".into())),
            (r#""~d1.5""#, Transit::Float(1.5)),
            (r#""~zINF""#, Transit::Float(f64::INFINITY)),
            (r#""~z-INF""#, Transit::Float(f64::NEG_INFINITY)),
            (r#""~_""#, Transit::Nil),
            (r#""~?t""#, true.into()),
            (r#""~bAQID""#, Transit::Bytes(vec![1, 2, 3])),
            (r#""~cA""#, Transit::tagged("c", "A".into())),
            (r#""~~x""#, "~x".into()),
            (r#""~^x""#, "^x".into()),
            (r#""~`x""#, "`x".into()),
            (r#""\u00e9\ud83d\ude00\n\ud800x""#, "\u{e9}\u{1f600}\n\u{fffd}x".into()),
            ("10", Transit::Int(10)),
            ("10.0", Transit::Float(10.0)),
            ("-1.5e3", Transit::Float(-1500.0)),
            (r#"["~#'",null]"#, Transit::Nil),
            (r#"["~#uri","http://x"]"#, Transit::Uri("http://x".into())),
            (r#""~rhttp://x""#, Transit::Uri("http://x".into())),
        ];
        for (text, value) in cases {
            assert_eq!(read(text), value, "{text}");
        }
        assert!(read(r#""~zNaN""#).as_f64().is_some_and(f64::is_nan));
    }

    #[test]
    fn reads_cached_and_verbose_forms() {
        let expected = Transit::vector([
            Transit::map([("name", "a"), ("kind", "b")]),
            Transit::map([("name", "c"), ("kind", "d")]),
            Transit::tagged("point", Transit::map([("x", 1), ("y", 2)])),
            Transit::tagged("point", Transit::map([("x", 3), ("y", 4)])),
        ]);
        let cached = r#"[["^ ","~:name","a","~:kind","b"],["^ ","^0","c","^1","d"],["~#point",["^ ","~:x",1,"~:y",2]],["^2",["^ ","~:x",3,"~:y",4]]]"#;
        assert_eq!(read(cached), expected);
        assert_eq!(written(&expected), cached);
        let verbose = r#"[{"~:name":"a","~:kind":"b"},{"~:name":"c","~:kind":"d"},{"~#point":{"~:x":1,"~:y":2}},{"~#point":{"~:x":3,"~:y":4}}]"#;
        assert_eq!(read(verbose), expected);
    }

    #[test]
    fn map_keys_of_every_kind() {
        let id = Uuid::from_u128(0x1234);
        let map = Transit::Map(vec![
            (id.into(), 1.into()),
            ("a long text".into(), 2.into()),
            (Transit::Int(12), 3.into()),
            (Transit::Float(0.5), 4.into()),
            (Transit::Nil, 5.into()),
            (true.into(), 6.into()),
            (Transit::Instant(12), 7.into()),
        ]);
        round(&map);
        round(&Transit::vector([map.clone(), map]));
        let composite = Transit::Map(vec![(Transit::vector(["a", "b"]), 1.into()), (Transit::kw("abc"), 2.into())]);
        assert_eq!(written(&composite), r#"["~#cmap",[["a","b"],1,"~:abc",2]]"#);
        round(&composite);
    }

    #[test]
    fn collections_and_unknown_tags_survive() {
        for value in [
            Transit::set_of([Transit::kw("fills"), Transit::kw("name")]),
            Transit::Set(vec![]),
            Transit::List(vec![1.into(), Transit::Nil]),
            Transit::Vector(vec![]),
            Transit::Map(vec![]),
            Transit::Uri("https://a/b?c".into()),
            Transit::tagged("penpot/tokens-lib", Transit::map([("sets", Transit::tagged("ordered-map", Transit::Vector(vec![])))])),
            Transit::tagged("penpot/path-data", Transit::Bytes(vec![0, 255, 7])),
            Transit::tagged("n", "123456789012345678901234".into()),
            Transit::Int(i64::MAX),
            Transit::Float(f64::INFINITY),
            Transit::Float(0.1 + 0.2),
            Transit::Float(1e21),
            Transit::Float(-0.0),
            Transit::str("^ "),
            Transit::str("~#x"),
            Transit::vector(["^ ", "x"]),
            Transit::str("a\"\\\u{1}\u{7f}\u{1f600}\n"),
        ] {
            round(&value);
            round(&Transit::vector([value.clone(), value]));
        }
    }

    #[test]
    fn cache_wraps_around_like_the_reference() {
        let keys = |from: usize| Transit::Map((from..from + 1500).map(|i| (Transit::kw(format!("key-{i}")), Transit::kw(format!("key-{}", i / 2)))).collect());
        round(&Transit::vector([keys(0), keys(1000), keys(0), keys(2500)]));
        // Two-digit codes start after 44 entries. The digits end one character before the backslash.
        let text = written(&Transit::vector([keys(0), keys(0)]));
        assert!(text.contains("\"^10\"") && text.contains("\"^[\""), "one- and two-digit codes");
        assert!(!text.contains('\\'), "no code needs an escape");
    }

    #[test]
    fn short_strings_are_measured_in_utf16() {
        // One emoji is two UTF-16 units: "~:" plus emoji has the minimum length of four.
        let value = Transit::vector([Transit::kw("\u{1f600}"), Transit::kw("\u{1f600}"), Transit::kw("ab"), Transit::kw("ab"), Transit::kw("a"), Transit::kw("a")]);
        assert_eq!(written(&value), "[\"~:\u{1f600}\",\"^0\",\"~:ab\",\"^1\",\"~:a\",\"~:a\"]");
        round(&value);
    }

    #[test]
    fn bad_input_is_an_error() {
        let deep = "[".repeat(100_000);
        for text in [
            "", "[", "[1", "[1,", "[1,]", "{", r#"{"a"}"#, r#"["^ ","a"]"#, r#"["^0"]"#, r#"["~#set"]"#, r#"["~#cmap",[1]]"#,
            r#"["a","~#set"]"#, "nul", "1 2", "-", "1e999", r#""\x""#, r#""\u12"#, r#""\u12é4""#, r#""~u123""#, r#""~""#, r#""~mx""#,
            r#""~b***""#, "\"a\nb\"", r#"{"~#a":1,"b":2}"#, "é", "\"^zzz\"", &deep,
        ] {
            assert!(Transit::decode(text.as_bytes()).is_err(), "{text:.40}");
        }
        assert!(Transit::decode(&[b'"', 0xff, b'"']).is_err());
    }

    #[test]
    fn repeated_strings_cannot_exhaust_memory() {
        let mut text = format!("[[\"^ \",\"{}\",1]", "k".repeat(1024 * 1024));
        text.push_str(&",[\"^ \",\"^0\",1]".repeat(2000));
        text.push(']');
        assert!(Transit::decode(text.as_bytes()).is_err());
    }

    #[test]
    fn duplicate_keys_keep_the_last_value() {
        assert_eq!(read(r#"["^ ","~:a",1,"~:b",2,"~:a",3]"#), Transit::map([("b", 2), ("a", 3)]));
    }

    #[test]
    fn access_and_update() {
        let mut shape = Transit::tagged("shape", Transit::map([("name", "a")]));
        assert_eq!(shape.get("name").and_then(Transit::as_str), Some("a"));
        assert_eq!(shape.set("name", "b"), Some("a".into()));
        assert_eq!(shape.set("x", 1.5), None);
        assert_eq!(shape.get("x").and_then(Transit::as_f64), Some(1.5));
        assert_eq!(shape.remove("name"), Some("b".into()));
        assert_eq!(shape.remove("name"), None);
        let mut nil = Transit::Nil;
        nil.set("a", 1);
        assert_eq!(nil, Transit::map([("a", 1)]));
        let id = Uuid::from_u128(1);
        nil.set_key(id.into(), 2);
        assert_eq!(nil.get_key(&id.into()), Some(&2.into()));
        assert_eq!(nil.remove_key(&id.into()), Some(2.into()));
    }

    #[test]
    fn equality_like_clojure() {
        let a = Transit::map([("a", Transit::set_of([1, 2])), ("b", Transit::vector([1]))]);
        let b = Transit::map([("b", Transit::List(vec![1.into()])), ("a", Transit::set_of([2, 1]))]);
        assert!(a.equals(&b) && a != b);
        assert!(!Transit::Int(1).equals(&Transit::Float(1.0)));
        let big = |ids: &mut dyn Iterator<Item = i64>| Transit::Map(ids.map(|i| (Transit::Int(i), Transit::Int(i))).collect());
        assert!(big(&mut (0..100)).equals(&big(&mut (0..100).rev())));
        assert!(!big(&mut (0..100)).equals(&big(&mut (1..101).rev())));
    }

    #[test]
    fn json_api_conversion() {
        let value = Transit::map([
            ("page-id", Transit::Uuid(Uuid::nil())),
            ("fill-color", "#fff".into()),
            ("type", Transit::kw("rect")),
            ("time", Transit::Instant(1_700_000_000_123)),
        ]);
        let json = value.to_json();
        assert_eq!(
            json,
            serde_json::json!({"pageId": "00000000-0000-0000-0000-000000000000", "fillColor": "#fff", "type": "rect", "time": "2023-11-14T22:13:20.123Z"})
        );
        let back = Transit::from_json(&json);
        assert_eq!(back.get("fill-color"), Some(&"#fff".into()));
        assert_eq!(back.get("page-id").and_then(Transit::as_uuid), Some(Uuid::nil()));
        assert_eq!(Transit::from_json(&serde_json::json!({"a/b": 1})), Transit::Map(vec![("a/b".into(), 1.into())]));
        assert_eq!((kebab("mainInstanceID"), kebab("p1"), camel("main-instance-id"), camel("skip-undelete?")), ("main-instance-id".into(), "p1".into(), "mainInstanceId".into(), "skipUndelete?".into()));
    }
}
