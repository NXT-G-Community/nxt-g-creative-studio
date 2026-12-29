//! Text layers: styled ranges, fonts and text styles.
use std::{
    collections::HashMap,
    sync::{Arc, LazyLock},
};

use serde_json::{Map, Value as Json, json};
use uuid::Uuid;

use super::{
    doc::{StyleLink, View},
    geometry::{num_text, round},
    kiwi::Value,
    mapper::{Mapper, Size, too_large},
    paint::Canvas,
    tokens::Modes,
};
use crate::error::Result;

/// Families of the Google Fonts catalog that ships with Penpot 2.20, one per line as
/// `Family|variants`. In the hexadecimal number, bit 2k is weight (k+1)*100 and bit 2k+1 its italic.
static GOOGLE_FONTS: LazyLock<HashMap<String, (&'static str, u32)>> = LazyLock::new(|| {
    let read = |line: &'static str| {
        let (family, bits) = line.split_once('|')?;
        Some((family.to_lowercase(), (family, u32::from_str_radix(bits, 16).ok()?)))
    };
    include_str!("gfonts.txt").lines().filter_map(read).collect()
});

/// The family bundled with Penpot: weights, and the names of the variants with one of their own.
const BUILTIN_BITS: u32 = 0x3 << 2 | 0x3 << 4 | 0x3 << 6 | 0x3 << 10 | 0x3 << 12 | 0x3 << 16;

/// Line height of "Auto" when the file does not tell the metrics of the font.
const AUTO_LINE_HEIGHT: f64 = 1.2;

/// Same value as `FAMILY_IDS` in `fonts.rs`: text in a font that Penpot does not have refers to
/// the id under which the font bridge offers that family from this computer.
const FAMILY_IDS: Uuid = Uuid::from_u128(0x7d1f4e06_52b9_4b0a_a3c7_91e2c85f6b34);
/// Stands for a font without a name in the file.
pub const NO_NAME: &str = "Unknown";

#[derive(Debug, Clone, PartialEq)]
pub struct Font {
    pub id: String,
    pub family: String,
    pub variant: String,
    pub weight: String,
    pub style: &'static str,
    /// False when neither Penpot nor Google Fonts has this family.
    pub known: bool,
    /// The exact weight or italic is missing and the nearest one is used.
    pub approximate: bool,
}

/// Penpot's `slug`: lower case, accents removed, punctuation dropped, spaces to dashes.
pub fn slug(name: &str) -> String {
    const FROM: &str = "ąàáäâãåæăćčĉęèéëêĝĥìíïîĵłľńňòóöőôõðøśșšŝťțŭùúüűûñÿýçżźž";
    const TO: &str = "aaaaaaaaaccceeeeeghiiiijllnnoooooooossssttuuuuuunyyczzz";
    let mut out = String::new();
    let mut space = false;
    for c in name.to_lowercase().chars() {
        let c = FROM.chars().position(|f| f == c).and_then(|i| TO.chars().nth(i)).unwrap_or(c);
        if c.is_ascii_whitespace() {
            if !space {
                out.push('-');
            }
            space = true;
        } else if c.is_ascii_alphanumeric() || c == '_' {
            out.push(c);
            space = false;
        }
    }
    out
}

fn weight_of(style: &str) -> u32 {
    let s: String = style.to_lowercase().chars().filter(char::is_ascii_alphanumeric).collect();
    let has = |names: &[&str]| names.iter().any(|n| s.contains(n));
    if has(&["extralight", "ultralight"]) {
        200
    } else if has(&["thin", "hairline"]) {
        100
    } else if has(&["semilight", "demilight", "light"]) {
        300
    } else if has(&["semibold", "demibold"]) {
        600
    } else if has(&["extrabold", "ultrabold", "heavy"]) {
        800
    } else if has(&["bold"]) {
        700
    } else if has(&["black", "ultra"]) {
        900
    } else if has(&["medium"]) {
        500
    } else {
        400
    }
}

pub fn font(family: &str, style: &str, weight: Option<f64>, italic: Option<bool>) -> Font {
    let family = family.trim();
    let weight = weight.filter(|w| *w >= 1.0).map_or_else(|| weight_of(style), |w| ((w / 100.0).round().clamp(1.0, 9.0) * 100.0) as u32);
    let lower = style.to_lowercase();
    let italic = italic.unwrap_or_else(|| lower.contains("italic") || lower.contains("oblique"));
    let key = family.to_lowercase();
    let builtin = ["source sans pro", "sourcesanspro"].contains(&key.as_str());
    // An installed variable font has a longer name than the same family in Google Fonts: "Inter Variable".
    let google = GOOGLE_FONTS.get(&key).or_else(|| GOOGLE_FONTS.get(key.strip_suffix(" variable")?)).copied();
    let (id, name, bits) = match (builtin, google) {
        (true, _) => ("sourcesanspro".to_owned(), "sourcesanspro".to_owned(), BUILTIN_BITS),
        (_, Some((name, bits))) => (format!("gfont-{}", slug(name)), name.to_owned(), bits),
        _ => {
            let name = if family.is_empty() { NO_NAME } else { family };
            (format!("custom-{}", Uuid::new_v5(&FAMILY_IDS, name.to_lowercase().as_bytes())), name.to_owned(), u32::MAX)
        }
    };
    let bit = |w: u32, i: bool| (w / 100 - 1) * 2 + u32::from(i);
    // Nearest weight, and among equals the same slant and then the heavier one.
    let candidates = (1..=9).flat_map(|w| [(w * 100, false), (w * 100, true)]).filter(|(w, i)| bits >> bit(*w, *i) & 1 == 1);
    let (w, i) = candidates.min_by_key(|(w, i)| (*i != italic, w.abs_diff(weight), 1000 - w)).unwrap_or((weight, italic));
    let suffix = if i { "italic" } else { "" };
    let known = builtin || google.is_some();
    let variant = match (builtin, w) {
        _ if !known => format!("{}-{w}", if i { "italic" } else { "normal" }),
        (_, 400) => if i { "italic" } else { "regular" }.to_owned(),
        (true, 700) => format!("bold{suffix}"),
        (true, 900) => format!("black{suffix}"),
        _ => format!("{w}{suffix}"),
    };
    Font {
        id,
        family: name,
        variant,
        weight: w.to_string(),
        style: if i { "italic" } else { "normal" },
        known,
        approximate: (w, i) != (weight, italic),
    }
}

/// A character range with one style: its own fields first, then those of the layer.
struct Run<'a, 'v> {
    style: Option<&'a Value>,
    view: &'v View<'a>,
}

impl<'a> Run<'a, '_> {
    fn get(&self, key: &str) -> Option<&'a Value> {
        self.style.and_then(|s| s.get(key)).or_else(|| self.view.get(key))
    }
}

/// What a text style decides for the text that is linked to it.
const TEXT_STYLE_FIELDS: &[&str] = &["fontName", "fontSize", "lineHeight", "letterSpacing", "textCase"];

/// Ranges of one line. Each takes more than 200 bytes, so more would not fit into a text anyway.
const MAX_RUNS: usize = if cfg!(test) { 10_000 } else { 100_000 };

pub struct TextShape {
    pub content: Json,
    pub grow: &'static str,
    pub fill_token: Option<String>,
}

impl<'a> Mapper<'a> {
    pub fn text(&mut self, view: &View<'a>, canvas: &Canvas, modes: &Modes) -> Result<TextShape> {
        let data = view.get("textData");
        let characters = data.and_then(|d| d.str("characters")).unwrap_or("");
        let ids = data.map_or(&[][..], |d| d.items("characterStyleIDs"));
        let table = data.map_or(&[][..], |d| d.items("styleOverrideTable"));
        let lines = data.map_or(&[][..], |d| d.items("lines"));
        // Once for the ranges here and once for the comparison with the main.
        self.spend(2 * (table.len() + ids.len()))?;
        let mut styles: HashMap<u32, &'a Value> = HashMap::new();
        for style in table {
            if let Some(id) = style.num("styleID") {
                styles.entry(id as u32).or_insert(style);
            }
        }

        let mut size = Size::default();
        let mut paragraphs = Vec::new();
        let mut fill_token = None;
        let mut offset = 0; // in UTF-16 units, which is how Figma counts characters
        let mut counters: Vec<u32> = Vec::new();
        for (n, line) in characters.split(['\n', '\u{2028}', '\u{2029}']).enumerate() {
            let mut runs: Vec<(u32, String)> = Vec::new();
            for c in line.chars() {
                let id = ids.get(offset).and_then(Value::as_num).map_or(0, |n| n as u32);
                let count = runs.len();
                match runs.last_mut() {
                    Some((last, text)) if *last == id => text.push(c),
                    _ if count >= MAX_RUNS => return Err(too_large()),
                    _ => runs.push((id, c.to_string())),
                }
                offset += c.len_utf16();
            }
            let break_style = ids.get(offset).and_then(Value::as_num).map_or(0, |n| n as u32);
            offset += 1;
            if let Some(marker) = lines.get(n).and_then(|l| self.list_marker(l, &mut counters)) {
                match runs.first_mut() {
                    Some((_, text)) => text.insert_str(0, &marker),
                    None => runs.push((break_style, marker)),
                }
            }
            if runs.is_empty() {
                runs.push((break_style, String::new()));
            }
            let mut children = Vec::new();
            for (id, text) in runs {
                let style = styles.get(&id).copied().filter(|_| id != 0);
                let run = Run { style, view };
                let (mut node, token) = self.span(&run, canvas, modes)?;
                if fill_token.is_none() && style.is_none() {
                    fill_token = token;
                }
                // The paragraph repeats the attributes of its first range.
                size.add(&node, if children.is_empty() { 2 } else { 1 })?;
                size.add(&text, 1)?;
                node.insert("text".into(), text.into());
                children.push(Json::Object(node));
            }
            let mut paragraph = match children.first() {
                Some(Json::Object(first)) => first.clone(),
                _ => Map::new(),
            };
            paragraph.remove("text");
            let align = match view.str("textAlignHorizontal") {
                Some("CENTER") => "center",
                Some("RIGHT") => "right",
                Some("JUSTIFIED") => "justify",
                _ => "left",
            };
            paragraph.insert("type".into(), "paragraph".into());
            paragraph.insert("textAlign".into(), align.into());
            paragraph.insert("textDirection".into(), "ltr".into());
            paragraph.insert("children".into(), children.into());
            paragraphs.push(Json::Object(paragraph));
        }

        if paragraphs.len() > 1 && view.num("paragraphSpacing").is_some_and(|s| s > 0.0) {
            self.notes.add("paragraph-spacing", "Penpot has no space between paragraphs of one text layer");
        }
        if view.num("paragraphIndent").is_some_and(|s| s > 0.0) {
            self.notes.add("paragraph-indent", "Penpot has no first-line indent");
        }
        if view.str("textTruncation") == Some("ENDING") || view.num("maxLines").is_some_and(|n| n > 0.0) {
            self.notes.add("text-truncation", "truncated text is shown in full");
        }
        let vertical = match view.str("textAlignVertical") {
            Some("CENTER") => "center",
            Some("BOTTOM") => "bottom",
            _ => "top",
        };
        let grow = match view.str("textAutoResize") {
            Some("WIDTH_AND_HEIGHT") => "auto-width",
            Some("HEIGHT") => "auto-height",
            _ => "fixed",
        };
        let content = json!({
            "type": "root", "verticalAlign": vertical,
            "children": [{ "type": "paragraph-set", "children": paragraphs }],
        });
        Ok(TextShape { content, grow, fill_token })
    }

    fn list_marker(&mut self, line: &Value, counters: &mut Vec<u32>) -> Option<String> {
        let kind = line.str("lineType").filter(|k| matches!(*k, "ORDERED_LIST" | "UNORDERED_LIST"));
        let Some(kind) = kind else {
            counters.clear();
            return None;
        };
        self.notes.add("text-list", "lists became plain lines that begin with a bullet or a number");
        let level = (line.num("indentationLevel").unwrap_or(1.0) as i64).clamp(1, 20) as usize;
        if line.flag("isFirstLineOfList") {
            counters.truncate(level - 1);
        }
        counters.resize(level, 0);
        counters[level - 1] += 1;
        let marker = if kind == "UNORDERED_LIST" { "\u{2022} ".to_owned() } else { format!("{}. ", counters[level - 1]) };
        Some(format!("{}{marker}", "    ".repeat(level - 1)))
    }

    fn span(&mut self, run: &Run<'a, '_>, canvas: &Canvas, modes: &Modes) -> Result<(Map<String, Json>, Option<String>)> {
        let style = self.doc.style(StyleLink::Text, &|key| run.get(key));
        let styled = style.filter(|(_, node)| node.get("fontName").is_some()).map(|(_, node)| View::plain(node));
        // A bold, slanted or underlined word can keep the link and say that it differs. The rest of its font can be old.
        let differs = matches!(run.get("isOverrideOverTextStyle"), Some(Value::Bool(true)));
        let own_line = differs && run.get("textDecoration").is_some();
        let own_face = differs && ["semanticWeight", "semanticItalic"].iter().any(|k| run.get(k).is_some());
        let face = styled.as_ref().filter(|_| own_face).and_then(|style| {
            let family = style.get("fontName")?.get("family")?.clone();
            let face = run.get("fontName")?.get("style")?.clone();
            Some(Value::Object(vec![(Arc::from("family"), family), (Arc::from("style"), face)]))
        });
        let get = |key: &str| match &styled {
            Some(_) if key == "fontName" && face.is_some() => face.as_ref(),
            Some(style) if TEXT_STYLE_FIELDS.contains(&key) => style.get(key),
            Some(style) if key == "textDecoration" && !own_line && style.str(key).is_some_and(|d| d != "NONE") => style.get(key),
            _ => run.get(key),
        };
        // A range with a size of its own does not follow the size variable of the layer.
        let range = run.style.map(View::plain);
        let sized = |range: &&View| range.get("fontSize").is_some() || self.tokens.number(&self.doc, range, "FONT_SIZE", modes).is_some();
        let source = styled.as_ref().or(range.as_ref().filter(sized)).unwrap_or(run.view);
        let scale = run.view.scale;
        let mut out = self.type_attributes(&get, source, scale, modes);
        // Text of a scaled instance has other sizes than its style, so Figma ends the link and keeps the look.
        let same_size = (scale - 1.0).abs() < 1e-6;
        if let Some((id, file)) = style.filter(|_| same_size).and_then(|(guid, _)| self.typography(guid)) {
            out.insert("typographyRefId".into(), id.to_string().into());
            out.insert("typographyRefFile".into(), file.to_string().into());
        }
        let (paints, color) = self.linked_paints(StyleLink::Fill, &|key| run.get(key), run.get("fillPaints"));
        let paints = self.paints(paints, canvas, modes, color)?;
        out.insert("fills".into(), paints.fills.into());
        if get("textCase").and_then(Value::as_str).is_some_and(|c| c.starts_with("SMALL_CAPS")) {
            self.notes.add("small-caps", "small capitals are shown as normal letters");
        }
        if run.get("hyperlink").is_some_and(|h| h.str("url").is_some()) {
            self.notes.add("text-link", "links inside text were left out");
        }
        if get("fontSize").and_then(Value::as_num).is_some_and(|s| s <= 0.0) {
            self.notes.add("font-size", "text without a size got 14 px");
        }
        Ok((out, paints.token))
    }

    /// Attributes shared by text and by typographies of the library. `source` is the text, or the style it is linked to.
    pub fn type_attributes<'x>(
        &mut self,
        get: &dyn Fn(&str) -> Option<&'x Value>,
        source: &View,
        scale: f64,
        modes: &Modes,
    ) -> Map<String, Json> {
        let name = get("fontName");
        let part = |key| name.and_then(|n| n.str(key)).unwrap_or("");
        let (family, style) = (part("family"), part("style"));
        // The file repeats the exact weight and slant of every font it uses.
        let meta = [get("derivedTextData"), get("textData"), source.get("derivedTextData"), source.get("textData")].into_iter().flatten().flat_map(|d| d.items("fontMetaData"));
        let same = |m: &&Value| {
            m.get("key").is_some_and(|k| k.str("family") == Some(family) && k.str("style") == Some(style))
        };
        let meta = meta.into_iter().find(same);
        let italic = meta.and_then(|m| m.str("fontStyle")).map(|s| s == "ITALIC");
        let font = font(family, style, meta.and_then(|m| m.num("fontWeight")), italic);
        if !font.known {
            self.notes.add("font-missing", "text uses fonts that neither Penpot nor Google Fonts has; it looks right only where these fonts are installed");
            self.missing_fonts.insert(font.family.clone());
        } else if font.approximate {
            self.notes.add("font-variant", "a weight or italic that the font does not have in Penpot became the nearest one");
        }

        let size = self.tokens.number(&self.doc, source, "FONT_SIZE", modes).or_else(|| get("fontSize")?.as_num());
        let size = size.filter(|s| *s > 0.0).unwrap_or(14.0) * scale;
        let measure = |key: &str| {
            let v = get(key)?;
            Some((v.num("value")?, v.str("units").unwrap_or("RAW")))
        };
        let auto = meta.and_then(|m| m.num("fontLineHeight")).filter(|h| (0.5..4.0).contains(h)).unwrap_or(AUTO_LINE_HEIGHT);
        let line = match measure("lineHeight") {
            Some((v, "PIXELS")) if v > 0.0 => v * scale / size,
            Some((v, "RAW")) if v > 0.0 => v,
            // A percentage counts from the natural line height of the font; "Auto" is 100 %.
            Some((v, "PERCENT")) if v > 0.0 => v / 100.0 * auto,
            _ => auto,
        };
        let spacing = match measure("letterSpacing") {
            Some((v, "PIXELS")) => v * scale,
            Some((v, "PERCENT")) => v / 100.0 * size,
            Some((v, _)) => v * size,
            None => 0.0,
        };
        let case = match get("textCase").and_then(Value::as_str) {
            Some("UPPER") => "uppercase",
            Some("LOWER") => "lowercase",
            Some("TITLE") => "capitalize",
            _ => "none",
        };
        let decoration = match get("textDecoration").and_then(Value::as_str) {
            Some("UNDERLINE") => "underline",
            Some("STRIKETHROUGH") => "line-through",
            _ => "none",
        };
        let mut out = Map::new();
        for (key, value) in [
            ("fontId", font.id),
            ("fontFamily", font.family),
            ("fontVariantId", font.variant),
            ("fontWeight", font.weight),
            ("fontStyle", font.style.to_owned()),
            ("fontSize", num_text(size.clamp(1.0, 1000.0))),
            ("lineHeight", num_text(round(line).clamp(0.0, 200.0))),
            ("letterSpacing", num_text(spacing.clamp(-200.0, 200.0))),
            ("textTransform", case.to_owned()),
            ("textDecoration", decoration.to_owned()),
        ] {
            out.insert(key.into(), value.into());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_fonts_in_the_penpot_catalog() {
        let f = font("Inter", "Semi Bold Italic", None, None);
        assert_eq!((f.id.as_str(), f.variant.as_str(), f.style, f.known, f.approximate), ("gfont-inter", "600italic", "italic", true, false));
        let f = font("Source Sans Pro", "Bold", None, None);
        assert_eq!((f.id.as_str(), f.variant.as_str(), f.weight.as_str()), ("sourcesanspro", "bold", "700"));
        // League Script has one weight only.
        let f = font("League Script", "Bold", None, None);
        assert_eq!((f.variant.as_str(), f.approximate), ("regular", true));
        let f = font("Inter Variable", "Medium", None, None);
        assert_eq!((f.id.as_str(), f.family.as_str(), f.variant.as_str(), f.known), ("gfont-inter", "Inter", "500", true));
        let f = font("Company Sans", "Medium", None, None);
        assert!(!f.known && f.id.starts_with("custom-") && f.variant == "normal-500");
    }

    #[test]
    fn slugs_match_the_ones_of_penpot() {
        assert_eq!(slug("Acme Design  System (v2)"), "acme-design-system-v2");
        assert_eq!(slug("M PLUS 1p"), "m-plus-1p");
        assert_eq!(slug("Café-Bar_1"), "cafebar_1");
    }
}
