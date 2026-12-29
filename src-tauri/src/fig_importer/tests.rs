//! Converts the fixtures and checks the archives with the rules of Penpot's own file validator.
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

use serde_json::{Value as Json, json};
use uuid::Uuid;

use super::{
    fixtures, import, parser,
    testkit::{Encoder, Fig, Packing, SCHEMA, at, container, g, zip},
    *,
};

struct Penpot {
    manifest: Json,
    file: Json,
    entries: HashMap<String, Json>,
    /// Page and shape id.
    shapes: HashMap<(String, String), Json>,
    page_names: HashMap<String, String>,
}

impl Penpot {
    fn open(path: &Path) -> Self {
        let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
        let mut entries = HashMap::new();
        for i in 0..zip.len() {
            let entry = zip.by_index(i).unwrap();
            let name = entry.name().unwrap().into_owned();
            let value = if name.ends_with(".json") { serde_json::from_reader(entry).unwrap() } else { json!(entry.size()) };
            assert!(entries.insert(name, value).is_none(), "an entry is there twice");
        }
        let manifest = entries["manifest.json"].clone();
        let id = manifest["files"][0]["id"].as_str().unwrap();
        let (mut shapes, mut page_names) = (HashMap::new(), HashMap::new());
        for (name, value) in &entries {
            let parts: Vec<&str> = name.trim_end_matches(".json").split('/').collect();
            match parts[..] {
                ["files", _, "pages", page] => drop(page_names.insert(page.to_owned(), value["name"].as_str().unwrap().to_owned())),
                ["files", _, "pages", page, shape] => {
                    assert_eq!(value["id"], shape);
                    shapes.insert((page.to_owned(), shape.to_owned()), value.clone());
                }
                _ => {}
            }
        }
        Self { file: entries[&format!("files/{id}.json")].clone(), manifest, entries, shapes, page_names }
    }

    fn id(&self) -> &str {
        self.file["id"].as_str().unwrap()
    }
    fn item(&self, kind: &str, id: &Json) -> Option<&Json> {
        self.entries.get(&format!("files/{}/{kind}/{}.json", self.id(), id.as_str()?))
    }
    fn items(&self, kind: &str) -> Vec<&Json> {
        let start = format!("files/{}/{kind}/", self.id());
        self.entries.iter().filter(|(n, _)| n.starts_with(&start) && n.matches('/').count() == 3).map(|(_, v)| v).collect()
    }
    /// The only shape with this name on a page.
    fn shape(&self, page: &str, name: &str) -> &Json {
        let mut found = self.shapes.iter().filter(|((p, _), s)| self.page_names[p] == page && s["name"] == name).map(|(_, s)| s);
        let first = found.next().unwrap_or_else(|| panic!("no shape {name} on {page}"));
        assert!(found.next().is_none(), "more than one shape {name}");
        first
    }
    fn by_id(&self, id: &Json) -> Option<&Json> {
        self.shapes.iter().find(|((_, i), _)| id == i.as_str()).map(|(_, s)| s)
    }
    fn child<'s>(&'s self, parent: &Json, name: &str) -> &'s Json {
        let mut children = parent["shapes"].as_array().unwrap().iter().filter_map(|id| self.by_id(id));
        children.find(|c| c["name"] == name).unwrap_or_else(|| panic!("no {name} in {}", parent["name"]))
    }

    /// Everything Penpot checks when it validates a file, plus consistent geometry.
    fn check(&self, libraries: &[&Penpot]) {
        let nil = Uuid::nil().to_string();
        let mut ids = HashSet::new();
        for ((page, id), s) in &self.shapes {
            let label = format!("{} ({}, {id})", s["name"], s["type"]);
            let get = |i: &Json| self.shapes.get(&(page.clone(), i.as_str().unwrap_or("").to_owned()));
            assert!(*id == nil || ids.insert(id.clone()), "{label}: the id is used twice");
            check_numbers(s, &label);
            self.check_geometry(s, &label);
            for paint in s["fills"].as_array().unwrap_or_else(|| panic!("{label}: no fills")).iter().chain(s["strokes"].as_array().unwrap()) {
                self.check_paint(paint, &label, libraries);
            }
            if let Some(content) = s["content"].as_object() {
                self.check_text(&json!(content), &label, libraries);
            }
            let children = s["shapes"].as_array().cloned().unwrap_or_default();
            assert!(s["type"] == "frame" || !children.is_empty() || !["group", "bool"].contains(&s["type"].as_str().unwrap()), "{label}: empty");
            for child in &children {
                let c = get(child).unwrap_or_else(|| panic!("{label}: missing child {child}"));
                assert_eq!(c["parentId"], json!(id), "{label}: child {} has another parent", c["name"]);
                let frame = if s["type"] == "frame" { json!(id) } else { s["frameId"].clone() };
                assert_eq!(c["frameId"], frame, "{label}: child {} has another frame", c["name"]);
            }
            assert_eq!(children.iter().map(|c| c.to_string()).collect::<HashSet<_>>().len(), children.len());
            if *id == nil {
                continue;
            }
            let parent = get(&s["parentId"]).unwrap_or_else(|| panic!("{label}: no parent"));
            assert!(parent["shapes"].as_array().unwrap().contains(&json!(id)), "{label}: the parent does not know it");
            for (cell_id, cell) in s["layoutGridCells"].as_object().into_iter().flatten() {
                assert_eq!(cell["id"], json!(cell_id));
                assert!(cell["shapes"].as_array().unwrap().iter().all(|c| children.contains(c)), "{label}: a cell holds a stranger");
            }
            self.check_component(s, parent, page, &label, libraries);
        }
        for c in self.items("components") {
            let main = self.shapes.get(&(c["mainInstancePage"].as_str().unwrap().into(), c["mainInstanceId"].as_str().unwrap().into()));
            let main = main.unwrap_or_else(|| panic!("component {} has no main", c["name"]));
            assert_eq!(main["componentId"], c["id"]);
            assert_eq!(main["mainInstance"], true);
            let path = c["path"].as_str().unwrap();
            let name = c["name"].as_str().unwrap();
            assert_eq!(main["name"], json!(if path.is_empty() { name.to_owned() } else { format!("{path} / {name}") }));
        }
        assert_eq!(self.entries.contains_key(&format!("files/{}/tokens.json", self.id())), self.entries.contains_key(&format!("files/{}/tokens-status.json", self.id())));
        for media in self.items("media") {
            let object = &self.entries[&format!("objects/{}.json", media["mediaId"].as_str().unwrap())];
            let binary = self.entries.iter().find(|(n, _)| n.starts_with(&format!("objects/{}.", object["id"].as_str().unwrap())) && !n.ends_with(".json"));
            assert_eq!(binary.unwrap().1, &object["size"]);
        }
    }

    fn check_geometry(&self, s: &Json, label: &str) {
        let n = |v: &Json| v.as_f64().unwrap_or_else(|| panic!("{label}: not a number: {v}"));
        let r = &s["selrect"];
        for (a, b) in [("x", "x"), ("y", "y"), ("width", "width"), ("height", "height")] {
            assert_eq!(n(&s[a]), n(&r[b]), "{label}: {a}");
        }
        assert!(n(&r["width"]) > 0.0 && n(&r["height"]) > 0.0, "{label}: no size");
        let m = &s["transform"];
        let (cx, cy) = (n(&r["x"]) + n(&r["width"]) / 2.0, n(&r["y"]) + n(&r["height"]) / 2.0);
        for (i, (sx, sy)) in [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)].into_iter().enumerate() {
            let (dx, dy) = (sx * n(&r["width"]), sy * n(&r["height"]));
            let want = (cx + n(&m["a"]) * dx + n(&m["c"]) * dy, cy + n(&m["b"]) * dx + n(&m["d"]) * dy);
            let p = &s["points"][i];
            // The matrix has eight decimals, which shows on enormous boxes.
            let near = |a: f64, b: f64| (a - b).abs() < 0.01 + 1e-8 * (n(&r["width"]) + n(&r["height"]));
            assert!(near(n(&p["x"]), want.0) && near(n(&p["y"]), want.1), "{label}: point {i} is {p}, not {want:?}");
        }
    }

    fn check_paint(&self, p: &Json, label: &str, libraries: &[&Penpot]) {
        let stroke = p.get("strokeStyle").is_some();
        let key = |name: &str| if stroke { name.replacen("fill", "stroke", 1) } else { name.to_owned() };
        let kinds = ["fillColor", "fillColorGradient", "fillImage"].iter().filter(|k| p.get(key(k)).is_some()).count();
        assert_eq!(kinds, 1, "{label}: a paint must have one kind: {p}");
        if let Some(image) = p.get(key("fillImage")) {
            let media = self.item("media", &image["id"]).unwrap_or_else(|| panic!("{label}: no picture"));
            assert_eq!((&media["width"], &media["mtype"]), (&image["width"], &image["mtype"]));
        }
        if let Some(id) = p.get(key("fillColorRefId")) {
            let file = &p[key("fillColorRefFile")];
            let known = std::iter::once(&self).chain(libraries).find(|f| json!(f.id()) == *file);
            assert!(known.is_some_and(|f| f.item("colors", id).is_some()), "{label}: no library color {id}");
        }
    }

    fn check_text(&self, node: &Json, label: &str, libraries: &[&Penpot]) {
        if let Some(text) = node.get("text") {
            assert!(text.is_string());
            for key in ["fontSize", "lineHeight", "letterSpacing", "fontWeight", "fontId", "fontVariantId", "fontFamily"] {
                assert!(node[key].as_str().is_some_and(|v| !v.is_empty()), "{label}: {key}");
            }
            if let Some(id) = node.get("typographyRefId") {
                let known = std::iter::once(&self).chain(libraries).find(|f| json!(f.id()) == node["typographyRefFile"]);
                assert!(known.is_some_and(|f| f.item("typographies", id).is_some()), "{label}: no typography {id}");
            }
        }
        node["fills"].as_array().into_iter().flatten().for_each(|f| self.check_paint(f, label, libraries));
        node["children"].as_array().into_iter().flatten().for_each(|c| self.check_text(c, label, libraries));
    }

    /// The closest shape around `s` that is the head of a copy or of a main.
    fn head_above<'s>(&'s self, page: &str, s: &'s Json) -> Option<&'s Json> {
        let mut at = s;
        loop {
            at = self.shapes.get(&(page.to_owned(), at["parentId"].as_str()?.to_owned())).filter(|p| p["id"] != json!(Uuid::nil()))?;
            if at.get("componentId").is_some() {
                return Some(at);
            }
        }
    }

    fn check_component(&self, s: &Json, parent: &Json, page: &str, label: &str, libraries: &[&Penpot]) {
        let flag = |s: &Json, k: &str| s[k].as_bool() == Some(true);
        let above = self.head_above(page, s);
        let in_copy = |s: &Json| {
            let mut s = s.clone();
            loop {
                if s.get("shapeRef").is_some() {
                    break true;
                }
                match self.shapes.get(&(page.to_owned(), s["parentId"].as_str().unwrap().to_owned())) {
                    Some(p) if p["id"] != s["id"] => s = p.clone(),
                    _ => break false,
                }
            }
        };
        let resolve = |file: &Json| std::iter::once(&self).chain(libraries).find(|f| json!(f.id()) == *file).copied();
        if let Some(component) = s.get("componentId") {
            assert_eq!(s["type"], "frame", "{label}: a component must be a board");
            if flag(s, "mainInstance") {
                assert!(above.is_none(), "{label}: a main inside a component");
                assert!(flag(s, "componentRoot") && s.get("shapeRef").is_none());
                assert_eq!(s["componentFile"], self.id());
                assert_eq!(self.item("components", component).expect(label)["mainInstanceId"], s["id"]);
                assert_eq!(s.get("variantId").is_some(), flag(parent, "isVariantContainer"), "{label}");
            } else {
                assert_eq!(flag(s, "componentRoot"), above.is_none(), "{label}: root of a copy");
                let file = resolve(&s["componentFile"]);
                if let Some(file) = file {
                    let c = file.item("components", component).unwrap_or_else(|| panic!("{label}: no component {component}"));
                    if above.is_none() {
                        assert_eq!(s["shapeRef"], c["mainInstanceId"], "{label}: must refer to the main");
                    }
                }
            }
        } else {
            assert_eq!(s.get("shapeRef").is_some(), in_copy(parent), "{label}: reference of a layer in a copy");
        }
        if let Some(reference) = s.get("shapeRef") {
            // The main that this layer refers to is the one of the nearest copy that is not nested
            // in another, unless that copy was swapped.
            let own = s.get("componentId").is_some() && above.is_none_or(|a| flag(a, "mainInstance"));
            let mut head = if own { s } else { above.unwrap() };
            let swapped = |s: &Json| s["touched"].as_array().is_some_and(|t| t.iter().any(|t| t.as_str().unwrap().starts_with("swap-slot-")));
            if s.get("componentId").is_some() && swapped(s) {
                head = s;
            }
            while !swapped(head) && !flag(head, "mainInstance") && head.get("shapeRef").is_some() {
                match self.head_above(page, head).filter(|h| !flag(h, "mainInstance")) {
                    Some(h) => head = h,
                    None => break,
                }
            }
            if let Some(file) = resolve(&head["componentFile"]) {
                let main = file.item("components", &head["componentId"]).unwrap();
                let target = file.by_id(reference).unwrap_or_else(|| panic!("{label}: refers to nothing"));
                let mut at = target;
                while at["id"] != main["mainInstanceId"] {
                    at = file.by_id(&at["parentId"]).filter(|p| p["id"] != json!(Uuid::nil())).unwrap_or_else(|| panic!("{label}: refers to a layer of another component"));
                }
                assert_eq!(target["type"], s["type"], "{label}: refers to another kind of layer");
            }
        }
    }
}

/// Penpot refuses a whole file for one larger number.
fn check_numbers(v: &Json, label: &str) {
    match v {
        Json::Number(n) => assert!(n.as_f64().is_some_and(|n| n.abs() < f64::from(i32::MAX)), "{label}: {n}"),
        Json::Array(a) => a.iter().for_each(|v| check_numbers(v, label)),
        Json::Object(o) => o.values().for_each(|v| check_numbers(v, label)),
        _ => {}
    }
}

fn convert(fig: &Fig, dir: &Path) -> (ImportReport, Penpot) {
    let path = dir.join(format!("{}.fig", fig.name));
    std::fs::write(&path, fig.build(Packing::Zstd)).unwrap();
    let report = import(&path, None, &|_, _| {}).unwrap();
    let archive = Penpot::open(&report.output_path);
    (report, archive)
}

fn number(v: &Json) -> f64 {
    v.as_f64().unwrap()
}
fn origin(s: &Json) -> (f64, f64) {
    (number(&s["x"]), number(&s["y"]))
}
fn touched(s: &Json) -> Vec<&str> {
    s["touched"].as_array().map(|t| t.iter().map(|t| t.as_str().unwrap()).collect()).unwrap_or_default()
}

#[test]
fn a_simple_file_becomes_a_valid_archive() {
    let dir = tempfile::tempdir().unwrap();
    let (report, p) = convert(&fixtures::simple(), dir.path());
    p.check(&[]);
    assert_eq!((report.pages, report.shapes, report.file_name.as_str()), (1, 3, "Simple"));
    assert!(report.simplified.is_empty() && report.orphans.is_empty());
    assert_eq!(p.manifest["files"][0]["name"], "Simple");
    let title = p.shape("Cover", "Title");
    assert_eq!(origin(title), (124.0, 220.0));
    let text = &title["content"]["children"][0]["children"][0]["children"][0];
    assert_eq!((&text["text"], &text["fontId"], &text["fontVariantId"], &text["fontSize"]), (&json!("Hello Penpot"), &json!("gfont-inter"), &json!("700"), &json!("24")));
    assert_eq!(title["growType"], "auto-width");
    assert_eq!(p.shape("Cover", "Banner")["r1"], json!(12.0));

    // The same file again: nothing is overwritten, and the ids stay the same.
    let again = import(&dir.path().join("Simple.fig"), None, &|_, _| {}).unwrap();
    assert_eq!(again.output_path.file_name().unwrap(), "Simple (2).penpot");
    assert_eq!(Penpot::open(&again.output_path).shapes.keys().collect::<HashSet<_>>(), p.shapes.keys().collect());
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 3, "temporary files are gone");
}

#[test]
fn both_compressions_give_the_same_design() {
    let fig = fixtures::shapes();
    let ids = |bytes: Vec<u8>| {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.fig");
        std::fs::write(&path, bytes).unwrap();
        let report = import(&path, None, &|_, _| {}).unwrap();
        Penpot::open(&report.output_path).check(&[]);
        (report.shapes, report.simplified.len())
    };
    let deflated = ids(fig.build(Packing::Deflate));
    assert_eq!(deflated, ids(fig.build(Packing::Zstd)));
    assert_eq!(deflated.0, ids(fig.canvas(Packing::Zstd)).0, "a canvas.fig without its archive");
}

#[test]
fn shapes_keep_their_look() {
    let dir = tempfile::tempdir().unwrap();
    let (report, p) = convert(&fixtures::shapes(), dir.path());
    p.check(&[]);
    let s = |name: &str| p.shape("Shapes", name);

    let dashed = s("Dashed inside");
    assert_eq!(dashed["strokes"][0]["strokeStyle"], "dashed");
    assert_eq!(dashed["strokes"][0]["strokeAlignment"], "inner");
    assert_eq!((&dashed["strokes"][0]["strokeDash"], &dashed["strokes"][0]["strokeGap"]), (&json!(10.0), &json!(6.0)));
    assert_eq!(["r1", "r2", "r3", "r4"].map(|k| number(&s("Four corners")[k])), [0.0, 24.0, 4.0, 40.0]);
    assert_eq!(s("Bottom border")["strokes"][0]["strokeWidthBottom"], json!(8.0));
    assert_eq!((&s("Hidden")["hidden"], &s("Locked outside")["blocked"]), (&json!(true), &json!(true)));

    assert_eq!(s("Circle")["type"], "circle");
    assert_eq!(s("Ring")["type"], "path");
    assert_eq!(s("By 30")["rotation"], json!(30.0));
    // Children of a turned frame turn with it.
    assert_eq!(s("Inner")["rotation"], json!(20.0));
    let mirrored = s("Left becomes right");
    assert_eq!(origin(mirrored), (660.0 + 180.0 - 26.0, 26.0));
    assert_eq!(mirrored["transform"]["a"], json!(-1.0));

    let ramp = &s("Down, fading")["fills"][0]["fillColorGradient"];
    assert_eq!(["startX", "startY", "endX", "endY"].map(|k| number(&ramp[k])), [0.5, 0.0, 0.5, 1.0]);
    assert_eq!(ramp["stops"][1]["opacity"], json!(0.0));
    assert_eq!(s("Radial")["fills"][0]["fillColorGradient"]["type"], "radial");
    assert_eq!(s("Radial")["fills"][1]["fillColor"], "#212529");

    let half = &s("Right half")["fills"][0]["fillImage"]["transform"];
    assert_eq!(["x", "y", "width", "height"].map(|k| number(&half[k])), [-1.0, 0.0, 2.0, 1.0]);
    assert_eq!(s("Cover")["fills"][0]["fillImage"]["keepAspectRatio"], true);
    assert_eq!(report.images, 1, "one picture that is used five times");

    let masked = s("Masked");
    let group = p.child(masked, "Mask group");
    assert_eq!((&group["maskedGroup"], &group["selrect"]), (&json!(true), &s("Mask")["selrect"]));
    assert_eq!(group["shapes"].as_array().unwrap().len(), 2);
    assert_eq!((&s("Faded group")["type"], &s("Faded group")["opacity"]), (&json!("group"), &json!(0.5)));
    assert_eq!((&s("Square minus circle")["type"], &s("Square minus circle")["boolType"]), (&json!("bool"), &json!("difference")));

    let wave = s("Wave");
    assert_eq!(wave["strokes"][0]["strokeCapStart"], "line-arrow");
    assert!(wave["fills"].as_array().unwrap().is_empty());
    assert_eq!(s("Kite")["type"], "group");
    assert_eq!(p.child(s("Kite"), "Part 2")["fills"][0]["fillColor"], "#d6336c");
    assert_eq!(number(&s("Kite")["width"]), 160.0);

    assert_eq!(s("Drop shadow")["shadow"][0]["style"], "drop-shadow");
    assert_eq!(s("Blurred")["blur"]["value"], json!(10.0));
    assert_eq!(s("Glass")["backgroundBlur"]["type"], "background-blur");
    assert_eq!(s("Multiply")["blendMode"], "multiply");
    assert_eq!((&s("Clipped")["showContent"], &s("Not clipped")["showContent"]), (&json!(false), &json!(true)));
    assert_eq!((&s("Pinned")["constraintsH"], &s("Pinned")["constraintsV"]), (&json!("right"), &json!("topbottom")));

    let notes: HashSet<&str> = report.simplified.iter().map(|n| n.kind.as_str()).collect();
    assert_eq!(notes, HashSet::from(["arc", "slice", "vector-parts"]));
}

#[test]
fn text_keeps_its_ranges() {
    let dir = tempfile::tempdir().unwrap();
    let (report, p) = convert(&fixtures::texts(), dir.path());
    p.check(&[]);
    let runs = |name: &str| -> Vec<Json> {
        let paragraphs = p.shape("Text", name)["content"]["children"][0]["children"].as_array().unwrap();
        paragraphs.iter().flat_map(|c| c["children"].as_array().unwrap().clone()).collect()
    };
    let styled = runs("Styled");
    let texts: Vec<&str> = styled.iter().map(|r| r["text"].as_str().unwrap()).collect();
    assert_eq!(texts, ["Regular, ", "bold", " and ", "red \u{1f600} italic", ".", "Second paragraph, ", "larger"]);
    assert_eq!((&styled[3]["fontStyle"], &styled[3]["fills"][0]["fillColor"]), (&json!("italic"), &json!("#e03131")));
    assert_eq!((&styled[6]["fontSize"], &styled[6]["fontWeight"]), (&json!("28"), &json!("400")));
    let upper = &runs("Upper")[0];
    assert_eq!((&upper["textTransform"], &upper["letterSpacing"], &upper["textDecoration"]), (&json!("uppercase"), &json!("1.6"), &json!("underline")));
    assert_eq!(runs("Centered")[0]["lineHeight"], "1.6");
    let list: Vec<Json> = runs("List").iter().map(|r| r["text"].clone()).collect();
    assert_eq!(list, ["1. First", "2. Second", "    1. Nested", "3. Third"]);
    let company = &runs("Company font")[0];
    assert!(company["fontId"].as_str().unwrap().starts_with("custom-"));
    assert_eq!(company["fontVariantId"], "normal-500");
    let notes: HashSet<&str> = report.simplified.iter().map(|n| n.kind.as_str()).collect();
    assert_eq!(notes, HashSet::from(["font-missing", "text-list", "text-truncation"]));
    assert_eq!(report.missing_fonts, ["Company Sans"]);
    assert_eq!(analyze(&dir.path().join("Texts.fig")).unwrap().missing_fonts, ["Company Sans"], "the preview names it too");
}

#[test]
fn font_variables_name_fonts_that_penpot_knows() {
    let dir = tempfile::tempdir().unwrap();
    let mut f = Fig::new("brands");
    f.page(1, "Page", json!({}));
    let modes = json!([{ "id": g(101), "name": "A", "sortPosition": "0" }, { "id": g(102), "name": "B", "sortPosition": "1" }]);
    f.add(100, 1, "VARIABLE_SET", "Brand", json!({ "key": "set", "variableSetModes": modes }));
    let value = |mode: u32, name: &str| json!({ "modeID": g(mode), "variableData": { "value": { "textValue": name } } });
    f.add(103, 1, "VARIABLE", "font", json!({
        "key": "var", "variableSetID": { "guid": g(100) }, "variableResolvedType": "STRING", "variableScopes": ["FONT_FAMILY"],
        "variableDataValues": { "entries": [value(101, "Inter Variable"), value(102, "Company Sans")] },
    }));
    let (report, p) = convert(&f, dir.path());
    let tokens = &p.entries[&format!("files/{}/tokens.json", p.id())];
    // Penpot looks the family up by this name when it applies the token again.
    assert_eq!((&tokens["Brand/A"]["font"]["$value"], &tokens["Brand/B"]["font"]["$value"]), (&json!(["Inter"]), &json!(["Company Sans"])));
    assert_eq!(report.missing_fonts, ["Company Sans"], "no layer uses it now, but another mode does");
}

#[test]
fn linked_styles_decide_over_what_the_layer_still_has() {
    let dir = tempfile::tempdir().unwrap();
    let (report, p) = convert(&fixtures::styled(), dir.path());
    p.check(&[]);
    let runs = p.shape("Page", "Heading")["content"]["children"][0]["children"][0]["children"].as_array().unwrap();
    let look = |run: &Json| ["fontFamily", "fontWeight", "fontStyle", "fontSize", "lineHeight", "letterSpacing", "textTransform"].map(|k| run[k].as_str().unwrap().to_owned());
    assert_eq!(look(&runs[0]), ["Geist", "600", "normal", "24", "1.25", "1.2", "uppercase"]);
    assert_eq!(look(&runs[1]), ["Playfair Display", "400", "italic", "16", "1.5", "0", "none"], "the text knows the line height of the font");
    assert_eq!(look(&runs[2]), ["Roboto", "700", "normal", "10", "1.2", "0", "none"], "this range has no style");
    let names = [0, 1].map(|i| p.item("typographies", &runs[i]["typographyRefId"]).unwrap()["name"].clone());
    assert_eq!((names, runs[2].get("typographyRefId")), ([json!("Title"), json!("Quote")], None));
    assert_eq!(look(&runs[3]), ["Geist", "700", "normal", "24", "1.25", "1.2", "uppercase"], "the rest of the style stays");
    assert_eq!(runs[3]["typographyRefId"], runs[0]["typographyRefId"]);
    let lines: Vec<_> = runs.iter().map(|r| r["textDecoration"].as_str().unwrap()).collect();
    assert_eq!(lines, ["underline", "line-through", "underline", "none"]);
    assert!(runs.iter().all(|r| r["fills"][0]["fillColor"] == "#101840"), "{runs:?}");

    let runs = p.shape("Page", "Only a link")["content"]["children"][0]["children"][0]["children"].as_array().unwrap();
    let face = |run: &Json| ["fontFamily", "fontWeight", "textDecoration"].map(|k| run[k].as_str().unwrap().to_owned());
    assert_eq!(face(&runs[0]), ["Playfair Display", "700", "line-through"], "only the weight differs from the style");
    assert_eq!(face(&runs[1]), ["Lato", "400", "none"]);

    let word = |name: &str| p.child(p.shape("Page", name), "Word")["content"]["children"][0]["children"][0]["children"][0].clone();
    assert_eq!(look(&word("Half")), ["Geist", "600", "normal", "12", "1.25", "0.6", "uppercase"], "half of the style");
    assert_eq!(word("Half").get("typographyRefId"), None, "a change of the style would undo the scale");
    assert!(word("Sign")["typographyRefId"].is_string());

    let runs = p.shape("Page", "Sizes")["content"]["children"][0]["children"][0]["children"].as_array().unwrap();
    let sizes: Vec<_> = runs.iter().map(|r| (r["fontSize"].as_str().unwrap(), r["lineHeight"].as_str().unwrap())).collect();
    assert_eq!(sizes, [("14", "1.4286"), ("11", "1.8182"), ("9", "2.2222")], "the variable of the layer is only for the first");

    let paints = |s: &Json| (s["fills"][0]["fillColor"].clone(), s["strokes"][0]["strokeColor"].clone(), s["shadow"].as_array().map(Vec::len));
    let new = (json!("#ffc700"), json!("#101840"), Some(1));
    assert_eq!(paints(p.shape("Page", "Box")), new, "the newer of two versions of the style");
    let board = p.shape("Page", "Not a group");
    assert_eq!((&board["type"], &board["fills"][0]["fillColor"]), (&json!("frame"), &new.0));

    let linked = p.child(p.shape("Page", "Linked"), "Tip");
    assert_eq!((paints(linked), touched(linked)), (new, vec!["fill-group", "shadow-group", "stroke-group"]));
    let unlinked = &p.child(p.shape("Page", "Unlinked"), "Tip")["fills"][0];
    assert_eq!((&unlinked["fillColor"], unlinked.get("fillColorRefId")), (&json!("#a259ff"), None));

    assert!(report.missing_fonts.is_empty(), "{:?}", report.missing_fonts);
    assert_eq!(analyze(&dir.path().join("Styles.fig")).unwrap().fonts, ["Geist", "Lato", "Playfair Display", "Roboto"]);
}

#[test]
fn auto_layout_becomes_flex_and_grid() {
    let dir = tempfile::tempdir().unwrap();
    let (_, p) = convert(&fixtures::layouts(), dir.path());
    p.check(&[]);
    let s = |name: &str| p.shape("Layout", name);
    let row = s("Row");
    assert_eq!((&row["layout"], &row["layoutFlexDir"], &row["layoutAlignItems"]), (&json!("flex"), &json!("row-reverse"), &json!("center")));
    assert_eq!(row["layoutPadding"], json!({ "p1": 20.0, "p2": 30.0, "p3": 20.0, "p4": 15.0 }));
    assert_eq!((&s("Block 102")["layoutItemHSizing"], &s("Block 102")["layoutItemVSizing"]), (&json!("fill"), &json!("fill")));
    assert_eq!((&s("Block 104")["layoutItemAbsolute"], &s("Block 104")["constraintsH"]), (&json!(true), &json!("right")));
    assert_eq!((&s("Column")["layoutItemVSizing"], &s("Column")["layoutItemHSizing"]), (&json!("auto"), &json!("fix")));
    assert_eq!((&s("Block 203")["layoutItemMinW"], s("Block 203").get("layoutItemMaxH")), (&json!(40.0), None));
    assert_eq!((&s("Wrap")["layoutWrapType"], &s("Wrap")["layoutGap"]), (&json!("wrap"), &json!({ "rowGap": 20.0, "columnGap": 10.0 })));
    assert_eq!(s("Space between")["layoutJustifyContent"], "space-between");
    let top = s("First on top");
    assert_eq!((&top["layoutFlexDir"], &top["shapes"][1]), (&json!("row"), &s("Block 501")["id"]));

    let grid = s("Grid");
    assert_eq!(grid["layoutGridRows"], json!([{ "type": "fixed", "value": 60.0 }, { "type": "flex", "value": 1.0 }]));
    let cells: Vec<&Json> = grid["layoutGridCells"].as_object().unwrap().values().collect();
    assert_eq!(cells.len(), 5, "two rows of three, where one layer covers two cells");
    let of = |name: &str| -> &Json { cells.iter().find(|c| c["shapes"][0] == s(name)["id"]).unwrap() };
    assert_eq!((&of("Block 602")["columnSpan"], &of("Block 602")["column"]), (&json!(2), &json!(2)));
    assert_eq!(of("Block 604")["justifySelf"], "end");
}

#[test]
fn components_variants_and_overrides() {
    let dir = tempfile::tempdir().unwrap();
    let (report, p) = convert(&fixtures::design_system(), dir.path());
    p.check(&[]);
    assert_eq!(report.components, 5);
    assert!(report.orphans.is_empty());

    let container = p.shapes.values().find(|s| s["isVariantContainer"] == true).unwrap();
    let mains: Vec<&Json> = container["shapes"].as_array().unwrap().iter().map(|i| p.by_id(i).unwrap()).collect();
    assert_eq!(mains.iter().map(|m| m["variantName"].as_str().unwrap()).collect::<Vec<_>>(), ["Primary", "Danger"]);
    let primary = p.item("components", &mains[0]["componentId"]).unwrap();
    assert_eq!(primary["variantProperties"], json!([{ "name": "Type", "value": "Primary" }]));
    assert_eq!(p.child(mains[0], "Icon")["componentId"], p.shape("Components", "Icon / Dot")["componentId"]);

    let screen = p.shape("Screens", "Screen");
    let plain = p.child(screen, "Card");
    assert!(touched(plain).is_empty(), "{:?}", touched(plain));
    assert!(touched(p.child(plain, "Title")).is_empty());

    let text_of = |s: &Json| s["content"]["children"][0]["children"][0]["children"][0]["text"].as_str().unwrap().to_owned();
    let changed = p.child(screen, "Changed card");
    assert_eq!(touched(changed), ["fill-group", "geometry-group", "name-group"]);
    assert_eq!(text_of(p.child(changed, "Title")), "Other title");
    assert_eq!(touched(p.child(changed, "Title")), ["content-group", "text-content-text"]);
    let action = p.child(changed, "Action");
    let slot = format!("swap-slot-{}", p.child(p.shape("Components", "Card"), "Action")["id"].as_str().unwrap());
    assert!(touched(action).contains(&slot.as_str()), "{:?}", touched(action));
    assert_eq!(action["componentId"], mains[1]["componentId"]);
    assert_eq!(text_of(p.child(action, "Label")), "Delete");
    assert_eq!(origin(action), (296.0, 128.0));

    let quiet = p.child(screen, "No icon");
    assert_eq!(p.child(quiet, "Icon")["hidden"], true);
    assert_eq!(touched(p.child(quiet, "Icon")), ["visibility-group"]);
    assert_eq!(text_of(p.child(quiet, "Label")), "Plain");
    let icon = p.child(p.child(screen, "Other icon"), "Icon");
    assert_eq!(icon["componentId"], p.shape("Components", "Icon / Square")["componentId"]);
    let large = p.child(screen, "Twice as large");
    let label = p.child(large, "Label");
    assert_eq!((number(&large["width"]), origin(label)), (200.0, (20.0 + 72.0, 260.0 + 18.0)));
    assert_eq!(label["content"]["children"][0]["children"][0]["children"][0]["fontSize"], "28");
    assert_eq!(p.child(screen, "Quarter turn")["rotation"], json!(90.0));
}

#[test]
fn variables_and_styles_become_tokens_and_library_items() {
    let dir = tempfile::tempdir().unwrap();
    let (report, p) = convert(&fixtures::design_system(), dir.path());
    let tokens = &p.entries[&format!("files/{}/tokens.json", p.id())];
    assert_eq!(tokens["Theme/Light"]["accent"]["$value"], "{blue.500}");
    assert_eq!(tokens["Theme/Dark"]["accent"]["$value"], "{blue.200}");
    assert_eq!(tokens["Primitives/Value"]["radius"], json!({ "$value": "8", "$type": "borderRadius", "$description": "" }));
    assert_eq!(tokens["Primitives/Value"]["space"]["$type"], "dimension");
    assert_eq!(tokens["$themes"].as_array().unwrap().len(), 4);
    assert_eq!(report.tokens, 7);
    let status = &p.entries[&format!("files/{}/tokens-status.json", p.id())];
    assert_eq!(status["activeThemes"], json!(["Primitives/Value", "Theme/Light", "Figma styles/Effects"]));

    let card = p.shape("Components", "Card");
    assert_eq!(card["appliedTokens"], json!({ "fill": "surface", "shadow": "shadow.Elevation.Card" }));
    let dark = p.shape("Screens", "Dark area");
    assert_eq!((&dark["fills"][0]["fillColor"], dark.get("appliedTokens")), (&json!("#212529"), None), "another mode keeps the value without a token");
    let in_the_dark = p.child(dark, "Card in the dark");
    assert_eq!(in_the_dark["fills"][0]["fillColor"], "#212529");

    let color = p.items("colors")[0];
    assert_eq!((&color["name"], &color["path"], &color["color"]), (&json!("Danger"), &json!("Brand"), &json!("#e03131")));
    let typography = p.items("typographies")[0];
    assert_eq!((&typography["name"], &typography["fontSize"], &typography["lineHeight"]), (&json!("H2"), &json!("24"), &json!("1.25")));
}

#[test]
fn a_library_and_the_file_that_uses_it_fit_together() {
    let dir = tempfile::tempdir().unwrap();
    // Library first: the second file finds it in the same folder.
    let (made, library) = convert(&fixtures::library(), dir.path());
    library.check(&[]);
    assert_eq!(library.file["isShared"], true);
    let (report, p) = convert(&fixtures::consumer(), dir.path());
    p.check(&[&library]);
    assert_eq!(p.manifest["externalLibraries"], json!([{ "id": library.id(), "name": "Team library", "slug": "team-library", "usedBy": [p.id()] }]));
    assert_eq!((report.components, report.orphans.len()), (0, 1), "only the button without a copy is an orphan");
    assert_eq!(report.orphans[0].name, "Lost button");
    let team = p.shape("Screens", "Team");
    let grace = p.child(team, "Grace");
    assert_eq!(p.child(grace, "Name")["shapeRef"], library.child(library.shape("Library", "Profile"), "Name")["id"]);
    assert_eq!(p.child(team, "Accent")["fills"][0]["fillColorRefFile"], library.id());

    // The other way round: components are restored.
    let other = tempfile::tempdir().unwrap();
    let (report, p) = convert(&fixtures::consumer(), other.path());
    p.check(&[]);
    assert_eq!((report.components, report.orphans.len()), (4, 4));
    assert!(p.manifest.get("externalLibraries").is_none());
    assert!(p.page_names.values().any(|n| n == "Restored components"));
    assert_eq!(made.orphans.len(), 0);
}

#[test]
fn two_versions_of_a_library_component_are_both_restored() {
    let dir = tempfile::tempdir().unwrap();
    let fig = fixtures::outdated_consumer();
    let (report, p) = convert(&fig, dir.path());
    p.check(&[]);
    let analysis = analyze(&dir.path().join("Product screens.fig")).unwrap();
    assert_eq!(analysis.orphaned_instances, report.orphans.len());

    let (new, old) = (p.shape("Screens", "New avatar"), p.shape("Screens", "Old avatar"));
    assert_ne!(new["componentId"], old["componentId"]);
    let layers = |s: &Json| s["shapes"].as_array().unwrap().len();
    assert_eq!((layers(new), layers(old), report.components), (1, 2, 5));
    assert_eq!(p.child(old, "Online")["fills"][0]["fillColor"], "#2f9e44");
    assert_eq!(report.simplified.iter().find(|n| n.kind == "component-version").map(|n| n.count), Some(1));
    // For the library they are the same component.
    let orphan = |name: &str| report.orphans.iter().find(|o| o.name == name).unwrap();
    assert_eq!(orphan("New avatar").component_id, orphan("Old avatar").component_id);

    // The versions of a style are one library color, and every layer keeps its own value.
    let color = |name: &str| &p.shape("Screens", name)["fills"][0];
    assert_eq!((&color("New accent")["fillColor"], &color("Old accent")["fillColor"]), (&json!("#7048e8"), &json!("#5f3dc4")));
    assert_eq!(color("Accent")["fillColor"], "#7048e8", "its version is not in the file");
    assert_eq!(color("New accent")["fillColorRefId"], color("Old accent")["fillColorRefId"]);
    assert_eq!((p.items("colors").len(), color("Old accent")["fillColorRefId"].is_string()), (1, true));

    // With the library in the same folder, both follow it.
    let both = tempfile::tempdir().unwrap();
    let (_, library) = convert(&fixtures::library(), both.path());
    let (report, p) = convert(&fig, both.path());
    assert_eq!((report.components, report.orphans.len()), (0, 1));
    assert_eq!(p.shape("Screens", "Old avatar")["componentId"], library.shape("Library", "Avatar")["componentId"]);
}

#[test]
fn token_names_are_unique_and_never_groups() {
    let dir = tempfile::tempdir().unwrap();
    let mut f = Fig::new("tokens");
    f.page(1, "Page", json!({}));
    let mut set = |id: u32, name: &str, variables: &[(&str, &[&str])]| {
        f.add(id, 1, "VARIABLE_SET", name, json!({ "key": format!("set{id}"), "variableSetModes": [{ "id": g(id + 1), "name": "Value", "sortPosition": "0" }] }));
        for (i, (name, scopes)) in variables.iter().enumerate() {
            let value = json!({ "entries": [{ "modeID": g(id + 1), "variableData": { "value": { "floatValue": i } } }] });
            f.add(id + 2 + i as u32, 1, "VARIABLE", name, json!({
                "key": format!("var{id}-{i}"), "variableSetID": { "guid": g(id) }, "variableResolvedType": "FLOAT", "variableScopes": scopes, "variableDataValues": value,
            }));
        }
    };
    let two = ["GAP", "WIDTH_HEIGHT"].as_slice();
    let one = ["GAP"].as_slice();
    set(100, "A", &[("space", two), ("space/sizing", one), ("space", two), ("space-1", one), ("space-1/spacing", one), ("red", one), ("red/100", one), ("red/base", one)]);
    set(200, "B", &[("space", one), ("space", two), ("red", two), ("shadow", one)]);
    f.add(300, 1, "RECTANGLE", "Card", json!({ "styleType": "EFFECT", "key": "s", "effects": [
        { "type": "DROP_SHADOW", "color": { "r": 0, "g": 0, "b": 0, "a": 1 }, "offset": { "x": 0, "y": 1 }, "radius": 2, "visible": true },
    ] }));
    let (_, p) = convert(&f, dir.path());

    fn walk(group: &Json, path: &str, tokens: &mut Vec<String>, groups: &mut HashSet<String>) {
        for (name, v) in group.as_object().unwrap() {
            let path = if path.is_empty() { name.clone() } else { format!("{path}.{name}") };
            if v.get("$value").is_some() {
                assert_eq!(v.as_object().unwrap().keys().filter(|k| !k.starts_with('$')).count(), 0, "{path} is a token and a group");
                tokens.push(path);
            } else {
                walk(v, &path, tokens, groups);
                groups.insert(path);
            }
        }
    }
    let (mut tokens, mut groups) = (Vec::new(), HashSet::new());
    let sets = p.entries[&format!("files/{}/tokens.json", p.id())].as_object().unwrap();
    for (_, set) in sets.iter().filter(|(n, _)| !n.starts_with('$')) {
        walk(set, "", &mut tokens, &mut groups);
    }
    assert_eq!(tokens.len(), 17, "one per variable and type, and the shadow: {tokens:?}");
    let unique: HashSet<_> = tokens.iter().cloned().collect();
    assert_eq!(unique.len(), tokens.len(), "{tokens:?}");
    assert!(unique.is_disjoint(&groups), "{tokens:?} {groups:?}");
}

#[test]
fn what_layers_do_is_counted_once_per_layer() {
    let dir = tempfile::tempdir().unwrap();
    let mut f = fixtures::design_system();
    let link = |deleted: bool| json!({
        "isDeleted": deleted, "event": { "interactionType": "ON_CLICK" },
        "actions": [{ "transitionNodeID": g(400), "connectionType": "INTERNAL_NODE", "navigationType": "NAVIGATE" }],
    });
    // The button has several instances, in the card and on the screen.
    f.edit(210, json!({ "prototypeInteractions": [link(false), link(true), { "event": { "interactionType": "ON_HOVER" } }] }));
    f.edit(400, json!({ "scrollDirection": "VERTICAL", "exportSettings": [{ "suffix": "@2x", "imageType": "PNG" }, { "imageType": "SVG" }] }));
    let (report, p) = convert(&f, dir.path());
    p.check(&[]);
    let count = |kind: &str| report.simplified.iter().find(|n| n.kind == kind).map(|n| n.count);
    assert_eq!((count("interaction"), count("scrolling"), count("export-setting")), (Some(1), Some(1), Some(2)));
    assert_eq!(count("annotation"), None);
}

#[test]
fn analysis_tells_what_will_happen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("consumer.fig");
    std::fs::write(&path, fixtures::consumer().build(Packing::Deflate)).unwrap();
    let a = analyze(&path).unwrap();
    assert_eq!((a.file_name.as_str(), a.pages.len(), a.pages[0].node_count), ("Product screens", 1, 6));
    assert_eq!((a.local_components, a.instances, a.orphaned_instances), (0, 4, 4));
    assert_eq!(a.fonts, ["Inter"], "fonts of library components count too");
    assert!(a.missing_fonts.is_empty(), "{:?}", a.missing_fonts);
    let known = a.external_libraries.iter().find(|l| !l.library_key.is_empty()).unwrap();
    let names: HashSet<&str> = known.components.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, HashSet::from(["Profile", "Badge / State=Old"]));
    assert!(known.components.iter().all(|c| c.recoverable));
    assert_eq!(a.external_libraries.len(), 2);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1, "a preview writes nothing");
}

#[test]
fn damaged_files_give_errors_and_no_panic() {
    let bytes = fixtures::simple().canvas(Packing::Deflate);
    for cut in (0..bytes.len()).step_by(97) {
        assert!(parser::parse(bytes[..cut].to_vec()).is_err(), "cut at {cut}");
    }
    // Flipped bits anywhere may still decode, but must never panic.
    for i in (0..bytes.len()).step_by(41) {
        let mut broken = bytes.clone();
        broken[i] ^= 0x5a;
        if let Ok(fig) = parser::parse(broken) {
            let _ = analyze_document(fig, "x");
        }
    }
    assert!(parser::parse(b"PK\x03\x04 nothing".to_vec()).is_err());
    assert!(parser::parse(zip(&[("readme.txt", b"hello")])).is_err());

    // A message with random bytes behind a valid schema.
    let schema = Encoder::new(SCHEMA).schema();
    let mut noise = 7u32;
    for _ in 0..200 {
        let message: Vec<u8> = (0..300)
            .map(|_| {
                noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (noise >> 24) as u8
            })
            .collect();
        let _ = parser::parse(container(&schema, &message, Packing::Zstd));
    }
}

#[test]
fn hostile_designs_end() {
    let convert = |fig: &Fig| {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.fig");
        std::fs::write(&path, fig.build(Packing::Zstd)).unwrap();
        import(&path, None, &|_, _| {}).map(|r| (Penpot::open(&r.output_path).check(&[]), r).1)
    };
    // A component that contains itself.
    let mut f = Fig::new("loop");
    f.page(1, "Page", json!({}));
    f.add(10, 1, "SYMBOL", "A", at(0.0, 0.0, 10.0, 10.0, json!({})));
    f.add(11, 10, "INSTANCE", "B in A", at(0.0, 0.0, 10.0, 10.0, json!({ "symbolData": { "symbolID": g(20) } })));
    f.add(20, 1, "SYMBOL", "B", at(0.0, 0.0, 10.0, 10.0, json!({})));
    f.add(21, 20, "INSTANCE", "A in B", at(0.0, 0.0, 10.0, 10.0, json!({ "symbolData": { "symbolID": g(10) } })));
    assert!(convert(&f).unwrap().simplified.iter().any(|n| n.kind == "instance-broken"));

    // Frames inside frames, deeper than Penpot can walk.
    let mut f = Fig::new("deep");
    f.page(1, "Page", json!({}));
    for i in 0..3000 {
        f.add(10 + i, 9 + i - 8 * u32::from(i == 0), "FRAME", "F", at(0.0, 0.0, 10.0, 10.0, json!({})));
    }
    assert!(convert(&f).unwrap().simplified.iter().any(|n| n.kind == "nesting"));

    // Ten components, each with ten instances of the one before: ten thousand million layers.
    let mut f = Fig::new("bomb");
    f.page(1, "Page", json!({}));
    for level in 0..10 {
        let id = 100 * (level + 1);
        f.add(id, 1, "SYMBOL", "S", at(0.0, 0.0, 10.0, 10.0, json!({})));
        for i in 0..10 * u32::from(level > 0) {
            f.add(id + 1 + i, id, "INSTANCE", "I", at(0.0, 0.0, 10.0, 10.0, json!({ "symbolData": { "symbolID": g(id - 100) } })));
        }
    }
    let error = convert(&f).unwrap_err().to_string();
    assert!(error.starts_with("FIG_UNSUPPORTED"), "{error}");

    // A component whose 500 overrides are read again for each of its 1000 instances.
    let mut f = Fig::new("overrides");
    f.page(1, "Page", json!({}));
    f.add(10, 1, "SYMBOL", "Inner", at(0.0, 0.0, 10.0, 10.0, json!({})));
    let overrides: Vec<_> = (0..500).map(|i| json!({ "guidPath": { "guids": [g(5000 + i)] }, "opacity": 0.5 })).collect();
    f.add(20, 1, "SYMBOL", "Outer", at(0.0, 0.0, 10.0, 10.0, json!({})));
    f.add(21, 20, "INSTANCE", "I", at(0.0, 0.0, 10.0, 10.0, json!({ "symbolData": { "symbolID": g(10), "symbolOverrides": overrides } })));
    for i in 0..1000 {
        f.add(100 + i, 1, "INSTANCE", "O", at(0.0, 0.0, 10.0, 10.0, json!({ "symbolData": { "symbolID": g(20) } })));
    }
    let error = convert(&f).unwrap_err().to_string();
    assert!(error.contains("repeat too much content"), "{error}");
}

/// The preview and the import must refuse `fig` with the same `reason`.
fn refused(fig: &Fig, reason: &str) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("x.fig");
    std::fs::write(&path, fig.build(Packing::Zstd)).unwrap();
    for error in [analyze(&path).map(drop).unwrap_err(), import(&path, None, &|_, _| {}).map(drop).unwrap_err()] {
        assert!(error.to_string().contains(reason), "{error}");
    }
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1, "nothing is left behind");
}

const TOO_LARGE: &str = "larger than what Penpot can import";

#[test]
fn texts_have_a_limit() {
    let page = |characters: String, ids: Vec<usize>| {
        let mut f = Fig::new("text");
        f.page(1, "Page", json!({}));
        f.add(10, 1, "TEXT", "T", at(0.0, 0.0, 10.0, 10.0, json!({
            "fontName": testkit::font("Inter", "Regular"), "textData": { "characters": characters, "characterStyleIDs": ids },
        })));
        f
    };
    refused(&page("\n".repeat(5_000_000), Vec::new()), TOO_LARGE);
    // One line whose style changes with every letter.
    refused(&page("x".repeat(20_000), (0..20_000).map(|i| i % 2 + 1).collect()), TOO_LARGE);
    let dir = tempfile::tempdir().unwrap();
    let (_, p) = convert(&page("Long text\n".repeat(10_000), Vec::new()), dir.path());
    assert_eq!(p.shape("Page", "T")["content"]["children"][0]["children"].as_array().unwrap().len(), 10_001);
}

#[test]
fn outlines_have_a_limit() {
    let page = |f: &mut Fig, blob: usize, entries: usize| {
        let entry = json!({ "windingRule": "NONZERO", "commandsBlob": blob, "styleID": 0 });
        f.page(1, "Page", json!({}));
        f.add(10, 1, "SYMBOL", "Main", at(0.0, 0.0, 10.0, 10.0, json!({})));
        f.add(11, 10, "VECTOR", "V", at(0.0, 0.0, 10.0, 10.0, json!({ "fillGeometry": vec![entry; entries], "fillPaints": [testkit::solid(0)] })));
    };
    // A small outline that a layer uses again and again.
    let line = testkit::commands(&[('M', &[0.0, 0.0]), ('L', &[5.0, 5.0])]);
    let mut f = Fig::new("shared");
    let blob = f.blob([line.clone(), vec![0; 2_000]].concat());
    page(&mut f, blob, 60);
    refused(&f, TOO_LARGE);

    // A damaged outline is left out, but it costs time in every instance.
    let mut f = Fig::new("damaged");
    let blob = f.blob([line.clone(), vec![0; 64_000], vec![9]].concat());
    page(&mut f, blob, 1);
    let dir = tempfile::tempdir().unwrap();
    assert!(convert(&f, dir.path()).0.simplified.iter().any(|n| n.kind == "empty-vector"));
    for i in 0..100 {
        f.add(100 + i, 1, "INSTANCE", "I", at(0.0, 0.0, 10.0, 10.0, json!({ "symbolData": { "symbolID": g(10) } })));
    }
    refused(&f, "repeat too much content");

    // Many small outlines in one layer are fine.
    let mut f = Fig::new("many");
    let blob = f.blob(line);
    page(&mut f, blob, 20_000);
    let (_, p) = convert(&f, dir.path());
    assert_eq!(p.shape("Page", "V")["content"].as_str().unwrap().matches('M').count(), 20_000);
}

#[test]
fn tokens_have_a_limit() {
    let page = |modes: u32, variables: u32, description: &str| {
        let mut f = Fig::new("tokens");
        f.page(1, "Page", json!({}));
        let modes: Vec<_> = (0..modes).map(|i| json!({ "id": g(1_000_000 + i), "name": "Mode", "sortPosition": format!("{i:06}") })).collect();
        f.add(100, 1, "VARIABLE_SET", "Set", json!({ "key": "set", "variableSetModes": modes }));
        for i in 0..variables {
            f.add(1000 + i, 1, "VARIABLE", &format!("group/v{i}"), json!({
                "key": format!("var{i}"), "variableSetID": { "guid": g(100) }, "variableResolvedType": "FLOAT", "variableScopes": ["GAP"], "description": description,
                "variableDataValues": { "entries": [{ "modeID": g(1_000_000), "variableData": { "value": { "floatValue": i } } }] },
            }));
        }
        f
    };
    refused(&page(2_000, 2_000, ""), TOO_LARGE);
    refused(&page(100, 1, &"d".repeat(1 << 20)), TOO_LARGE);
    // As large as a design system gets.
    let dir = tempfile::tempdir().unwrap();
    let (_, p) = convert(&page(40, 1_000, "What it is for"), dir.path());
    let tokens = &p.entries[&format!("files/{}/tokens.json", p.id())];
    assert_eq!(tokens["$themes"].as_array().unwrap().len(), 40);
    assert_eq!(tokens["Set/Mode 40"]["group"]["v999"]["$value"], "999");
}

#[test]
fn repeated_data_is_cut() {
    let dir = tempfile::tempdir().unwrap();
    let long = "n".repeat(1 << 20);
    let mut f = Fig::new("cut");
    f.page(1, &long, json!({}));
    f.add(10, 1, "FRAME", &long, at(0.0, 0.0, 100.0, 100.0, json!({ "isStateGroup": true, "frameMaskDisabled": false })));
    for i in 0..200 {
        f.add(100 + i, 10, "SYMBOL", &format!("P{i}=x"), at(0.0, 0.0, 10.0, 10.0, json!({})));
        f.add(400 + i, 1, "INSTANCE", &long[..2_000], at(0.0, 0.0, 10.0, 10.0, json!({ "symbolData": { "symbolID": { "sessionID": 7, "localID": i } } })));
    }
    let color = testkit::rgba(0, 1.0);
    let shadow = json!({ "type": "DROP_SHADOW", "color": color, "offset": { "x": 1, "y": 1 }, "radius": 1, "visible": true });
    let gradient = json!({ "type": "GRADIENT_LINEAR", "opacity": 1, "visible": true, "stops": vec![json!({ "color": color, "position": 0.5 }); 1_000] });
    f.add(20, 1, "RECTANGLE", "Card", at(0.0, 0.0, 10.0, 10.0, json!({ "effects": vec![shadow; 1_000], "fillPaints": [gradient] })));
    let (report, p) = convert(&f, dir.path());
    assert!(report.orphans.len() == 200 && report.orphans.iter().all(|o| o.name.len() == 500 && o.page_name.len() == 500));
    let components = p.items("components");
    assert!(components.len() == 200 && components.iter().all(|c| c["name"].as_str().unwrap().len() == 500));
    assert!(components.iter().all(|c| c["variantProperties"].as_array().unwrap().len() == 50));
    let combinations: HashSet<String> = components.iter().map(|c| c["variantProperties"].to_string()).collect();
    assert_eq!(combinations.len(), 200);
    let card = p.shapes.values().find(|s| s["name"] == "Card").unwrap();
    assert_eq!(card["shadow"].as_array().unwrap().len(), 100);
    assert_eq!(card["fills"][0]["fillColorGradient"]["stops"].as_array().unwrap().len(), 16);

    // A layer with many hidden fills is read again for each of its instances.
    let mut f = Fig::new("fills");
    f.page(1, "Page", json!({}));
    f.add(10, 1, "SYMBOL", "Main", at(0.0, 0.0, 10.0, 10.0, json!({})));
    let hidden = json!({ "type": "SOLID", "visible": false });
    f.add(11, 10, "RECTANGLE", "R", at(0.0, 0.0, 10.0, 10.0, json!({ "fillPaints": vec![hidden; 20_000] })));
    for i in 0..100 {
        f.add(100 + i, 1, "INSTANCE", "I", at(0.0, 0.0, 10.0, 10.0, json!({ "symbolData": { "symbolID": g(10) } })));
    }
    refused(&f, "repeat too much content");

    // The same for a style with many hidden fills or effects.
    let hidden = json!({ "type": "SOLID", "visible": false });
    for (kind, link, look) in [
        ("FILL", "styleIdForFill", json!({ "fillPaints": vec![hidden; 20_000] })),
        ("EFFECT", "styleIdForEffect", json!({ "effects": vec![json!({ "type": "NOISE", "visible": false }); 20_000] })),
    ] {
        let mut f = Fig::new("style");
        f.page(1, "Page", json!({}));
        let mut style = json!({ "styleType": kind, "key": "style" });
        testkit::merge(&mut style, look);
        f.add(10, 1, "RECTANGLE", "Style", style);
        for i in 0..100 {
            f.add(100 + i, 1, "RECTANGLE", "R", at(0.0, 0.0, 10.0, 10.0, json!({ (link): { "guid": g(10) } })));
        }
        refused(&f, "repeat too much content");
    }
}

#[test]
fn pictures_have_a_limit_together() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("x.fig");
    let mut f = Fig::new("pictures");
    f.page(1, "Page", json!({}));
    for i in 0..3u8 {
        // Two megabytes that take almost no space in the archive.
        let image = f.image([testkit::picture(8, 8), vec![i; 2 << 20]].concat());
        f.add(10 + u32::from(i), 1, "RECTANGLE", "Picture", at(0.0, 0.0, 8.0, 8.0, json!({ "fillPaints": [{ "type": "IMAGE", "image": image, "imageScaleMode": "FILL" }] })));
        std::fs::write(&path, f.build(Packing::Zstd)).unwrap();
        let results = [import(&path, None, &|_, _| {}).map(drop), analyze(&path).map(drop)];
        for result in results {
            match result {
                Ok(()) => assert_eq!(i, 0),
                Err(e) => assert!(i > 0 && e.to_string().contains("pictures of this design"), "{i}: {e}"),
            }
        }
    }
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2, "failed imports leave nothing behind");

    // Two names for the same data.
    let whole = f.build(Packing::Zstd);
    let mut zip = zip::ZipWriter::new_append(std::io::Cursor::new(whole)).unwrap();
    zip.shallow_copy_file("canvas.fig", "images/0123456789012345678901234567890123456789").unwrap();
    let error = parser::parse(zip.finish().unwrap().into_inner()).err().unwrap().to_string();
    assert!(error.contains("overlap"), "{error}");
}

#[test]
fn odd_values_stay_inside_the_limits_of_penpot() {
    let dir = tempfile::tempdir().unwrap();
    let mut f = Fig::new("odd: name?");
    f.name = "odd".into();
    f.page(1, "", json!({}));
    let nan = json!({ "type": "SOLID", "color": { "r": 7, "g": -1, "b": 0.5, "a": 1 }, "opacity": 3 });
    f.add(10, 1, "RECTANGLE", "", at(0.0, 0.0, 0.0, 0.0, json!({ "fillPaints": vec![nan; 12], "opacity": 9, "strokeWeight": -4 })));
    f.add(11, 1, "FRAME", "Empty group", at(0.0, 0.0, 10.0, 10.0, json!({ "frameMaskDisabled": false, "resizeToFit": true })));
    f.add(12, 1, "TEXT", "No text", at(0.0, 0.0, 10.0, 10.0, json!({})));
    f.add(13, 1, "VECTOR", "No outline", at(0.0, 0.0, 10.0, 10.0, json!({})));
    f.add(14, 1, "STICKY", "Note", at(0.0, 0.0, 10.0, 10.0, json!({})));
    let far = json!({ "m00": 1e20, "m01": -1e20, "m02": 1e30, "m10": 1e20, "m11": 1e20, "m12": -1e30 });
    for (i, kind) in ["RECTANGLE", "FRAME", "TEXT", "ELLIPSE"].into_iter().enumerate() {
        let id = 20 + 2 * i as u32;
        f.add(id, 1, kind, "Far", at(1e30, -1e30, 1e30, 1e30, json!({ "strokeWeight": 1e30, "cornerRadius": 1e30, "strokePaints": [testkit::solid(0)] })));
        f.add(id + 1, 1, kind, "Turned far", at(0.0, 0.0, 1e30, 3e9, json!({ "transform": far })));
    }
    let effect = |kind: &str| json!({ "type": kind, "color": testkit::rgba(0, 1.0), "offset": { "x": 1e30, "y": -1e30 }, "radius": 1e30, "spread": 1e30, "visible": true });
    let gradient = json!({
        "type": "GRADIENT_LINEAR", "opacity": 1, "visible": true, "transform": { "m00": 1e30, "m01": -1e30, "m02": 1e30, "m10": 0, "m11": 1e-30, "m12": 1e30 },
        "stops": [{ "color": testkit::rgba(0, 1.0), "position": -1e30 }, { "color": testkit::rgba(0, 1.0), "position": 1e30 }],
    });
    f.add(30, 1, "RECTANGLE", "Effects", at(0.0, 0.0, 10.0, 10.0, json!({ "effects": [effect("DROP_SHADOW"), effect("FOREGROUND_BLUR")], "fillPaints": [gradient] })));
    let track = |id: u32, kind: &str| json!({ "id": g(id), "trackSize": { "maxSizing": { "type": kind, "value": 1e30 } } });
    let paddings = json!({ "stackSpacing": 1e30, "stackHorizontalPadding": 1e30, "stackVerticalPadding": 1e30, "stackPaddingRight": 1e30, "stackPaddingBottom": -1e30 });
    for (id, mode, name) in [(31, "HORIZONTAL", "Far row"), (32, "GRID", "Far grid")] {
        f.add(id, 1, "FRAME", name, at(0.0, 0.0, 100.0, 100.0, json!({
            "stackMode": mode, "gridRowGap": 1e30, "minSize": { "value": { "x": 1e30, "y": 1e30 } },
            "gridRows": { "entries": [{ "id": g(900), "position": "a" }] }, "gridRowsSizing": { "entries": [track(900, "FLEX")] },
            "gridColumns": { "entries": [{ "id": g(901), "position": "a" }] }, "gridColumnsSizing": { "entries": [track(901, "FIXED")] },
        })));
        f.edit(id, paddings.clone());
    }
    let (report, p) = convert(&f, dir.path());
    p.check(&[]);
    assert_eq!(p.shape("Page", "Far row")["layoutPadding"], json!({ "p1": 2e9, "p2": 2e9, "p3": 0.0, "p4": 2e9 }));
    assert_eq!(p.shape("Page", "Far grid")["layoutGridRows"], json!([{ "type": "flex", "value": 2e9 }]));
    assert_eq!(p.shape("Page", "Layer")["fills"].as_array().unwrap().len(), 8);
    let notes: HashSet<&str> = report.simplified.iter().map(|n| n.kind.as_str()).collect();
    assert_eq!(notes, HashSet::from(["fills", "empty-vector", "layer-sticky", "font-missing"]));
    assert!(report.missing_fonts.is_empty(), "nobody can install a font without a name: {:?}", report.missing_fonts);
}
