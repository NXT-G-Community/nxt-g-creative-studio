//! Auto layout: flex and grid containers, and how their children take part.
use serde_json::{Map, Value as Json, json};
use uuid::Uuid;

use super::{
    doc::{Guid, View, guid_of},
    geometry::{Matrix, Rect, round},
    kiwi::Value,
    mapper::{Mapper, uuid5},
    tokens::Modes,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    None,
    Row,
    Column,
    Grid,
}

/// A finished shape, as its parent needs it.
#[derive(Debug, Clone)]
pub struct Placed {
    pub id: Uuid,
    /// The box before its rotation.
    pub rect: Rect,
    pub turn: Matrix,
    /// Takes part in the auto layout of its parent.
    in_flow: bool,
    cell: Option<Cell>,
}

#[derive(Debug, Clone)]
struct Cell {
    row: Guid,
    column: Guid,
    row_span: usize,
    column_span: usize,
    align: &'static str,
    justify: &'static str,
}

impl Placed {
    pub fn new(id: Uuid, rect: Rect, turn: Matrix) -> Self {
        Self { id, rect, turn, in_flow: true, cell: None }
    }

    pub fn of(id: Uuid, rect: Rect, turn: Matrix, view: &View) -> Self {
        let align = |key| match view.str(key) {
            Some("MIN") => "start",
            Some("CENTER") => "center",
            Some("MAX") => "end",
            _ => "auto",
        };
        let span = |key| (view.num(key).unwrap_or(1.0) as usize).clamp(1, MAX_TRACKS);
        let anchor = |key| view.get(key).and_then(Guid::read);
        let cell = anchor("gridRowAnchor").zip(anchor("gridColumnAnchor")).map(|(row, column)| Cell {
            row,
            column,
            row_span: span("gridRowSpan"),
            column_span: span("gridColumnSpan"),
            align: align("gridChildVerticalAlign"),
            justify: align("gridChildHorizontalAlign"),
        });
        let in_flow = view.visible() && view.str("stackPositioning") != Some("ABSOLUTE");
        Self { id, rect, turn, in_flow, cell }
    }
}

const MAX_TRACKS: usize = 200;

fn direction(view: &View) -> Layout {
    match view.str("stackMode") {
        Some("HORIZONTAL") => Layout::Row,
        Some("VERTICAL") => Layout::Column,
        Some("GRID") => Layout::Grid,
        _ => Layout::None,
    }
}

/// Paddings in the order of Penpot: top, right, bottom, left.
fn paddings(view: &View) -> [f64; 4] {
    let all = view.num("stackPadding").unwrap_or(0.0);
    let left = view.num("stackHorizontalPadding").unwrap_or(all);
    let top = view.num("stackVerticalPadding").unwrap_or(all);
    // The oldest files have one value for all sides.
    let right = view.num("stackPaddingRight").unwrap_or(if view.get("stackHorizontalPadding").is_some() { 0.0 } else { left });
    let bottom = view.num("stackPaddingBottom").unwrap_or(if view.get("stackVerticalPadding").is_some() { 0.0 } else { top });
    [top, right, bottom, left].map(|p| round(p * view.scale).max(0.0))
}

impl Mapper<'_> {
    /// Container fields of a board. The sizes follow in `container_sizing`.
    pub fn layout_container(&mut self, shape: &mut Map<String, Json>, view: &View, modes: &Modes, (w, h): (f64, f64)) -> Layout {
        let layout = direction(view);
        if layout == Layout::None {
            return layout;
        }
        let bound = |field: &str, key: &str| {
            self.tokens.number(&self.doc, view, field, modes).or_else(|| view.num(key)).map(|n| round(n * view.scale))
        };
        let [mut top, mut right, mut bottom, mut left] = paddings(view);
        for (side, field) in [
            (&mut top, "STACK_PADDING_TOP"),
            (&mut right, "STACK_PADDING_RIGHT"),
            (&mut bottom, "STACK_PADDING_BOTTOM"),
            (&mut left, "STACK_PADDING_LEFT"),
        ] {
            if let Some(n) = self.tokens.number(&self.doc, view, field, modes) {
                *side = round(n * view.scale).max(0.0);
            }
        }
        let padding_type = if top == bottom && left == right { "simple" } else { "multiple" };
        // Penpot loses the children when the paddings leave exactly no room.
        for (a, b, size) in [(&mut top, &mut bottom, h), (&mut left, &mut right, w)] {
            if size > 0.0 && (*a + *b - round(size)).abs() < 1e-6 {
                (*a, *b) = ((*a - 1e-4).max(0.0), (*b - 1e-4).max(0.0));
            }
        }
        let wrap = view.str("stackWrap") == Some("WRAP") && layout == Layout::Row;
        let main = view.str("stackPrimaryAlignItems");
        let spread = matches!(main, Some("SPACE_BETWEEN" | "SPACE_EVENLY"));
        let cross_spread = view.str("stackCounterAlignContent") == Some("SPACE_BETWEEN");
        let along = if spread { 0.0 } else { bound("STACK_SPACING", "stackSpacing").unwrap_or(0.0) };
        let across = if !wrap || cross_spread { 0.0 } else { bound("STACK_COUNTER_SPACING", "stackCounterSpacing").unwrap_or(0.0) };
        let (row_gap, column_gap) = match layout {
            Layout::Row => (across, along),
            Layout::Column => (along, across),
            _ => (bound("GRID_ROW_GAP", "gridRowGap").unwrap_or(0.0), bound("GRID_COLUMN_GAP", "gridColumnGap").unwrap_or(0.0)),
        };
        if row_gap < 0.0 || column_gap < 0.0 {
            self.notes.add("negative-gap", "Penpot has no negative gaps; layers keep their place until the layout is changed");
        }
        let place = |v: Option<&str>| match v {
            Some("CENTER") => "center",
            Some("MAX") => "end",
            _ => "start",
        };
        let cross = place(view.str("stackCounterAlignItems"));
        if view.str("stackCounterAlignItems") == Some("BASELINE") {
            self.notes.add("baseline", "baseline alignment became alignment at the top");
        }
        let justify = match main {
            Some("SPACE_BETWEEN") => "space-between",
            Some("SPACE_EVENLY") => "space-evenly",
            other => place(other),
        };
        for (key, value) in [
            ("layout", if layout == Layout::Grid { "grid" } else { "flex" }.into()),
            ("layoutGap", json!({ "rowGap": row_gap.max(0.0), "columnGap": column_gap.max(0.0) })),
            ("layoutGapType", "multiple".into()),
            ("layoutPadding", json!({ "p1": top, "p2": right, "p3": bottom, "p4": left })),
            ("layoutPaddingType", padding_type.into()),
            ("layoutJustifyContent", justify.into()),
            ("layoutAlignContent", if cross_spread { "space-between" } else { cross }.into()),
            ("layoutAlignItems", cross.into()),
            ("layoutJustifyItems", if spread { "stretch" } else { place(main) }.into()),
        ] {
            shape.insert(key.into(), value);
        }
        if layout == Layout::Grid {
            shape.insert("layoutGridDir".into(), "row".into());
        } else {
            // Penpot starts a row with the topmost layer, Figma with the lowest one.
            let reversed = !view.flag("stackReverseZIndex");
            let dir = match (layout, reversed) {
                (Layout::Row, true) => "row-reverse",
                (Layout::Row, false) => "row",
                (_, true) => "column-reverse",
                (_, false) => "column",
            };
            shape.insert("layoutFlexDir".into(), dir.into());
            shape.insert("layoutWrapType".into(), if wrap { "wrap" } else { "nowrap" }.into());
        }
        layout
    }

    /// Fields of a child of an auto layout, and the size limits of any layer.
    pub fn layout_item(&mut self, shape: &mut Map<String, Json>, view: &View, parent: Layout, kind: &str) {
        for (field, keys) in [("minSize", ["layoutItemMinW", "layoutItemMinH"]), ("maxSize", ["layoutItemMaxW", "layoutItemMaxH"])] {
            for (axis, key) in ["x", "y"].into_iter().zip(keys) {
                let limit = view.get(field).and_then(|s| s.path(&["value", axis])).and_then(Value::as_num);
                if let Some(limit) = limit.filter(|n| *n > 0.0 && n.is_finite()) {
                    shape.insert(key.into(), json!(round(limit * view.scale)));
                }
            }
        }
        if parent == Layout::None {
            return;
        }
        if view.str("stackPositioning") == Some("ABSOLUTE") {
            shape.insert("layoutItemAbsolute".into(), true.into());
            return;
        }
        let (fill_w, fill_h) = fills_parent(view, parent);
        let sizing = |fill| if fill { "fill" } else { "fix" };
        shape.insert("layoutItemHSizing".into(), sizing(fill_w).into());
        shape.insert("layoutItemVSizing".into(), sizing(fill_h).into());
        let own = match view.str("stackChildAlignSelf") {
            Some("MIN") => "start",
            Some("CENTER") => "center",
            Some("MAX") => "end",
            Some("STRETCH") if kind != "group" => "stretch",
            _ => return,
        };
        shape.insert("layoutItemAlignSelf".into(), own.into());
    }

    /// Tracks of a grid and the layer in every cell.
    pub fn grid_cells(&mut self, shape: &mut Map<String, Json>, view: &View, id: &Uuid, children: &[Placed]) {
        let rows = tracks(view, "gridRows", "gridRowsSizing");
        let columns = tracks(view, "gridColumns", "gridColumnsSizing");
        let position = |list: &[(Guid, Json)], anchor: Guid| list.iter().position(|(id, _)| *id == anchor);
        let mut taken = vec![vec![false; columns.len()]; rows.len()];
        let mut cells = Map::new();
        let mut add = |row: usize, column: usize, placed: Option<(&Placed, &Cell)>| {
            let cell_id = uuid5(id, &format!("cell:{row}:{column}"));
            let shapes: Vec<Uuid> = placed.iter().map(|(p, _)| p.id).collect();
            let cell = placed.map(|(_, c)| c);
            cells.insert(
                cell_id.to_string(),
                json!({
                    "id": cell_id, "row": row + 1, "column": column + 1,
                    "rowSpan": cell.map_or(1, |c| c.row_span.min(rows.len() - row)),
                    "columnSpan": cell.map_or(1, |c| c.column_span.min(columns.len() - column)),
                    "position": if cell.is_some() { "manual" } else { "auto" },
                    "alignSelf": cell.map_or("auto", |c| c.align),
                    "justifySelf": cell.map_or("auto", |c| c.justify),
                    "shapes": shapes,
                }),
            );
        };
        let mut lost = 0;
        for child in children.iter().filter(|c| c.in_flow) {
            let at = child.cell.as_ref().and_then(|c| Some((c, position(&rows, c.row)?, position(&columns, c.column)?)));
            let Some((cell, row, column)) = at.filter(|(_, r, c)| !taken[*r][*c]) else {
                lost += 1;
                continue;
            };
            for line in taken.iter_mut().skip(row).take(cell.row_span) {
                for slot in line.iter_mut().skip(column).take(cell.column_span) {
                    *slot = true;
                }
            }
            add(row, column, Some((child, cell)));
        }
        for (row, line) in taken.iter().enumerate() {
            for (column, used) in line.iter().enumerate() {
                if !used {
                    add(row, column, None);
                }
            }
        }
        self.notes.add_many("grid-cell", lost, "layers that share a grid cell are placed by Penpot when the grid changes");
        let list = |tracks: Vec<(Guid, Json)>| -> Json { tracks.into_iter().map(|(_, t)| t).collect() };
        shape.insert("layoutGridCells".into(), cells.into());
        shape.insert("layoutGridRows".into(), list(rows));
        shape.insert("layoutGridColumns".into(), list(columns));
    }
}

/// Whether a child stretches to the width and to the height of its parent.
fn fills_parent(view: &View, parent: Layout) -> (bool, bool) {
    let grow = view.num("stackChildPrimaryGrow").is_some_and(|g| g > 0.0);
    let stretch = view.str("stackChildAlignSelf") == Some("STRETCH");
    match parent {
        Layout::Column => (stretch, grow),
        _ => (grow, stretch),
    }
}

/// Tracks in order, with the ids that children use to name them.
fn tracks(view: &View, order: &str, sizes: &str) -> Vec<(Guid, Json)> {
    let entries = |key: &str| view.get(key).map_or(&[][..], |m| m.items("entries"));
    let mut list: Vec<(&str, Guid)> =
        entries(order).iter().filter_map(|e| Some((e.str("position").unwrap_or(""), guid_of(e, "id")?))).collect();
    list.sort();
    list.truncate(MAX_TRACKS);
    let size = |id: Guid| {
        let entry = entries(sizes).iter().find(|e| guid_of(e, "id") == Some(id));
        let max = entry.and_then(|e| e.path(&["trackSize", "maxSizing"]));
        let value = max.and_then(|m| m.num("value")).filter(|v| *v > 0.0);
        match max.and_then(|m| m.str("type")) {
            Some("FIXED") => json!({ "type": "fixed", "value": round(value.unwrap_or(0.0) * view.scale) }),
            Some("HUG") => json!({ "type": "auto" }),
            _ => json!({ "type": "flex", "value": round(value.unwrap_or(1.0)).max(1e-4) }),
        }
    };
    list.into_iter().map(|(_, id)| (id, size(id))).collect()
}

/// Whether a container keeps its size or takes the one of its content.
pub fn container_sizing(shape: &mut Map<String, Json>, view: &View, parent: Layout, layout: Layout, size: (f64, f64), children: &[Placed]) {
    let absolute = view.str("stackPositioning") == Some("ABSOLUTE");
    let (fill_w, fill_h) = if parent == Layout::None || absolute { (false, false) } else { fills_parent(view, parent) };
    if layout == Layout::None {
        return;
    }
    let content: Vec<(f64, f64)> = children.iter().filter(|c| c.in_flow).map(|c| turned_size(&c.rect, &c.turn)).collect();
    let hug = |key: &str, primary: bool, horizontal: bool| match view.str(key) {
        Some("FIXED") => false,
        Some(_) => true,
        None if !primary || content.is_empty() => false,
        None => {
            // The field is missing when it has its default value, which the schema does not tell:
            // hugging is certain when the content fits exactly.
            let [top, right, bottom, left] = paddings(view);
            let gaps = view.num("stackSpacing").unwrap_or(0.0) * view.scale * (content.len() - 1) as f64;
            let (pad, size) = if horizontal { (left + right, size.0) } else { (top + bottom, size.1) };
            let sum: f64 = content.iter().map(|c| if horizontal { c.0 } else { c.1 }).sum();
            (sum + gaps + pad - size).abs() < 0.6
        }
    };
    let (w, h) = match layout {
        Layout::Column => (hug("stackCounterSizing", false, true), hug("stackPrimarySizing", true, false)),
        _ => (hug("stackPrimarySizing", layout == Layout::Row, true), hug("stackCounterSizing", false, false)),
    };
    for (key, fill, hug) in [("layoutItemHSizing", fill_w, w), ("layoutItemVSizing", fill_h, h)] {
        let sizing = if fill { "fill" } else if hug { "auto" } else { "fix" };
        shape.insert(key.into(), sizing.into());
    }
}

/// Size of the upright box around a turned one.
fn turned_size(r: &Rect, m: &Matrix) -> (f64, f64) {
    (r.w * m.a.abs() + r.h * m.c.abs(), r.w * m.b.abs() + r.h * m.d.abs())
}
