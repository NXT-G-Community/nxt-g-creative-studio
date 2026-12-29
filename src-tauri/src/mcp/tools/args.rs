//! Tool inputs. Names and nesting are those of the canvas operations, so an input is passed on as it is.
//! The doc comments become the descriptions that a model reads; limits are enforced by `schema::check`.
use std::path::PathBuf;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Input of a canvas tool.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct Scoped<T> {
    /// An id from list_workspaces. Default: the active workspace.
    #[serde(default, skip_serializing)]
    pub workspace_id: Option<Uuid>,
    #[serde(flatten)]
    pub args: T,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct Nothing {}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SwitchWorkspace {
    /// An id from list_workspaces.
    pub workspace_id: Uuid,
}

// ---------- files and pages ----------

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct CreateFile {
    /// Name of the new file.
    #[schemars(length(min = 1, max = 250))]
    pub name: String,
    /// Name or id of an existing project in the team that the window shows. Default: the drafts of that team.
    pub project: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct CreatePage {
    /// Name of the new page.
    #[schemars(length(min = 1, max = 250))]
    pub name: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct OpenPage {
    /// An id from list_pages.
    pub page_id: Uuid,
}

// ---------- read ----------

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct GetCanvasTree {
    /// Start at this node. Default: the whole page.
    pub root_id: Option<Uuid>,
    /// Levels of children to include. Deeper nodes are reported only as a child count. Default 4.
    #[schemars(range(min = 0, max = 20))]
    pub depth: Option<u8>,
    /// Stop after this many nodes. Default 200.
    #[schemars(range(min = 1, max = 2000))]
    pub max_nodes: Option<u16>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct InspectNodeStyles {
    /// Nodes to inspect.
    #[schemars(length(min = 1, max = 50))]
    pub node_ids: Vec<Uuid>,
    /// Add the CSS that Penpot generates for each node. Default false.
    #[serde(default)]
    pub include_css: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(inline)]
pub enum ExportFormat {
    #[default]
    Png,
    Jpeg,
    Webp,
    Svg,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ExportNode {
    /// Node to render. Default: the selected node if exactly one is selected, otherwise the page.
    pub node_id: Option<Uuid>,
    /// Image format. "svg" returns the markup as text. Default "png".
    #[serde(default)]
    pub format: ExportFormat,
    /// Pixels per canvas unit. Use a lower value for large boards. Default 1.
    #[schemars(range(min = 0.1, max = 4.0))]
    pub scale: Option<f64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ListLocalFonts {
    /// Part of a family name, for example "sans". Upper and lower case are the same.
    pub query: Option<String>,
    /// Families to return at most. Default 100.
    #[schemars(range(min = 1, max = 1000))]
    pub limit: Option<u16>,
}

// ---------- values ----------

/// `schema::check` recognises these two patterns, so that a mistake is reported with its place.
pub const COLOR_PATTERN: &str = "^#[0-9a-fA-F]{6}$";
pub const NODE_PATTERN: &str = r"^(\$[0-9]{1,3}|[0-9a-fA-F-]{32,36})$";

/// `#rrggbb`
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(try_from = "String")]
pub struct Color(String);

impl TryFrom<String> for Color {
    type Error = String;
    fn try_from(text: String) -> Result<Self, String> {
        let digits = text.strip_prefix('#').unwrap_or_default();
        if digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            Ok(Self(text))
        } else {
            Err(format!("\"{text}\" is not a colour; use #rrggbb and give transparency with the opacity field"))
        }
    }
}

impl JsonSchema for Color {
    fn inline_schema() -> bool {
        true
    }
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Color".into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "string", "pattern": COLOR_PATTERN })
    }
}

/// A node id, or in a batch `$n` for the node that operation `n` created.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(try_from = "String")]
pub struct NodeRef(String);

impl NodeRef {
    /// The `n` of `$n`.
    pub fn operation(&self) -> Option<usize> {
        self.0.strip_prefix('$')?.parse().ok()
    }
}

impl TryFrom<String> for NodeRef {
    type Error = String;
    fn try_from(text: String) -> Result<Self, String> {
        let reference = text.strip_prefix('$').is_some_and(|n| n.len() <= 3 && n.parse::<usize>().is_ok());
        if reference || Uuid::parse_str(&text).is_ok() {
            Ok(Self(text))
        } else {
            Err(format!("\"{text}\" is not a node id; use an id from get_canvas_tree, or in a batch \"$n\" for the node that operation n created"))
        }
    }
}

impl JsonSchema for NodeRef {
    fn inline_schema() -> bool {
        true
    }
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "NodeRef".into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "string", "pattern": NODE_PATTERN })
    }
}

macro_rules! choices {
    ($($(#[$meta:meta])* $name:ident { $($variant:ident),+ $(,)? })+) => {$(
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
        #[serde(rename_all = "kebab-case")]
        #[schemars(inline)]
        pub enum $name { $($variant),+ }
    )+};
}

choices! {
    BlendMode {
        Normal, Darken, Multiply, ColorBurn, Lighten, Screen, ColorDodge, Overlay, SoftLight, HardLight,
        Difference, Exclusion, Hue, Saturation, Color, Luminosity,
    }
    LayoutType { Flex }
    Direction { Row, RowReverse, Column, ColumnReverse }
    Wrap { Wrap, Nowrap }
    AlignItems { Start, Center, End, Stretch }
    AlignSelf { Auto, Start, Center, End, Stretch }
    JustifyContent { Start, Center, End, SpaceBetween, SpaceAround, SpaceEvenly, Stretch }
    Sizing { Fix, Fill, Auto }
    GradientType { Linear, Radial }
    StrokeStyle { Solid, Dotted, Dashed, Mixed }
    StrokeAlignment { Center, Inner, Outer }
    ShadowStyle { DropShadow, InnerShadow }
    FontStyle { Normal, Italic }
    TextAlign { Left, Center, Right, Justify }
    VerticalAlign { Top, Center, Bottom }
    GrowType { Fixed, AutoWidth, AutoHeight }
    ShapeKind { Rectangle, Ellipse, Path }
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct GradientStop {
    pub color: Color,
    #[schemars(range(min = 0.0, max = 1.0))]
    pub opacity: Option<f64>,
    /// Position on the gradient line, 0 to 1.
    #[schemars(range(min = 0.0, max = 1.0))]
    pub offset: f64,
}

/// Coordinates are fractions of the node: 0,0 is its top left corner and 1,1 its bottom right corner.
#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct Gradient {
    #[serde(rename = "type")]
    pub kind: GradientType,
    pub start_x: f64,
    pub start_y: f64,
    pub end_x: f64,
    pub end_y: f64,
    /// Radial gradients: width relative to the length. Default 1.
    #[serde(default = "one")]
    pub width: f64,
    #[schemars(length(min = 2, max = 16))]
    pub stops: Vec<GradientStop>,
}

fn one() -> f64 {
    1.0
}

/// A solid colour or a gradient.
#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct Fill {
    pub fill_color: Option<Color>,
    #[schemars(range(min = 0.0, max = 1.0))]
    pub fill_opacity: Option<f64>,
    pub fill_color_gradient: Option<Gradient>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct Stroke {
    pub stroke_color: Color,
    #[schemars(range(min = 0.0, max = 1.0))]
    pub stroke_opacity: Option<f64>,
    #[schemars(range(min = 0.0, max = 1000.0))]
    pub stroke_width: Option<f64>,
    pub stroke_style: Option<StrokeStyle>,
    pub stroke_alignment: Option<StrokeAlignment>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct Shadow {
    /// Default "drop-shadow".
    pub style: Option<ShadowStyle>,
    pub offset_x: f64,
    pub offset_y: f64,
    #[schemars(range(min = 0.0, max = 1000.0))]
    pub blur: f64,
    pub spread: Option<f64>,
    pub color: Color,
    /// Default 0.2.
    #[schemars(range(min = 0.0, max = 1.0))]
    pub opacity: Option<f64>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(untagged)]
#[schemars(inline)]
pub enum OneOrFour {
    One(f64),
    Four([f64; 4]),
}

/// Flex layout of a frame. Children are placed by the layout, so their x and y are ignored.
#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct Layout {
    #[serde(rename = "type")]
    pub kind: LayoutType,
    pub direction: Option<Direction>,
    pub wrap: Option<Wrap>,
    #[schemars(range(min = 0.0))]
    pub row_gap: Option<f64>,
    #[schemars(range(min = 0.0))]
    pub column_gap: Option<f64>,
    /// One number for all sides, or [top, right, bottom, left].
    pub padding: Option<OneOrFour>,
    /// Alignment across the direction.
    pub align_items: Option<AlignItems>,
    /// Distribution along the direction.
    pub justify_content: Option<JustifyContent>,
    /// Width of the frame itself: "auto" fits the content.
    pub horizontal_sizing: Option<Sizing>,
    /// Height of the frame itself: "auto" fits the content.
    pub vertical_sizing: Option<Sizing>,
}

/// Behaviour of this node inside a parent that has a layout.
#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct LayoutChild {
    /// "fill" takes the free space, "auto" fits the content, "fix" keeps the width.
    pub horizontal_sizing: Option<Sizing>,
    /// "fill" takes the free space, "auto" fits the content, "fix" keeps the height.
    pub vertical_sizing: Option<Sizing>,
    /// Leave the layout and use x and y.
    pub absolute: Option<bool>,
    pub align_self: Option<AlignSelf>,
}

/// Properties of every node.
#[derive(Debug, Clone, Default, Deserialize, Serialize, JsonSchema)]
pub struct Common {
    /// From the left edge of the parent, or of the page without a parent. Can be negative.
    pub x: Option<f64>,
    /// From the top edge of the parent, or of the page without a parent.
    pub y: Option<f64>,
    #[schemars(range(min = 0.01, max = 100_000.0))]
    pub width: Option<f64>,
    #[schemars(range(min = 0.01, max = 100_000.0))]
    pub height: Option<f64>,
    /// Degrees, clockwise.
    #[schemars(range(min = -360.0, max = 360.0))]
    pub rotation: Option<f64>,
    /// Opacity of the whole node, 0 to 1.
    #[schemars(range(min = 0.0, max = 1.0))]
    pub opacity: Option<f64>,
    pub hidden: Option<bool>,
    /// Locked in the editor.
    pub blocked: Option<bool>,
    pub blend_mode: Option<BlendMode>,
    /// Replaces all shadows; [] removes them.
    #[schemars(length(max = 16))]
    pub shadows: Option<Vec<Shadow>>,
    pub layout_child: Option<LayoutChild>,
}

/// Fill, stroke and corners.
#[derive(Debug, Clone, Default, Deserialize, Serialize, JsonSchema)]
pub struct Paint {
    /// One solid fill. For text use color.
    pub fill_color: Option<Color>,
    /// Opacity of fill_color, 0 to 1.
    #[schemars(range(min = 0.0, max = 1.0))]
    pub fill_opacity: Option<f64>,
    /// Replaces all fills, for gradients or several fills; [] removes them. Do not combine with fill_color.
    #[schemars(length(max = 16))]
    pub fills: Option<Vec<Fill>>,
    /// One solid stroke.
    pub stroke_color: Option<Color>,
    /// Width of stroke_color. Default 1.
    #[schemars(range(min = 0.0, max = 1000.0))]
    pub stroke_width: Option<f64>,
    /// Replaces all strokes; [] removes them. Do not combine with stroke_color.
    #[schemars(length(max = 16))]
    pub strokes: Option<Vec<Stroke>>,
    /// One radius for all corners, or [top left, top right, bottom right, bottom left].
    pub border_radius: Option<OneOrFour>,
}

/// Typography.
#[derive(Debug, Clone, Default, Deserialize, Serialize, JsonSchema)]
pub struct TextStyle {
    /// Family of this computer (list_local_fonts), or a Penpot or Google font.
    pub font_family: Option<String>,
    #[schemars(range(min = 1.0, max = 2000.0))]
    pub font_size: Option<f64>,
    #[schemars(range(min = 100, max = 900))]
    pub font_weight: Option<u16>,
    pub font_style: Option<FontStyle>,
    /// Multiple of the font size, for example 1.4.
    #[schemars(range(min = 0.0, max = 100.0))]
    pub line_height: Option<f64>,
    /// Pixels.
    #[schemars(range(min = -100.0, max = 1000.0))]
    pub letter_spacing: Option<f64>,
    pub align: Option<TextAlign>,
    pub vertical_align: Option<VerticalAlign>,
    /// How the box follows the text: "auto-width" (one line), "auto-height" (wraps at width) or "fixed".
    pub grow_type: Option<GrowType>,
    /// Text colour.
    pub color: Option<Color>,
}

// ---------- write ----------

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct CreateFrame {
    /// Layer name that says what the frame is, for example "Login card".
    #[schemars(length(min = 1, max = 250))]
    pub name: String,
    /// Node that will contain the frame. Default: the page itself.
    pub parent_id: Option<NodeRef>,
    #[serde(flatten)]
    pub common: Common,
    #[serde(flatten)]
    pub paint: Paint,
    pub layout: Option<Layout>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct CreateShape {
    pub shape: ShapeKind,
    /// SVG path data, for example "M0 0 L24 12 L0 24 Z". Required for "path" and only allowed there.
    #[schemars(length(min = 1, max = 100_000))]
    pub path_data: Option<String>,
    /// Layer name.
    #[schemars(length(min = 1, max = 250))]
    pub name: Option<String>,
    /// Frame or group that will contain the shape. Default: the page itself.
    pub parent_id: Option<NodeRef>,
    #[serde(flatten)]
    pub common: Common,
    #[serde(flatten)]
    pub paint: Paint,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct AddTextLayer {
    /// The text. "\n" starts a new line.
    #[schemars(length(min = 1, max = 50_000))]
    pub characters: String,
    /// Layer name. Default: the text.
    #[schemars(length(min = 1, max = 250))]
    pub name: Option<String>,
    /// Frame or group that will contain the text. Default: the page itself.
    pub parent_id: Option<NodeRef>,
    #[serde(flatten)]
    pub common: Common,
    #[serde(flatten)]
    pub text: TextStyle,
}

/// Only the given properties change.
#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[schemars(extend("minProperties" = 1))]
pub struct NodeProperties {
    #[schemars(length(min = 1, max = 250))]
    pub name: Option<String>,
    #[serde(flatten)]
    pub common: Common,
    #[serde(flatten)]
    pub paint: Paint,
    /// Frames only.
    pub layout: Option<Layout>,
    /// Text layers only: replaces the text.
    #[schemars(length(min = 1, max = 50_000))]
    pub characters: Option<String>,
    /// Text layers only.
    #[serde(flatten)]
    pub text: TextStyle,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct UpdateNodeProperties {
    pub node_id: NodeRef,
    pub properties: NodeProperties,
}

/// Names as Penpot uses them.
// Penpot's plugin types also have "all", which version 2.20 always refuses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(inline)]
pub enum TokenProperty {
    Fill,
    StrokeColor,
    StrokeWidth,
    StrokeWidthTop,
    StrokeWidthRight,
    StrokeWidthBottom,
    StrokeWidthLeft,
    BorderRadiusTopLeft,
    BorderRadiusTopRight,
    BorderRadiusBottomRight,
    BorderRadiusBottomLeft,
    Shadow,
    Opacity,
    Rotation,
    X,
    Y,
    Width,
    Height,
    LayoutItemMinW,
    LayoutItemMaxW,
    LayoutItemMinH,
    LayoutItemMaxH,
    RowGap,
    ColumnGap,
    PaddingTop,
    PaddingRight,
    PaddingBottom,
    PaddingLeft,
    MarginTop,
    MarginRight,
    MarginBottom,
    MarginLeft,
    Typography,
    FontFamilies,
    FontSize,
    FontWeight,
    LetterSpacing,
    TextCase,
    TextDecoration,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct ApplyDesignToken {
    /// Full token name, for example "color.brand.500". The token must be in an active set.
    #[schemars(length(min = 1, max = 500))]
    pub token: String,
    #[schemars(length(min = 1, max = 200))]
    pub node_ids: Vec<NodeRef>,
    /// Properties that receive the token. Default: the usual property of the token type, for example fill for a colour.
    #[schemars(length(min = 1, max = 40))]
    pub properties: Option<Vec<TokenProperty>>,
}

/// Deletes nodes with everything in them.
#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct DeleteNodes {
    #[schemars(length(min = 1, max = 200))]
    pub node_ids: Vec<NodeRef>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "op", content = "args", rename_all = "snake_case")]
pub enum DesignOp {
    CreateFrame(CreateFrame),
    CreateShape(CreateShape),
    AddTextLayer(AddTextLayer),
    UpdateNodeProperties(UpdateNodeProperties),
    ApplyDesignToken(ApplyDesignToken),
    DeleteNodes(DeleteNodes),
}

impl DesignOp {
    /// Whether `$n` can stand for the node of this operation.
    fn has_one_node(&self) -> bool {
        !matches!(self, Self::ApplyDesignToken(_) | Self::DeleteNodes(_))
    }

    fn references(&self) -> Vec<&NodeRef> {
        match self {
            Self::CreateFrame(args) => args.parent_id.iter().collect(),
            Self::CreateShape(args) => args.parent_id.iter().collect(),
            Self::AddTextLayer(args) => args.parent_id.iter().collect(),
            Self::UpdateNodeProperties(args) => vec![&args.node_id],
            Self::ApplyDesignToken(args) => args.node_ids.iter().collect(),
            Self::DeleteNodes(args) => args.node_ids.iter().collect(),
        }
    }

    /// Rules that a JSON schema cannot express in a way that models follow.
    fn check(&self, earlier: &[DesignOp]) -> Result<(), String> {
        for index in self.references().into_iter().filter_map(NodeRef::operation) {
            if !earlier.get(index).is_some_and(DesignOp::has_one_node) {
                return Err(if earlier.is_empty() {
                    format!("\"${index}\" does not refer to a node; such references work only in batch_execute_design_ops, after the operation that creates the node")
                } else {
                    format!("\"${index}\" must refer to an earlier operation that creates or updates a node")
                });
            }
        }
        match self {
            Self::CreateShape(args) => match (args.shape, &args.path_data) {
                (ShapeKind::Path, None) => Err("path_data is required for the shape \"path\"".into()),
                (ShapeKind::Rectangle | ShapeKind::Ellipse, Some(_)) => Err("path_data is only allowed for the shape \"path\"".into()),
                _ => Ok(()),
            },
            _ => Ok(()),
        }
    }

    /// A single operation, outside a batch.
    pub fn check_alone(&self) -> Result<(), String> {
        self.check(&[])
    }
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct BatchExecute {
    /// Run in this order. "$0" in parent_id, node_id or node_ids is the node that the first operation created, "$1" the second, and so on.
    #[schemars(length(min = 1, max = 100))]
    pub operations: Vec<DesignOp>,
}

impl BatchExecute {
    /// Finds mistakes before the first operation runs, because a batch that stops halfway leaves changes behind.
    pub fn check(&self) -> Result<(), String> {
        self.operations.iter().enumerate().try_for_each(|(index, operation)| {
            operation.check(&self.operations[..index]).map_err(|problem| format!("operations[{index}]: {problem}"))
        })
    }
}

// ---------- migration ----------

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ImportFigFile {
    /// Absolute path of a .fig file on this computer, saved in Figma with File > Save local copy.
    pub path: PathBuf,
    /// Absolute path of an existing folder for the .penpot file. Default: the folder of the .fig file.
    pub output_dir: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(inline)]
pub enum RelinkMode {
    #[default]
    Suggest,
    Apply,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct RelinkPair {
    /// An orphaned instance from scan_orphaned_components.
    pub node_id: Uuid,
    /// The component of the library that replaces it.
    pub component_id: Uuid,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct RelinkInstances {
    /// "suggest" changes nothing and proposes a component for every orphaned instance. "apply" asks the user, connects the library and replaces the instances. Default "suggest".
    #[serde(default)]
    pub mode: RelinkMode,
    /// Shared library that has the components. Without it, "suggest" lists the libraries to choose from; "apply" requires it.
    pub library_id: Option<Uuid>,
    /// Apply every match with at least this score. 0.95 accepts only exact component ids, 0.9 also unique equal names.
    #[schemars(range(min = 0.5, max = 1.0))]
    pub min_score: Option<f32>,
    /// Exact replacements, for example chosen by the user from the suggestions. They win over automatic matches.
    #[schemars(length(max = 2000))]
    #[serde(default)]
    pub pairs: Vec<RelinkPair>,
}
