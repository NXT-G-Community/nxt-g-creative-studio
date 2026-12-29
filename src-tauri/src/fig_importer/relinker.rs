//! Components that live in another file: finding converted libraries, and scoring candidates for an
//! orphaned instance.
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{BufReader, Read},
    path::Path,
};

use serde::Deserialize;
use serde_json::Value as Json;
use uuid::Uuid;
use zip::ZipArchive;

use crate::error::{Result, StudioError};

/// Marks components that were rebuilt from the hidden copy in a file that only used them.
pub const RESTORED: &str = "(restored)";

#[derive(Debug, Clone, Deserialize)]
pub struct Candidate {
    pub id: Uuid,
    pub name: String,
    #[serde(default)]
    pub path: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Match {
    pub component_id: Uuid,
    pub component_name: String,
    pub score: f32,
    pub reason: &'static str,
}

pub const SUGGEST_THRESHOLD: f32 = 0.60;

fn norm(s: &str) -> String {
    let s = s.replace(RESTORED, "").to_lowercase();
    s.split(|c: char| !c.is_alphanumeric()).filter(|p| !p.is_empty()).collect::<Vec<_>>().join("/")
}

/// Dice similarity of letter pairs; 1.0 is identical.
fn dice(a: &str, b: &str) -> f32 {
    let pairs = |s: &str| {
        let c: Vec<char> = s.chars().collect();
        c.windows(2).map(|w| (w[0], w[1])).collect::<Vec<_>>()
    };
    let (left, mut right) = (pairs(a), pairs(b));
    if left.is_empty() || right.is_empty() {
        return if a == b { 1.0 } else { 0.0 };
    }
    let total = left.len() + right.len();
    let mut shared = 0;
    for pair in &left {
        if let Some(i) = right.iter().position(|x| x == pair) {
            right.swap_remove(i);
            shared += 1;
        }
    }
    2.0 * shared as f32 / total as f32
}

/// `component_id` is known when the file comes from this importer, which gives components the same id in every file.
pub fn best_match(name: &str, component_id: Option<Uuid>, library: &[Candidate]) -> Option<Match> {
    let make = |c: &Candidate, score, reason| Match {
        component_id: c.id,
        component_name: c.name.clone(),
        score,
        reason,
    };
    if let Some(c) = library.iter().find(|c| Some(c.id) == component_id) {
        return Some(make(c, 1.0, "component-key"));
    }
    let wanted = norm(name);
    if wanted.is_empty() {
        return None;
    }
    let full = |c: &Candidate| norm(&format!("{}/{}", c.path, c.name));
    let exact: Vec<_> = library.iter().filter(|c| full(c) == wanted || norm(&c.name) == wanted).collect();
    match exact[..] {
        [one] => return Some(make(one, 0.9, "exact-name")),
        [first, ..] => return Some(make(first, 0.7, "ambiguous-name")),
        [] => {}
    }
    library
        .iter()
        .map(|c| (dice(&wanted, &full(c)).max(dice(&wanted, &norm(&c.name))) * 0.85, c))
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .filter(|(score, _)| *score >= SUGGEST_THRESHOLD)
        .map(|(score, c)| make(c, score, "similar-name"))
}

/// What a converted library offers.
#[derive(Debug, Clone, Default)]
pub struct Library {
    pub id: Uuid,
    pub name: String,
    pub components: HashSet<Uuid>,
    pub colors: HashSet<Uuid>,
    pub typographies: HashSet<Uuid>,
}

/// Archives looked at in one folder, and the size of a JSON entry that is still read.
const MAX_ARCHIVES: usize = 200;
const MAX_JSON: u64 = 64 * 1024 * 1024;

type Archive = ZipArchive<BufReader<File>>;

fn damaged(e: impl std::fmt::Display) -> StudioError {
    StudioError::InvalidInput(format!("not a valid .penpot file: {e}"))
}

fn open(path: &Path) -> Result<Archive> {
    ZipArchive::new(BufReader::new(File::open(path)?)).map_err(damaged)
}

fn read_json(zip: &mut Archive, name: &str) -> Result<Json> {
    let mut bytes = Vec::new();
    zip.by_name(name).map_err(damaged)?.take(MAX_JSON).read_to_end(&mut bytes)?;
    serde_json::from_slice(&bytes).map_err(damaged)
}

/// Looks in `dirs` for `.penpot` files that hold `components`, or shared files with `styles`.
/// A `.fig` file does not name its libraries, so ids are the only way to recognize them.
pub fn find_libraries(dirs: &[&Path], own: Uuid, components: &HashSet<Uuid>, styles: &HashSet<Uuid>) -> Vec<Library> {
    let mut out: Vec<Library> = Vec::new();
    if components.is_empty() && styles.is_empty() {
        return out;
    }
    let mut paths: Vec<_> = dirs
        .iter()
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flat_map(|entries| entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "penpot")).take(MAX_ARCHIVES))
        .collect();
    paths.sort();
    paths.dedup();
    for path in paths {
        // Files that cannot be read are not ours to complain about.
        for library in read_libraries(&path, components, styles).unwrap_or_default() {
            if library.id != own && !out.iter().any(|l| l.id == library.id) {
                out.push(library);
            }
        }
    }
    out
}

fn read_libraries(path: &Path, components: &HashSet<Uuid>, styles: &HashSet<Uuid>) -> Result<Vec<Library>> {
    let mut zip = open(path)?;
    let mut found: HashMap<Uuid, Library> = HashMap::new();
    for name in zip.file_names().flatten() {
        let Some((file, kind, id)) = parts(&name) else { continue };
        let library = found.entry(file).or_default();
        match kind {
            "components" if components.contains(&id) => library.components.insert(id),
            "colors" if styles.contains(&id) => library.colors.insert(id),
            "typographies" if styles.contains(&id) => library.typographies.insert(id),
            _ => false,
        };
    }
    let mut out = Vec::new();
    for (id, mut library) in found {
        // Another file that uses the same library can hold a restored component with this id.
        for component in library.components.clone() {
            if is_restored(&read_json(&mut zip, &format!("files/{id}/components/{component}.json"))?) {
                library.components.remove(&component);
            }
        }
        let record = read_json(&mut zip, &format!("files/{id}.json"))?;
        let shared = record["isShared"].as_bool() == Some(true);
        if library.components.is_empty() && !(shared && !(library.colors.is_empty() && library.typographies.is_empty())) {
            continue;
        }
        library.id = id;
        library.name = record["name"].as_str().unwrap_or("Library").to_owned();
        out.push(library);
    }
    Ok(out)
}

/// `files/<file>/<kind>/<id>.json`
fn parts(name: &str) -> Option<(Uuid, &str, Uuid)> {
    let mut split = name.strip_prefix("files/")?.split('/');
    let (file, kind, id) = (split.next()?, split.next()?, split.next()?.strip_suffix(".json")?);
    if split.next().is_some() {
        return None;
    }
    Some((file.parse().ok()?, kind, id.parse().ok()?))
}

fn is_restored(component: &Json) -> bool {
    ["name", "path"].iter().any(|k| component[k].as_str().is_some_and(|t| t.contains(RESTORED)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }
    fn library() -> Vec<Candidate> {
        [(1, "Button", "Forms"), (2, "Button", "Marketing"), (3, "Date picker", ""), (4, "Avatar", "People")]
            .map(|(n, name, path)| Candidate { id: id(n), name: name.into(), path: path.into() })
            .into()
    }
    fn find(name: &str, component: Option<u128>) -> Option<(Uuid, &'static str, f32)> {
        best_match(name, component.map(id), &library()).map(|m| (m.component_id, m.reason, m.score))
    }

    #[test]
    fn the_component_id_beats_every_name() {
        assert_eq!(find("Avatar", Some(3)), Some((id(3), "component-key", 1.0)));
    }

    #[test]
    fn names_are_compared_with_and_without_their_path() {
        assert_eq!(find("people / AVATAR", None), Some((id(4), "exact-name", 0.9)));
        assert_eq!(find("Avatar (restored)", None).map(|m| m.0), Some(id(4)));
        assert_eq!(find("Button", None).map(|m| m.1), Some("ambiguous-name"));
        assert_eq!(find("Forms/Button", None), Some((id(1), "exact-name", 0.9)));
        let (found, reason, score) = find("Datepicker", None).unwrap();
        assert_eq!((found, reason), (id(3), "similar-name"));
        assert!((SUGGEST_THRESHOLD..0.9).contains(&score));
        assert_eq!(find("Zebra", None), None);
        assert_eq!(find("", None), None);
    }
}
