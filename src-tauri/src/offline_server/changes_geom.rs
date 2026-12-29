// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not
// distributed with this file, You can obtain one at http://mozilla.org/MPL/2.0/. Copyright (c) KALEIDOS SUBSIDIARY SL
// Rewritten in Rust after Penpot 2.20.0, common/src/app/common/geom.

//! Points, rectangles and matrices as Penpot's `common/geom` computes them on the JVM. The order of the operations is
//! kept, so that results are equal to the last bit in nearly all cases.

use super::super::transit::Transit;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// `x' = a·x + c·y + e`, `y' = b·x + d·y + f`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Matrix {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub e: f64,
    pub f: f64,
}

pub const IDENTITY: Matrix = Matrix { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 };

pub fn almost_zero(value: f64) -> bool {
    value.abs() < 1e-4
}

/// `mth/close?` with its default precision.
pub fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 0.001
}

impl Point {
    pub fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    pub fn read(value: &Transit) -> Option<Self> {
        Some(Self { x: value.get("x")?.as_f64()?, y: value.get("y")?.as_f64()? })
    }

    pub fn write(self) -> Transit {
        Transit::tagged("point", Transit::map([("x", self.x), ("y", self.y)]))
    }

    pub fn distance(self, other: Self) -> f64 {
        (self.x - other.x).hypot(self.y - other.y)
    }

    pub fn lerp(self, other: Self, t: f64) -> Self {
        let lerp = |a: f64, b: f64| (1.0 - t) * a + t * b;
        Self { x: lerp(self.x, other.x), y: lerp(self.y, other.y) }
    }

    pub fn transform(self, m: &Matrix) -> Self {
        Self { x: self.x * m.a + self.y * m.c + m.e, y: self.x * m.b + self.y * m.d + m.f }
    }

    pub fn negate(self) -> Self {
        Self { x: -self.x, y: -self.y }
    }
}

impl Matrix {
    pub fn read(value: &Transit) -> Option<Self> {
        let get = |key| value.get(key)?.as_f64();
        Some(Self { a: get("a")?, b: get("b")?, c: get("c")?, d: get("d")?, e: get("e")?, f: get("f")? })
    }

    pub fn translation(to: Point) -> Self {
        Self { e: to.x, f: to.y, ..IDENTITY }
    }

    pub fn scaling(x: f64, y: f64) -> Self {
        Self { a: x, d: y, ..IDENTITY }
    }

    /// A rotation in degrees.
    pub fn rotation(angle: f64) -> Self {
        let angle = angle.to_radians();
        Self { a: angle.cos(), b: angle.sin(), c: -angle.sin(), d: angle.cos(), e: 0.0, f: 0.0 }
    }

    pub fn multiply(&self, o: &Self) -> Self {
        Self {
            a: self.a * o.a + self.c * o.b,
            b: self.b * o.a + self.d * o.b,
            c: self.a * o.c + self.c * o.d,
            d: self.b * o.c + self.d * o.d,
            e: self.a * o.e + self.c * o.f + self.e,
            f: self.b * o.e + self.d * o.f + self.f,
        }
    }

    /// `gmt/transform-in`: the matrix around `center`.
    pub fn around(&self, center: Point) -> Self {
        IDENTITY
            .multiply(&Self::translation(center))
            .multiply(self)
            .multiply(&Self::translation(center.negate()))
    }
}

impl Rect {
    /// `make-rect`: at least 0.01 in both directions, and a default for values that are not finite.
    pub fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        if [x, y, width, height].iter().all(|value| value.is_finite()) {
            Self { x, y, width: if width > 0.01 { width } else { 0.01 }, height: if height > 0.01 { height } else { 0.01 } }
        } else {
            Self { x: 0.0, y: 0.0, width: 0.01, height: 0.01 }
        }
    }

    pub fn read(value: &Transit) -> Option<Self> {
        let get = |key| value.get(key)?.as_f64();
        Some(Self { x: get("x")?, y: get("y")?, width: get("width")?, height: get("height")? })
    }

    pub fn write(self) -> Transit {
        Transit::tagged(
            "rect",
            Transit::map([
                ("x", self.x),
                ("y", self.y),
                ("width", self.width),
                ("height", self.height),
                ("x1", self.x),
                ("y1", self.y),
                ("x2", self.x + self.width),
                ("y2", self.y + self.height),
            ]),
        )
    }

    pub fn center(&self) -> Point {
        Point::new(self.x + self.width / 2.0, self.y + self.height / 2.0)
    }

    pub fn points(&self) -> [Point; 4] {
        let (w, h) = (self.width.max(0.01), self.height.max(0.01));
        [
            Point::new(self.x, self.y),
            Point::new(self.x + w, self.y),
            Point::new(self.x + w, self.y + h),
            Point::new(self.x, self.y + h),
        ]
    }

    /// `None` without points or when a value is not finite.
    pub fn around(points: &[Point]) -> Option<Self> {
        let (min, max) = bounds(points);
        let finite = [min.x, min.y, max.x, max.y].iter().all(|value| value.is_finite());
        finite.then(|| Self::new(min.x, min.y, max.x - min.x, max.y - min.y))
    }

    /// `transform-selrect`, which keeps only two corners.
    pub fn transform(&self, m: &Matrix) -> Self {
        let a = Point::new(self.x, self.y).transform(m);
        let b = Point::new(self.x + self.width, self.y + self.height).transform(m);
        Self::new(a.x.min(b.x), a.y.min(b.y), (a.x - b.x).abs(), (a.y - b.y).abs())
    }

    pub fn overlaps(&self, other: &Self) -> bool {
        let (x2a, y2a) = (self.x + self.width, self.y + self.height);
        let (x2b, y2b) = (other.x + other.width, other.y + other.height);
        (x2a > other.x || almost_zero(x2a - other.x))
            && (x2b >= self.x || almost_zero(x2b - self.x))
            && (other.y <= y2a || almost_zero(other.y - y2a))
            && (self.y <= y2b || almost_zero(self.y - y2b))
    }

    pub fn contains(&self, point: Point) -> bool {
        let (x2, y2) = (self.x + self.width, self.y + self.height);
        (point.x > self.x || almost_zero(point.x - self.x))
            && (point.x < x2 || almost_zero(point.x - x2))
            && (point.y > self.y || almost_zero(point.y - self.y))
            && (point.y < y2 || almost_zero(point.y - y2))
    }
}

fn bounds(points: &[Point]) -> (Point, Point) {
    // `f64::min` ignores NaN while the JVM keeps it, so NaN is checked separately.
    if points.iter().any(|point| point.x.is_nan() || point.y.is_nan()) {
        let nan = Point::new(f64::NAN, f64::NAN);
        return (nan, nan);
    }
    let start = (Point::new(f64::INFINITY, f64::INFINITY), Point::new(f64::NEG_INFINITY, f64::NEG_INFINITY));
    points.iter().fold(start, |(min, max), point| {
        (Point::new(min.x.min(point.x), min.y.min(point.y)), Point::new(max.x.max(point.x), max.y.max(point.y)))
    })
}

/// NaN without points.
pub fn center_of(points: &[Point]) -> Point {
    let (min, max) = bounds(points);
    Point::new((min.x + max.x) / 2.0, (min.y + max.y) / 2.0)
}

/// Transforms points around `center`. A missing matrix changes nothing.
pub fn transform_points(points: &[Point], center: Option<Point>, matrix: Option<&Matrix>) -> Vec<Point> {
    let Some(matrix) = matrix else { return points.to_vec() };
    let matrix = match center {
        Some(center) => Matrix::translation(center)
            .multiply(matrix)
            .multiply(&Matrix { e: -center.x, f: -center.y, ..IDENTITY }),
        None => IDENTITY.multiply(matrix).multiply(&IDENTITY),
    };
    points.iter().map(|point| point.transform(&matrix)).collect()
}

pub fn read_points(value: Option<&Transit>) -> Vec<Point> {
    value.and_then(Transit::items).into_iter().flatten().filter_map(Point::read).collect()
}

pub fn write_points(points: &[Point]) -> Transit {
    Transit::Vector(points.iter().map(|point| point.write()).collect())
}

/// Clojure's `+` for two numbers: integers stay integers. Anything else than numbers gives the first value.
pub fn plus(a: &Transit, b: &Transit) -> Transit {
    match (a, b) {
        (Transit::Int(x), Transit::Int(y)) => x.checked_add(*y).map_or(Transit::Float(*x as f64 + *y as f64), Transit::Int),
        _ => match (a.as_f64(), b.as_f64()) {
            (Some(x), Some(y)) => Transit::Float(x + y),
            _ => a.clone(),
        },
    }
}
