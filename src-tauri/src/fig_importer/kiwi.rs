//! Dynamic Kiwi decoder. The schema is read from the .fig file itself, so a newer format
//! version needs no new code here as long as the container stays the same.
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use crate::error::{Result, StudioError};

fn bad(msg: impl Into<String>) -> StudioError {
    StudioError::Fig(msg.into())
}

/// Real documents nest about 15 levels; the rest is margin that still fits a 2 MB stack.
const MAX_DEPTH: usize = 128;
const MAX_DEFINITIONS: usize = 10_000;
const MAX_FIELDS: usize = 200_000;
/// The largest type of the published schema has 530 fields.
const MAX_FIELDS_PER_TYPE: usize = 2_000;
/// Bounds the time: arrays of empty structs, for example, take no input bytes at all.
const MAX_VALUES: usize = 100_000_000;
/// Bounds the memory of the decoded document. An allocation that fails would end the whole
/// application, so this has to stop a hostile file first.
const MAX_MEMORY: usize = if cfg!(test) { 64 << 20 } else { 2 << 30 };
/// An entry of an object: the largest place a value can take.
const ENTRY: usize = size_of::<(Arc<str>, Value)>();

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Enum,
    Struct,
    Message,
}

#[derive(Debug, Clone, Copy)]
enum Type {
    Bool,
    Byte,
    Int,
    Uint,
    Float,
    String,
    Int64,
    Uint64,
    Def(usize),
}

#[derive(Debug)]
struct Field {
    name: Arc<str>,
    ty: Type,
    array: bool,
    value: u32,
}

#[derive(Debug)]
struct Definition {
    name: String,
    kind: Kind,
    fields: Vec<Field>,
    by_id: HashMap<u32, usize>,
}

#[derive(Debug)]
pub struct Schema {
    defs: Vec<Definition>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Bool(bool),
    Int(i64),
    Uint(u64),
    Float(f64),
    Str(String),
    Enum(Arc<str>),
    Bytes(Vec<u8>),
    Array(Vec<Value>),
    /// Field order of the file. Objects have at most a few dozen fields, so a linear scan is
    /// smaller and faster than a hash map.
    Object(Vec<(Arc<str>, Value)>),
}

impl Value {
    /// How many values this one consists of, with long texts and byte fields in proportion.
    pub fn weight(&self) -> usize {
        1 + match self {
            Value::Array(items) => items.iter().map(Value::weight).sum(),
            Value::Object(fields) => fields.iter().map(|(_, v)| v.weight()).sum(),
            Value::Str(s) => s.len() / 16,
            Value::Bytes(b) => b.len() / 16,
            _ => 0,
        }
    }
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Object(m) => m.iter().find(|(k, _)| &**k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn path(&self, keys: &[&str]) -> Option<&Value> {
        keys.iter().try_fold(self, |v, k| v.get(k))
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            Value::Enum(s) => Some(s),
            _ => None,
        }
    }
    /// Finite numbers only: NaN and infinity in a file would poison every coordinate after it.
    pub fn as_num(&self) -> Option<f64> {
        match self {
            Value::Float(f) => Some(*f),
            Value::Int(i) => Some(*i as f64),
            Value::Uint(u) => Some(*u as f64),
            _ => None,
        }
        .filter(|n| n.is_finite())
    }
    pub fn as_items(&self) -> &[Value] {
        match self {
            Value::Array(a) => a,
            _ => &[],
        }
    }
    pub fn str(&self, key: &str) -> Option<&str> {
        self.get(key)?.as_str()
    }
    pub fn num(&self, key: &str) -> Option<f64> {
        self.get(key)?.as_num()
    }
    pub fn bool(&self, key: &str) -> Option<bool> {
        match self.get(key)? {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }
    pub fn flag(&self, key: &str) -> bool {
        self.bool(key) == Some(true)
    }
    pub fn items(&self, key: &str) -> &[Value] {
        self.get(key).map_or(&[], Value::as_items)
    }
}

/// What a document may still use.
struct Budget {
    values: usize,
    memory: usize,
}

impl Budget {
    fn new() -> Self {
        Self { values: MAX_VALUES, memory: MAX_MEMORY }
    }
    /// Pays for one value that owns `bytes` besides itself.
    fn spend(&mut self, bytes: usize) -> Result<()> {
        self.values = self.values.checked_sub(1).ok_or_else(|| bad("the document has too many values"))?;
        let left = self.memory.checked_sub(ENTRY).and_then(|m| m.checked_sub(bytes));
        self.memory = left.ok_or_else(|| bad("the document needs too much memory"))?;
        Ok(())
    }
}

/// Byte cursor that never reads past the end.
struct Reader<'a> {
    buf: &'a [u8],
    at: usize,
    budget: Budget,
}

impl<'a> Reader<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Self { buf, at: 0, budget: Budget::new() }
    }
    fn byte(&mut self) -> Result<u8> {
        let b = *self.buf.get(self.at).ok_or_else(|| bad("the Kiwi data ends too early"))?;
        self.at += 1;
        Ok(b)
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.at.checked_add(n).filter(|e| *e <= self.buf.len());
        let end = end.ok_or_else(|| bad("a length in the Kiwi data is larger than the data"))?;
        let s = &self.buf[self.at..end];
        self.at = end;
        Ok(s)
    }
    fn var_u32(&mut self) -> Result<u32> {
        let mut out = 0u32;
        for shift in [0, 7, 14, 21, 28] {
            let b = self.byte()?;
            out |= u32::from(b & 127) << shift;
            if b & 128 == 0 {
                return Ok(out);
            }
        }
        Err(bad("a number in the Kiwi data is too long"))
    }
    fn var_i32(&mut self) -> Result<i32> {
        let v = self.var_u32()?;
        Ok(((v >> 1) as i32) ^ -((v & 1) as i32))
    }
    fn var_u64(&mut self) -> Result<u64> {
        let mut out = 0u64;
        for i in 0..8 {
            let b = u64::from(self.byte()?);
            out |= (b & 127) << (7 * i);
            if b & 128 == 0 {
                return Ok(out);
            }
        }
        // The ninth byte carries eight payload bits and has no continuation flag.
        Ok(out | (u64::from(self.byte()?) << 56))
    }
    fn var_float(&mut self) -> Result<f32> {
        let first = self.byte()?;
        if first == 0 {
            return Ok(0.0);
        }
        let mut raw = [first, 0, 0, 0];
        raw[1..].copy_from_slice(self.take(3)?);
        Ok(f32::from_bits(u32::from_le_bytes(raw).rotate_left(23)))
    }
    fn string(&mut self) -> Result<String> {
        let rest = &self.buf[self.at..];
        let len = rest.iter().position(|b| *b == 0).ok_or_else(|| bad("a text in the Kiwi data has no end"))?;
        self.at += len + 1;
        Ok(String::from_utf8_lossy(&rest[..len]).into_owned())
    }
}

impl Schema {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let mut r = Reader::new(bytes);
        let count = r.var_u32()? as usize;
        if count > MAX_DEFINITIONS {
            return Err(bad("the Kiwi schema has too many types"));
        }
        let mut fields_left = MAX_FIELDS;
        let mut defs = Vec::with_capacity(count);
        for _ in 0..count {
            let name = r.string()?;
            let kind = match r.byte()? {
                0 => Kind::Enum,
                1 => Kind::Struct,
                2 => Kind::Message,
                k => return Err(bad(format!("unknown Kiwi type kind {k}"))),
            };
            let n = r.var_u32()? as usize;
            fields_left = fields_left.checked_sub(n).ok_or_else(|| bad("the Kiwi schema has too many fields"))?;
            let mut fields = Vec::with_capacity(n.min(4096));
            if kind != Kind::Enum && n > MAX_FIELDS_PER_TYPE {
                return Err(bad(format!("the type {name} has too many fields")));
            }
            for _ in 0..n {
                let name: Arc<str> = r.string()?.into();
                let index = r.var_i32()?;
                let array = r.byte()? != 0;
                let value = r.var_u32()?;
                let ty = match index {
                    -1 => Type::Bool,
                    -2 => Type::Byte,
                    -3 => Type::Int,
                    -4 => Type::Uint,
                    -5 => Type::Float,
                    -6 => Type::String,
                    -7 => Type::Int64,
                    -8 => Type::Uint64,
                    i if i >= 0 && (i as usize) < count => Type::Def(i as usize),
                    // Enum members carry no type; writers put any number here.
                    _ if kind == Kind::Enum => Type::Uint,
                    i => return Err(bad(format!("unknown type {i} for the field {name}"))),
                };
                fields.push(Field { name, ty, array, value });
            }
            let by_id = fields.iter().enumerate().map(|(i, f)| (f.value, i)).collect();
            defs.push(Definition { name, kind, fields, by_id });
        }
        Ok(Self { defs })
    }

    /// Decodes `bytes` as `root`. Fields for which `skip` answers true are read but not kept.
    pub fn decode(&self, root: &str, bytes: &[u8], skip: &dyn Fn(&str) -> bool) -> Result<Value> {
        let def = self.defs.iter().position(|d| d.name == root);
        let def = def.ok_or_else(|| bad(format!("the schema has no type {root}")))?;
        self.value(&mut Reader::new(bytes), Type::Def(def), 0, skip)
    }

    fn field(&self, r: &mut Reader, f: &Field, depth: usize, skip: &dyn Fn(&str) -> bool) -> Result<Value> {
        if !f.array {
            return self.value(r, f.ty, depth, skip);
        }
        let len = r.var_u32()? as usize;
        if matches!(f.ty, Type::Byte) {
            let bytes = r.take(len)?;
            r.budget.spend(len)?;
            return Ok(Value::Bytes(bytes.to_vec()));
        }
        r.budget.spend(0)?;
        // `len` comes from the file: reserve only what the remaining bytes could hold.
        let mut out = Vec::with_capacity(len.min(r.buf.len() - r.at).min(1024));
        for _ in 0..len {
            out.push(self.value(r, f.ty, depth, skip)?);
        }
        out.shrink_to_fit();
        Ok(Value::Array(out))
    }

    fn value(&self, r: &mut Reader, ty: Type, depth: usize, skip: &dyn Fn(&str) -> bool) -> Result<Value> {
        r.budget.spend(0)?;
        Ok(match ty {
            Type::Bool => Value::Bool(r.byte()? != 0),
            Type::Byte => Value::Uint(r.byte()?.into()),
            Type::Int => Value::Int(r.var_i32()?.into()),
            Type::Uint => Value::Uint(r.var_u32()?.into()),
            Type::Float => Value::Float(r.var_float()?.into()),
            Type::String => {
                let text = r.string()?;
                r.budget.spend(text.len())?;
                Value::Str(text)
            }
            Type::Int64 => {
                let v = r.var_u64()?;
                Value::Int(((v >> 1) as i64) ^ -((v & 1) as i64))
            }
            Type::Uint64 => Value::Uint(r.var_u64()?),
            Type::Def(i) => return self.definition(r, &self.defs[i], depth, skip),
        })
    }

    fn definition(&self, r: &mut Reader, def: &Definition, depth: usize, skip: &dyn Fn(&str) -> bool) -> Result<Value> {
        if depth > MAX_DEPTH {
            return Err(bad("the document is nested too deeply"));
        }
        match def.kind {
            Kind::Enum => {
                let v = r.var_u32()?;
                Ok(def.by_id.get(&v).map_or(Value::Uint(v.into()), |f| Value::Enum(def.fields[*f].name.clone())))
            }
            Kind::Struct => {
                let mut map = Vec::with_capacity(def.fields.len());
                for f in &def.fields {
                    map.push((f.name.clone(), self.field(r, f, depth + 1, skip)?));
                }
                Ok(Value::Object(map))
            }
            Kind::Message => {
                let mut map: Vec<(Arc<str>, Value)> = Vec::new();
                let (mut last, mut ordered) = (0, true);
                loop {
                    let id = r.var_u32()?;
                    if id == 0 {
                        break;
                    }
                    let f = def.by_id.get(&id).map(|i| &def.fields[*i]);
                    let f = f.ok_or_else(|| bad(format!("unknown field {id} in {}", def.name)))?;
                    let before = r.budget.memory;
                    let value = self.field(r, f, depth + 1, skip)?;
                    if skip(&f.name) {
                        r.budget.memory = before;
                        continue;
                    }
                    ordered &= id > last;
                    last = id;
                    map.push((f.name.clone(), value));
                }
                // Writers store fields in ascending order, so only an odd file can repeat one.
                if !ordered {
                    let mut seen = HashSet::new();
                    map.reverse();
                    map.retain(|(name, _)| seen.insert(name.clone()));
                    map.reverse();
                }
                map.shrink_to_fit();
                Ok(Value::Object(map))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{super::testkit::Encoder, *};

    fn decode(schema: &str, message: &[u8]) -> Result<Value> {
        // The encoder reads one field per line.
        let schema = schema.replace("; ", ";\n").replace("{ ", "{\n");
        Schema::parse(&Encoder::new(&schema).schema())?.decode("M", message, &|f| f == "unused")
    }
    fn refused(result: Result<Value>, reason: &str) {
        let error = result.unwrap_err().to_string();
        assert!(error.contains(reason), "{error}");
    }

    #[test]
    fn small_data_cannot_become_a_huge_document() {
        let schema = "struct Empty { }\nmessage M { uint[] list = 1; byte[] bytes = 2; string text = 3; Empty[] empties = 4; M child = 5; }";
        // Empty lists, empty byte fields, short texts and empty objects, two or three bytes each.
        for field in [&[1, 0][..], &[2, 0], &[3, b'x', 0], &[5, 0]] {
            refused(decode(schema, &[field.repeat(3_000_000), vec![0]].concat()), "too much memory");
        }
        // One list that says it has 2^32 - 1 values, which take no bytes.
        refused(decode(schema, &[4, 255, 255, 255, 255, 15, 0]), "too much memory");
        // One field on top of the other.
        assert!(decode(schema, &[5].repeat(3_000_000)).is_err());
    }

    #[test]
    fn unused_fields_cost_no_memory() {
        let schema = "message M { uint[] unused = 1; uint n = 2; }";
        let long = [[1, 0].repeat(3_000_000), vec![2, 7, 0]].concat();
        let value = decode(schema, &long).unwrap();
        assert_eq!((value.num("n"), value.get("unused").is_some()), (Some(7.0), false));
    }

    #[test]
    fn the_last_of_equal_fields_counts() {
        let value = decode("message M { uint a = 1; uint b = 2; }", &[1, 5, 2, 6, 1, 7, 0]).unwrap();
        let Value::Object(fields) = &value else { panic!("not an object") };
        assert_eq!((fields.len(), value.num("a"), value.num("b")), (2, Some(7.0), Some(6.0)));
    }

    #[test]
    fn types_have_a_limit_of_fields() {
        let fields = |n: u32| (1..=n).map(|i| format!("uint f{i} = {i}; ")).collect::<String>();
        assert!(decode(&format!("message M {{ {} }}", fields(2_000)), &[0]).is_ok());
        refused(decode(&format!("message M {{ {} }}", fields(2_001)), &[0]), "too many fields");
    }
}
