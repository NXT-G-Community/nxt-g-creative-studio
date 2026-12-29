//! Designs for the tests, built with `testkit`. The live test imports the same files into Penpot.
use serde_json::{Value as Json, json};

use super::testkit::*;

fn stroke(hex: u32, weight: f64, align: &str) -> Json {
    json!({ "strokePaints": [solid(hex)], "strokeWeight": weight, "strokeAlign": align })
}

fn with(mut a: Json, b: Json) -> Json {
    merge(&mut a, b);
    a
}

fn fill(hex: u32) -> Json {
    json!({ "fillPaints": [solid(hex)] })
}

/// A box that clips, as Figma saves frames.
fn frame(hex: u32) -> Json {
    json!({ "fillPaints": [solid(hex)], "frameMaskDisabled": false, "resizeToFit": false })
}

fn group() -> Json {
    json!({ "frameMaskDisabled": false, "resizeToFit": true })
}

fn write(text: &str, family: &str, style: &str, size: f64, hex: u32) -> Json {
    json!({
        "textData": text_data(&[(text, json!({}))]), "fontName": font(family, style), "fontSize": size,
        "fillPaints": [solid(hex)], "textAutoResize": "WIDTH_AND_HEIGHT",
        "lineHeight": { "value": 100, "units": "PERCENT" }, "letterSpacing": { "value": 0, "units": "PERCENT" },
    })
}

fn gradient(kind: &str, transform: [f64; 6], stops: &[(u32, f64, f64)]) -> Json {
    let [m00, m01, m02, m10, m11, m12] = transform;
    let stops: Vec<_> = stops.iter().map(|(c, a, p)| json!({ "color": rgba(*c, *a), "position": p })).collect();
    json!({
        "type": kind, "opacity": 1.0, "visible": true, "blendMode": "NORMAL", "stops": stops,
        "transform": { "m00": m00, "m01": m01, "m02": m02, "m10": m10, "m11": m11, "m12": m12 },
    })
}

fn picture_fill(image: &Json, mode: &str, more: Json) -> Json {
    with(json!({ "type": "IMAGE", "opacity": 1.0, "visible": true, "blendMode": "NORMAL", "image": image, "imageScaleMode": mode }), more)
}

fn shadow(kind: &str, y: f64, radius: f64, alpha: f64) -> Json {
    json!({ "type": kind, "color": rgba(0x101840, alpha), "offset": { "x": 0, "y": y }, "radius": radius, "spread": 0, "visible": true, "blendMode": "NORMAL" })
}

const RIGHT: [f64; 6] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
const DOWN: [f64; 6] = [0.0, 1.0, 0.0, -1.0, 0.0, 1.0];

pub fn simple() -> Fig {
    let mut f = Fig::new("Simple");
    f.page(1, "Cover", json!({}));
    f.add(10, 1, "FRAME", "Card", at(100.0, 80.0, 400.0, 240.0, frame(0xffffff)));
    f.add(11, 10, "ROUNDED_RECTANGLE", "Banner", at(24.0, 24.0, 352.0, 96.0, with(fill(0x3b5bdb), json!({ "cornerRadius": 12 }))));
    f.add(12, 10, "TEXT", "Title", at(24.0, 140.0, 180.0, 29.0, write("Hello Penpot", "Inter", "Bold", 24.0, 0x212529)));
    f
}

/// Every kind of layer and paint on one page of 4 x 4 tiles.
pub fn shapes() -> Fig {
    let mut f = Fig::new("Shapes");
    let picture = f.image(picture(120, 80));
    f.page(1, "Shapes", json!({}));
    let tile = |f: &mut Fig, id: u32, name: &str| {
        let n = f64::from(id / 100 - 1);
        f.add(id, 1, "FRAME", name, at((n % 4.0) * 220.0, (n / 4.0).floor() * 220.0, 200.0, 200.0, frame(0xffffff)));
    };

    tile(&mut f, 100, "Boxes");
    let independent = json!({ "rectangleTopLeftCornerRadius": 0, "rectangleTopRightCornerRadius": 24, "rectangleBottomRightCornerRadius": 4, "rectangleBottomLeftCornerRadius": 40 });
    f.add(101, 100, "ROUNDED_RECTANGLE", "Dashed inside", at(16.0, 16.0, 80.0, 80.0, with(with(fill(0xffe3e3), stroke(0xe03131, 4.0, "INSIDE")), json!({ "cornerRadius": 12, "dashPattern": [10, 6] }))));
    f.add(102, 100, "ROUNDED_RECTANGLE", "Four corners", at(104.0, 16.0, 80.0, 80.0, with(fill(0x2f9e44), independent)));
    let sides = json!({ "borderStrokeWeightsIndependent": true, "borderTopWeight": 0, "borderRightWeight": 0, "borderBottomWeight": 8, "borderLeftWeight": 2 });
    f.add(103, 100, "FRAME", "Bottom border", at(16.0, 112.0, 80.0, 64.0, with(with(frame(0xf1f3f5), stroke(0x1971c2, 1.0, "INSIDE")), sides)));
    f.add(104, 100, "RECTANGLE", "Hidden", at(104.0, 112.0, 80.0, 64.0, with(fill(0xff00ff), json!({ "visible": false }))));
    f.add(105, 100, "RECTANGLE", "Locked outside", at(112.0, 120.0, 64.0, 48.0, with(with(fill(0xfff3bf), stroke(0xf08c00, 3.0, "OUTSIDE")), json!({ "locked": true }))));

    tile(&mut f, 200, "Ellipses");
    f.add(201, 200, "ELLIPSE", "Circle", at(16.0, 16.0, 76.0, 76.0, fill(0x7048e8)));
    let ring = json!({ "arcData": { "startingAngle": 0, "endingAngle": std::f64::consts::TAU, "innerRadius": 0.6 } });
    f.add(202, 200, "ELLIPSE", "Ring", at(108.0, 16.0, 76.0, 76.0, with(fill(0x0c8599), ring)));
    let pie = json!({ "arcData": { "startingAngle": 0, "endingAngle": 4.712389, "innerRadius": 0 } });
    f.add(203, 200, "ELLIPSE", "Three quarters", at(16.0, 108.0, 76.0, 76.0, with(fill(0xe8590c), pie)));
    let gauge = json!({ "arcData": { "startingAngle": std::f64::consts::PI, "endingAngle": std::f64::consts::TAU, "innerRadius": 0.7 } });
    f.add(204, 200, "ELLIPSE", "Gauge", at(108.0, 108.0, 76.0, 76.0, with(fill(0xc2255c), gauge)));

    tile(&mut f, 300, "Turned");
    f.add(301, 300, "RECTANGLE", "By 30", turned(70.0, 20.0, 90.0, 40.0, 30.0, fill(0x1971c2)));
    f.add(302, 300, "FRAME", "Turned frame", turned(60.0, 100.0, 90.0, 60.0, 20.0, frame(0xd0ebff)));
    f.add(303, 302, "RECTANGLE", "Inner", at(8.0, 8.0, 30.0, 44.0, fill(0xe03131)));
    f.add(304, 302, "ELLIPSE", "Inner dot", at(52.0, 18.0, 24.0, 24.0, fill(0x2f9e44)));

    tile(&mut f, 400, "Mirrored");
    let mut mirror = at(100.0, 20.0, 80.0, 60.0, frame(0xfff3bf));
    mirror["transform"] = json!({ "m00": -1, "m01": 0, "m02": 180, "m10": 0, "m11": 1, "m12": 20 });
    f.add(401, 400, "FRAME", "Mirrored frame", mirror);
    f.add(402, 401, "RECTANGLE", "Left becomes right", at(6.0, 6.0, 20.0, 48.0, fill(0xe8590c)));
    let mut upside = at(20.0, 110.0, 80.0, 60.0, json!({ "fillPaints": [gradient("GRADIENT_LINEAR", DOWN, &[(0x000000, 1.0, 0.0), (0xffffff, 1.0, 1.0)])] }));
    upside["transform"] = json!({ "m00": 1, "m01": 0, "m02": 20, "m10": 0, "m11": -1, "m12": 170 });
    f.add(403, 400, "RECTANGLE", "Upside down gradient", upside);

    tile(&mut f, 500, "Gradients");
    let ramp = [(0xf03e3e, 1.0, 0.0), (0xfab005, 1.0, 0.5), (0x37b24d, 1.0, 1.0)];
    f.add(501, 500, "RECTANGLE", "To the right", at(16.0, 16.0, 76.0, 76.0, json!({ "fillPaints": [gradient("GRADIENT_LINEAR", RIGHT, &ramp)] })));
    f.add(502, 500, "RECTANGLE", "Down, fading", at(108.0, 16.0, 76.0, 76.0, json!({ "fillPaints": [gradient("GRADIENT_LINEAR", DOWN, &[(0x1c7ed6, 1.0, 0.0), (0x1c7ed6, 0.0, 1.0)])] })));
    f.add(503, 500, "RECTANGLE", "Radial", at(16.0, 108.0, 168.0, 76.0, json!({ "fillPaints": [solid(0x212529), gradient("GRADIENT_RADIAL", RIGHT, &[(0xffffff, 1.0, 0.0), (0x5f3dc4, 1.0, 1.0)])] })));

    tile(&mut f, 600, "Pictures");
    f.add(601, 600, "RECTANGLE", "Cover", at(16.0, 16.0, 76.0, 76.0, json!({ "fillPaints": [picture_fill(&picture, "FILL", json!({}))] })));
    f.add(602, 600, "RECTANGLE", "Contain", at(108.0, 16.0, 76.0, 76.0, json!({ "fillPaints": [solid(0xdee2e6), picture_fill(&picture, "FIT", json!({}))] })));
    // The right half of the picture.
    let crop = json!({ "transform": { "m00": 0.5, "m01": 0, "m02": 0.5, "m10": 0, "m11": 1, "m12": 0 } });
    f.add(603, 600, "RECTANGLE", "Right half", at(16.0, 108.0, 76.0, 76.0, json!({ "fillPaints": [picture_fill(&picture, "STRETCH", crop)] })));
    f.add(604, 600, "RECTANGLE", "Half transparent", at(108.0, 108.0, 76.0, 76.0, json!({ "fillPaints": [picture_fill(&picture, "FILL", json!({ "opacity": 0.4 }))] })));

    tile(&mut f, 700, "Mask and group");
    f.add(701, 700, "FRAME", "Masked", at(20.0, 20.0, 90.0, 90.0, group()));
    f.add(702, 701, "ELLIPSE", "Mask", at(0.0, 0.0, 90.0, 90.0, with(fill(0x000000), json!({ "mask": true, "maskType": "ALPHA" }))));
    f.add(703, 701, "RECTANGLE", "Photo", at(-20.0, 0.0, 130.0, 90.0, json!({ "fillPaints": [picture_fill(&picture, "FILL", json!({}))] })));
    f.add(704, 700, "FRAME", "Faded group", at(110.0, 110.0, 70.0, 70.0, with(group(), json!({ "opacity": 0.5 }))));
    f.add(705, 704, "RECTANGLE", "Back", at(0.0, 0.0, 50.0, 50.0, fill(0xe03131)));
    f.add(706, 704, "RECTANGLE", "Front", at(20.0, 20.0, 50.0, 50.0, fill(0x1971c2)));

    tile(&mut f, 800, "Boolean");
    let square_with_hole = f.blob(commands(&[
        ('M', &[0.0, 0.0]), ('L', &[100.0, 0.0]), ('L', &[100.0, 100.0]), ('L', &[0.0, 100.0]), ('Z', &[]),
        ('M', &[30.0, 50.0]), ('C', &[30.0, 61.05, 38.95, 70.0, 50.0, 70.0]), ('C', &[61.05, 70.0, 70.0, 61.05, 70.0, 50.0]),
        ('C', &[70.0, 38.95, 61.05, 30.0, 50.0, 30.0]), ('C', &[38.95, 30.0, 30.0, 38.95, 30.0, 50.0]), ('Z', &[]),
    ]));
    f.add(801, 800, "BOOLEAN_OPERATION", "Square minus circle", at(50.0, 50.0, 100.0, 100.0, with(fill(0x0b7285), json!({
        "booleanOperation": "SUBTRACT", "fillGeometry": [{ "windingRule": "NONZERO", "commandsBlob": square_with_hole, "styleID": 0 }]
    }))));
    f.add(802, 801, "RECTANGLE", "Square", at(0.0, 0.0, 100.0, 100.0, fill(0x0b7285)));
    f.add(803, 801, "ELLIPSE", "Hole", at(30.0, 30.0, 40.0, 40.0, fill(0x0b7285)));

    tile(&mut f, 900, "Vectors");
    let wave = f.blob(network(&[(0, 0.0, 30.0), (0, 80.0, 30.0), (0, 160.0, 30.0)], &[(0, [30.0, -50.0], 1, [-30.0, 50.0]), (1, [30.0, -50.0], 2, [-30.0, 50.0])], &[]));
    f.add(901, 900, "VECTOR", "Wave", at(20.0, 10.0, 160.0, 60.0, with(stroke(0x5f3dc4, 4.0, "CENTER"), json!({ "strokeCap": "ARROW_LINES", "vectorData": { "vectorNetworkBlob": wave, "normalizedSize": { "x": 160, "y": 60 } } }))));
    // Two triangles, one with its own color, stored at half the size.
    let kite = f.blob(network(
        &[(0, 0.0, 20.0), (0, 40.0, 0.0), (0, 40.0, 40.0), (0, 80.0, 20.0)],
        &[(0, [0.0; 2], 1, [0.0; 2]), (1, [0.0; 2], 2, [0.0; 2]), (2, [0.0; 2], 0, [0.0; 2]), (1, [0.0; 2], 3, [0.0; 2]), (3, [0.0; 2], 2, [0.0; 2])],
        &[(0, &[&[0, 1, 2]]), (1, &[&[3, 4, 1]])],
    ));
    f.add(902, 900, "VECTOR", "Kite", at(20.0, 90.0, 160.0, 80.0, with(fill(0xf59f00), json!({ "vectorData": {
        "vectorNetworkBlob": kite, "normalizedSize": { "x": 80, "y": 40 }, "styleOverrideTable": [{ "styleID": 1, "fillPaints": [solid(0xd6336c)] }]
    } }))));

    tile(&mut f, 1000, "Lines and stars");
    f.add(1001, 1000, "STAR", "Star", at(16.0, 16.0, 76.0, 76.0, with(fill(0xf59f00), json!({ "count": 5, "starInnerScale": 0.382 }))));
    f.add(1002, 1000, "REGULAR_POLYGON", "Hexagon", at(108.0, 16.0, 76.0, 76.0, with(fill(0x1098ad), json!({ "count": 6 }))));
    f.add(1003, 1000, "LINE", "Arrow", turned(20.0, 180.0, 170.0, 0.0, -25.0, with(stroke(0x212529, 3.0, "CENTER"), json!({ "strokeCap": "NONE" }))));
    f.add(1004, 1000, "LINE", "Level line", at(20.0, 186.0, 160.0, 0.0, with(stroke(0xadb5bd, 2.0, "CENTER"), json!({ "dashPattern": [4, 4] }))));

    tile(&mut f, 1100, "Effects");
    f.add(1101, 1100, "ROUNDED_RECTANGLE", "Drop shadow", at(20.0, 20.0, 68.0, 68.0, with(fill(0xffffff), json!({ "cornerRadius": 8, "effects": [shadow("DROP_SHADOW", 6.0, 12.0, 0.4)] }))));
    f.add(1102, 1100, "ROUNDED_RECTANGLE", "Inner shadow", at(112.0, 20.0, 68.0, 68.0, with(fill(0xffe066), json!({ "cornerRadius": 8, "effects": [shadow("INNER_SHADOW", 6.0, 10.0, 0.5)] }))));
    f.add(1103, 1100, "ELLIPSE", "Blurred", at(20.0, 112.0, 68.0, 68.0, with(fill(0xe03131), json!({ "effects": [{ "type": "FOREGROUND_BLUR", "radius": 10, "visible": true }] }))));
    f.add(1104, 1100, "ROUNDED_RECTANGLE", "Glass", at(70.0, 130.0, 100.0, 40.0, with(json!({ "fillPaints": [with(solid(0x74c0fc), json!({ "opacity": 0.3 }))] }), json!({ "cornerRadius": 8, "effects": [{ "type": "BACKGROUND_BLUR", "radius": 12, "visible": true }] }))));

    tile(&mut f, 1200, "Blending");
    f.add(1201, 1200, "RECTANGLE", "Below", at(30.0, 30.0, 100.0, 100.0, fill(0xffd43b)));
    f.add(1202, 1200, "RECTANGLE", "Multiply", at(70.0, 70.0, 100.0, 100.0, with(fill(0x4dabf7), json!({ "blendMode": "MULTIPLY" }))));

    f.add(1300, 1, "SECTION", "Section", at(0.0, 660.0, 420.0, 200.0, fill(0xe5dbff)));
    f.add(1301, 1300, "FRAME", "Clipped", at(20.0, 40.0, 150.0, 140.0, frame(0xffffff)));
    f.add(1302, 1301, "ELLIPSE", "Cut off", at(80.0, 70.0, 120.0, 120.0, fill(0x7048e8)));
    f.add(1303, 1300, "FRAME", "Not clipped", at(210.0, 40.0, 120.0, 100.0, with(frame(0xffffff), json!({ "frameMaskDisabled": true }))));
    f.add(1304, 1303, "ELLIPSE", "Sticks out", at(80.0, 50.0, 70.0, 70.0, fill(0x2f9e44)));
    f.add(1305, 1300, "SLICE", "Slice", at(0.0, 0.0, 10.0, 10.0, json!({})));
    let pixels = json!({ "horizontalConstraint": "MAX", "verticalConstraint": "STRETCH" });
    f.add(1306, 1303, "RECTANGLE", "Pinned", at(90.0, 10.0, 20.0, 30.0, with(fill(0xe03131), pixels)));
    f
}

pub fn texts() -> Fig {
    let mut f = Fig::new("Texts");
    f.page(1, "Text", json!({ "backgroundColor": rgba(0xffffff, 1.0) }));
    let runs = [
        ("Regular, ", json!({})),
        ("bold", json!({ "fontName": font("Inter", "Bold") })),
        (" and ", json!({})),
        ("red \u{1f600} italic", json!({ "fontName": font("Inter", "Italic"), "fillPaints": [solid(0xe03131)] })),
        (".\nSecond paragraph, ", json!({})),
        ("larger", json!({ "fontSize": 28 })),
    ];
    let base = |size: f64| write("x", "Inter", "Regular", size, 0x212529);
    f.add(10, 1, "TEXT", "Styled", at(0.0, 0.0, 420.0, 70.0, with(base(18.0), json!({ "textData": text_data(&runs), "textAutoResize": "HEIGHT" }))));
    let spaced = json!({ "textCase": "UPPER", "letterSpacing": { "value": 10, "units": "PERCENT" }, "textDecoration": "UNDERLINE" });
    f.add(11, 1, "TEXT", "Upper", at(0.0, 90.0, 300.0, 22.0, with(write("Upper and spaced", "Roboto", "Medium", 16.0, 0x1971c2), spaced)));
    let centered = json!({ "textAutoResize": "NONE", "textAlignHorizontal": "CENTER", "textAlignVertical": "CENTER", "lineHeight": { "value": 32, "units": "PIXELS" } });
    f.add(12, 1, "RECTANGLE", "Text box", at(0.0, 130.0, 240.0, 120.0, fill(0xf1f3f5)));
    f.add(13, 1, "TEXT", "Centered", at(0.0, 130.0, 240.0, 120.0, with(write("Centered in\nits box", "Inter", "Semi Bold", 20.0, 0x212529), centered)));
    let mut list = text_data(&[("First\nSecond\nNested\nThird", json!({}))]);
    let line = |level: i32, first: bool| json!({ "lineType": "ORDERED_LIST", "indentationLevel": level, "isFirstLineOfList": first });
    list["lines"] = json!([line(1, true), line(1, false), line(2, true), line(1, false)]);
    f.add(14, 1, "TEXT", "List", at(270.0, 130.0, 150.0, 90.0, with(base(16.0), json!({ "textData": list }))));
    f.add(15, 1, "TEXT", "Company font", at(0.0, 270.0, 300.0, 24.0, write("A font of this company", "Company Sans", "Medium", 18.0, 0x212529)));
    let right = json!({ "textAutoResize": "NONE", "textAlignHorizontal": "RIGHT", "textTruncation": "ENDING" });
    f.add(16, 1, "TEXT", "Right", at(0.0, 310.0, 420.0, 24.0, with(write("To the right", "Playfair Display", "Bold Italic", 20.0, 0x5f3dc4), right)));
    let mut turned_text = turned(470.0, 0.0, 200.0, 24.0, 90.0, write("Down the side", "Inter", "Regular", 18.0, 0x2f9e44));
    turned_text["fillPaints"] = json!([gradient("GRADIENT_LINEAR", RIGHT, &[(0xe03131, 1.0, 0.0), (0x1971c2, 1.0, 1.0)])]);
    f.add(17, 1, "TEXT", "Turned", turned_text);
    f
}

fn stack(mode: &str, gap: f64, pad: [f64; 4]) -> Json {
    let [top, right, bottom, left] = pad;
    json!({
        "stackMode": mode, "stackSpacing": gap, "stackVerticalPadding": top, "stackPaddingRight": right,
        "stackPaddingBottom": bottom, "stackHorizontalPadding": left, "stackPrimarySizing": "FIXED", "stackCounterSizing": "FIXED",
    })
}

pub fn layouts() -> Fig {
    let mut f = Fig::new("Layouts");
    f.page(1, "Layout", json!({}));
    let block = |f: &mut Fig, id: u32, parent: u32, x: f64, y: f64, w: f64, h: f64, more: Json| {
        const COLORS: [u32; 5] = [0xe03131, 0x1971c2, 0x2f9e44, 0xf08c00, 0x7048e8];
        f.add(id, parent, "RECTANGLE", &format!("Block {id}"), at(x, y, w, h, with(fill(COLORS[id as usize % 5]), more)));
    };

    f.add(100, 1, "FRAME", "Row", at(0.0, 0.0, 300.0, 100.0, with(frame(0xffffff), stack("HORIZONTAL", 10.0, [20.0, 30.0, 20.0, 15.0]))));
    f.edit(100, json!({ "stackCounterAlignItems": "CENTER" }));
    block(&mut f, 101, 100, 15.0, 30.0, 40.0, 40.0, json!({}));
    block(&mut f, 102, 100, 65.0, 20.0, 155.0, 60.0, json!({ "stackChildPrimaryGrow": 1, "stackChildAlignSelf": "STRETCH" }));
    block(&mut f, 103, 100, 230.0, 35.0, 40.0, 30.0, json!({}));
    block(&mut f, 104, 100, 280.0, 0.0, 20.0, 20.0, json!({ "stackPositioning": "ABSOLUTE", "horizontalConstraint": "MAX" }));

    f.add(200, 1, "FRAME", "Column", at(320.0, 0.0, 120.0, 230.0, with(frame(0xffffff), stack("VERTICAL", 8.0, [10.0; 4]))));
    f.edit(200, json!({ "stackCounterAlignItems": "MAX", "stackPrimarySizing": "RESIZE_TO_FIT_WITH_IMPLICIT_SIZE" }));
    block(&mut f, 201, 200, 70.0, 10.0, 40.0, 60.0, json!({}));
    block(&mut f, 202, 200, 10.0, 78.0, 100.0, 60.0, json!({ "stackChildAlignSelf": "STRETCH" }));
    block(&mut f, 203, 200, 50.0, 146.0, 60.0, 74.0, json!({ "minSize": { "value": { "x": 40, "y": 20 } }, "maxSize": { "value": { "x": 200, "y": 0 } } }));

    f.add(300, 1, "FRAME", "Wrap", at(460.0, 0.0, 200.0, 130.0, with(frame(0xffffff), stack("HORIZONTAL", 10.0, [10.0; 4]))));
    f.edit(300, json!({ "stackWrap": "WRAP", "stackCounterSpacing": 20, "stackCounterSizing": "RESIZE_TO_FIT_WITH_IMPLICIT_SIZE" }));
    for i in 0..5 {
        let (column, row) = (f64::from(i % 3), f64::from(i / 3));
        block(&mut f, 301 + i, 300, 10.0 + column * 60.0, 10.0 + row * 65.0, 50.0, 45.0, json!({}));
    }

    f.add(400, 1, "FRAME", "Space between", at(0.0, 120.0, 300.0, 60.0, with(frame(0xffffff), stack("HORIZONTAL", 5.0, [10.0; 4]))));
    f.edit(400, json!({ "stackPrimaryAlignItems": "SPACE_BETWEEN" }));
    block(&mut f, 401, 400, 10.0, 10.0, 40.0, 40.0, json!({}));
    block(&mut f, 402, 400, 130.0, 10.0, 40.0, 40.0, json!({}));
    block(&mut f, 403, 400, 250.0, 10.0, 40.0, 40.0, json!({}));

    f.add(500, 1, "FRAME", "First on top", at(0.0, 200.0, 120.0, 60.0, with(frame(0xffffff), stack("HORIZONTAL", 0.0, [10.0; 4]))));
    f.edit(500, json!({ "stackReverseZIndex": true }));
    block(&mut f, 501, 500, 10.0, 10.0, 40.0, 40.0, json!({}));
    block(&mut f, 502, 500, 50.0, 10.0, 40.0, 40.0, json!({}));

    let id = |n: u32| g(9000 + n);
    let order = |ids: &[u32]| json!({ "entries": ids.iter().enumerate().map(|(i, n)| json!({ "id": id(*n), "position": format!("{i}") })).collect::<Vec<_>>() });
    let track = |n: u32, kind: &str, value: f64| json!({ "id": id(n), "trackSize": { "minSizing": { "type": kind, "value": value }, "maxSizing": { "type": kind, "value": value } } });
    f.add(600, 1, "FRAME", "Grid", at(0.0, 280.0, 320.0, 170.0, with(frame(0xffffff), stack("GRID", 0.0, [10.0; 4]))));
    f.edit(600, json!({
        "gridRowGap": 10, "gridColumnGap": 10, "gridRows": order(&[1, 2]), "gridColumns": order(&[3, 4, 5]),
        "gridRowsSizing": { "entries": [track(1, "FIXED", 60.0), track(2, "FLEX", 1.0)] },
        "gridColumnsSizing": { "entries": [track(3, "FIXED", 80.0), track(4, "FLEX", 1.0), track(5, "FLEX", 1.0)] },
    }));
    let cell = |row: u32, column: u32, spans: [u32; 2]| json!({ "gridRowAnchor": id(row), "gridColumnAnchor": id(column), "gridRowSpan": spans[0], "gridColumnSpan": spans[1] });
    block(&mut f, 601, 600, 10.0, 10.0, 80.0, 60.0, cell(1, 3, [1, 1]));
    block(&mut f, 602, 600, 100.0, 10.0, 210.0, 60.0, cell(1, 4, [1, 2]));
    block(&mut f, 603, 600, 10.0, 80.0, 40.0, 40.0, cell(2, 3, [1, 1]));
    block(&mut f, 604, 600, 270.0, 120.0, 40.0, 40.0, with(cell(2, 5, [1, 1]), json!({ "gridChildHorizontalAlign": "MAX", "gridChildVerticalAlign": "MAX" })));
    f
}

fn alias(variable: u32) -> Json {
    json!({ "value": { "alias": { "guid": g(variable) } } })
}

fn bind(fields: &[(&str, u32)]) -> Json {
    let entry = |(field, variable): &(&str, u32)| json!({ "variableField": field, "variableData": alias(*variable) });
    json!({ "variableConsumptionMap": { "entries": fields.iter().map(entry).collect::<Vec<_>>() } })
}

fn bound(hex: u32, variable: u32) -> Json {
    json!({ "fillPaints": [with(solid(hex), json!({ "colorVar": alias(variable) }))] })
}

/// Variables, styles, local components, variants, and instances with many kinds of overrides.
pub fn design_system() -> Fig {
    let mut f = Fig::new("Design system");
    f.page(1, "Components", json!({}));
    f.page(2, "Screens", json!({}));
    f.page(3, "Internal only canvas", json!({ "internalOnly": true, "visible": false }));

    let set = |f: &mut Fig, id: u32, name: &str, modes: &[(u32, &str)]| {
        let modes: Vec<_> = modes.iter().enumerate().map(|(i, (m, n))| json!({ "id": g(*m), "name": n, "sortPosition": format!("{i}") })).collect();
        f.add(id, 3, "VARIABLE_SET", name, json!({ "key": format!("set{id}"), "variableSetModes": modes }));
    };
    set(&mut f, 2000, "Primitives", &[(2001, "Value")]);
    set(&mut f, 2010, "Theme", &[(2011, "Light"), (2012, "Dark")]);
    let variable = |f: &mut Fig, id: u32, set: u32, name: &str, kind: &str, scopes: &[&str], values: &[(u32, Json)]| {
        let entries: Vec<_> = values.iter().map(|(m, v)| json!({ "modeID": g(*m), "variableData": { "value": v } })).collect();
        f.add(id, 3, "VARIABLE", name, json!({
            "key": format!("var{id}"), "variableSetID": { "guid": g(set) }, "variableResolvedType": kind,
            "variableScopes": scopes, "variableDataValues": { "entries": entries },
        }));
    };
    let color = |hex: u32| json!({ "colorValue": rgba(hex, 1.0) });
    let number = |n: f64| json!({ "floatValue": n });
    let to = |id: u32| json!({ "alias": { "guid": g(id) } });
    variable(&mut f, 2101, 2000, "blue/500", "COLOR", &["ALL_SCOPES"], &[(2001, color(0x228be6))]);
    variable(&mut f, 2102, 2000, "blue/200", "COLOR", &["ALL_SCOPES"], &[(2001, color(0xa5d8ff))]);
    variable(&mut f, 2103, 2000, "radius", "FLOAT", &["CORNER_RADIUS"], &[(2001, number(8.0))]);
    variable(&mut f, 2104, 2000, "space", "FLOAT", &["ALL_SCOPES"], &[(2001, number(12.0))]);
    variable(&mut f, 2105, 2000, "enabled", "BOOLEAN", &["ALL_SCOPES"], &[(2001, json!({ "boolValue": true }))]);
    variable(&mut f, 2111, 2010, "surface", "COLOR", &["ALL_SCOPES"], &[(2011, color(0xffffff)), (2012, color(0x212529))]);
    variable(&mut f, 2112, 2010, "accent", "COLOR", &["ALL_SCOPES"], &[(2011, to(2101)), (2012, to(2102))]);

    f.add(2201, 3, "RECTANGLE", "Brand/Danger", with(fill(0xe03131), json!({ "styleType": "FILL", "key": "style-danger" })));
    let heading = json!({ "fontName": font("Inter", "Bold"), "fontSize": 24, "lineHeight": { "value": 1.25, "units": "RAW" }, "letterSpacing": { "value": -1, "units": "PERCENT" } });
    f.add(2202, 3, "TEXT", "Heading/H2", with(heading.clone(), json!({ "styleType": "TEXT", "key": "style-h2", "textData": text_data(&[("Ag", json!({}))]) })));
    f.add(2203, 3, "RECTANGLE", "Elevation/Card", json!({ "styleType": "EFFECT", "key": "style-card", "effects": [shadow("DROP_SHADOW", 4.0, 12.0, 0.25)] }));

    // Icons, two of them to swap.
    f.add(100, 1, "SYMBOL", "Icon/Dot", at(0.0, 0.0, 16.0, 16.0, with(frame(0xffffff), json!({ "componentKey": "icon-dot", "fillPaints": [] }))));
    f.add(101, 100, "ELLIPSE", "Glyph", at(2.0, 2.0, 12.0, 12.0, fill(0xffffff)));
    f.add(110, 1, "SYMBOL", "Icon/Square", at(30.0, 0.0, 16.0, 16.0, with(frame(0xffffff), json!({ "componentKey": "icon-square", "fillPaints": [] }))));
    f.add(111, 110, "RECTANGLE", "Glyph", at(3.0, 3.0, 10.0, 10.0, fill(0xffffff)));

    // Button with two variants, a text, a visibility and a swap property.
    let props = json!([
        { "id": g(3001), "name": "Label", "type": "TEXT" }, { "id": g(3002), "name": "Show icon", "type": "BOOL" },
        { "id": g(3003), "name": "Icon", "type": "INSTANCE_SWAP" },
    ]);
    f.add(200, 1, "FRAME", "Button", at(0.0, 40.0, 140.0, 120.0, json!({
        "isStateGroup": true, "componentPropDefs": props, "frameMaskDisabled": false, "resizeToFit": false,
        "stateGroupPropertyValueOrders": [{ "property": "Type" }], "strokePaints": [solid(0x9775fa)], "strokeWeight": 1, "strokeAlign": "INSIDE",
    })));
    for (i, (name, hex)) in [("Type=Primary", 0x228be6), ("Type=Danger", 0xe03131)].into_iter().enumerate() {
        let id = 210 + 10 * i as u32;
        let look = if i == 0 { bound(hex, 2112) } else { with(fill(hex), json!({ "styleIdForFill": { "guid": g(2201) } })) };
        f.add(id, 200, "SYMBOL", name, at(20.0, 20.0 + 48.0 * i as f64, 100.0, 36.0, with(with(look, stack("HORIZONTAL", 8.0, [10.0, 12.0, 10.0, 12.0])), json!({
            "componentKey": format!("button-{i}"), "cornerRadius": 8, "stackCounterAlignItems": "CENTER", "stackPrimaryAlignItems": "CENTER",
            "frameMaskDisabled": false, "resizeToFit": false,
        }))));
        f.edit(id, bind(&[("CORNER_RADIUS", 2103)]));
        let reference = |field: &str, id: u32| json!({ "defID": g(id), "componentPropNodeField": field });
        f.add(id + 1, id, "INSTANCE", "Icon", at(12.0, 10.0, 16.0, 16.0, json!({
            "symbolData": { "symbolID": g(100) }, "componentPropRefs": [reference("VISIBLE", 3002), reference("OVERRIDDEN_SYMBOL_ID", 3003)],
        })));
        f.add(id + 2, id, "TEXT", "Label", at(36.0, 9.0, 47.0, 17.0, with(write("Button", "Inter", "Medium", 14.0, 0xffffff), json!({ "componentPropRefs": [reference("TEXT_DATA", 3001)] }))));
    }

    // A card that contains a button.
    f.add(300, 1, "SYMBOL", "Card", at(200.0, 40.0, 240.0, 140.0, with(bound(0xffffff, 2111), json!({
        "componentKey": "card", "cornerRadius": 12, "styleIdForEffect": { "guid": g(2203) }, "effects": [shadow("DROP_SHADOW", 4.0, 12.0, 0.25)],
        "frameMaskDisabled": false, "resizeToFit": false,
    }))));
    f.add(301, 300, "TEXT", "Title", at(16.0, 16.0, 120.0, 30.0, with(with(write("Card title", "Inter", "Bold", 24.0, 0x212529), heading), json!({ "styleIdForText": { "guid": g(2202) } }))));
    f.add(302, 300, "INSTANCE", "Action", at(16.0, 88.0, 100.0, 36.0, json!({ "symbolData": { "symbolID": g(210) } })));

    // The second page uses them.
    f.add(400, 2, "FRAME", "Screen", at(0.0, 0.0, 560.0, 420.0, frame(0xf1f3f5)));
    f.add(401, 400, "INSTANCE", "Card", at(20.0, 20.0, 240.0, 140.0, json!({ "symbolData": { "symbolID": g(300) } })));
    f.add(402, 400, "INSTANCE", "Changed card", at(280.0, 20.0, 260.0, 160.0, json!({
        "symbolData": { "symbolID": g(300), "symbolOverrides": [
            { "guidPath": { "guids": [g(301)] }, "textData": text_data(&[("Other title", json!({}))]) },
            { "guidPath": { "guids": [g(302)] }, "overriddenSymbolID": g(220) },
            { "guidPath": { "guids": [g(302), g(222)] }, "textData": text_data(&[("Delete", json!({}))]) },
        ] },
        "derivedSymbolData": [{ "guidPath": { "guids": [g(302)] }, "transform": { "m00": 1, "m01": 0, "m02": 16, "m10": 0, "m11": 1, "m12": 108 } }],
        "fillPaints": [solid(0xfff9db)],
    })));
    let text = |t: &str| json!({ "textValue": { "characters": t } });
    f.add(403, 400, "INSTANCE", "No icon", at(20.0, 200.0, 74.0, 36.0, json!({
        "symbolData": { "symbolID": g(210) },
        "componentPropAssignments": [{ "defID": g(3001), "value": text("Plain") }, { "defID": g(3002), "value": { "boolValue": false } }],
        "derivedSymbolData": [{ "guidPath": { "guids": [g(212)] }, "transform": { "m00": 1, "m01": 0, "m02": 12, "m10": 0, "m11": 1, "m12": 9 }, "size": { "x": 36, "y": 17 } }],
    })));
    f.add(404, 400, "INSTANCE", "Other icon", at(120.0, 200.0, 100.0, 36.0, json!({
        "symbolData": { "symbolID": g(210) }, "componentPropAssignments": [{ "defID": g(3003), "value": { "guidValue": g(110) } }],
    })));
    f.add(405, 400, "INSTANCE", "Twice as large", at(20.0, 260.0, 200.0, 72.0, json!({ "symbolData": { "symbolID": g(220), "uniformScaleFactor": 2 } })));
    let dark = json!({ "variableModeBySetMap": { "entries": [{ "variableSetID": { "guid": g(2010) }, "variableModeID": g(2012) }] } });
    f.add(406, 400, "FRAME", "Dark area", at(280.0, 200.0, 260.0, 180.0, with(bound(0x212529, 2111), dark)));
    f.edit(406, json!({ "frameMaskDisabled": false }));
    f.add(407, 406, "INSTANCE", "Card in the dark", at(10.0, 20.0, 240.0, 140.0, json!({ "symbolData": { "symbolID": g(300) } })));
    f.add(408, 400, "INSTANCE", "Quarter turn", turned(260.0, 350.0, 100.0, 36.0, 90.0, json!({ "symbolData": { "symbolID": g(210) } })));
    f
}

const LIBRARY_KEY: &str = "LibraryFileKey000000";

/// The components of the library. In the file that uses them they have other ids, and
/// `overrideKey` keeps the original ones.
fn library_parts(f: &mut Fig, page: u32, shift: u32, copy: bool) {
    let mark = |id: u32, key: &str| {
        let mut out = json!({ "overrideKey": g(id) });
        if !key.is_empty() {
            merge(&mut out, json!({ "componentKey": key, "sharedSymbolVersion": "1:2" }));
            if copy {
                merge(&mut out, json!({ "sourceLibraryKey": LIBRARY_KEY }));
            }
        }
        out
    };
    f.add(shift + 10, page, "SYMBOL", "Avatar", at(0.0, 0.0, 48.0, 48.0, with(with(frame(0xffd8a8), json!({ "cornerRadius": 24 })), mark(10, "avatar"))));
    f.add(shift + 11, shift + 10, "TEXT", "Initials", at(12.0, 14.0, 24.0, 20.0, with(write("AB", "Inter", "Bold", 16.0, 0xd9480f), mark(11, ""))));
    let set = json!({ "isStateGroup": true, "frameMaskDisabled": false, "strokePaints": [solid(0x9775fa)], "strokeWeight": 1 });
    f.add(shift + 20, page, "FRAME", "Badge", at(80.0, 0.0, 120.0, 90.0, with(set, mark(20, ""))));
    for (i, (name, hex)) in [("State=New", 0x2f9e44), ("State=Old", 0x868e96)].into_iter().enumerate() {
        let id = 30 + 10 * i as u32;
        let look = with(frame(hex), json!({ "cornerRadius": 10 }));
        f.add(shift + id, shift + 20, "SYMBOL", name, at(20.0, 20.0 + 30.0 * i as f64, 60.0, 20.0, with(look, mark(id, &format!("badge-{i}")))));
        f.add(shift + id + 1, shift + id, "TEXT", "Word", at(16.0, 3.0, 28.0, 15.0, with(write("New", "Inter", "Medium", 12.0, 0xffffff), mark(id + 1, ""))));
    }
    f.add(shift + 50, page, "SYMBOL", "Profile", at(0.0, 120.0, 220.0, 72.0, with(with(frame(0xffffff), json!({ "cornerRadius": 8 })), mark(50, "profile"))));
    f.add(shift + 51, shift + 50, "INSTANCE", "Picture", at(12.0, 12.0, 48.0, 48.0, with(json!({ "symbolData": { "symbolID": g(shift + 10) } }), mark(51, ""))));
    f.add(shift + 52, shift + 50, "TEXT", "Name", at(72.0, 14.0, 90.0, 20.0, with(write("Ada Lovelace", "Inter", "Medium", 16.0, 0x212529), mark(52, ""))));
    f.add(shift + 53, shift + 50, "INSTANCE", "Status", at(72.0, 40.0, 60.0, 20.0, with(json!({ "symbolData": { "symbolID": g(shift + 30) } }), mark(53, ""))));
    let source = if copy { json!({ "sourceLibraryKey": LIBRARY_KEY }) } else { json!({}) };
    f.add(shift + 60, 3, "RECTANGLE", "Library/Accent", with(with(fill(0x7048e8), json!({ "styleType": "FILL", "key": "library-accent" })), source));
}

pub fn library() -> Fig {
    let mut f = Fig::new("Team library");
    f.page(1, "Library", json!({}));
    f.page(3, "Internal only canvas", json!({ "internalOnly": true }));
    library_parts(&mut f, 1, 0, false);
    f
}

/// The consumer after an update of the library: one instance still uses an older version, which has
/// one layer more, and there is an older version of the style.
pub fn outdated_consumer() -> Fig {
    let mut f = consumer();
    let copy = |id: u32| json!({ "overrideKey": g(id), "sourceLibraryKey": LIBRARY_KEY });
    let mark = with(copy(10), json!({ "componentKey": "avatar", "sharedSymbolVersion": "1:1" }));
    f.add(2010, 3, "SYMBOL", "Avatar", at(300.0, 0.0, 48.0, 48.0, with(frame(0xb2f2bb), mark)));
    f.add(2011, 2010, "TEXT", "Initials", at(12.0, 14.0, 24.0, 20.0, with(write("AB", "Inter", "Bold", 16.0, 0xd9480f), copy(11))));
    f.add(2012, 2010, "ELLIPSE", "Online", at(36.0, 36.0, 12.0, 12.0, with(fill(0x2f9e44), copy(12))));
    let style = with(copy(60), json!({ "styleType": "FILL", "key": "library-accent" }));
    f.add(2060, 3, "RECTANGLE", "Library/Accent", with(fill(0x5f3dc4), style));
    f.add(110, 1, "INSTANCE", "New avatar", at(0.0, 300.0, 48.0, 48.0, json!({ "symbolData": { "symbolID": g(1010) } })));
    f.add(111, 1, "INSTANCE", "Old avatar", at(60.0, 300.0, 48.0, 48.0, json!({ "symbolData": { "symbolID": g(2010) } })));
    f.add(112, 1, "RECTANGLE", "New accent", at(120.0, 300.0, 48.0, 48.0, with(fill(0x7048e8), json!({ "styleIdForFill": { "guid": g(1060) } }))));
    f.add(113, 1, "RECTANGLE", "Old accent", at(180.0, 300.0, 48.0, 48.0, with(fill(0x5f3dc4), json!({ "styleIdForFill": { "guid": g(2060) } }))));
    f
}

pub fn consumer() -> Fig {
    let mut f = Fig::new("Product screens");
    f.page(1, "Screens", json!({}));
    f.page(3, "Internal only canvas", json!({ "internalOnly": true }));
    library_parts(&mut f, 3, 1000, true);
    f.add(100, 1, "FRAME", "Team", at(0.0, 0.0, 500.0, 260.0, frame(0xe7f5ff)));
    f.add(101, 100, "INSTANCE", "Profile", at(20.0, 20.0, 220.0, 72.0, json!({ "symbolData": { "symbolID": g(1050) } })));
    f.add(102, 100, "INSTANCE", "Grace", at(260.0, 20.0, 220.0, 72.0, json!({ "symbolData": { "symbolID": g(1050), "symbolOverrides": [
        { "guidPath": { "guids": [g(52)] }, "textData": text_data(&[("Grace Hopper", json!({}))]) },
        { "guidPath": { "guids": [g(51), g(11)] }, "textData": text_data(&[("GH", json!({}))]) },
        { "guidPath": { "guids": [g(51)] }, "fillPaints": [solid(0xb2f2bb)] },
        { "guidPath": { "guids": [g(53)] }, "overriddenSymbolID": g(1040) },
    ] } })));
    f.add(103, 100, "INSTANCE", "Badge", at(20.0, 120.0, 60.0, 20.0, json!({ "symbolData": { "symbolID": g(1040) } })));
    f.add(104, 100, "INSTANCE", "Lost button", at(20.0, 160.0, 120.0, 40.0, json!({ "symbolData": { "symbolID": { "sessionID": 77, "localID": 5 } } })));
    f.add(105, 100, "RECTANGLE", "Accent", at(260.0, 120.0, 100.0, 40.0, with(fill(0x7048e8), json!({ "styleIdForFill": { "assetRef": { "key": "library-accent", "version": "1:1" } } }))));
    f
}

/// Layers as Figma saves them after a style was applied: they keep their old looks next to the link, and instances
/// store nothing but the link.
pub fn styled() -> Fig {
    let mut f = Fig::new("Styles");
    f.page(1, "Page", json!({}));
    f.page(3, "Internal only canvas", json!({ "internalOnly": true, "visible": false }));
    let style = |f: &mut Fig, id: u32, kind: &str, name: &str, key: &str, version: &str, look: Json| {
        let node = if kind == "TEXT" { "TEXT" } else { "RECTANGLE" };
        f.add(id, 3, node, name, with(look, json!({ "styleType": kind, "key": key, "version": version })));
    };
    let title = json!({ "lineHeight": { "value": 30, "units": "PIXELS" }, "letterSpacing": { "value": 5, "units": "PERCENT" }, "textCase": "UPPER" });
    style(&mut f, 100, "TEXT", "Title", "title", "1:1", with(write("Ag", "Geist", "SemiBold", 24.0, 0), title));
    let quote = with(write("Ag", "Playfair Display", "Italic", 16.0, 0), json!({ "textDecoration": "STRIKETHROUGH" }));
    style(&mut f, 101, "TEXT", "Quote", "quote", "1:1", quote);
    style(&mut f, 102, "FILL", "Gold", "gold", "1:2", fill(0xffc700));
    style(&mut f, 103, "FILL", "Ink", "ink", "1:1", fill(0x101840));
    style(&mut f, 104, "EFFECT", "Raised", "raised", "1:1", json!({ "effects": [shadow("DROP_SHADOW", 4.0, 12.0, 0.25)] }));
    style(&mut f, 105, "FILL", "Gold", "gold", "1:1", fill(0xffe066));
    let to = |id: u32| json!({ "guid": g(id) });
    let nothing = json!({ "guid": { "sessionID": u32::MAX, "localID": u32::MAX } });

    let mut data = text_data(&[
        ("Plain ", json!({})),
        ("quoted ", json!({ "styleIdForText": to(101) })),
        ("loose ", json!({ "fontName": font("Roboto", "Bold"), "fontSize": 10, "styleIdForText": nothing })),
        ("bold", json!({ "fontName": font("Inter", "Bold"), "isOverrideOverTextStyle": true, "semanticWeight": "BOLD", "textDecoration": "NONE" })),
    ]);
    let bold = json!({ "fontName": font("Inter", "Bold"), "isOverrideOverTextStyle": true, "semanticWeight": "BOLD" });
    let same_font = json!({ "fontSize": 10, "styleIdForText": nothing });
    let more = text_data(&[("struck ", bold), ("detached", same_font)]);
    let only_link = json!({ "textData": more, "fontName": font("Lato", "Regular"), "fontSize": 12, "styleIdForText": to(101) });
    f.add(14, 1, "TEXT", "Only a link", at(0.0, 240.0, 300.0, 30.0, only_link));
    data["fontMetaData"] = json!([{ "key": font("Playfair Display", "Italic"), "fontLineHeight": 1.5, "fontStyle": "ITALIC", "fontWeight": 400 }]);
    let links = json!({ "textData": data, "textDecoration": "UNDERLINE", "styleIdForText": to(100), "styleIdForFill": to(103) });
    f.add(10, 1, "TEXT", "Heading", at(0.0, 0.0, 300.0, 30.0, with(write("", "Inter", "Regular", 12.0, 0xffffff), links)));

    let old = with(fill(0xffffff), json!({ "strokePaints": [solid(0xffffff)], "strokeWeight": 2 }));
    let gold = json!({ "assetRef": { "key": "gold", "version": "1:2" } });
    let links = json!({ "styleIdForFill": gold, "styleIdForStrokeFill": to(103), "styleIdForEffect": to(104) });
    f.add(11, 1, "RECTANGLE", "Box", at(0.0, 50.0, 40.0, 40.0, with(old.clone(), links.clone())));
    f.add(12, 1, "FRAME", "Not a group", at(60.0, 50.0, 40.0, 40.0, with(group(), json!({ "styleIdForFill": to(102) }))));
    f.add(13, 12, "RECTANGLE", "Inside", at(0.0, 0.0, 40.0, 40.0, fill(0x2f9e44)));

    f.add(20, 1, "SYMBOL", "Plain", at(0.0, 120.0, 40.0, 40.0, with(frame(0xffffff), json!({ "componentKey": "plain" }))));
    f.add(21, 20, "RECTANGLE", "Tip", at(10.0, 10.0, 20.0, 20.0, old));
    f.add(22, 1, "SYMBOL", "Golden", at(60.0, 120.0, 40.0, 40.0, with(frame(0xffffff), json!({ "componentKey": "golden" }))));
    f.add(23, 22, "RECTANGLE", "Tip", at(10.0, 10.0, 20.0, 20.0, with(fill(0xffffff), json!({ "styleIdForFill": to(102) }))));
    let mut instance = |id: u32, name: &str, x: f64, of: u32, tip: u32, change: Json| {
        let change = with(change, json!({ "guidPath": { "guids": [g(tip)] } }));
        f.add(id, 1, "INSTANCE", name, at(x, 180.0, 40.0, 40.0, json!({ "symbolData": { "symbolID": g(of), "symbolOverrides": [change] } })));
    };
    instance(30, "Linked", 0.0, 20, 21, links);
    instance(31, "Unlinked", 60.0, 22, 23, with(fill(0xa259ff), json!({ "styleIdForFill": nothing })));

    f.add(24, 1, "SYMBOL", "Sign", at(120.0, 120.0, 80.0, 40.0, with(frame(0xffffff), json!({ "componentKey": "sign" }))));
    f.add(25, 24, "TEXT", "Word", at(0.0, 0.0, 80.0, 30.0, with(write("Word", "Inter", "Regular", 12.0, 0), json!({ "styleIdForText": to(100) }))));
    f.add(32, 1, "INSTANCE", "Half", at(120.0, 180.0, 40.0, 20.0, json!({ "symbolData": { "symbolID": g(24), "uniformScaleFactor": 0.5 } })));

    f.add(110, 3, "VARIABLE_SET", "Sizes", json!({ "key": "sizes", "variableSetModes": [{ "id": g(111), "name": "Value", "sortPosition": "0" }] }));
    for (id, size) in [(112, 14), (113, 9)] {
        f.add(id, 3, "VARIABLE", &format!("text/{size}"), json!({
            "key": format!("size{size}"), "variableSetID": { "guid": g(110) }, "variableResolvedType": "FLOAT", "variableScopes": ["FONT_SIZE"],
            "variableDataValues": { "entries": [{ "modeID": g(111), "variableData": { "value": { "floatValue": size } } }] },
        }));
    }
    let sizes = text_data(&[("layer ", json!({})), ("own ", json!({ "fontSize": 11 })), ("other", bind(&[("FONT_SIZE", 113)]))]);
    let lines = json!({ "textData": sizes, "lineHeight": { "value": 20, "units": "PIXELS" } });
    f.add(15, 1, "TEXT", "Sizes", at(0.0, 280.0, 300.0, 30.0, with(with(write("", "Lato", "Regular", 14.0, 0), lines), bind(&[("FONT_SIZE", 112)]))));
    f
}
