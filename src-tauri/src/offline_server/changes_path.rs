// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not
// distributed with this file, You can obtain one at http://mozilla.org/MPL/2.0/. Copyright (c) KALEIDOS SUBSIDIARY SL
// Rewritten in Rust after Penpot 2.20.0, common/src/app/common/types/path.

//! Path contents and boolean shapes (`common/types/path` of Penpot 2.20.0).
//!
//! A stored content is a byte string with 28 little-endian bytes per segment: the kind (u16: 1 move-to, 2 line-to,
//! 3 curve-to, 4 close-path), two unused bytes and six f32 values c1x, c1y, c2x, c2y, x and y.
//!
//! The boolean operation is a port of the JVM version, including its quirks. `None` means that Penpot would fail too.

use std::cmp::Ordering;

use super::geom::{IDENTITY, Matrix, Point, Rect, almost_zero, center_of, close, read_points, transform_points, write_points};
use super::super::transit::Transit;

const SEGMENT_SIZE: usize = 28;
const TAG: &str = "penpot/path-data";
/// Coordinates are clamped to the range of a 32-bit integer.
const MAX_COORDINATE: f64 = 2_147_483_647.0;
const MIN_COORDINATE: f64 = -2_147_483_648.0;
/// Protects against shapes that contain themselves.
const MAX_NESTING: usize = 128;
/// Halving a curve this often reaches the precision of f64.
const MAX_SPLITS: usize = 60;
const CIRCLE: f64 = 0.551915024494;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Move,
    Line,
    Curve,
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Segment {
    kind: Kind,
    to: Point,
    c1: Point,
    c2: Point,
    /// The point before the segment. Only the boolean operation uses it.
    prev: Option<Point>,
}

type Curve = [Point; 4];

impl Segment {
    fn straight(kind: Kind, to: Point) -> Self {
        Self { kind, to, c1: Point::new(0.0, 0.0), c2: Point::new(0.0, 0.0), prev: None }
    }

    fn curve(to: Point, c1: Point, c2: Point) -> Self {
        Self { kind: Kind::Curve, to, c1, c2, prev: None }
    }

    fn point(&self) -> Option<Point> {
        (self.kind != Kind::Close).then_some(self.to)
    }

    fn line_from_prev(&self) -> Option<[Point; 2]> {
        Some([self.prev?, self.to])
    }

    fn curve_from_prev(&self) -> Option<Curve> {
        Some([self.prev?, self.to, self.c1, self.c2])
    }

    fn bounds(&self) -> Option<Rect> {
        match self.kind {
            Kind::Move => Rect::around(&[self.to]),
            Kind::Line => Rect::around(&self.line_from_prev()?),
            Kind::Curve => {
                let curve = self.curve_from_prev()?;
                let mut points = vec![curve[0], curve[1]];
                points.extend(extremities(&curve).into_iter().map(|t| curve_point(&curve, t)));
                Rect::around(&points)
            }
            Kind::Close => None,
        }
    }
}

// --- bytes

pub fn from_bytes(bytes: &[u8]) -> Vec<Segment> {
    let (chunks, _) = bytes.as_chunks::<SEGMENT_SIZE>();
    chunks
        .iter()
        .filter_map(|chunk| {
            let kind = match u16::from_le_bytes([chunk[0], chunk[1]]) {
                1 => Kind::Move,
                2 => Kind::Line,
                3 => Kind::Curve,
                4 => Kind::Close,
                _ => return None,
            };
            let value = |offset: usize| {
                let bytes = [chunk[offset], chunk[offset + 1], chunk[offset + 2], chunk[offset + 3]];
                f64::from(f32::from_le_bytes(bytes)).clamp(MIN_COORDINATE, MAX_COORDINATE)
            };
            let point = |offset: usize| Point::new(value(offset), value(offset + 4));
            let zero = Point::new(0.0, 0.0);
            let (c1, c2) = if kind == Kind::Curve { (point(4), point(12)) } else { (zero, zero) };
            Some(Segment { kind, to: point(20), c1, c2, prev: None })
        })
        .collect()
}

pub fn to_bytes(segments: &[Segment]) -> Vec<u8> {
    let mut bytes = vec![0; segments.len() * SEGMENT_SIZE];
    for (segment, chunk) in segments.iter().zip(bytes.as_chunks_mut::<SEGMENT_SIZE>().0) {
        let mut put = |offset: usize, point: Point| {
            for (offset, value) in [(offset, point.x), (offset + 4, point.y)] {
                let value = value.clamp(MIN_COORDINATE, MAX_COORDINATE) as f32;
                chunk[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
            }
        };
        let kind: u8 = match segment.kind {
            Kind::Move => 1,
            Kind::Line => 2,
            Kind::Curve => 3,
            Kind::Close => 4,
        };
        if segment.kind == Kind::Curve {
            put(4, segment.c1);
            put(12, segment.c2);
        }
        if segment.kind != Kind::Close {
            put(20, segment.to);
        }
        chunk[0] = kind;
    }
    bytes
}

/// Transforms stored bytes in place, with one rounding to f32 as in Penpot.
fn transform_bytes(bytes: &mut [u8], m: &Matrix) {
    for chunk in bytes.as_chunks_mut::<SEGMENT_SIZE>().0 {
        let offsets: &[usize] = match chunk[0] {
            1 | 2 => &[20],
            3 => &[4, 12, 20],
            _ => continue,
        };
        for &offset in offsets {
            let read = |at: usize| f32::from_le_bytes([chunk[at], chunk[at + 1], chunk[at + 2], chunk[at + 3]]);
            let point = Point::new(read(offset).into(), read(offset + 4).into()).transform(m);
            chunk[offset..offset + 4].copy_from_slice(&(point.x as f32).to_le_bytes());
            chunk[offset + 4..offset + 8].copy_from_slice(&(point.y as f32).to_le_bytes());
        }
    }
}

/// Moves the content of a path or boolean shape. Other values, such as a missing content, stay as they are.
pub fn move_content(content: &mut Transit, by: Point) {
    if by.x == 0.0 && by.y == 0.0 {
        return;
    }
    if let Transit::Tagged(_, inner) = content
        && let Transit::Bytes(bytes) = inner.as_mut()
    {
        transform_bytes(bytes, &Matrix::translation(by));
    }
}

/// Turns a content in one of its plain forms (a vector of segments) into the stored form.
pub fn pack(content: &Transit) -> Option<Transit> {
    let mut segments = Vec::new();
    for segment in content.items()? {
        let params = segment.get("params");
        let number = |key: &str| params?.get(key)?.as_f64();
        let to = || Some(Point::new(number("x")?, number("y")?));
        segments.push(match segment.get("command")?.as_name()? {
            "move-to" => Segment::straight(Kind::Move, to()?),
            "line-to" => Segment::straight(Kind::Line, to()?),
            "curve-to" => {
                let to = to()?;
                let or = |key: &str, default: f64| number(key).unwrap_or(default);
                let c1 = Point::new(or("c1x", to.x), or("c1y", to.y));
                Segment::curve(to, c1, Point::new(or("c2x", to.x), or("c2y", to.y)))
            }
            "close-path" => Segment::straight(Kind::Close, Point::new(0.0, 0.0)),
            _ => return None,
        });
    }
    Some(tagged(to_bytes(&segments)))
}

fn tagged(bytes: Vec<u8>) -> Transit {
    Transit::tagged(TAG, Transit::Bytes(bytes))
}

fn stored_bytes(shape: &Transit) -> &[u8] {
    match shape.get("content") {
        Some(Transit::Tagged(_, inner)) => inner.as_bytes().unwrap_or_default(),
        _ => &[],
    }
}

// --- extent

/// `content->selrect`.
fn content_rect(content: &[Segment]) -> Option<Rect> {
    let mut points: Vec<Point> = Vec::new();
    let mut rest = content;
    let (mut from, mut start) = (None, None);
    while !rest.is_empty() {
        // Trailing move-to segments draw nothing. One is dropped per round, as in the original.
        if let Some((last, others)) = rest.split_last()
            && last.kind == Kind::Move
        {
            rest = others;
        }
        let Some((segment, others)) = rest.split_first() else { break };
        rest = others;
        match segment.kind {
            Kind::Move => {
                points.push(segment.to);
                (from, start) = (Some(segment.to), Some(segment.to));
            }
            Kind::Close => {
                points.extend(start);
                from = start;
            }
            Kind::Line | Kind::Curve => {
                if let Some(from) = from {
                    points.extend([from, segment.to]);
                    if segment.kind == Kind::Curve {
                        let curve = [from, segment.to, segment.c1, segment.c2];
                        points.extend(extremities(&curve).into_iter().map(|t| curve_point(&curve, t)));
                    }
                }
                from = Some(segment.to);
            }
        }
    }
    if points.is_empty() {
        points = content.iter().filter_map(Segment::point).collect();
    }
    if points.is_empty() { Some(Rect::new(0.0, 0.0, 0.01, 0.01)) } else { Rect::around(&points) }
}

// --- curves

fn curve_point(curve: &Curve, t: f64) -> Point {
    let [start, end, h1, h2] = curve;
    let t2 = t * t;
    let t3 = t2 * t;
    let start_v = -t3 + 3.0 * t2 + -3.0 * t + 1.0;
    let h1_v = 3.0 * t3 + -6.0 * t2 + 3.0 * t;
    let h2_v = -3.0 * t3 + 3.0 * t2;
    let value = |f: fn(&Point) -> f64| f(start) * start_v + f(h1) * h1_v + f(h2) * h2_v + f(end) * t3;
    Point::new(value(|p| p.x), value(|p| p.y))
}

fn cubic_root(value: f64) -> f64 {
    if value > 0.0 { value.powf(1.0 / 3.0) } else { -(-value).powf(1.0 / 3.0) }
}

/// Real roots of `d·t³ + a·t² + b·t + c`.
fn roots(a: f64, b: f64, c: f64, d: f64) -> Vec<f64> {
    use std::f64::consts::PI;
    let root = (b * b - 4.0 * a * c).sqrt();
    if almost_zero(d) && almost_zero(a) && almost_zero(b) {
        return Vec::new();
    }
    if almost_zero(d) && almost_zero(a) {
        return vec![-c / b];
    }
    if almost_zero(d) {
        return vec![(-b + root) / (2.0 * a), (-b - root) / (2.0 * a)];
    }
    let (a, b, c) = (a / d, b / d, c / d);
    let p = (3.0 * b - a * a) / 3.0;
    let q = (2.0 * a * a * a + -9.0 * a * b + 27.0 * c) / 27.0;
    let (p3, q2) = (p / 3.0, q / 2.0);
    let discriminant = q2 * q2 + p3 * p3 * p3;
    if discriminant < 0.0 {
        let mp3 = -p / 3.0;
        let r = (mp3 * mp3 * mp3).sqrt();
        let phi = (-q / (2.0 * r)).clamp(-1.0, 1.0).acos();
        let t1 = 2.0 * cubic_root(r);
        let at = |angle: f64| t1 * (angle / 3.0).cos() - a / 3.0;
        return vec![at(phi), at(phi + 2.0 * PI), at(phi + 4.0 * PI)];
    }
    if almost_zero(discriminant) {
        let u1 = if q2 < 0.0 { cubic_root(-q2) } else { -cubic_root(q2) };
        return vec![2.0 * u1 - a / 3.0, -u1 - a / 3.0];
    }
    let sd = discriminant.sqrt();
    vec![cubic_root(sd - q2) - cubic_root(sd + q2) - a / 3.0]
}

/// Parameters of the extreme points of a curve.
fn extremities([start, end, h1, h2]: &Curve) -> Vec<f64> {
    let mut result = Vec::new();
    for [c0, c1, c2, c3] in [[start.x, h1.x, h2.x, end.x], [start.y, h1.y, h2.y, end.y]] {
        let a = -3.0 * c0 + 9.0 * c1 + -9.0 * c2 + 3.0 * c3;
        let b = 6.0 * c0 + -12.0 * c1 + 6.0 * c2;
        let c = 3.0 * c1 + -3.0 * c0;
        result.extend(roots(a, b, c, 0.0).into_iter().filter(|t| *t > 0.01 && *t < 0.99));
    }
    result
}

/// The normalized direction of the curve.
fn tangent([start, end, h1, h2]: &Curve, t: f64) -> Point {
    let t2 = t * t;
    let derivative = |[c0, c1, c2, c3]: [f64; 4]| {
        c0 * (-3.0 * t2 + 6.0 * t + -3.0)
            + c1 * (9.0 * t2 + -12.0 * t + 3.0)
            + c2 * (-9.0 * t2 + 6.0 * t)
            + c3 * (3.0 * t2)
    };
    let x = derivative([start.x, h1.x, h2.x, end.x]);
    let y = derivative([start.y, h1.y, h2.y, end.y]);
    let d = x.hypot(y);
    if almost_zero(d) { Point::new(0.0, 0.0) } else { Point::new(x / d, y / d) }
}

fn split_curve([start, end, h1, h2]: &Curve, t: f64) -> [Curve; 2] {
    let p1 = start.lerp(*h1, t);
    let p2 = h1.lerp(*h2, t);
    let p3 = h2.lerp(*end, t);
    let p4 = p1.lerp(p2, t);
    let p5 = p2.lerp(p3, t);
    let middle = p4.lerp(p5, t);
    [[*start, middle, p1, p4], [middle, *end, p5, p3]]
}

fn sub_curve(curve: &Curve, t1: f64, t2: f64) -> Curve {
    let (t1, t2) = if t1 < t2 { (t1, t2) } else { (t2, t1) };
    let [_, rest] = split_curve(curve, t1);
    split_curve(&rest, (t2 - t1) / (1.0 - t1))[0]
}

fn sub_curve_bounds(curve: &Curve, from: f64, to: f64) -> Option<Rect> {
    let part = sub_curve(curve, from, to);
    let mut points = vec![part[0], part[1]];
    points.extend(extremities(&part).into_iter().map(|t| curve_point(&part, t)));
    Rect::around(&points)
}

// --- crossings

fn line_point([from, to]: &[Point; 2], t: f64) -> Point {
    Point::new(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t)
}

fn line_parameter([a, b]: &[Point; 2], point: Point) -> f64 {
    match (almost_zero(a.x - b.x), almost_zero(a.y - b.y)) {
        (true, true) => f64::INFINITY,
        (true, false) => (point.y - a.y) / (b.y - a.y),
        _ => (point.x - a.x) / (b.x - a.x),
    }
}

fn line_has_point(point: Point, [a, b]: &[Point; 2]) -> bool {
    if almost_zero(a.x - b.x) {
        return almost_zero(point.x - a.x);
    }
    let m = (b.y - a.y) / (b.x - a.x);
    almost_zero(point.y - (m * point.x + -m * a.x + a.y))
}

fn in_unit_range(t: f64) -> bool {
    (t > 0.0 || almost_zero(t)) && (t < 1.0 || almost_zero(t - 1.0))
}

fn line_crossing(l1: &[Point; 2], l2: &[Point; 2]) -> Option<(f64, f64)> {
    let ([a, b], [c, d]) = (l1, l2);
    let (first, second) = (a.x * b.y - a.y * b.x, c.x * d.y - c.y * d.x);
    let nx = (c.x - d.x) * first - (a.x - b.x) * second;
    let ny = (c.y - d.y) * first - (a.y - b.y) * second;
    let det = (a.x - b.x) * (c.y - d.y) - (a.y - b.y) * (c.x - d.x);
    if !almost_zero(det) {
        let cross = Point::new(nx / det, ny / det);
        Some((line_parameter(l1, cross), line_parameter(l2, cross)))
    } else if line_has_point(*c, l1) {
        Some((line_parameter(l1, *c), 0.0))
    } else if line_has_point(*d, l1) {
        Some((line_parameter(l1, *d), 1.0))
    } else if line_has_point(*b, l2) {
        Some((1.0, line_parameter(l2, *b)))
    } else if line_has_point(*a, l2) {
        Some((0.0, line_parameter(l2, *a)))
    } else {
        None
    }
}

fn line_line_intersect(l1: &[Point; 2], l2: &[Point; 2]) -> (Vec<f64>, Vec<f64>) {
    match line_crossing(l1, l2) {
        Some((t1, t2)) if in_unit_range(t1) && in_unit_range(t2) => (vec![t1], vec![t2]),
        _ => (Vec::new(), Vec::new()),
    }
}

fn line_curve_crossing([from, to]: &[Point; 2], curve: &Curve) -> Vec<f64> {
    let theta = (to.y - from.y).atan2(to.x - from.x).to_degrees();
    let transform =
        IDENTITY.multiply(&Matrix::rotation(-theta)).multiply(&Matrix::translation(from.negate()));
    let [pa, pd, pb, pc] = curve.map(|point| point.transform(&transform).y);
    let a = 3.0 * pa + -6.0 * pb + 3.0 * pc;
    let b = -3.0 * pa + 3.0 * pb;
    let d = -pa + 3.0 * pb + -3.0 * pc + pd;
    roots(a, b, pa, d).into_iter().filter(|t| *t >= 0.0 && *t <= 1.0).collect()
}

fn line_curve_intersect(line: &[Point; 2], curve: &Curve) -> (Vec<f64>, Vec<f64>) {
    let mut curve_ts = line_curve_crossing(line, curve);
    curve_ts.retain(|t| {
        let t = if almost_zero(*t) { 0.0 } else { *t };
        (0.0..=1.0).contains(&line_parameter(line, curve_point(curve, t)))
    });
    let line_ts = curve_ts.iter().map(|t| line_parameter(line, curve_point(curve, *t))).collect();
    (line_ts, curve_ts)
}

struct Hit {
    p1: Point,
    p2: Point,
    distance: f64,
    t1: f64,
    t2: f64,
}

/// `(mth/precision t 4)`: the JVM version rounds a 32-bit float.
fn four_digits(t: f64) -> f64 {
    (f64::from((t * 10_000.0) as f32) + 0.5).floor() / 10_000.0
}

fn curve_hits(c1: &Curve, r1: (f64, f64), c2: &Curve, r2: (f64, f64), depth: usize, hits: &mut Vec<Hit>) -> Option<()> {
    if !sub_curve_bounds(c1, r1.0, r1.1)?.overlaps(&sub_curve_bounds(c2, r2.0, r2.1)?) {
        return Some(());
    }
    let (p1, p2) = (curve_point(c1, r1.0), curve_point(c2, r2.0));
    let distance = p1.distance(p2);
    if distance < 0.1 {
        hits.push(Hit { p1, p2, distance, t1: four_digits(r1.0), t2: four_digits(r2.0) });
        return Some(());
    }
    if depth == 0 {
        return None;
    }
    let (h1, h2) = (r1.0 + (r1.1 - r1.0) / 2.0, r2.0 + (r2.1 - r2.0) / 2.0);
    for first in [(r1.0, h1), (h1, r1.1)] {
        for second in [(r2.0, h2), (h2, r2.1)] {
            curve_hits(c1, first, c2, second, depth - 1, hits)?;
        }
    }
    Some(())
}

fn curve_curve_intersect(c1: &Curve, c2: &Curve) -> Option<(Vec<f64>, Vec<f64>)> {
    let mut hits = Vec::new();
    curve_hits(c1, (0.0, 1.0), c2, (0.0, 1.0), MAX_SPLITS, &mut hits)?;
    hits.sort_by(|a, b| a.distance.total_cmp(&b.distance));
    let mut found: Vec<Hit> = Vec::new();
    for hit in hits {
        // Hits closer than two pixels to a better one are the same crossing.
        if found.iter().all(|other| hit.p1.distance(other.p1) >= 2.0 && hit.p2.distance(other.p2) >= 2.0) {
            found.push(hit);
        }
    }
    Some((found.iter().map(|hit| hit.t1).collect(), found.iter().map(|hit| hit.t2).collect()))
}

// --- subpaths

#[derive(Clone, Debug, PartialEq)]
struct Subpath {
    from: Point,
    to: Point,
    data: Vec<Segment>,
}

fn near(a: Point, b: Point) -> bool {
    a.distance(b) < 0.1
}

impl Subpath {
    fn is_closed(&self) -> bool {
        near(self.from, self.to)
    }

    fn reversed(&self) -> Self {
        let mut data = vec![Segment::straight(Kind::Move, self.to)];
        for pair in self.data.windows(2).rev() {
            let (prev, segment) = (pair[0], pair[1]);
            // `prev` of the segment stays as it was, which the original does too.
            let mut reversed = Segment { to: prev.to, ..segment };
            if segment.kind == Kind::Curve {
                (reversed.c1, reversed.c2) = (segment.c2, segment.c1);
            }
            data.push(reversed);
        }
        Self { from: self.to, to: self.from, data }
    }

    fn join(&self, other: &Self) -> Self {
        let mut data = self.data.clone();
        data.extend(other.data.iter().skip(1));
        Self { from: self.from, to: other.to, data }
    }
}

fn subpaths(content: &[Segment]) -> Vec<Subpath> {
    let mut result: Vec<Subpath> = Vec::new();
    for segment in content {
        if segment.kind == Kind::Move {
            result.push(Subpath { from: segment.to, to: segment.to, data: vec![*segment] });
        } else if let Some(last) = result.last_mut() {
            if segment.kind != Kind::Close {
                last.to = segment.to;
                last.data.push(*segment);
            } else if !last.is_closed() {
                last.to = last.from;
                last.data.push(Segment::straight(Kind::Line, last.from));
            }
        }
    }
    result
}

fn close_subpaths(content: &[Segment]) -> Vec<Segment> {
    let mut result = Vec::new();
    let mut pending = std::collections::VecDeque::from(subpaths(content));
    while let Some(mut current) = pending.pop_front() {
        // Joins every other open subpath that touches an end, until a round changes nothing.
        while !current.is_closed() {
            let before = current.clone();
            let mut rest = std::collections::VecDeque::with_capacity(pending.len());
            for other in pending.drain(..) {
                if other.is_closed() {
                    rest.push_back(other);
                } else if near(current.to, other.from) {
                    current = current.join(&other);
                } else if near(current.from, other.to) {
                    current = other.join(&current);
                } else if near(current.to, other.to) {
                    current = current.join(&other.reversed());
                } else if near(current.from, other.from) {
                    current = other.reversed().join(&current);
                } else {
                    rest.push_back(other);
                }
            }
            pending = rest;
            if current == before {
                break;
            }
        }
        result.append(&mut current.data);
    }
    result
}

fn reverse_content(content: &[Segment]) -> Vec<Segment> {
    subpaths(content).iter().rev().flat_map(|subpath| subpath.reversed().data).collect()
}

fn is_clockwise(content: &[Segment]) -> bool {
    let Some(subpath) = subpaths(content).into_iter().next() else { return false };
    let points: Vec<Point> = subpath.data.iter().map(|segment| segment.to).collect();
    let next = points.iter().cycle().skip(1);
    points.iter().zip(next).fold(0.0, |area, (a, b)| area + (a.x * b.y - b.x * a.y)) > 0.0
}

// --- the boolean operation

fn set_prev(content: &mut [Segment], first: Option<Point>) {
    let mut prev: Option<Segment> = None;
    for segment in content {
        match prev {
            Some(prev) => segment.prev = prev.point(),
            None if first.is_some() => segment.prev = first,
            None => {}
        }
        prev = Some(*segment);
    }
}

/// Replaces close commands by lines.
fn without_closes(content: &[Segment]) -> Option<Vec<Segment>> {
    let mut result = Vec::with_capacity(content.len());
    let (mut start, mut last): (Option<Point>, Option<Point>) = (None, None);
    for segment in content {
        if segment.kind != Kind::Close {
            result.push(*segment);
        } else if let Some(last) = last
            && last.distance(start?) >= 0.01
        {
            result.push(Segment::straight(Kind::Line, start?));
        }
        if segment.kind == Kind::Move {
            start = Some(segment.to);
        }
        last = segment.point();
    }
    Some(result)
}

fn split_segment(segment: &Segment, values: &[f64]) -> Option<Vec<Segment>> {
    let mut values: Vec<f64> = values.iter().copied().filter(|t| *t > 0.0 && *t < 1.0).collect();
    if values.is_empty() || !matches!(segment.kind, Kind::Line | Kind::Curve) {
        return Some(vec![*segment]);
    }
    values.push(1.0);
    values.sort_by(f64::total_cmp);
    values.dedup();
    let from = segment.prev?;
    if segment.kind == Kind::Line {
        return Some(values.iter().map(|t| Segment::straight(Kind::Line, from.lerp(segment.to, *t))).collect());
    }
    let curve = segment.curve_from_prev()?;
    let mut previous = 0.0;
    let mut result = Vec::with_capacity(values.len());
    for t in values {
        let [_, to, c1, c2] = sub_curve(&curve, previous, t);
        result.push(Segment::curve(to, c1, c2));
        previous = t;
    }
    Some(result)
}

/// The parameters at which `a` crosses `b`.
fn crossings(a: &Segment, b: &Segment) -> Option<Vec<f64>> {
    Some(match (a.kind, b.kind) {
        (Kind::Line, Kind::Line) => line_line_intersect(&a.line_from_prev()?, &b.line_from_prev()?).0,
        (Kind::Line, Kind::Curve) => line_curve_intersect(&a.line_from_prev()?, &b.curve_from_prev()?).0,
        (Kind::Curve, Kind::Line) => line_curve_intersect(&b.line_from_prev()?, &a.curve_from_prev()?).1,
        (Kind::Curve, Kind::Curve) => curve_curve_intersect(&a.curve_from_prev()?, &b.curve_from_prev()?)?.0,
        _ => Vec::new(),
    })
}

/// Splits the segments of `content` where they cross `other`.
fn split_content(content: &[Segment], other: &[Segment], other_rect: &Rect) -> Option<Vec<Segment>> {
    let others: Vec<(Segment, Rect)> = other
        .iter()
        .filter(|segment| segment.kind != Kind::Move)
        .map(|segment| Some((*segment, segment.bounds()?)))
        .collect::<Option<_>>()?;
    let mut result = Vec::new();
    for segment in content {
        if segment.kind == Kind::Move {
            result.push(*segment);
            continue;
        }
        let bounds = segment.bounds()?;
        let mut parts = vec![(*segment, bounds)];
        if bounds.overlaps(other_rect) {
            for (other, other_bounds) in others.iter().filter(|(_, rect)| bounds.overlaps(rect)) {
                let mut next = Vec::with_capacity(parts.len());
                for (part, part_bounds) in parts {
                    if !part_bounds.overlaps(other_bounds) {
                        next.push((part, part_bounds));
                        continue;
                    }
                    let mut pieces = split_segment(&part, &crossings(&part, other)?)?;
                    set_prev(&mut pieces, part.prev);
                    for piece in pieces {
                        next.push((piece, piece.bounds()?));
                    }
                }
                parts = next;
            }
        }
        result.extend(parts.into_iter().map(|(part, _)| part));
    }
    Some(result)
}

/// The closed outline of a content, for the test whether a point is inside.
struct Outline(Vec<(Segment, Rect)>);

impl Outline {
    fn new(content: &[Segment]) -> Option<Self> {
        let closed = close_subpaths(content);
        let segments = closed.iter().filter(|segment| matches!(segment.kind, Kind::Line | Kind::Curve));
        Some(Self(segments.map(|segment| Some((*segment, segment.bounds()?))).collect::<Option<_>>()?))
    }

    fn contains(&self, point: Point) -> Option<bool> {
        let mut winding = 0;
        for (segment, rect) in &self.0 {
            let (top, bottom) = (rect.y, rect.y + rect.height);
            if (point.y > top || almost_zero(point.y - top)) && (point.y < bottom || almost_zero(point.y - bottom)) {
                winding += match segment.kind {
                    Kind::Line => line_winding(point, &segment.line_from_prev()?),
                    _ => curve_winding(point, &segment.curve_from_prev()?),
                };
            }
        }
        Some(winding != 0)
    }
}

fn ray(point: Point) -> [Point; 2] {
    [point, Point::new(point.x + 1.0, point.y)]
}

fn line_winding(point: Point, line: &[Point; 2]) -> i32 {
    // A ray through a vertex would count twice, so the vertex is moved away.
    let moved = line.map(|p| if almost_zero(p.y - point.y) { Point::new(p.x, p.y + 10.0) } else { p });
    match line_crossing(&ray(point), &moved) {
        Some((ray_t, line_t)) if ray_t > 0.0 && in_unit_range(line_t) => {
            let y = line_point(line, line_t).y;
            let ([from, to], differs) = (line, |a: f64, b: f64| !almost_zero(a - b));
            if y > to.y && differs(y, to.y) {
                1
            } else if y < to.y && differs(y, to.y) {
                -1
            } else if y < from.y {
                1
            } else if y > from.y {
                -1
            } else {
                0
            }
        }
        _ => 0,
    }
}

fn curve_winding(point: Point, curve: &Curve) -> i32 {
    let ray = ray(point);
    let mut winding = 0;
    for t in line_curve_crossing(&ray, curve) {
        let direction = tangent(curve, t);
        let angle = direction.y.atan2(direction.x).to_degrees();
        let hits = line_parameter(&ray, curve_point(curve, t)) > 0.0;
        if hits && (angle - 180.0).abs() > 0.01 && angle.abs() > 0.01 {
            winding += if direction.y > 0.0 {
                -1
            } else if direction.y < 0.0 {
                1
            } else {
                0
            };
        }
    }
    winding
}

fn curve_has_point(point: Point, curve: &Curve, from: f64, to: f64) -> Option<bool> {
    if !sub_curve_bounds(curve, from, to)?.contains(point) {
        return Some(false);
    }
    if almost_zero(from - to) {
        return Some(curve_point(curve, from).distance(point) < 0.1);
    }
    let half = from + (to - from) / 2.0;
    Some(curve_has_point(point, curve, from, half)? || curve_has_point(point, curve, half, to)?)
}

fn on_border(point: Point, content: &[Segment]) -> Option<bool> {
    for segment in content {
        let hit = match segment.kind {
            Kind::Line => {
                let line = segment.line_from_prev()?;
                line_has_point(point, &line) && in_unit_range(line_parameter(&line, point))
            }
            Kind::Curve => curve_has_point(point, &segment.curve_from_prev()?, 0.0, 1.0)?,
            _ => false,
        };
        if hit {
            return Some(true);
        }
    }
    Some(false)
}

fn middle(segment: &Segment) -> Option<Point> {
    match segment.kind {
        Kind::Curve => Some(curve_point(&segment.curve_from_prev()?, 0.5)),
        _ => Some(line_point(&segment.line_from_prev()?, 0.5)),
    }
}

/// One operand with everything the operation needs about it.
struct Operand {
    content: Vec<Segment>,
    rect: Rect,
    outline: Outline,
}

impl Operand {
    /// Whether the middle of the segment is inside the operand or on its border.
    fn contains(&self, segment: &Segment) -> Option<bool> {
        let point = middle(segment)?;
        Some(
            self.rect.contains(point) && (self.outline.contains(point)? || on_border(point, &self.content)?),
        )
    }
}

fn overlaps_segment(segment: &Segment, content: &[Segment]) -> Option<bool> {
    let ends = |s: &Segment| Some((s.prev?, s.to));
    let (p1, q1) = ends(segment)?;
    for other in content.iter().filter(|other| other.kind == segment.kind) {
        let (p2, q2) = ends(other)?;
        let curve = segment.kind == Kind::Curve;
        let same = near(p1, p2) && near(q1, q2) && (!curve || near(segment.c1, other.c1) && near(segment.c2, other.c2));
        let opposite =
            near(p1, q2) && near(q1, p2) && (!curve || near(segment.c1, other.c2) && near(segment.c2, other.c1));
        if same || opposite {
            return Some(true);
        }
    }
    Some(false)
}

fn keep(segments: &[Segment], mut test: impl FnMut(&Segment) -> Option<bool>) -> Option<Vec<Segment>> {
    let mut result = Vec::new();
    for segment in segments {
        if test(segment)? {
            result.push(*segment);
        }
    }
    Some(result)
}

/// A sorted set like Clojure's (a red-black tree), but with an order that treats near values as equal. Such an order is
/// not transitive, so whether a value is found depends on the shape of the tree. Therefore it is balanced in the same
/// way as the original.
#[derive(Default)]
struct NearSet(Option<Box<Node>>);

struct Node {
    red: bool,
    key: [f64; 4],
    children: [Option<Box<Node>>; 2],
}

impl NearSet {
    fn order(a: &[f64; 4], b: &[f64; 4]) -> Ordering {
        if a.iter().zip(b).all(|(a, b)| close(*a, *b)) {
            return Ordering::Equal;
        }
        a.partial_cmp(b).unwrap_or(Ordering::Equal)
    }

    fn contains(&self, key: &[f64; 4]) -> bool {
        let mut node = &self.0;
        while let Some(current) = node {
            node = match Self::order(key, &current.key) {
                Ordering::Equal => return true,
                order => &current.children[usize::from(order == Ordering::Greater)],
            };
        }
        false
    }

    /// Adds a key that is not contained.
    fn insert(&mut self, key: [f64; 4]) {
        let mut root = Node::insert(self.0.take(), key);
        root.red = false;
        self.0 = Some(root);
    }
}

impl Node {
    fn insert(node: Option<Box<Self>>, key: [f64; 4]) -> Box<Self> {
        let Some(mut node) = node else { return Box::new(Self { red: true, key, children: [None, None] }) };
        let side = usize::from(NearSet::order(&key, &node.key) == Ordering::Greater);
        let child = Self::insert(node.children[side].take(), key);
        if node.red || !child.red { node.with(side, child) } else { node.balance(side, child) }
    }

    fn with(mut self: Box<Self>, side: usize, child: Box<Self>) -> Box<Self> {
        self.children[side] = Some(child);
        self
    }

    /// Makes `child`, which is red, a child of this black node. Two red nodes in a row are rotated.
    fn balance(mut self: Box<Self>, side: usize, mut child: Box<Self>) -> Box<Self> {
        let other = 1 - side;
        let is_red = |node: &Option<Box<Self>>| node.as_ref().is_some_and(|node| node.red);
        if is_red(&child.children[side]) {
            if let Some(outer) = &mut child.children[side] {
                outer.red = false;
            }
            self.children[side] = child.children[other].take();
            return child.with(other, self);
        }
        if is_red(&child.children[other])
            && let Some(mut inner) = child.children[other].take()
        {
            child.red = false;
            child.children[other] = inner.children[side].take();
            self.children[side] = inner.children[other].take();
            return inner.with(side, child).with(other, self);
        }
        self.with(side, child)
    }
}

fn without_duplicates(content: Vec<Segment>) -> Option<Vec<Segment>> {
    let mut seen = NearSet::default();
    let mut result = Vec::with_capacity(content.len());
    for segment in content {
        let (from, to) = (segment.prev?, segment.to);
        let key = [from.x, from.y, to.x, to.y];
        let known = seen.contains(&key);
        if !known && !seen.contains(&[to.x, to.y, from.x, from.y]) {
            result.push(segment);
        }
        if !known {
            seen.insert(key);
        }
    }
    Some(result)
}

/// Adds the move-to segments that a list of loose segments needs.
fn with_moves(content: &[Segment]) -> Option<Vec<Segment>> {
    let mut result = Vec::with_capacity(content.len());
    let mut last = None;
    for segment in content {
        if segment.prev != last {
            result.push(Segment::straight(Kind::Move, segment.prev?));
        }
        last = segment.point();
        result.push(Segment { prev: None, ..*segment });
    }
    Some(result)
}

fn combine(operation: &str, a: &[Segment], b: &[Segment]) -> Option<Vec<Segment>> {
    let reverse = operation != "union" && is_clockwise(a) == is_clockwise(b);
    let prepare = |mut content: Vec<Segment>| {
        set_prev(&mut content, None);
        Some(Operand { rect: content_rect(&content)?, outline: Outline::new(&content)?, content })
    };
    let a = prepare(without_closes(a)?)?;
    let b = without_closes(b)?;
    let b = prepare(if reverse { reverse_content(&b) } else { b })?;
    let split = |content: &Operand, other: &Operand| {
        let mut parts = split_content(&content.content, &other.content, &other.rect)?;
        set_prev(&mut parts, None);
        parts.retain(|segment| segment.prev.is_some() && matches!(segment.kind, Kind::Line | Kind::Curve));
        Some(parts)
    };
    let (a_parts, b_parts) = (split(&a, &b)?, split(&b, &a)?);
    let content = match operation {
        "union" => {
            let mut content = keep(&a_parts, |segment| Some(!b.contains(segment)?))?;
            content.extend(keep(&b_parts, |segment| Some(!a.contains(segment)?))?);
            let rect = content_rect(&with_moves(&content)?)?;
            let outline = Outline::new(&content)?;
            // Shared borders are missing so far. They belong to the result when they are not inside of it.
            let border = keep(&b_parts, |segment| {
                let point = middle(segment)?;
                Some(
                    a.contains(segment)?
                        && overlaps_segment(segment, &a_parts)?
                        && !(rect.contains(point) && outline.contains(point)?),
                )
            })?;
            content.extend(border);
            content
        }
        "difference" => {
            let mut content = keep(&a_parts, |segment| Some(!b.contains(segment)?))?;
            content.extend(keep(&b_parts, |segment| {
                Some(a.contains(segment)? && !overlaps_segment(segment, &a_parts)?)
            })?);
            content
        }
        "intersection" => {
            let mut content = keep(&a_parts, |segment| b.contains(segment))?;
            content.extend(keep(&b_parts, |segment| a.contains(segment))?);
            content
        }
        "exclude" => a_parts.into_iter().chain(b_parts).collect(),
        _ => return None,
    };
    Some(close_subpaths(&with_moves(&without_duplicates(content)?)?))
}

fn boolean(operation: &str, contents: &[Vec<Segment>]) -> Option<Vec<Segment>> {
    let Some((first, rest)) = contents.split_first() else { return Some(Vec::new()) };
    rest.iter().try_fold(first.clone(), |result, content| combine(operation, &result, content))
}

// --- shapes as paths

/// A number that remembers whether Clojure would hold it as an integer: `(= 1 1.0)` is false there, and the outline
/// of a rectangle depends on that.
#[derive(Clone, Copy, PartialEq)]
struct Num {
    value: f64,
    exact: bool,
}

impl Num {
    fn read(value: Option<&Transit>) -> Option<Self> {
        let value = value?;
        Some(Self { value: value.as_f64()?, exact: matches!(value, Transit::Int(_)) })
    }
    fn plus(self, other: Self) -> Self {
        Self { value: self.value + other.value, exact: self.exact && other.exact }
    }
    fn minus(self, other: Self) -> Self {
        Self { value: self.value - other.value, exact: self.exact && other.exact }
    }
}

const ZERO: Num = Num { value: 0.0, exact: true };

/// Radii that do not overlap, as in CSS.
fn corner_radii(shape: &Transit, width: Num, height: Num) -> Option<[Num; 4]> {
    let radii = ["r1", "r2", "r3", "r4"].map(|key| shape.get(key).unwrap_or(&Transit::Nil));
    let ratio = |size: Num, sum: f64| if almost_zero(sum) { f64::INFINITY } else { size.value / sum };
    let shrink = |radii: [Num; 4], factor: f64| {
        let exact = width.exact && height.exact && radii.iter().all(|radius| radius.exact);
        if factor < 1.0 { radii.map(|radius| Num { value: radius.value * factor, exact }) } else { radii }
    };
    if radii.iter().all(|radius| radius.equals(radii[0])) {
        return Some(match Num::read(Some(radii[0])) {
            Some(radius) if !almost_zero(radius.value) => {
                let factor = ratio(width, 2.0 * radius.value).min(ratio(height, 2.0 * radius.value));
                shrink([radius; 4], factor)
            }
            _ => [ZERO; 4],
        });
    }
    let [r1, r2, r3, r4] = radii.map(|radius| Num::read(Some(radius)));
    let radii = [r1?, r2?, r3?, r4?];
    let [r1, r2, r3, r4] = radii.map(|radius| radius.value);
    let factor =
        ratio(width, r1 + r2).min(ratio(height, r2 + r3)).min(ratio(width, r3 + r4)).min(ratio(height, r4 + r1));
    Some(shrink(radii, factor))
}

fn rect_outline(shape: &Transit) -> Option<Vec<Segment>> {
    let [x, y, w, h] = ["x", "y", "width", "height"].map(|key| Num::read(shape.get(key)));
    let (x, y, w, h) = (x?, y?, w?, h?);
    let radii = corner_radii(shape, w, h)?;
    let [r1, r2, r3, r4] = radii;
    let point = |p: (Num, Num)| Point::new(p.0.value, p.1.value);
    let (right, bottom) = (w.plus(x), h.plus(y));
    let corners = [
        ((x, y.plus(r1)), (x.plus(r1), y)),
        ((right.minus(r2), y), (right, y.plus(r2))),
        ((right, bottom.minus(r3)), (right.minus(r3), bottom)),
        ((x.plus(r4), bottom), (x, bottom.minus(r4))),
    ];
    let mut result = Vec::new();
    for (index, (from, to)) in corners.into_iter().enumerate() {
        result.push(Segment::straight(if index == 0 { Kind::Move } else { Kind::Line }, point(from)));
        if from != to {
            result.push(corner_arc(point(from), point(to), index, radii[index].value));
        }
    }
    result.push(Segment::straight(Kind::Line, point(corners[0].0)));
    Some(result)
}

/// `corner` counts clockwise from the top left.
fn corner_arc(from: Point, to: Point, corner: usize, radius: f64) -> Segment {
    let x = [from.x, from.x - radius, to.x - radius, to.x][corner];
    let y = [from.y - radius, from.y, to.y - 2.0 * radius, to.y - radius][corner];
    let size = radius * 2.0;
    let (low, high) = (size / 2.0 * (1.0 - CIRCLE), size / 2.0 * (1.0 + CIRCLE));
    let (c1x, c2x, c1y, c2y) = (x + low, x + high, y + low, y + high);
    let (h1, h2) = match corner {
        0 => (Point { y: c1y, ..from }, Point { x: c1x, ..to }),
        1 => (Point { x: c2x, ..from }, Point { y: c1y, ..to }),
        2 => (Point { y: c2y, ..from }, Point { x: c2x, ..to }),
        _ => (Point { x: c1x, ..from }, Point { y: c2y, ..to }),
    };
    Segment::curve(to, h1, h2)
}

fn circle_outline(shape: &Transit) -> Option<Vec<Segment>> {
    let [x, y, w, h] = ["x", "y", "width", "height"].map(|key| shape.get(key).and_then(Transit::as_f64));
    let (x, y, w, h) = (x?, y?, w?, h?);
    let (mx, my, ex, ey) = (x + w / 2.0, y + h / 2.0, x + w, y + h);
    let (c1x, c2x) = (x + w / 2.0 * (1.0 - CIRCLE), x + w / 2.0 * (1.0 + CIRCLE));
    let (c1y, c2y) = (y + h / 2.0 * (1.0 - CIRCLE), y + h / 2.0 * (1.0 + CIRCLE));
    let p = Point::new;
    Some(vec![
        Segment::straight(Kind::Move, p(mx, y)),
        Segment::curve(p(ex, my), p(c2x, y), p(ex, c1y)),
        Segment::curve(p(mx, ey), p(ex, c2y), p(c2x, ey)),
        Segment::curve(p(x, my), p(c1x, ey), p(x, c2y)),
        Segment::curve(p(mx, y), p(x, c1y), p(c1x, y)),
    ])
}

fn flipped(shape: &Transit, matrix: Option<Matrix>) -> Option<Matrix> {
    let is_set = |key| shape.get(key).is_some_and(Transit::is_truthy);
    let mut matrix = matrix;
    for (key, scale) in [("flip-x", Matrix::scaling(-1.0, 1.0)), ("flip-y", Matrix::scaling(1.0, -1.0))] {
        if is_set(key) {
            matrix = Some(matrix.map_or(scale, |matrix| matrix.multiply(&scale)));
        }
    }
    matrix
}

fn is_kind(shape: &Transit, kind: &str) -> bool {
    shape.get("type").is_some_and(|value| value.is_kw(kind))
}

/// The outline of any shape. Shapes that cannot become a path have an empty one.
fn shape_content<'a, F>(shape: &'a Transit, lookup: &F, depth: usize) -> Option<Vec<Segment>>
where
    F: Fn(&Transit) -> Option<&'a Transit>,
{
    if depth == 0 {
        return None;
    }
    let children = || shape.get("shapes").and_then(Transit::items).into_iter().flatten().filter_map(lookup);
    match shape.get("type").and_then(Transit::as_kw).unwrap_or_default() {
        "path" => Some(from_bytes(stored_bytes(shape))),
        "group" | "frame" => {
            let mut result = Vec::new();
            for child in children().filter(|child| !is_kind(child, "svg-raw")) {
                result.append(&mut shape_content(child, lookup, depth - 1)?);
            }
            Some(from_bytes(&to_bytes(&result)))
        }
        "bool" => {
            let contents: Vec<_> = children().map(|child| shape_content(child, lookup, depth - 1)).collect::<Option<_>>()?;
            let operation = shape.get("bool-type").and_then(Transit::as_name)?;
            Some(from_bytes(&to_bytes(&boolean(operation, &contents)?)))
        }
        kind @ ("rect" | "circle" | "image" | "text") => {
            let outline = if kind == "circle" { circle_outline(shape)? } else { rect_outline(shape)? };
            let mut bytes = to_bytes(&outline);
            if let Some(matrix) = flipped(shape, shape.get("transform").and_then(Matrix::read)) {
                let center = shape.get("selrect").and_then(Rect::read)?.center();
                transform_bytes(&mut bytes, &matrix.around(center));
            }
            Some(from_bytes(&bytes))
        }
        _ => Some(Vec::new()),
    }
}

/// `update-bool-shape`: calculates content, points and selection rectangle of a boolean shape from its children.
/// Returns the attributes to set.
pub fn bool_geometry<'a, F>(shape: &'a Transit, lookup: &F) -> Option<[(&'static str, Transit); 3]>
where
    F: Fn(&Transit) -> Option<&'a Transit>,
{
    let children = shape.get("shapes").and_then(Transit::items).into_iter().flatten().filter_map(lookup);
    let contents: Vec<_> = children
        .filter(|child| !child.get("hidden").is_some_and(Transit::is_truthy) && !is_kind(child, "svg-raw"))
        .map(|child| shape_content(child, lookup, MAX_NESTING))
        .collect::<Option<_>>()?;
    let bytes = to_bytes(&boolean(shape.get("bool-type").and_then(Transit::as_name)?, &contents)?);

    let matrix = |key| shape.get(key).and_then(Matrix::read);
    let transform = flipped(shape, matrix("transform"));
    let inverse = flipped(shape, Some(IDENTITY))?;
    let inverse = matrix("transform-inverse").map_or(inverse, |matrix| inverse.multiply(&matrix));
    let content = from_bytes(&bytes);
    let center = match shape.get("selrect").and_then(Rect::read) {
        Some(rect) => rect.center(),
        None => content_rect(&content)?.center(),
    };
    let mut base = bytes.clone();
    transform_bytes(&mut base, &inverse.around(center));
    let corners = content_rect(&from_bytes(&base))?.points();
    let points = transform_points(&corners, Some(center), transform.as_ref());
    let rect = Rect::around(&transform_points(&points, Some(center_of(&points)), Some(&inverse)))?;
    Some([("content", tagged(bytes)), ("points", write_points(&points)), ("selrect", rect.write())])
}

/// `update-group-selrect`: the attributes of a group that encloses the points of its children.
pub fn group_geometry(group: &Transit, children: &[&Transit]) -> Option<Vec<(&'static str, Transit)>> {
    let mut points: Vec<Point> = children.iter().flat_map(|child| read_points(child.get("points"))).collect();
    let center = center_of(&points);
    if points.is_empty() {
        points = read_points(group.get("points"));
    }
    let matrix = |key: &str| match group.get(key) {
        None => Some(IDENTITY),
        Some(value) => Matrix::read(value),
    };
    let (transform, inverse) = (matrix("transform"), matrix("transform-inverse"));
    let base = transform_points(&points, Some(center), inverse.as_ref());
    let points = transform_points(&Rect::around(&base)?.points(), Some(center), transform.as_ref());
    let to_rect = inverse.map(|inverse| inverse.around(center_of(&points)));
    let new_rect = Rect::around(&transform_points(&points, None, to_rect.as_ref()))?;

    let mut result = Vec::new();
    if let (Some(viewbox), Some(old)) = (group.get_some("svg-viewbox"), group.get("selrect").and_then(Rect::read)) {
        let mut viewbox = viewbox.clone();
        for (key, new, old) in [
            ("x", new_rect.x, old.x),
            ("y", new_rect.y, old.y),
            ("width", new_rect.width, old.width),
            ("height", new_rect.height, old.height),
        ] {
            let value = viewbox.get(key).and_then(Transit::as_f64)?;
            viewbox.set(key, value + (new - old));
        }
        result.push(("svg-viewbox", viewbox));
    }
    // The original ends with a transformation by the unit matrix, which rounds once more.
    let rect = new_rect.transform(&IDENTITY);
    let points = transform_points(&points, None, Some(&IDENTITY));
    result.extend([
        ("flip-x", Transit::Bool(false)),
        ("flip-y", Transit::Bool(false)),
        ("x", rect.x.into()),
        ("y", rect.y.into()),
        ("width", rect.width.into()),
        ("height", rect.height.into()),
        ("selrect", rect.write()),
        ("points", write_points(&points)),
    ]);
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x: f64, y: f64, size: f64) -> Vec<Segment> {
        let p = Point::new;
        let corners = [p(x, y), p(x + size, y), p(x + size, y + size), p(x, y + size), p(x, y)];
        let kind = |index| if index == 0 { Kind::Move } else { Kind::Line };
        corners.into_iter().enumerate().map(|(index, point)| Segment::straight(kind(index), point)).collect()
    }

    fn rect(content: &[Segment]) -> [f64; 4] {
        let rect = content_rect(content).unwrap();
        [rect.x, rect.y, rect.width, rect.height]
    }

    #[test]
    fn bytes_survive() {
        let curve = Segment::curve(Point::new(1.5, 2.0), Point::new(3.0, 4.0), Point::new(-5.0, 6.25));
        let content = [Segment::straight(Kind::Move, Point::new(0.0, 0.5)), curve, Segment::straight(Kind::Close, Point::new(0.0, 0.0))];
        assert_eq!(from_bytes(&to_bytes(&content)), content);
        assert!(from_bytes(&[9; 60]).is_empty());
    }

    #[test]
    fn boolean_operations_on_squares() {
        let (a, b) = (square(0.0, 0.0, 10.0), square(5.0, 5.0, 10.0));
        let run = |operation: &str| boolean(operation, &[a.clone(), b.clone()]).unwrap();
        assert_eq!(rect(&run("union")), [0.0, 0.0, 15.0, 15.0]);
        assert_eq!(subpaths(&run("union")).len(), 1);
        assert_eq!(rect(&run("intersection")), [5.0, 5.0, 5.0, 5.0]);
        assert_eq!(rect(&run("difference")), [0.0, 0.0, 10.0, 10.0]);
        assert_eq!(rect(&run("exclude")), [0.0, 0.0, 15.0, 15.0]);
        assert!(boolean("nope", &[a, b]).is_none());
        assert!(boolean("union", &[]).unwrap().is_empty());
    }

    #[test]
    fn near_values_are_equal() {
        let mut set = NearSet::default();
        for number in 0..200 {
            let key = [f64::from(number * 37 % 200), 0.0, 1.0, 2.0];
            assert!(!set.contains(&key));
            set.insert(key);
            assert!(set.contains(&key) && set.contains(&key.map(|value| value + 0.0009)));
        }
        fn depth(node: &Option<Box<Node>>) -> usize {
            node.as_ref().map_or(0, |node| 1 + depth(&node.children[0]).max(depth(&node.children[1])))
        }
        assert!(depth(&set.0) <= 15);
    }

    #[test]
    fn curves_cross() {
        let circle = |x: f64| {
            circle_outline(&Transit::map([("x", x), ("y", 0.0), ("width", 100.0), ("height", 100.0)])).unwrap()
        };
        let [x, y, w, h] = rect(&boolean("intersection", &[circle(0.0), circle(50.0)]).unwrap());
        assert!((x - 50.0).abs() < 0.2 && (w - 50.0).abs() < 0.4, "{x} {w}");
        assert!((y - 6.7).abs() < 0.3 && (h - 86.6).abs() < 0.6, "{y} {h}");
    }
}
