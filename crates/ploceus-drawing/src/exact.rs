//! How exact a part is to be made, as a drawing says it: the limits after a size, a frame for a
//! shape or a place (ISO 1101), a datum's letter on its triangle (ISO 5459), a roughness.

use super::*;
use ploceus_eval::precision::{Kind, Precise, Shape, What, after, bounds};
use std::cell::RefCell;
use std::collections::BTreeSet;

/// How tall a frame is, mm.
pub(crate) const FRAME: f64 = 5.4;

/// One row of the block at the end of a leader.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Row {
    Text(String),
    Frame(Kind, String, Vec<char>),
    Finish(String),
    Datum(char),
}

fn zone_w(z: &str) -> f64 {
    text_w(z, DIM) + 2.4
}

impl Row {
    pub fn size(&self) -> (f64, f64) {
        match self {
            Row::Text(s) => (text_w(s, DIM), DIM * 1.3),
            Row::Frame(_, z, to) => (FRAME * (1 + to.len()) as f64 + zone_w(z), FRAME),
            Row::Finish(s) => (5.0 + text_w(s, DIM), FRAME),
            Row::Datum(_) => (FRAME, 3.0 + FRAME),
        }
    }
}

/// A frame's symbol, in a box from -1 to 1, y down.
pub fn symbol(k: Kind) -> Vec<Vec<(f64, f64)>> {
    let arc = |x: f64, y: f64, r: f64, a0: f64, a1: f64| -> Vec<(f64, f64)> {
        (0..=32).map(|i| (a0 + (a1 - a0) * i as f64 / 32.0) * TAU).map(|a| (x + r * a.dcos(), y - r * a.dsin())).collect()
    };
    let arrow = |x: f64| [vec![(x - 0.55, 0.8), (x + 0.55, -0.8)], vec![(x + 0.05, -0.55), (x + 0.55, -0.8), (x + 0.6, -0.2)]];
    match k {
        Kind::Flatness => vec![vec![(-1.0, 0.6), (-0.4, -0.6), (1.0, -0.6), (0.4, 0.6), (-1.0, 0.6)]],
        Kind::Straightness => vec![vec![(-1.0, 0.0), (1.0, 0.0)]],
        Kind::Roundness => vec![arc(0.0, 0.0, 0.8, 0.0, 1.0)],
        Kind::Cylindricity => vec![arc(0.0, 0.0, 0.52, 0.0, 1.0), vec![(-0.95, 0.85), (-0.17, -0.85)], vec![(0.17, 0.85), (0.95, -0.85)]],
        Kind::Profile => {
            let mut p = arc(0.0, 0.45, 0.95, 0.0, 0.5);
            p.push(p[0]);
            vec![p]
        }
        Kind::Parallelism => vec![vec![(-0.8, 0.85), (0.0, -0.85)], vec![(0.0, 0.85), (0.8, -0.85)]],
        Kind::Perpendicularity => vec![vec![(-0.9, 0.8), (0.9, 0.8)], vec![(0.0, 0.8), (0.0, -0.85)]],
        Kind::Angularity => vec![vec![(0.95, 0.7), (-0.9, 0.7), (0.6, -0.7)]],
        Kind::Position => vec![arc(0.0, 0.0, 0.6, 0.0, 1.0), vec![(-1.0, 0.0), (1.0, 0.0)], vec![(0.0, -1.0), (0.0, 1.0)]],
        Kind::Coaxiality => vec![arc(0.0, 0.0, 0.85, 0.0, 1.0), arc(0.0, 0.0, 0.45, 0.0, 1.0)],
        Kind::Runout => arrow(0.0).to_vec(),
        Kind::TotalRunout => {
            let mut v = arrow(-0.4).to_vec();
            v.extend(arrow(0.4));
            v.push(vec![(-0.95, 0.8), (-0.15, 0.8)]);
            v
        }
    }
}

impl Builder {
    pub fn boxed(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) {
        self.taken.push(Rect { x0, y0, x1, y1 });
        self.line(vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)], Pen::Thin);
    }
    fn letters(&mut self, x: f64, y: f64, s: &str) {
        self.items.push(Item::Text { x, y: y + DIM * 0.35, s: s.into(), size: DIM, anchor: Anchor::Middle, vertical: false, bold: false, kind: TextKind::Callout });
    }
    /// The triangle of a datum standing on what it is of, and its letter in a box `stem` mm out.
    pub fn datum(&mut self, at: (f64, f64), out: (f64, f64), stem: f64, c: char) {
        const TALL: f64 = 2.2;
        let apex = (at.0 + out.0 * TALL, at.1 + out.1 * TALL);
        let side = (-out.1 * 1.4, out.0 * 1.4);
        self.items.push(Item::Fill { pts: [(at.0 + side.0, at.1 + side.1), (at.0 - side.0, at.1 - side.1), apex] });
        let end = (at.0 + out.0 * stem, at.1 + out.1 * stem);
        self.line(vec![apex, end], Pen::Thin);
        let h = FRAME / 2.0;
        // (Out along the page or up it: the box begins where the stem ends.)
        let far = h / out.0.abs().max(out.1.abs()).max(1e-9);
        let m = (end.0 + out.0 * far, end.1 + out.1 * far);
        self.boxed(m.0 - h, m.1 - h, m.0 + h, m.1 + h);
        self.letters(m.0, m.1, &c.to_string());
    }
    /// A row with its top left at (x, y); a text row runs from `ax`, by its anchor.
    pub fn row(&mut self, row: &Row, x: f64, y: f64, w: f64, (ax, anchor): (f64, Anchor)) {
        let (rw, _) = row.size();
        let x = if anchor == Anchor::End { x + w - rw } else { x };
        match row {
            Row::Text(s) => self.items.push(Item::Text { x: ax, y: y + DIM * 0.95, s: s.clone(), size: DIM, anchor, vertical: false, bold: false, kind: TextKind::Callout }),
            Row::Frame(k, z, to) => {
                self.boxed(x, y, x + rw, y + FRAME);
                let (cx, cy, s) = (x + FRAME / 2.0, y + FRAME / 2.0, FRAME * 0.33);
                for l in symbol(*k) {
                    self.line(l.iter().map(|p| (cx + s * p.0, cy + s * p.1)).collect(), Pen::Thin);
                }
                self.line(vec![(x + FRAME, y), (x + FRAME, y + FRAME)], Pen::Thin);
                self.letters(x + FRAME + zone_w(z) / 2.0, cy, z);
                for (i, c) in to.iter().enumerate() {
                    let l = x + FRAME * (1 + i) as f64 + zone_w(z);
                    self.line(vec![(l, y), (l, y + FRAME)], Pen::Thin);
                    self.letters(l + FRAME / 2.0, cy, &c.to_string());
                }
            }
            Row::Finish(s) => {
                // Metal is taken off to reach it: the tick, closed.
                let b = y + FRAME - 0.4;
                self.line(vec![(x, b - 2.4), (x + 1.4, b), (x + 4.4, b - 4.8), (x + rw + 0.4, b - 4.8)], Pen::Thin);
                self.line(vec![(x, b - 2.4), (x + 2.9, b - 2.4)], Pen::Thin);
                self.items.push(Item::Text { x: x + 4.6, y: b - 0.7, s: s.clone(), size: DIM, anchor: Anchor::Start, vertical: false, bold: false, kind: TextKind::Callout });
            }
            Row::Datum(c) => self.datum((x + FRAME / 2.0, y), (0.0, 1.0), 3.0, *c),
        }
    }
}

/// What a leader ends in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum End {
    /// On a line.
    Arrow,
    /// On the face itself.
    Dot,
    /// At the end of a dimension, which has its arrow.
    Bare,
}

/// Where on the sheet something can be pointed at.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Spot {
    pub at: (f64, f64),
    /// How far round it the leader begins (a circle's radius on paper).
    pub r: f64,
    /// Away from the part.
    pub away: (f64, f64),
    /// How near that way the leader has to go (the cosine).
    pub least: f64,
    /// mm of leader it is worth to be elsewhere.
    pub worse: f64,
    pub end: End,
}

/// The lines about one part, and which are on the sheet so far.
pub(crate) struct Marks<'a> {
    all: Vec<&'a Precise>,
    drawn: RefCell<BTreeSet<usize>>,
}

impl<'a> Marks<'a> {
    pub fn of(model: &'a Model, part: &PartModel) -> Marks<'a> {
        Marks { all: model.precise.iter().filter(|p| p.part == part.name && !matches!(p.what, What::General(_))).collect(), drawn: Default::default() }
    }
    fn done(&self, i: usize) {
        self.drawn.borrow_mut().insert(i);
    }
    /// Whether line `i` is about something round with one of these faces.
    fn on(&self, i: usize, faces: &[usize]) -> bool {
        self.all[i].place.as_ref().is_some_and(|p| matches!(p.shape, Shape::Round { .. }) && p.faces.iter().any(|f| faces.contains(f)))
    }

    /// What follows a diameter of these faces: ` H7 (+0.021/0)`.
    pub fn across(&self, faces: &[usize], d: f64) -> String {
        let hit = (0..self.all.len()).find(|&i| matches!(self.all[i].what, What::Size { d: x, .. } if (x - d).abs() < 1e-3) && self.on(i, faces));
        let Some(i) = hit else { return String::new() };
        self.done(i);
        match &self.all[i].what {
            What::Size { fit, lo, hi, .. } => format!(" {}", after(fit, *lo, *hi)),
            _ => String::new(),
        }
    }
    /// What follows the size of the whole part along `dir`.
    pub fn whole(&self, dir: Vec3) -> String {
        for (i, p) in self.all.iter().enumerate() {
            if let What::Length { dir: d, lo, hi, whole: true, .. } = &p.what
                && d.cross(dir).length() < 1e-6
            {
                self.done(i);
                return format!(" {}", bounds(*lo, *hi));
            }
        }
        String::new()
    }
    /// The lengths inside it that run along `dir`: from, to, and what they say.
    pub fn lengths(&self, dir: Vec3) -> Vec<(usize, f64, f64, String)> {
        let of = |(i, p): (usize, &&Precise)| match &p.what {
            What::Length { dir: d, from, to, lo, hi, whole: false } if d.dot(dir) > 1.0 - 1e-9 => Some((i, *from, *to, crate::sized(to - from, &format!(" {}", bounds(*lo, *hi))))),
            _ => None,
        };
        self.all.iter().enumerate().filter_map(of).collect()
    }
    pub fn drew(&self, i: usize) {
        self.done(i);
    }

    fn rows(&self, is: impl Iterator<Item = usize>) -> (Vec<Row>, Vec<usize>) {
        let mut rows: Vec<(u8, Row)> = Vec::new();
        let mut from = Vec::new();
        for i in is {
            rows.push(match &self.all[i].what {
                What::Finish(ra) => (0, Row::Finish(ploceus_eval::precision::roughness(*ra))),
                What::Form { kind, zone, round, to } => (1, Row::Frame(*kind, format!("{}{}", if *round { "Ø" } else { "" }, ploceus_eval::precision::num(*zone)), to.clone())),
                What::Datum(c) => (2, Row::Datum(*c)),
                _ => continue,
            });
            from.push(i);
        }
        rows.sort_by_key(|r| r.0);
        (rows.into_iter().map(|r| r.1).collect(), from)
    }
    /// What is said of something round besides its size, on any of these faces.
    pub fn about(&self, faces: &[usize]) -> (Vec<Row>, Vec<usize>) {
        self.rows((0..self.all.len()).filter(|&i| self.on(i, faces)))
    }
    /// Whether a datum is on a flat face, with nothing else said there to stand it under.
    pub fn bare_datum(&self) -> bool {
        self.left().iter().any(|l| matches!(l.0, Shape::Flat { .. }) && matches!(l.2.as_slice(), [Row::Datum(_)]))
    }
    /// Which lines are not on the sheet yet, gathered by what they are of: rows, and the lines.
    pub fn left(&self) -> Vec<(&'a Shape, &'a [usize], Vec<Row>, Vec<usize>)> {
        let mut out: Vec<(&Shape, &[usize], Vec<usize>)> = Vec::new();
        for (i, p) in self.all.iter().enumerate() {
            let Some(pl) = &p.place else { continue };
            if self.drawn.borrow().contains(&i) || matches!(p.what, What::Length { .. } | What::Size { .. }) {
                continue;
            }
            match out.iter_mut().find(|o| o.1 == pl.faces.as_slice()) {
                Some(o) => o.2.push(i),
                None => out.push((&pl.shape, &pl.faces, vec![i])),
            }
        }
        out.into_iter().map(|(s, f, is)| { let (r, from) = self.rows(is.into_iter()); (s, f, r, from) }).collect()
    }
    /// Those with no room on a view, in words.
    pub fn notes(&self) -> Vec<String> {
        let drawn = self.drawn.borrow();
        self.all.iter().enumerate().filter(|(i, p)| !drawn.contains(i) && p.place.is_some()).map(|(_, p)| format!("{}: {}", p.of().replace(['.', '_'], " ").to_uppercase(), if matches!(p.what, What::Form { .. } | What::Datum(_)) { p.said().to_uppercase() } else { p.said() })).collect()
    }
    /// How rough all of it may be.
    pub fn overall(&self) -> Option<f64> {
        self.all.iter().find_map(|p| if let (None, What::Finish(ra)) = (&p.place, &p.what) { Some(*ra) } else { None })
    }
    /// The standards the sheet is read by.
    pub fn standards(&self) -> Option<String> {
        let any = |f: &dyn Fn(&What) -> bool| self.all.iter().any(|p| f(&p.what));
        let mut s = Vec::new();
        if any(&|w| matches!(w, What::Size { fit: Some(_), .. })) {
            s.push("FITS ISO 286");
        }
        if any(&|w| matches!(w, What::Form { .. })) {
            s.push("GEOMETRY ISO 1101");
        }
        if any(&|w| matches!(w, What::Datum(_))) {
            s.push("DATUMS ISO 5459");
        }
        (!s.is_empty()).then(|| s.join(", "))
    }
    /// Whether where `rd` is has a tolerance of its own, so its place is exact on the sheet.
    pub fn placed(&self, rd: &Round) -> bool {
        (0..self.all.len()).any(|i| matches!(self.all[i].what, What::Form { kind: Kind::Position, .. }) && self.on(i, &rd.faces))
    }
    /// Where the places of holes a view sees are measured from, along `dir`: the first of their
    /// datums that says.
    pub fn zero(&self, dir: Vec3, toward: Vec3) -> Option<f64> {
        let datum = |c: char| self.all.iter().find(|p| p.what == What::Datum(c)).and_then(|p| p.place.as_ref());
        self.all.iter().enumerate().filter_map(|(i, p)| {
            let What::Form { kind: Kind::Position, to, .. } = &p.what else { return None };
            let Shape::Round { axes, .. } = &self.all[i].place.as_ref()?.shape else { return None };
            axes.first().filter(|a| a.1.cross(toward).length() < 1e-6)?;
            to.iter().filter_map(|c| match &datum(*c)?.shape {
                Shape::Flat { o, n } if n.cross(dir).length() < 1e-6 => Some(o.dot(dir)),
                Shape::Round { axes, .. } if axes[0].1.cross(toward).length() < 1e-6 => Some(axes[0].0.dot(dir)),
                _ => None,
            }).next()
        }).next()
    }
}

/// Where a face is a line in a view: the pieces of it that are drawn (from, to, along the view's own
/// axes), and which way is out.
pub(crate) fn seen_as_line(prep: &Prep, proj: &Proj, view: View, shape: &Shape, faces: &[usize]) -> Vec<(Vec2, Vec2, Vec2)> {
    let (r, u, t) = view.basis();
    let flat = |v: Vec3| v2(v.dot(r), v.dot(u));
    let lines: Vec<(Vec2, f64)> = match shape {
        Shape::Flat { o, n } if n.dot(t).abs() < 1e-6 => vec![(flat(*n), o.dot(*n))],
        Shape::Round { r: rad, axes, hole: false } => axes
            .iter()
            .filter(|a| a.1.dot(t).abs() < 1e-6)
            .flat_map(|a| {
                let m = a.1.cross(t).normalized();
                [(flat(m), a.0.dot(m) + rad), (flat(-m), rad - a.0.dot(m))]
            })
            .collect(),
        _ => return Vec::new(),
    };
    let mut out = Vec::new();
    for (m, d) in lines {
        let along = v2(-m.y, m.x);
        // How far the face itself goes along the line.
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for e in prep.edges_of(faces) {
            for p in prep.sample_edge(e, prep.diag / 16.0) {
                let x = flat(p).dot(along);
                (lo, hi) = (lo.min(x), hi.max(x));
            }
        }
        for pl in &proj.visible {
            for s in pl.windows(2) {
                if s.iter().any(|q| (q.dot(m) - d).abs() > 5e-3) {
                    continue;
                }
                let (a, b) = (s[0].dot(along), s[1].dot(along));
                let (a, b) = (a.min(b).max(lo), a.max(b).min(hi));
                if b - a > 1e-2 {
                    out.push((m * d + along * a, m * d + along * b, m));
                }
            }
        }
    }
    out.sort_by(|a: &(Vec2, Vec2, Vec2), b| (b.1 - b.0).length().total_cmp(&(a.1 - a.0).length()));
    out
}

/// Spots on the faces themselves where a view looks at them: the middles of their biggest pieces.
pub(crate) fn seen_face_on(prep: &Prep, view: View, faces: &[usize]) -> Vec<Vec2> {
    let basis = view.basis();
    let (r, u, t) = basis;
    let occ = Occ::new(&prep.mesh, basis);
    let mut all: Vec<(f64, Vec2)> = Vec::new();
    for (tri, f) in prep.mesh.triangles.iter().zip(&prep.mesh.tri_face) {
        if !faces.contains(&f.ix()) {
            continue;
        }
        let [a, b, c] = tri.map(|i| prep.mesh.positions[i as usize]);
        let n = (b - a).cross(c - a);
        let q = (a + b + c) / 3.0;
        let area = n.dot(t) / 2.0;
        if area > 0.15 * n.length() && !occ.hidden(v3(q.dot(r), q.dot(u), q.dot(t)), 0.02 + 2e-4 * prep.diag) {
            all.push((area, v2(q.dot(r), q.dot(u))));
        }
    }
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    all.into_iter().take(8).map(|x| x.1).collect()
}
