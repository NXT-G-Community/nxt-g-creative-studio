//! Replays recordings of a real Penpot 2.20.0 backend and compares the results.
//!
//! A recording (`tests/fixtures/offline/*.json.gz`) is `{"name", "start", "steps": [{"changes", "data"}]}`. `start`
//! and `data` are `get-file` responses, `changes` is an `update-file` request, all in their original Transit form.
//! `data` is null if the backend refused the changes. It is missing where a large recording was shortened.
//! More recordings can be checked with `OFFLINE_RECORDINGS=<folder with .json files>`.

use std::io::Read;

use serde_json::Value;

use super::*;

macro_rules! recordings {
    ($($name:literal),* $(,)?) => {
        &[$(($name, include_bytes!(concat!("../../tests/fixtures/offline/", $name, ".json.gz")))),*]
    };
}

const RECORDINGS: &[(&str, &[u8])] = recordings![
    "bools", "components", "external", "groups", "library", "pages", "plugin_components", "plugin_library", "plugin_tokens", "random1",
    "shapes", "tokens", "tree", "ui_layout", "ui_shapes",
];

#[derive(Default)]
struct Report {
    /// Real differences, with their path.
    differences: Vec<String>,
    /// The same number as an integer and as a float.
    number_types: usize,
    /// Numbers that differ in the last digits.
    rounding: usize,
    /// Paths that differ only in segments without a length. Booleans have them where a crossing is at the end of a
    /// segment: the last bit of `cos` and `pow`, which the JVM computes with its own library, decides about them.
    empty_segments: usize,
    values: usize,
    /// Steps after which the data of the backend was different.
    effective: usize,
}

impl Report {
    fn compare(&mut self, path: &str, ours: &Transit, theirs: &Transit) {
        self.values += 1;
        match (ours, theirs) {
            (Transit::Int(a), Transit::Float(b)) | (Transit::Float(b), Transit::Int(a)) if *a as f64 == *b => {
                self.number_types += 1;
            }
            (Transit::Float(a), Transit::Float(b)) if a != b && (a - b).abs() <= 1e-9 * a.abs().max(1.0) => {
                self.rounding += 1;
            }
            // The time of a change is never equal. `replay` checks whether it changed at all.
            (Transit::Instant(_), Transit::Instant(_)) if path.ends_with("/modified-at") => {}
            (Transit::Tagged(a, x), Transit::Tagged(b, y)) if a == b => self.compare(path, x, y),
            (Transit::Map(a), Transit::Map(b)) => {
                let name = |key: &Transit| format!("{path}/{}", key.as_name().map_or_else(|| format!("{key:?}"), str::to_owned));
                for (key, value) in a {
                    match theirs.get_key(key) {
                        Some(other) => self.compare(&name(key), value, other),
                        None => self.differences.push(format!("{}: only ours: {value:?}", name(key))),
                    }
                }
                for (key, value) in b.iter().filter(|(key, _)| ours.get_key(key).is_none()) {
                    self.differences.push(format!("{}: missing: {value:?}", name(key)));
                }
            }
            (Transit::Vector(a), Transit::Vector(b)) if a.len() == b.len() => {
                for (index, (a, b)) in a.iter().zip(b).enumerate() {
                    self.compare(&format!("{path}[{index}]"), a, b);
                }
            }
            (Transit::Bytes(a), Transit::Bytes(b)) if a != b => {
                if near_bytes(a, b) {
                    self.rounding += 1;
                } else if near_bytes(&without_empty_segments(a), &without_empty_segments(b)) {
                    self.empty_segments += 1;
                } else {
                    self.differences.push(format!("{path}: {} instead of {}", segments(a), segments(b)));
                }
            }
            _ if ours.equals(theirs) => {}
            _ => self.differences.push(format!("{path}: {ours:?} instead of {theirs:?}")),
        }
    }
}

fn number(bytes: &[u8]) -> f32 {
    bytes.try_into().map_or(f32::NAN, f32::from_le_bytes)
}

fn near_bytes(a: &[u8], b: &[u8]) -> bool {
    let near = |(a, b): (&[u8], &[u8])| {
        let (x, y) = (number(a), number(b));
        a == b || (x - y).abs() <= 1e-4 * x.abs().max(1.0)
    };
    a.len() == b.len() && a.chunks(4).zip(b.chunks(4)).all(near)
}

/// The kind of a segment of 28 bytes and its coordinates, of which the last two are the end point.
fn segment(bytes: &[u8; 28]) -> (&'static str, Vec<f32>) {
    let (kind, skipped) = [("?", 28), ("M", 20), ("L", 20), ("C", 4), ("Z", 28)][usize::from(bytes[0]).min(4)];
    (kind, bytes[skipped..].chunks(4).map(number).collect())
}

fn without_empty_segments(bytes: &[u8]) -> Vec<u8> {
    let mut last = Vec::new();
    let mut result = Vec::new();
    for bytes in bytes.as_chunks::<28>().0 {
        let (kind, numbers) = segment(bytes);
        let empty = matches!(kind, "L" | "C") && numbers.chunks(2).all(|point| point == last);
        if !empty {
            result.extend(bytes);
        }
        last = numbers.chunks(2).last().map(<[f32]>::to_vec).unwrap_or_default();
    }
    result
}

/// The segments of a path, for people.
fn segments(bytes: &[u8]) -> String {
    let text = |bytes: &[u8; 28]| {
        let (kind, numbers) = segment(bytes);
        format!("{kind}{}", numbers.iter().map(f32::to_string).collect::<Vec<_>>().join(" "))
    };
    bytes.as_chunks::<28>().0.iter().map(text).collect::<Vec<_>>().join(" ")
}

/// The `data` of a response, with plain maps of shapes.
fn file_data(response: &Value) -> Transit {
    let response = Transit::decode(response.as_str().unwrap().as_bytes()).unwrap();
    let mut data = response.get("data").cloned().unwrap();
    for map in ["pages-index", "components"] {
        for (_, container) in data.get_mut(map).and_then(Transit::entries_mut).into_iter().flatten() {
            if let Some(objects) = container.get_mut("objects") {
                *objects = Objects::read(std::mem::take(objects)).unwrap().into_transit();
            }
        }
    }
    data
}

fn changes_of(request: &Transit) -> Vec<Transit> {
    if let Some(changes) = request.get("changes").and_then(Transit::items) {
        return changes.clone();
    }
    let groups = request.get("changes-with-metadata").and_then(Transit::items).unwrap();
    groups.iter().flat_map(|group| group.get("changes").and_then(Transit::items).cloned().unwrap()).collect()
}

/// All modification times with their path.
fn times(path: String, value: &Transit, result: &mut Vec<(String, i64)>) {
    if let Some(time) = value.as_instant() {
        result.push((path, time));
    } else if let Some(entries) = value.entries() {
        entries.iter().for_each(|(key, value)| times(format!("{path}/{key:?}"), value, result));
    } else if !matches!(value, Transit::Set(_)) {
        // Entries of ordered maps are pairs, their first item is a better name than the index.
        for (index, item) in value.items().into_iter().flatten().enumerate() {
            let name = match item.items().map(Vec::as_slice) {
                Some([Transit::Str(name), _]) => name.clone(),
                _ => index.to_string(),
            };
            times(format!("{path}/{name}"), item, result);
        }
    }
}

/// The paths whose time is different after a step.
fn new_times(before: &Transit, after: &Transit) -> Vec<String> {
    let (mut old, mut new) = (Vec::new(), Vec::new());
    times(String::new(), before, &mut old);
    times(String::new(), after, &mut new);
    new.retain(|entry| !old.contains(entry) && !entry.0.contains(tokens_hidden_theme()));
    new.into_iter().map(|(path, _)| path).collect()
}

fn tokens_hidden_theme() -> &'static str {
    "HIDDEN__TOKEN__THEME"
}

fn replay(name: &str, recording: &Value) -> Report {
    let mut report = Report::default();
    let mut theirs = file_data(&recording["start"]);
    // After a step without data, `theirs` has times of this code.
    let mut own_times = false;
    for (index, step) in recording["steps"].as_array().unwrap().iter().enumerate() {
        let request = Transit::decode(step["changes"].as_str().unwrap().as_bytes()).unwrap();
        // Times are from the past, so the ones that this code sets are always different.
        let mut ours = theirs.clone();
        let result = apply(&mut ours, &changes_of(&request));
        let label = format!("{name} #{index} {}", step["label"].as_str().unwrap_or_default());
        if step.get("data").is_none() {
            match result {
                Ok(()) => (theirs, own_times) = (ours, true),
                Err(error) => report.differences.push(format!("{label}: {error}")),
            }
            continue;
        }
        if step["data"].is_null() {
            if result.is_ok() {
                report.differences.push(format!("{label}: the backend refuses this change"));
            }
            continue;
        }
        let expected = file_data(&step["data"]);
        report.effective += usize::from(expected != theirs);
        if let Err(error) = result {
            report.differences.push(format!("{label}: {error}"));
        } else {
            let encoded = Transit::decode(&ours.encode()).unwrap();
            assert_eq!(encoded, ours, "the encoded form is different");
            report.compare(&label, &ours, &expected);
            let (mut a, mut b) = (new_times(&theirs, &ours), new_times(&theirs, &expected));
            a.sort_unstable();
            b.sort_unstable();
            if a != b && !own_times {
                report.differences.push(format!("{label}: new times {a:?} instead of {b:?}"));
            }
        }
        (theirs, own_times) = (expected, false);
    }
    report
}

/// Applies all steps one after another, without a look at the results of the backend.
fn replay_blindly(name: &str, recording: &Value) -> Report {
    let mut report = Report::default();
    let mut ours = file_data(&recording["start"]);
    let mut theirs = ours.clone();
    let refused = |step: &&Value| step.get("data").is_some_and(Value::is_null);
    for step in recording["steps"].as_array().unwrap().iter().filter(|step| !refused(step)) {
        let request = Transit::decode(step["changes"].as_str().unwrap().as_bytes()).unwrap();
        if let Err(error) = apply(&mut ours, &changes_of(&request)) {
            report.differences.push(format!("{name}: {error}"));
            return report;
        }
        if step.get("data").is_some() {
            theirs = file_data(&step["data"]);
        }
    }
    report.compare(&format!("{name} (whole)"), &ours, &theirs);
    report
}

fn check(name: &str, json: &[u8]) -> usize {
    let recording: Value = serde_json::from_slice(json).unwrap();
    let steps = replay(name, &recording);
    let whole = replay_blindly(name, &recording);
    let count = recording["steps"].as_array().unwrap().len();
    println!(
        "{name}: {count} steps, {} with an effect, {} values, {} differences, {} number types, {} rounded, {} empty segments; whole: {} differences, {} number types, {} rounded, {} empty segments",
        steps.effective, steps.values, steps.differences.len(), steps.number_types, steps.rounding, steps.empty_segments,
        whole.differences.len(), whole.number_types, whole.rounding, whole.empty_segments,
    );
    for difference in steps.differences.iter().chain(&whole.differences).take(60) {
        println!("  {}", difference.chars().take(1500).collect::<String>());
    }
    steps.differences.len() + whole.differences.len()
}

fn unpack(bytes: &[u8]) -> Vec<u8> {
    let mut json = Vec::new();
    flate2::read::GzDecoder::new(bytes).read_to_end(&mut json).unwrap();
    json
}

/// The recordings start with a file that `create-file` just made.
#[test]
fn new_files_are_like_those_of_the_backend() {
    for (name, bytes) in RECORDINGS {
        let recording: Value = serde_json::from_slice(&unpack(bytes)).unwrap();
        let theirs = file_data(&recording["start"]);
        let id = theirs.get("id").and_then(Transit::as_uuid).unwrap();
        let page = theirs.get("pages").and_then(Transit::items).unwrap()[0].as_uuid().unwrap();
        let mut report = Report::default();
        report.compare(name, &empty_file_data(id, page), &theirs);
        assert!(report.values > 50);
        assert_eq!((report.differences, report.number_types, report.rounding), (Vec::new(), 0, 0));
    }
}

#[test]
fn recordings_of_the_real_backend() {
    let mut failures = 0;
    for (name, bytes) in RECORDINGS {
        failures += check(name, &unpack(bytes));
    }
    if let Some(folder) = std::env::var_os("OFFLINE_RECORDINGS") {
        let mut files: Vec<_> = std::fs::read_dir(folder).unwrap().map(|file| file.unwrap().path()).collect();
        files.sort();
        for file in files.iter().filter(|file| file.extension().is_some_and(|extension| extension == "json")) {
            failures += check(&file.file_stem().unwrap().to_string_lossy(), &std::fs::read(file).unwrap());
        }
    }
    assert_eq!(failures, 0, "differences to the backend");
}

fn new_file() -> (Transit, Uuid) {
    let page = Uuid::from_u128(2);
    (empty_file_data(Uuid::from_u128(1), page), page)
}

#[test]
fn empty_segments_are_found() {
    let encode = |kind: u8, numbers: &[f32]| {
        let mut bytes = vec![0; 28];
        bytes[0] = kind;
        let start = 28 - numbers.len() * 4;
        bytes[start..].copy_from_slice(&numbers.iter().flat_map(|number| number.to_le_bytes()).collect::<Vec<_>>());
        bytes
    };
    let (start, line, curve) = (encode(1, &[5.0, 5.0]), encode(2, &[5.0, 5.0]), encode(3, &[5.0, 5.0, 9.0, 5.0, 5.0, 5.0]));
    assert_eq!(without_empty_segments(&[start.clone(), line, curve.clone()].concat()), [start, curve].concat());
}

#[test]
fn unknown_changes_are_errors() {
    let (mut data, page) = new_file();
    let before = data.clone();
    let change = |kind: &str| Transit::map([("type", Transit::kw(kind)), ("page-id", page.into()), ("id", Uuid::nil().into())]);
    for kind in ["nonsense", "add-obj", "mod-obj", "set-token", "mov-page", "add-page"] {
        assert!(apply(&mut data, &[change(kind)]).is_err(), "{kind}");
        assert_eq!(data, before);
    }
    let mut unknown = change("mod-obj");
    unknown.set("operations", Transit::vector([Transit::map([("type", Transit::kw("nonsense"))])]));
    assert!(apply(&mut data, &[unknown]).is_err());
    assert!(apply(&mut data, &[Transit::Nil]).is_err());
    // Also after a change that is right.
    let size = Transit::map([("type", Transit::kw("set-base-font-size")), ("base-font-size", Transit::str("20px"))]);
    apply(&mut data.clone(), std::slice::from_ref(&size)).unwrap();
    assert!(apply(&mut data.clone(), &[size, change("paint-the-sky")]).is_err());
    assert!(apply(&mut Transit::Nil, &[]).is_err());
    assert_eq!(data, before);
}

#[test]
fn unknown_targets_are_ignored() {
    let (mut data, page) = new_file();
    let before = data.clone();
    let id = Uuid::from_u128(77);
    let base = |kind: &str, page: Uuid| {
        Transit::map([("type", Transit::kw(kind)), ("page-id", page.into()), ("id", id.into()), ("operations", Transit::vector::<Transit>([]))])
    };
    let changes = [base("mod-obj", page), base("del-obj", page), base("del-obj", id), base("mod-page", page), base("del-component", page)];
    apply(&mut data, &changes).unwrap();
    assert_eq!(data, before);
}
