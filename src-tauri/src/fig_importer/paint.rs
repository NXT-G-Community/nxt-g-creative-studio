//! Fills, strokes, effects and pictures.
use serde_json::{Map, Value as Json, json};
use uuid::Uuid;

use super::{
    doc::{StyleLink, View},
    geometry::{Matrix, Rect, pt, round},
    kiwi::Value,
    mapper::{Mapper, uuid5},
    tokens::{Literal, Modes, hex, read_color},
};
use crate::{error::Result, offline_server::media::inspect_image};

/// Penpot keeps at most this many fills on a layer and stops in a gradient.
const MAX_FILLS: usize = 8;
const MAX_STOPS: usize = 16;
/// Figma allows eight of each kind.
pub const MAX_SHADOWS: usize = 100;

#[derive(Debug, Clone)]
pub struct Media {
    pub id: Uuid,
    pub width: u32,
    pub height: u32,
    pub mime: &'static str,
}

/// The box a paint is laid over, in the units of the node.
#[derive(Debug, Clone, Copy)]
pub struct Canvas {
    pub w: f64,
    pub h: f64,
    /// Paths are stored with their final coordinates. This is the node's matrix and the box
    /// Penpot uses for the path, to bring gradients and pictures along.
    pub baked: Option<(Matrix, Rect)>,
}

impl Canvas {
    /// 0..1 coordinates of the node -> 0..1 coordinates of the Penpot shape.
    fn placement(&self) -> Matrix {
        let Some((node, r)) = self.baked.filter(|(_, r)| r.w > 0.0 && r.h > 0.0) else { return Matrix::IDENTITY };
        let absolute = node.then(&Matrix::scale(self.w, self.h));
        Matrix { a: 1.0 / r.w, b: 0.0, c: 0.0, d: 1.0 / r.h, e: -r.x / r.w, f: -r.y / r.h }.then(&absolute)
    }
}

/// A Penpot fill and the token of its color.
type Fill = (Map<String, Json>, Option<String>);

/// Paints of one layer after conversion.
#[derive(Debug, Default)]
pub struct Paints {
    pub fills: Vec<Json>,
    /// Token of the top paint.
    pub token: Option<String>,
}

impl<'a> Mapper<'a> {
    /// The paints to draw for a layer or a range of text, and the library color they come from. `own` are the ones it has itself.
    pub fn linked_paints(
        &mut self,
        link: StyleLink,
        get: &dyn Fn(&str) -> Option<&'a Value>,
        own: Option<&'a Value>,
    ) -> (&'a [Value], Option<(Uuid, Uuid)>) {
        let style = self.doc.style(link, get);
        let paints = style.and_then(|(_, node)| node.get("fillPaints")).or(own);
        (paints.map_or(&[][..], Value::as_items), style.and_then(|(guid, _)| self.color_style(guid)))
    }

    /// Converts a list of paints. `style` links the result to a library color.
    pub fn paints(&mut self, paints: &[Value], canvas: &Canvas, modes: &Modes, style: Option<(Uuid, Uuid)>) -> Result<Paints> {
        // The paints of a style are read again for every layer that is linked to it.
        self.spend(paints.len() / 4)?;
        let mut out = Paints::default();
        let last = paints.len().saturating_sub(1);
        let mut hidden_over = paints.len().saturating_sub(MAX_FILLS);
        // Figma lists paints from bottom to top, Penpot from top to bottom.
        for (i, paint) in paints.iter().enumerate().rev() {
            let visible = paint.bool("visible").unwrap_or(true);
            if !visible && hidden_over > 0 {
                hidden_over -= 1;
                continue;
            }
            if out.fills.len() == MAX_FILLS {
                self.notes.add("fills", "Penpot keeps 8 fills per layer; the lowest ones were left out");
                break;
            }
            let Some((mut fill, token)) = self.paint(paint, canvas, modes)? else { continue };
            if let Some((id, file)) = style.filter(|_| paints.len() == 1) {
                fill.insert("fillColorRefId".into(), id.to_string().into());
                fill.insert("fillColorRefFile".into(), file.to_string().into());
            }
            if i == last {
                out.token = token;
            }
            out.fills.push(Json::Object(fill));
        }
        Ok(out)
    }

    /// One paint as a Penpot fill. `None` when nothing of it can be shown.
    pub fn paint(&mut self, paint: &Value, canvas: &Canvas, modes: &Modes) -> Result<Option<Fill>> {
        let visible = paint.bool("visible").unwrap_or(true);
        let opacity = paint.num("opacity").unwrap_or(1.0).clamp(0.0, 1.0);
        if !matches!(paint.str("blendMode"), None | Some("NORMAL" | "PASS_THROUGH")) {
            self.notes.add("fill-blend-mode", "blend modes of single fills are not supported by Penpot; the fill is drawn normally");
        }
        let mut fill = Map::new();
        let mut token = None;
        let mut alpha = opacity;
        match paint.str("type").unwrap_or("SOLID") {
            "SOLID" => {
                let mut color = paint.get("color").and_then(read_color).unwrap_or([0.0, 0.0, 0.0, 1.0]);
                if let Some((c, t)) = self.bound_color(paint.get("colorVar"), modes) {
                    (color, token) = (c, t);
                }
                alpha *= color[3];
                fill.insert("fillColor".into(), hex(color).into());
            }
            kind @ ("GRADIENT_LINEAR" | "GRADIENT_RADIAL" | "GRADIENT_ANGULAR" | "GRADIENT_DIAMOND") => {
                let Some(gradient) = self.gradient(paint, kind, canvas, modes) else { return Ok(None) };
                fill.insert("fillColorGradient".into(), gradient);
            }
            "IMAGE" => {
                let Some(image) = self.image_fill(paint, canvas)? else { return Ok(None) };
                fill.insert("fillImage".into(), image);
            }
            _ => {
                self.notes.add("special-fill", "video, pattern, noise and emoji fills have no Penpot counterpart and were left out");
                return Ok(None);
            }
        }
        // Penpot has no switch for a single fill, so a hidden one becomes transparent.
        fill.insert("fillOpacity".into(), json!(if visible { round(alpha) } else { 0.0 }));
        Ok(Some((fill, token.filter(|_| visible))))
    }

    fn bound_color(&self, reference: Option<&Value>, modes: &Modes) -> Option<([f64; 4], Option<String>)> {
        let variable = self.doc.asset(reference?.path(&["value", "alias"])?)?;
        let resolved = self.tokens.resolve(variable, modes)?;
        let Literal::Color(color) = resolved.literal else { return None };
        Some((color, resolved.variable.and_then(|v| self.tokens.color_token(v))))
    }

    fn gradient(&mut self, paint: &Value, kind: &str, canvas: &Canvas, modes: &Modes) -> Option<Json> {
        // The matrix leads from the layer to the gradient; its handles need the way back.
        let back = Matrix::read(paint.get("transform")).inverse()?;
        let place = canvas.placement().then(&back);
        let (start, end) = if kind == "GRADIENT_LINEAR" {
            (place.apply(pt(0.0, 0.5)), place.apply(pt(1.0, 0.5)))
        } else {
            (place.apply(pt(0.5, 0.5)), place.apply(pt(1.0, 0.5)))
        };
        let mut width = 1.0;
        if kind != "GRADIENT_LINEAR" {
            if kind != "GRADIENT_RADIAL" {
                self.notes.add("gradient", "angular and diamond gradients became radial gradients");
            }
            // Ratio between the two radii as Penpot draws them, in the pixels of the shape.
            let (w, h) = canvas.baked.map_or((canvas.w, canvas.h), |(_, r)| (r.w, r.h));
            let side = place.apply(pt(0.5, 1.0));
            let long = ((end.x - start.x) * w).hypot((end.y - start.y) * h);
            let short = ((side.x - start.x) * w).hypot((side.y - start.y) * h);
            if long > 1e-6 {
                width = short / long;
            }
        }
        let bound = paint.items("stopsVar");
        let plain = paint.items("stops");
        let mut stops: Vec<Json> = Vec::new();
        for (i, stop) in plain.iter().take(MAX_STOPS).enumerate() {
            let mut color = stop.get("color").and_then(read_color)?;
            if let Some((c, _)) = bound.get(i).and_then(|b| self.bound_color(b.get("colorVar"), modes)) {
                color = c;
            }
            let offset = stop.num("position").unwrap_or(0.0).clamp(0.0, 1.0);
            stops.push(json!({ "color": hex(color), "opacity": round(color[3]), "offset": round(offset) }));
        }
        if stops.is_empty() {
            return None;
        }
        if plain.len() > MAX_STOPS {
            self.notes.add("gradient-stops", "Penpot keeps 16 stops per gradient; the last ones were left out");
        }
        Some(json!({
            "type": if kind == "GRADIENT_LINEAR" { "linear" } else { "radial" },
            "startX": round(start.x), "startY": round(start.y),
            "endX": round(end.x), "endY": round(end.y),
            "width": round(width), "stops": stops,
        }))
    }

    fn image_fill(&mut self, paint: &Value, canvas: &Canvas) -> Result<Option<Json>> {
        let hash = paint.path(&["image", "hash"]).and_then(image_hash);
        let Some(media) = (match hash {
            Some(hash) => self.media(&hash)?,
            None => None,
        }) else {
            self.notes.add("image-missing", "the file does not contain this picture; the fill was left out");
            return Ok(None);
        };
        if paint.get("animatedImage").is_some() {
            self.notes.add("animated-image", "animated pictures show their first frame");
        }
        if paint.get("paintFilter").is_some() || paint.get("filterColorAdjust").is_some() {
            self.notes.add("image-filter", "color adjustments of pictures (exposure, contrast and so on) were left out");
        }
        let mut image = json!({ "id": media.id, "width": media.width, "height": media.height, "mtype": media.mime });
        let place = canvas.placement();
        let whole = Matrix::IDENTITY;
        // Where the full picture lies, in 0..1 coordinates of the layer. `None` covers the layer.
        let spot = match paint.str("imageScaleMode").unwrap_or("FILL") {
            "STRETCH" => match Matrix::read(paint.get("transform")).inverse() {
                Some(back) if back.b.abs() < 1e-4 && back.c.abs() < 1e-4 => Some(back),
                Some(_) => {
                    self.notes.add("image-crop", "rotated picture crops are shown without the rotation");
                    None
                }
                None => Some(whole),
            },
            "FIT" => {
                let (iw, ih) = (f64::from(media.width.max(1)), f64::from(media.height.max(1)));
                let k = (canvas.w / iw).min(canvas.h / ih);
                (canvas.w > 0.0 && canvas.h > 0.0).then(|| {
                    let (w, h) = (iw * k / canvas.w, ih * k / canvas.h);
                    Matrix { a: w, d: h, e: (1.0 - w) / 2.0, f: (1.0 - h) / 2.0, ..whole }
                })
            }
            "TILE" => {
                self.notes.add("image-tile", "tiled pictures cover the layer once");
                None
            }
            _ => None,
        };
        let spot = spot.map(|s| place.then(&s));
        match spot {
            Some(s) if s.b.abs() < 1e-4 && s.c.abs() < 1e-4 && s.a > 0.0 && s.d > 0.0 => {
                image["keepAspectRatio"] = false.into();
                if (s.a - 1.0).abs() > 1e-4 || (s.d - 1.0).abs() > 1e-4 || s.e.abs() > 1e-4 || s.f.abs() > 1e-4 {
                    image["transform"] = json!({ "x": round(s.e), "y": round(s.f), "width": round(s.a), "height": round(s.d) });
                }
            }
            _ => image["keepAspectRatio"] = true.into(),
        }
        Ok(Some(image))
    }

    /// Copies a picture into the archive the first time it is used.
    pub fn media(&mut self, hash: &str) -> Result<Option<Media>> {
        if let Some(known) = self.media.get(hash) {
            return Ok(known.clone());
        }
        let bytes = self.images.read(hash)?;
        let media = match bytes.as_deref().and_then(|b| Some((b, inspect(b)?))) {
            Some((bytes, (mime, width, height))) => {
                let media = Media { id: uuid5(&self.file_id, &format!("media:{hash}")), width, height, mime };
                self.out.media(&media, hash, bytes)?;
                Some(media)
            }
            None => None,
        };
        self.media.insert(hash.to_owned(), media.clone());
        Ok(media)
    }

    /// Strokes of a layer. `ends` are the line ends of an open path.
    pub fn strokes(&mut self, view: &View<'a>, canvas: &Canvas, modes: &Modes, ends: (Option<&str>, Option<&str>)) -> Result<Paints> {
        let (paints, style) = self.linked_paints(StyleLink::Stroke, &|key| view.get(key), view.get("strokePaints"));
        if paints.is_empty() {
            return Ok(Paints::default());
        }
        let mut converted = self.paints(paints, canvas, modes, style)?;

        let scale = view.scale;
        let weight = self.tokens.number(&self.doc, view, "STROKE_WEIGHT", modes).or_else(|| view.num("strokeWeight")).unwrap_or(1.0);
        let weight = (weight * scale).max(0.0);
        let mut shared = Map::new();
        let align = match view.str("strokeAlign") {
            Some("INSIDE") => "inner",
            Some("OUTSIDE") => "outer",
            _ => "center",
        };
        shared.insert("strokeAlignment".into(), align.into());
        let sides = ["borderTopWeight", "borderRightWeight", "borderBottomWeight", "borderLeftWeight"];
        let mut widest = weight;
        if view.flag("borderStrokeWeightsIndependent") {
            let sides = sides.map(|k| view.num(k).map_or(weight, |n| (n * scale).max(0.0)));
            widest = sides.iter().copied().fold(0.0, f64::max);
            for (key, w) in ["strokeWidthTop", "strokeWidthRight", "strokeWidthBottom", "strokeWidthLeft"].into_iter().zip(sides) {
                shared.insert(key.into(), json!(round(w)));
            }
        }
        if widest <= 0.0 {
            return Ok(Paints::default());
        }
        shared.insert("strokeWidth".into(), json!(round(widest)));

        let dashes: Vec<f64> = view.items("dashPattern").iter().filter_map(Value::as_num).map(|n| n * scale).collect();
        let solid = dashes.is_empty() || dashes.iter().all(|d| *d <= 0.0);
        shared.insert("strokeStyle".into(), if solid { "solid" } else { "dashed" }.into());
        if !solid {
            if dashes.len() > 2 {
                self.notes.add("dash-pattern", "dash patterns with more than two values use the first two");
            }
            shared.insert("strokeDash".into(), json!(round(dashes[0].max(0.0))));
            shared.insert("strokeGap".into(), json!(round(dashes.get(1).copied().unwrap_or(dashes[0]).max(0.0))));
        }
        let mut caps = |cap: Option<&str>| match cap {
            Some("ROUND") => Some("round"),
            Some("SQUARE") => Some("square"),
            Some("ARROW_LINES") => Some("line-arrow"),
            Some("ARROW_EQUILATERAL" | "TRIANGLE_FILLED") => Some("triangle-arrow"),
            Some("DIAMOND_FILLED") => Some("diamond-marker"),
            Some("CIRCLE_FILLED") => Some("circle-marker"),
            None | Some("NONE") => None,
            Some(_) => {
                self.notes.add("stroke-cap", "decorative line ends became plain ones");
                None
            }
        };
        let (start, end) = (caps(ends.0), caps(ends.1));

        let count = converted.fills.len();
        for (i, fill) in converted.fills.iter_mut().enumerate() {
            let Json::Object(mut source) = fill.take() else { continue };
            let mut stroke = shared.clone();
            for (from, to) in [
                ("fillColor", "strokeColor"),
                ("fillOpacity", "strokeOpacity"),
                ("fillColorGradient", "strokeColorGradient"),
                ("fillImage", "strokeImage"),
                ("fillColorRefId", "strokeColorRefId"),
                ("fillColorRefFile", "strokeColorRefFile"),
            ] {
                if let Some(v) = source.remove(from) {
                    stroke.insert(to.into(), v);
                }
            }
            // Several strokes share one line, so only the lowest draws the ends.
            if i + 1 == count {
                for (key, cap) in [("strokeCapStart", start), ("strokeCapEnd", end)] {
                    if let Some(cap) = cap {
                        stroke.insert(key.into(), cap.into());
                    }
                }
            }
            *fill = Json::Object(stroke);
        }
        Ok(converted)
    }

    /// Shadows, blurs, opacity and blend mode.
    pub fn effects(&mut self, shape: &mut Map<String, Json>, view: &View<'a>, id: &Uuid, modes: &Modes) {
        let mut shadows = Vec::new();
        for (i, e) in self.doc.effects(view).iter().enumerate().rev() {
            let visible = e.bool("visible").unwrap_or(true);
            let radius = round((e.num("radius").unwrap_or(0.0) * view.scale).max(0.0));
            let effect_id = uuid5(id, &format!("effect:{i}"));
            match e.str("type") {
                Some("DROP_SHADOW" | "INNER_SHADOW") if shadows.len() == MAX_SHADOWS => {
                    self.notes.add("shadows", "only the first 100 shadows of a layer were kept");
                }
                Some(kind @ ("DROP_SHADOW" | "INNER_SHADOW")) => {
                    if let Some(s) = self.shadow(e, kind, view.scale, modes) {
                        let mut s = s;
                        s.insert("id".into(), effect_id.to_string().into());
                        s.insert("hidden".into(), (!visible).into());
                        shadows.push(Json::Object(s));
                    }
                }
                Some(kind @ ("FOREGROUND_BLUR" | "BACKGROUND_BLUR")) => {
                    if e.str("blurOpType") == Some("PROGRESSIVE") {
                        self.notes.add("progressive-blur", "progressive blurs became even blurs");
                    }
                    let layer = kind == "FOREGROUND_BLUR";
                    let (key, kind) = if layer { ("blur", "layer-blur") } else { ("backgroundBlur", "background-blur") };
                    shape.insert(key.into(), json!({ "id": effect_id, "type": kind, "value": radius, "hidden": !visible }));
                }
                _ => self.notes.add("effect", "noise, texture, glass and repeat effects were left out"),
            }
        }
        if !shadows.is_empty() {
            shape.insert("shadow".into(), shadows.into());
        }
        let opacity = self.tokens.number(&self.doc, view, "OPACITY", modes).map(|n| n / 100.0).or_else(|| view.num("opacity"));
        if let Some(opacity) = opacity.map(|o| o.clamp(0.0, 1.0)).filter(|o| *o < 1.0) {
            shape.insert("opacity".into(), json!(round(opacity)));
        }
        if let Some(mode) = view.str("blendMode").and_then(|m| self.blend_mode(m)) {
            shape.insert("blendMode".into(), mode.into());
        }
    }

    /// One shadow without its id.
    pub fn shadow(&mut self, e: &Value, kind: &str, scale: f64, modes: &Modes) -> Option<Map<String, Json>> {
        let mut color = e.get("color").and_then(read_color)?;
        if let Some((c, _)) = self.bound_color(e.get("colorVar"), modes) {
            color = c;
        }
        let offset = |k| e.path(&["offset", k]).and_then(Value::as_num).map_or(0.0, |n| round(n * scale));
        let size = |k: &str| e.num(k).map_or(0.0, |n| round(n * scale));
        let Json::Object(out) = json!({
            "style": if kind == "DROP_SHADOW" { "drop-shadow" } else { "inner-shadow" },
            "offsetX": offset("x"), "offsetY": offset("y"),
            "blur": size("radius").max(0.0), "spread": size("spread"),
            "color": { "color": hex(color), "opacity": round(color[3]) },
        }) else {
            return None;
        };
        Some(out)
    }

    fn blend_mode(&mut self, mode: &str) -> Option<&'static str> {
        Some(match mode {
            "DARKEN" => "darken",
            "MULTIPLY" => "multiply",
            "COLOR_BURN" => "color-burn",
            "LIGHTEN" => "lighten",
            "SCREEN" => "screen",
            "COLOR_DODGE" => "color-dodge",
            "OVERLAY" => "overlay",
            "SOFT_LIGHT" => "soft-light",
            "HARD_LIGHT" => "hard-light",
            "DIFFERENCE" => "difference",
            "EXCLUSION" => "exclusion",
            "HUE" => "hue",
            "SATURATION" => "saturation",
            "COLOR" => "color",
            "LUMINOSITY" => "luminosity",
            "LINEAR_BURN" | "LINEAR_DODGE" => {
                self.notes.add("blend-mode", "linear burn and linear dodge became color burn and color dodge");
                if mode == "LINEAR_BURN" { "color-burn" } else { "color-dodge" }
            }
            _ => return None,
        })
    }
}

/// Pictures are named after their SHA-1.
pub fn image_hash(value: &Value) -> Option<String> {
    let Value::Bytes(bytes) = value else { return None };
    (bytes.len() == 20).then(|| bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Type and size of a picture, as browsers show it. The archive has no SVG pictures, and Penpot refuses sizes that do
/// not fit a signed number.
fn inspect(bytes: &[u8]) -> Option<(&'static str, u32, u32)> {
    let info = inspect_image(bytes).ok().filter(|info| info.mtype != "image/svg+xml")?;
    let size = |n| i32::try_from(n).ok().map(i32::unsigned_abs);
    Some((info.mtype, size(info.width)?, size(info.height)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_pictures_that_penpot_takes_go_into_the_archive() {
        let png = |width: [u8; 4]| [b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".as_slice(), &width, &[0, 0, 0, 9]].concat();
        assert_eq!(inspect(&png([0, 0, 0, 7])), Some(("image/png", 7, 9)));
        assert_eq!(inspect(&png([128, 0, 0, 0])), None, "Penpot stores signed numbers");
        assert_eq!(inspect(b"<svg viewBox='0 0 24 12'/>"), None);
    }
}
