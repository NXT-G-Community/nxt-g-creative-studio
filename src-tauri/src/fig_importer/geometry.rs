//! Affine math, path data and the two binary path formats inside a .fig file.
use super::kiwi::Value;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

pub const fn pt(x: f64, y: f64) -> Point {
    Point { x, y }
}

/// Column vectors: x' = a*x + c*y + e, y' = b*x + d*y + f.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Matrix {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub e: f64,
    pub f: f64,
}

impl Matrix {
    pub const IDENTITY: Self = Self { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 };

    pub fn read(value: Option<&Value>) -> Self {
        let get = |key, default| value.and_then(|v| v.num(key)).unwrap_or(default);
        Self { a: get("m00", 1.0), c: get("m01", 0.0), e: get("m02", 0.0), b: get("m10", 0.0), d: get("m11", 1.0), f: get("m12", 0.0) }
    }
    /// `self` after `inner`: first `inner`, then `self`.
    pub fn then(&self, inner: &Self) -> Self {
        Self {
            a: self.a * inner.a + self.c * inner.b,
            b: self.b * inner.a + self.d * inner.b,
            c: self.a * inner.c + self.c * inner.d,
            d: self.b * inner.c + self.d * inner.d,
            e: self.a * inner.e + self.c * inner.f + self.e,
            f: self.b * inner.e + self.d * inner.f + self.f,
        }
    }
    pub fn apply(&self, p: Point) -> Point {
        pt(self.a * p.x + self.c * p.y + self.e, self.b * p.x + self.d * p.y + self.f)
    }
    pub fn inverse(&self) -> Option<Self> {
        let det = self.a * self.d - self.b * self.c;
        if det.abs() < 1e-12 || !det.is_finite() {
            return None;
        }
        let (a, b, c, d) = (self.d / det, -self.b / det, -self.c / det, self.a / det);
        Some(Self { a, b, c, d, e: -(a * self.e + c * self.f), f: -(b * self.e + d * self.f) })
    }
    pub fn scale(x: f64, y: f64) -> Self {
        Self { a: x, d: y, ..Self::IDENTITY }
    }
    pub fn linear(&self) -> Self {
        Self { e: 0.0, f: 0.0, ..*self }
    }
    pub fn degrees(&self) -> f64 {
        let deg = self.b.atan2(self.a).to_degrees();
        if deg < -1e-6 { deg + 360.0 } else { deg.max(0.0) }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn around(points: impl IntoIterator<Item = Point>) -> Option<Self> {
        let mut it = points.into_iter();
        let first = it.next()?;
        let (mut lo, mut hi) = (first, first);
        for p in it {
            lo = pt(lo.x.min(p.x), lo.y.min(p.y));
            hi = pt(hi.x.max(p.x), hi.y.max(p.y));
        }
        Some(Self { x: lo.x, y: lo.y, w: hi.x - lo.x, h: hi.y - lo.y })
    }
    pub fn corners(&self) -> [Point; 4] {
        let (x2, y2) = (self.x + self.w, self.y + self.h);
        [pt(self.x, self.y), pt(x2, self.y), pt(x2, y2), pt(self.x, y2)]
    }
    pub fn center(&self) -> Point {
        pt(self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Segment {
    Move(Point),
    Line(Point),
    Curve(Point, Point, Point),
    Close,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Path(pub Vec<Segment>);

impl Path {
    pub fn transform(&self, m: &Matrix) -> Self {
        let map = |s: &Segment| match *s {
            Segment::Move(p) => Segment::Move(m.apply(p)),
            Segment::Line(p) => Segment::Line(m.apply(p)),
            Segment::Curve(a, b, p) => Segment::Curve(m.apply(a), m.apply(b), m.apply(p)),
            Segment::Close => Segment::Close,
        };
        Self(self.0.iter().map(map).collect())
    }

    /// Exact bounds: a curve counts with its real extremes, not with its handles.
    pub fn bounds(&self) -> Option<Rect> {
        let mut points = Vec::new();
        let (mut at, mut start) = (pt(0.0, 0.0), pt(0.0, 0.0));
        for s in &self.0 {
            match *s {
                Segment::Move(p) => (at, start) = (p, p),
                Segment::Line(p) => at = p,
                Segment::Curve(a, b, p) => {
                    for t in extremes([at.x, a.x, b.x, p.x]).into_iter().chain(extremes([at.y, a.y, b.y, p.y])) {
                        points.push(pt(bezier([at.x, a.x, b.x, p.x], t), bezier([at.y, a.y, b.y, p.y], t)));
                    }
                    at = p;
                }
                Segment::Close => at = start,
            }
            points.push(at);
        }
        Rect::around(points)
    }

    /// SVG path text with absolute commands, which Penpot accepts as path content. `None` when it
    /// would be longer than `limit`.
    pub fn to_svg(&self, limit: usize) -> Option<String> {
        let mut out = String::new();
        let number = |out: &mut String, sep: char, n: f64| {
            out.push(sep);
            out.push_str(&num_text(n));
        };
        for s in &self.0 {
            if out.len() > limit {
                return None;
            }
            match *s {
                Segment::Move(p) | Segment::Line(p) => {
                    number(&mut out, if matches!(s, Segment::Move(_)) { 'M' } else { 'L' }, p.x);
                    number(&mut out, ',', p.y);
                }
                Segment::Curve(a, b, p) => {
                    for (i, q) in [a, b, p].into_iter().enumerate() {
                        number(&mut out, if i == 0 { 'C' } else { ' ' }, q.x);
                        number(&mut out, ',', q.y);
                    }
                }
                Segment::Close => out.push('Z'),
            }
        }
        Some(out)
    }

    /// Fills the box from `points` given in 0..1 coordinates.
    pub fn polygon(points: &[Point], w: f64, h: f64) -> Self {
        let mut out: Vec<Segment> = points.iter().map(|p| Segment::Line(pt(p.x * w, p.y * h))).collect();
        if let Some(Segment::Line(p)) = out.first().copied() {
            out[0] = Segment::Move(p);
            out.push(Segment::Close);
        }
        Self(out)
    }

    pub fn is_empty(&self) -> bool {
        !self.0.iter().any(|s| matches!(s, Segment::Line(_) | Segment::Curve(..)))
    }
}

/// Shortest text with at most four decimals.
pub fn num_text(n: f64) -> String {
    let r = round(n);
    if r == 0.0 { "0".into() } else { format!("{r}") }
}

/// Four decimals, within the range that Penpot accepts: one number beyond 2^31, or one that is
/// not finite, makes it refuse the whole file.
pub fn round(n: f64) -> f64 {
    const LIMIT: f64 = 2e9;
    if n.is_finite() { (n.clamp(-LIMIT, LIMIT) * 10_000.0).round() / 10_000.0 } else { 0.0 }
}

fn bezier([a, b, c, d]: [f64; 4], t: f64) -> f64 {
    let u = 1.0 - t;
    u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d
}

/// Parameters in (0, 1) where the derivative of a cubic is zero.
fn extremes([p0, p1, p2, p3]: [f64; 4]) -> Vec<f64> {
    let (a, b, c) = (-p0 + 3.0 * p1 - 3.0 * p2 + p3, 2.0 * (p0 - 2.0 * p1 + p2), p1 - p0);
    let roots = if a.abs() < 1e-9 {
        if b.abs() < 1e-9 { vec![] } else { vec![-c / b] }
    } else {
        let disc = b * b - 4.0 * a * c;
        if disc < 0.0 { vec![] } else { vec![(-b + disc.sqrt()) / (2.0 * a), (-b - disc.sqrt()) / (2.0 * a)] }
    };
    roots.into_iter().filter(|t| *t > 0.0 && *t < 1.0).collect()
}

struct Bytes<'a>(&'a [u8]);

impl Bytes<'_> {
    fn u32(&mut self) -> Option<u32> {
        let (head, rest) = self.0.split_first_chunk::<4>()?;
        self.0 = rest;
        Some(u32::from_le_bytes(*head))
    }
    fn f32(&mut self) -> Option<f64> {
        let v = f64::from(f32::from_bits(self.u32()?));
        v.is_finite().then_some(v)
    }
    fn point(&mut self) -> Option<Point> {
        Some(pt(self.f32()?, self.f32()?))
    }
}

/// How many segments one layer may still get. One byte of a file can stand for a segment of 56
/// bytes, and many outlines of a layer can share the same data.
pub struct Room(usize);

impl Default for Room {
    fn default() -> Self {
        Self(if cfg!(test) { 100_000 } else { 5_000_000 })
    }
}

impl Room {
    fn take(&mut self, segments: usize) -> Option<()> {
        self.0 = self.0.saturating_sub(segments);
        (!self.is_full()).then_some(())
    }
    pub fn is_full(&self) -> bool {
        self.0 == 0
    }
}

/// `commandsBlob`: a command byte, then its coordinates as little-endian f32.
pub fn commands(blob: &[u8], room: &mut Room) -> Option<Path> {
    let mut r = Bytes(blob);
    let mut out = Vec::new();
    let mut at = pt(0.0, 0.0);
    while let Some((cmd, rest)) = r.0.split_first() {
        r.0 = rest;
        let segment = match cmd {
            0 => Segment::Close,
            1 => Segment::Move(r.point()?),
            2 => Segment::Line(r.point()?),
            3 => {
                let (q, p) = (r.point()?, r.point()?);
                let toward = |from: Point| pt(from.x + (q.x - from.x) * 2.0 / 3.0, from.y + (q.y - from.y) * 2.0 / 3.0);
                Segment::Curve(toward(at), toward(p), p)
            }
            4 => Segment::Curve(r.point()?, r.point()?, r.point()?),
            _ => return None,
        };
        if let Segment::Move(p) | Segment::Line(p) | Segment::Curve(_, _, p) = segment {
            at = p;
        }
        // Drawing must begin with a move, and Penpot has no use for a lone close.
        if out.is_empty() && !matches!(segment, Segment::Move(_)) {
            continue;
        }
        room.take(1)?;
        out.push(segment);
    }
    Some(Path(out))
}

#[derive(Debug, Clone, Copy)]
struct Edge {
    start: usize,
    from: Point,
    end: usize,
    to: Point,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Region {
    pub style: u32,
    pub even_odd: bool,
    pub path: Path,
}

/// A vector network split into what Penpot can hold: filled regions and loose lines.
#[derive(Debug, Clone, Default)]
pub struct Network {
    pub regions: Vec<Region>,
    /// Lines that belong to no region; they get a stroke but no fill.
    pub open: Path,
    /// Style of the first and of the last vertex of `open`, which carry the line ends.
    pub ends: Option<(u32, u32)>,
}

/// `vectorNetworkBlob`: counts, vertices, segments with tangents, then regions of segment loops.
pub fn network(blob: &[u8], room: &mut Room) -> Option<Network> {
    let mut r = Bytes(blob);
    let (vertices, segments, regions) = (r.u32()? as usize, r.u32()? as usize, r.u32()? as usize);
    // Counts come from the file: they must fit in the bytes that follow.
    if vertices.checked_mul(12)?.checked_add(segments.checked_mul(28)?)? > r.0.len() {
        return None;
    }
    room.take(vertices.checked_add(segments)?)?;
    let mut points = Vec::with_capacity(vertices);
    for _ in 0..vertices {
        points.push((r.u32()?, r.point()?));
    }
    let mut edges = Vec::with_capacity(segments);
    for _ in 0..segments {
        r.u32()?;
        let (start, from, end, to) = (r.u32()? as usize, r.point()?, r.u32()? as usize, r.point()?);
        if start >= vertices || end >= vertices {
            return None;
        }
        edges.push(Edge { start, from, end, to });
    }
    let mut used = vec![false; edges.len()];
    let mut out = Network::default();
    for _ in 0..regions {
        let head = r.u32()?;
        let mut path = Path::default();
        for _ in 0..r.u32()? {
            let mut indices = Vec::new();
            let count = r.u32()?;
            room.take(drawn(count as usize))?;
            for _ in 0..count {
                let i = r.u32()? as usize;
                *used.get_mut(i)? = true;
                indices.push(i);
            }
            trace(&edges, &points, &indices, true, &mut path);
        }
        if !path.is_empty() {
            out.regions.push(Region { style: head >> 1, even_odd: head & 1 == 0, path });
        }
    }
    let loose: Vec<usize> = (0..edges.len()).filter(|i| !used[*i]).collect();
    for chain in chains(&edges, vertices, &loose) {
        room.take(drawn(chain.len()))?;
        let (first, last) = trace(&edges, &points, &chain, false, &mut out.open)?;
        out.ends.get_or_insert((points[first].0, points[last].0));
    }
    Some(out)
}

/// The most segments that `trace` makes of `edges`: each can need a move, and the path begins with
/// one and ends with a close.
fn drawn(edges: usize) -> usize {
    edges.saturating_mul(2).saturating_add(2)
}

/// Appends connected `indices` to `path` and returns the vertices where the run starts and ends.
fn trace(edges: &[Edge], points: &[(u32, Point)], indices: &[usize], close: bool, path: &mut Path) -> Option<(usize, usize)> {
    let first = edges[*indices.first()?];
    // The first segment points the way that lets the second one continue.
    let next = indices.get(1).map(|i| edges[*i]);
    let backward = next.is_some_and(|n| ![n.start, n.end].contains(&first.end) && [n.start, n.end].contains(&first.start));
    let origin = if backward { first.end } else { first.start };
    let mut at = origin;
    path.0.push(Segment::Move(points[at].1));
    for i in indices {
        let e = edges[*i];
        let (to, out_tangent, in_tangent) = if e.start == at {
            (e.end, e.from, e.to)
        } else if e.end == at {
            (e.start, e.to, e.from)
        } else {
            path.0.push(Segment::Move(points[e.start].1));
            at = e.start;
            (e.end, e.from, e.to)
        };
        let (a, b) = (points[at].1, points[to].1);
        let straight = [out_tangent.x, out_tangent.y, in_tangent.x, in_tangent.y].iter().all(|v| *v == 0.0);
        path.0.push(if straight {
            Segment::Line(b)
        } else {
            Segment::Curve(pt(a.x + out_tangent.x, a.y + out_tangent.y), pt(b.x + in_tangent.x, b.y + in_tangent.y), b)
        });
        at = to;
    }
    if close || (at == origin && indices.len() > 1) {
        path.0.push(Segment::Close);
    }
    Some((origin, at))
}

/// Groups loose segments into runs that can be drawn without lifting the pen.
fn chains(edges: &[Edge], vertices: usize, loose: &[usize]) -> Vec<Vec<usize>> {
    let mut at_vertex: Vec<Vec<usize>> = vec![Vec::new(); vertices];
    for i in loose {
        at_vertex[edges[*i].start].push(*i);
        if edges[*i].end != edges[*i].start {
            at_vertex[edges[*i].end].push(*i);
        }
    }
    let degree: Vec<usize> = at_vertex.iter().map(Vec::len).collect();
    let mut done = vec![false; edges.len()];
    let mut out = Vec::new();
    // Runs begin at line ends and forks; what remains afterwards are closed rings.
    let ends = |v: usize| degree[v] != 2;
    let starts = loose.iter().filter(|i| ends(edges[**i].start) || ends(edges[**i].end)).chain(loose);
    for i in starts {
        if done[*i] {
            continue;
        }
        let e = edges[*i];
        let mut at = if ends(e.end) && !ends(e.start) { e.start } else { e.end };
        done[*i] = true;
        let mut chain = vec![*i];
        while !ends(at) {
            let Some(next) = at_vertex[at].iter().copied().find(|n| !done[*n]) else { break };
            done[next] = true;
            chain.push(next);
            at = if edges[next].start == at { edges[next].end } else { edges[next].start };
        }
        out.push(chain);
    }
    out
}

/// Pie or ring of an ellipse in a `w` x `h` box; angles in radians, `inner` is the hole (0..1).
pub fn arc(w: f64, h: f64, start: f64, end: f64, inner: f64) -> Path {
    let on = |angle: f64, k: f64| pt(w / 2.0 * (1.0 + k * angle.cos()), h / 2.0 * (1.0 + k * angle.sin()));
    let sweep = (end - start).clamp(-std::f64::consts::TAU, std::f64::consts::TAU);
    let full = sweep.abs() > std::f64::consts::TAU - 1e-4;
    let steps = (sweep.abs() / std::f64::consts::FRAC_PI_2).ceil().max(1.0);
    let run = |out: &mut Vec<Segment>, from: f64, sweep: f64, k: f64| {
        let step = sweep / steps;
        let handle = 4.0 / 3.0 * (step / 4.0).tan();
        for i in 0..steps as usize {
            let (a, b) = (from + step * i as f64, from + step * (i + 1) as f64);
            let tangent = |angle: f64, s: f64| {
                let p = on(angle, k);
                pt(p.x - s * handle * k * w / 2.0 * angle.sin(), p.y + s * handle * k * h / 2.0 * angle.cos())
            };
            out.push(Segment::Curve(tangent(a, 1.0), tangent(b, -1.0), on(b, k)));
        }
    };
    let mut out = vec![Segment::Move(on(start, 1.0))];
    run(&mut out, start, sweep, 1.0);
    if full {
        out.push(Segment::Close);
        if inner > 0.0 {
            out.push(Segment::Move(on(start + sweep, inner)));
            run(&mut out, start + sweep, -sweep, inner);
            out.push(Segment::Close);
        }
    } else {
        out.push(Segment::Line(on(start + sweep, inner)));
        if inner > 0.0 {
            run(&mut out, start + sweep, -sweep, inner);
        }
        out.push(Segment::Close);
    }
    Path(out)
}

/// Corners of a regular polygon or star that touches its box, in 0..1 coordinates.
pub fn star(count: usize, inner: Option<f64>) -> Vec<Point> {
    let n = count.clamp(3, 1000);
    let steps = if inner.is_some() { n * 2 } else { n };
    let corner = |i: usize| {
        let angle = std::f64::consts::TAU * i as f64 / steps as f64 - std::f64::consts::FRAC_PI_2;
        let k = if i % 2 == 1 { inner.unwrap_or(1.0) } else { 1.0 };
        pt(0.5 + k * angle.cos() / 2.0, 0.5 + k * angle.sin() / 2.0)
    };
    (0..steps).map(corner).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(out: &mut Vec<u8>, v: u32) {
        out.extend(v.to_le_bytes());
    }
    fn f(out: &mut Vec<u8>, v: f32) {
        out.extend(v.to_le_bytes());
    }

    #[test]
    fn matrix_inverse_undoes_the_matrix() {
        let m = Matrix { a: 0.8, b: 0.6, c: -0.6, d: 0.8, e: 10.0, f: -4.0 };
        let i = m.inverse().unwrap().then(&m);
        assert!((i.a - 1.0).abs() < 1e-9 && i.e.abs() < 1e-9 && i.b.abs() < 1e-9);
        assert!(Matrix::scale(0.0, 1.0).inverse().is_none());
    }

    #[test]
    fn curve_bounds_use_the_curve_and_not_its_handles() {
        let p = Path(vec![Segment::Move(pt(0.0, 0.0)), Segment::Curve(pt(0.0, 100.0), pt(100.0, 100.0), pt(100.0, 0.0))]);
        let b = p.bounds().unwrap();
        assert!((b.h - 75.0).abs() < 1e-9, "{b:?}");
    }

    #[test]
    fn full_ellipse_arc_touches_its_box() {
        let b = arc(40.0, 20.0, 0.0, std::f64::consts::TAU, 0.5).bounds().unwrap();
        assert!(b.x.abs() < 0.02 && b.y.abs() < 0.02 && (b.w - 40.0).abs() < 0.05 && (b.h - 20.0).abs() < 0.05, "{b:?}");
    }

    #[test]
    fn commands_reject_unknown_and_truncated_data() {
        assert!(commands(&[9], &mut Room::default()).is_none());
        assert!(commands(&[1, 0, 0], &mut Room::default()).is_none());
        assert!(commands(&[0], &mut Room::default()).unwrap().is_empty());
        let mut b = vec![1];
        f(&mut b, 0.0);
        f(&mut b, 0.0);
        b.push(3);
        for v in [5.0, 10.0, 10.0, 0.0] {
            f(&mut b, v);
        }
        let Segment::Curve(a, _, p) = commands(&b, &mut Room::default()).unwrap().0[1] else { panic!("expected a curve") };
        assert!((a.x - 10.0 / 3.0).abs() < 1e-6 && p == pt(10.0, 0.0));
    }

    #[test]
    fn network_joins_loose_segments_and_keeps_regions() {
        let mut b = Vec::new();
        for v in [5, 4, 1] {
            u(&mut b, v);
        }
        for (x, y) in [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (20.0, 20.0), (30.0, 20.0)] {
            u(&mut b, 0);
            f(&mut b, x);
            f(&mut b, y);
        }
        for (s, e) in [(0, 1), (2, 1), (2, 0), (4, 3)] {
            u(&mut b, 0);
            u(&mut b, s);
            f(&mut b, 0.0);
            f(&mut b, 0.0);
            u(&mut b, e);
            f(&mut b, 0.0);
            f(&mut b, 0.0);
        }
        for v in [3 << 1, 1, 3, 0, 1, 2] {
            u(&mut b, v);
        }
        let n = network(&b, &mut Room::default()).unwrap();
        assert_eq!(n.regions.len(), 1);
        assert_eq!((n.regions[0].style, n.regions[0].even_odd), (3, true));
        assert_eq!(n.regions[0].path.to_svg(99).unwrap(), "M0,0L10,0L10,10L0,0Z");
        assert_eq!(n.open.to_svg(99).unwrap(), "M30,20L20,20");
        // A vertex count that does not fit in the data must not allocate or panic.
        let mut huge = Vec::new();
        for v in [u32::MAX, u32::MAX, 1] {
            u(&mut huge, v);
        }
        assert!(network(&huge, &mut Room::default()).is_none());
    }

    #[test]
    fn outlines_have_a_limit_of_segments() {
        // A move and a line, and then one close for every byte.
        let mut b = vec![1];
        b.extend([0; 8]);
        b.push(2);
        b.extend([0; 8]);
        b.extend(vec![0; 99_990]);
        let mut room = Room::default();
        assert_eq!(commands(&b, &mut room).unwrap().0.len(), 99_992);
        assert!(!room.is_full());
        assert!(commands(&b, &mut room).is_none() && room.is_full(), "the layer shares one limit");

        // Two vertices and a line between them, and a region that follows it back and forth.
        let mut b = Vec::new();
        for v in [2, 1, 1] {
            u(&mut b, v);
        }
        b.extend([0; 2 * 12]);
        for v in [0, 0, 0, 0, 1, 0, 0] {
            u(&mut b, v);
        }
        for v in [0, 1, 60_000] {
            u(&mut b, v);
        }
        b.extend(vec![0; 4 * 60_000]);
        let mut room = Room::default();
        assert!(network(&b, &mut room).is_none() && room.is_full());
    }
}
