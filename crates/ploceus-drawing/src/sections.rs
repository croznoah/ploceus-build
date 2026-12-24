//! A shape with no sizes to give it by (twisted, swept, drawn through points): outlines across it,
//! drawn one over the other, and a table of their points.

use super::*;
use crate::layout::Paper;

/// What x, y and z are on the sheets.
pub(crate) const XYZ: &str = "X ACROSS THE FRONT VIEW, Y INTO IT, Z UP IT, FROM THE PART'S LOWER LEFT FRONT CORNER";
const NAMES: [&str; 3] = ["X", "Y", "Z"];
const ROW: f64 = 3.4;
const SIZE: f64 = 2.1;
const COLUMN: f64 = 25.0;
/// The room the outlines have on the first sheet.
const PICTURE: f64 = 92.0;

/// One line across the shape: its points in order, whether each is a corner, whether it closes.
struct Outline {
    pts: Vec<(Vec2, bool)>,
    closed: bool,
}

struct Cut {
    at: f64,
    lines: Vec<Outline>,
}

/// A run of points with those left out that a line past them misses by less than `tol`.
fn thinned(p: &[Vec2], tol: f64) -> Vec<usize> {
    let mut keep = vec![false; p.len()];
    keep[0] = true;
    keep[p.len() - 1] = true;
    let mut todo = vec![(0, p.len() - 1)];
    while let Some((a, z)) = todo.pop() {
        let d = p[z] - p[a];
        let l = d.length();
        let off = |q: Vec2| if l < 1e-9 { (q - p[a]).length() } else { ((q.x - p[a].x) * d.y - (q.y - p[a].y) * d.x).abs() / l };
        let far = (a + 1..z).map(|i| (off(p[i]), i)).max_by(|x, y| x.0.total_cmp(&y.0));
        if let Some((o, i)) = far
            && o > tol
        {
            keep[i] = true;
            todo.extend([(a, i), (i, z)]);
        }
    }
    (0..p.len()).filter(|i| keep[*i]).collect()
}

type Tris = Vec<[Vec3; 3]>;

/// The lines these triangles make on a plane `h` along `dir`, as points across it.
fn lines_at(tris: &Tris, (dir, a, b): (Vec3, Vec3, Vec3), h: f64) -> Vec<(Vec<Vec2>, bool)> {
    let key = |p: Vec2| ((p.x * 500.0).round() as i64, (p.y * 500.0).round() as i64);
    let mut at: std::collections::BTreeMap<(i64, i64), (Vec2, Vec<(i64, i64)>)> = Default::default();
    for p in tris {
        let hits: Vec<Vec2> = (0..3).filter_map(|i| {
            let (p, q) = (p[i], p[(i + 1) % 3]);
            let (x, y) = (p.dot(dir) - h, q.dot(dir) - h);
            ((x < 0.0) != (y < 0.0)).then(|| p + (q - p) * (x / (x - y))).map(|r| v2(r.dot(a), r.dot(b)))
        }).collect();
        if let [p, q] = hits[..]
            && key(p) != key(q)
        {
            at.entry(key(p)).or_insert((p, Vec::new())).1.push(key(q));
            at.entry(key(q)).or_insert((q, Vec::new())).1.push(key(p));
        }
    }
    let mut out = Vec::new();
    // Open ones from their ends first, then those that close.
    while let Some(start) = at.iter().find(|x| x.1.1.len() == 1).or_else(|| at.iter().find(|x| !x.1.1.is_empty())).map(|x| *x.0) {
        let (mut line, mut k) = (vec![at[&start].0], start);
        while let Some(n) = at.get_mut(&k).and_then(|x| x.1.pop()) {
            let back = &mut at.get_mut(&n).expect("both ends are in it").1;
            if let Some(i) = back.iter().position(|x| *x == k) {
                back.remove(i);
            }
            line.push(at[&n].0);
            k = n;
        }
        if line.len() > 1 {
            out.push((line, k == start));
        }
    }
    out
}

/// How far they go along a direction.
fn span(tris: &Tris, d: Vec3) -> (f64, f64) {
    tris.iter().flatten().map(|p| p.dot(d)).fold((f64::INFINITY, f64::NEG_INFINITY), |m, x| (m.0.min(x), m.1.max(x)))
}

/// Round about one of the directions: which, where its middle is, and how wide it is all along it
/// (each side of it that is a line of its own).
fn turned(tris: &Tris, t: [Vec3; 3], low: [f64; 3], tol: f64) -> Option<(usize, [f64; 2], Vec<Vec<Vec2>>)> {
    const STEPS: usize = 160;
    (0..3).find_map(|d| {
        let (a, b) = match d { 0 => (1, 2), 1 => (0, 2), _ => (0, 1) };
        let (lo, hi) = span(tris, t[d]);
        let mut mid: Option<Vec2> = None;
        let mut at = |k: f64| -> Option<Vec<f64>> {
            let lines = lines_at(tris, (t[d], t[a], t[b]), lo + k * (hi - lo));
            let mut out = Vec::new();
            for (p, closed) in &lines {
                let c = (p.iter().fold(v2(f64::INFINITY, f64::INFINITY), |m, q| v2(m.x.min(q.x), m.y.min(q.y))) + p.iter().fold(v2(f64::NEG_INFINITY, f64::NEG_INFINITY), |m, q| v2(m.x.max(q.x), m.y.max(q.y)))) * 0.5;
                let c = *mid.get_or_insert(c);
                let r = p.iter().map(|q| (*q - c).length()).fold((f64::INFINITY, f64::NEG_INFINITY), |m, x| (m.0.min(x), m.1.max(x)));
                // (The chords of what it is drawn with are a little inside it.)
                if !closed || p.len() < 8 || r.1 - r.0 > 0.03 {
                    return None;
                }
                out.push(2.0 * r.1);
            }
            out.sort_by(f64::total_cmp);
            (!out.is_empty()).then_some(out)
        };
        let first = at(0.5)?;
        let all: Vec<(f64, Vec<f64>)> = (0..=STEPS).map(|i| i as f64 / STEPS as f64).map(|k| Some((lo + k * (hi - lo) - low[d], at(k.clamp(2e-4, 1.0 - 2e-4))?))).collect::<Option<_>>()?;
        if all.iter().any(|x| x.1.len() != first.len()) {
            return None;
        }
        let sides = (0..first.len()).map(|j| {
            let line: Vec<Vec2> = all.iter().map(|x| v2(x.0, x.1[j])).collect();
            thinned(&line, tol).into_iter().map(|i| line[i]).collect()
        }).collect();
        let c = mid?;
        Some((d, [c.x - low[a], c.y - low[b]], sides))
    })
}

/// The outlines across some faces: along which of the directions, and each.
fn cuts(tris: &Tris, t: [Vec3; 3], low: [f64; 3], tol: f64) -> (usize, Vec<Cut>, bool) {
    let span = |d: usize| span(tris, t[d]);
    let across = |d: usize| (t[d], t[(d + 1) % 3], t[(d + 2) % 3]);
    // (x before y before z in the table.)
    let across = |d: usize| if d == 1 { let (n, z, x) = across(d); (n, x, z) } else { across(d) };
    // The same all the way along one of them: one outline will do.
    let long = |l: &[(Vec<Vec2>, bool)]| {
        let mut sum = [0.0; 3];
        for p in l.iter().flat_map(|l| l.0.windows(2)) {
            let (m, w) = ((p[0] + p[1]) * 0.5, (p[1] - p[0]).length());
            sum = [sum[0] + w, sum[1] + w * m.x, sum[2] + w * m.y];
        }
        sum.map(|s| s / if s.abs() > 1.0 { s.abs().sqrt().max(1.0) } else { 1.0 })
    };
    let same = (0..3).find(|&d| {
        let (lo, hi) = span(d);
        let of = [0.03, 0.31, 0.64, 0.97].map(|k| long(&lines_at(tris, across(d), lo + k * (hi - lo))));
        of[0][0] > 1e-3 && of.iter().all(|x| x.iter().zip(&of[0]).all(|(a, b)| (a - b).abs() < 0.02))
    });
    let d = same.unwrap_or_else(|| (0..3).max_by(|a, b| { let l = |d: usize| { let s = span(d); s.1 - s.0 }; l(*a).total_cmp(&l(*b)) }).unwrap_or(2));
    let (lo, hi) = span(d);
    let n = if same.is_some() { 1 } else { 11 };
    let basis = across(d);
    let from = v2(t.iter().zip(low).find(|x| x.0.dot(basis.1) > 0.5).map_or(0.0, |x| x.1), t.iter().zip(low).find(|x| x.0.dot(basis.2) > 0.5).map_or(0.0, |x| x.1));
    let all = (0..n).map(|i| {
        // (Just inside its ends.)
        let k = if n == 1 { 0.5 } else { (i as f64 / (n - 1) as f64).clamp(2e-4, 1.0 - 2e-4) };
        let h = lo + k * (hi - lo);
        let lines = lines_at(tris, basis, h).into_iter().map(|(p, closed)| {
            // A closed one starts at a corner if it has one.
            let turn = |a: Vec2, b: Vec2, c: Vec2| { let (u, v) = ((b - a).normalized(), (c - b).normalized()); u.dot(v) < 0.9 };
            let m = p.len() - closed as usize;
            let corner = |i: usize| if closed { turn(p[(i + m - 1) % m], p[i % m], p[(i + 1) % m]) } else { i > 0 && i + 1 < m && turn(p[i - 1], p[i], p[i + 1]) };
            let first = if closed { (0..m).find(|&i| corner(i)).unwrap_or(0) } else { 0 };
            let order: Vec<usize> = if closed { (0..=m).map(|i| (first + i) % m).collect() } else { (0..m).collect() };
            let pts: Vec<Vec2> = order.iter().map(|&i| p[i]).collect();
            // Each stretch between corners on its own; one with none in two halves.
            let mut stops: Vec<usize> = (0..pts.len()).filter(|&i| i == 0 || i + 1 == pts.len() || corner(order[i])).collect();
            if stops.len() == 2 && closed {
                stops.insert(1, pts.len() / 2);
            }
            let mut keep: Vec<usize> = stops.windows(2).flat_map(|w| thinned(&pts[w[0]..=w[1]], tol).into_iter().map(|i| i + w[0]).collect::<Vec<_>>()).collect();
            keep.dedup();
            if closed {
                keep.pop();
            }
            Outline { pts: keep.into_iter().map(|i| (pts[i] - from, corner(order[i]))).collect(), closed }
        }).collect();
        let k = if n == 1 { 0.5 } else { i as f64 / (n - 1) as f64 };
        Cut { at: lo + k * (hi - lo) - low[d], lines }
    }).collect();
    (d, all, same.is_some())
}

/// The sheets of tables for `free`, the faces that have no sizes.
pub(crate) fn sheets(model: &Model, part: &PartModel, opts: &Options, prep: &Prep, turn: Turn, free: &[Vec<usize>]) -> Vec<Doc> {
    let t = [turn.x, turn.y, turn.z];
    let corners = [prep.lo, prep.hi];
    let low = t.map(|d| [(0, 0, 0), (1, 0, 0), (0, 1, 0), (0, 0, 1), (1, 1, 0), (1, 0, 1), (0, 1, 1), (1, 1, 1)].iter().map(|&(i, j, k): &(usize, usize, usize)| v3(corners[i].x, corners[j].y, corners[k].z).dot(d)).fold(f64::INFINITY, f64::min));
    let paper = Paper::of(opts.sheet);
    let region = paper.region;
    let rows = ((region.y1 - region.y0) / ROW) as usize - 1;
    if free.is_empty() {
        return Vec::new();
    }
    // The tables, a cell to a line: words, bold, where from its column's left.
    type Cell = Vec<(String, bool, f64, Anchor)>;
    let mut cells: Vec<Cell> = Vec::new();
    // (What begins here stands off what is over it, and is not left alone at a column's foot.)
    let begin = |cells: &mut Vec<Cell>, least: usize| {
        if !cells.len().is_multiple_of(rows) {
            cells.push(Vec::new());
        }
        let last = rows - cells.len() % rows;
        if last < least {
            cells.extend((0..last).map(|_| Vec::new()));
        }
    };
    let names = |a: &str, b: &str| -> Cell { vec![(a.into(), false, 10.5, Anchor::End), (b.into(), false, 20.5, Anchor::End)] };
    let pair = |p: Vec2| -> Cell { vec![(num(p.x), false, 10.5, Anchor::End), (num(p.y), false, 20.5, Anchor::End)] };
    let (mut near, mut kinds) = (0.0f64, [false; 3]);
    let mut drawn: Vec<Outline> = Vec::new();
    for (i, faces) in free.iter().enumerate() {
        let on: std::collections::HashSet<usize> = faces.iter().copied().collect();
        let tris: Tris = prep.mesh.triangles.iter().zip(&prep.mesh.tri_face).filter(|x| on.contains(&x.1.ix())).map(|x| x.0.map(|i| prep.mesh.positions[i as usize])).collect();
        if free.len() > 1 {
            begin(&mut cells, 6);
            cells.push(vec![(format!("{}: {}", i + 1, prep.body.faces[faces[0]].tag.feature.replace('_', " ").to_uppercase()), true, 1.0, Anchor::Start)]);
        }
        if let Some((d, mid, sides)) = turned(&tris, t, low, 0.05) {
            near = near.max(0.05);
            kinds[0] = true;
            let (a, b) = match d { 0 => (1, 2), 1 => (0, 2), _ => (0, 1) };
            for (j, line) in sides.iter().enumerate() {
                begin(&mut cells, 5);
                cells.push(vec![(if j == 0 { format!("ROUND ABOUT {} {}, {} {}", NAMES[a], num(mid[0]), NAMES[b], num(mid[1])) } else { "AND".into() }, j == 0, 1.0, Anchor::Start)]);
                cells.push(names(NAMES[d], "Ø"));
                cells.extend(line.iter().map(|p| pair(*p)));
            }
            if free.len() == 1 {
                for line in &sides {
                    let half = |k: f64| Outline { pts: line.iter().map(|p| (v2(k * p.y / 2.0, p.x), false)).collect(), closed: false };
                    drawn.extend([half(1.0), half(-1.0)]);
                }
            }
            continue;
        }
        // As near as goes on two sheets or so.
        let count = |c: &[Cut]| c.iter().flat_map(|c| &c.lines).map(|l| l.pts.len() + 1).sum::<usize>();
        let most = 14 * rows / free.len().min(4);
        let (tol, (d, all, same)) = [0.05, 0.1, 0.2, 0.4].into_iter().map(|t0| (t0, cuts(&tris, t, low, t0))).find(|x| x.0 >= 0.4 || count(&x.1.1) < most).expect("the last is taken");
        near = near.max(tol);
        kinds[if same { 1 } else { 2 }] = true;
        let (a, b) = match d { 0 => (1, 2), 1 => (0, 2), _ => (0, 1) };
        for c in all.iter().filter(|c| !c.lines.is_empty()) {
            for (j, l) in c.lines.iter().enumerate() {
                if j == 0 {
                    begin(&mut cells, 4);
                    let (from, to) = span(&tris, t[d]);
                    let head = if same { format!("{} {} TO {}", NAMES[d], num(from - low[d]), num(to - low[d])) } else { format!("{} = {}", NAMES[d], num(c.at)) };
                    cells.push(vec![(head, true, 1.0, Anchor::Start)]);
                    cells.push(names(NAMES[a], NAMES[b]));
                } else {
                    cells.push(vec![("NEXT".into(), false, 1.0, Anchor::Start)]);
                }
                cells.extend(l.pts.iter().map(|(p, corner)| {
                    let mut row = pair(*p);
                    if *corner {
                        row.push(("*".into(), false, 21.5, Anchor::Start));
                    }
                    row
                }));
            }
        }
        if free.len() == 1 {
            drawn = all.into_iter().flat_map(|c| c.lines).collect();
        }
    }
    let mut notes = vec!["DIMENSIONS IN MILLIMETRES".to_string(), XYZ.to_string()];
    if kinds[0] {
        notes.push("ROUND SHAPES: HOW WIDE ALL ALONG THEM".into());
    }
    if kinds[1] || kinds[2] {
        notes.push("OUTLINES ACROSS THE SHAPE, SMOOTH FROM EACH TO THE NEXT; * IS A CORNER".into());
    }
    notes.push(format!("POINTS IN ORDER, ON A SMOOTH CURVE; STRAIGHT LINES BETWEEN THEM ARE WITHIN {}", num(near)));
    let mut out = Vec::new();
    let mut left: &[Cell] = &cells;
    while !left.is_empty() {
        let mut b = Builder::local(region);
        b.line(paper.border(), Pen::Frame);
        let mut x = region.x0;
        let mut scale = "NONE".to_string();
        if out.is_empty() && !drawn.is_empty() {
            let ends = drawn.iter().flat_map(|l| &l.pts).fold((v2(f64::INFINITY, f64::INFINITY), v2(f64::NEG_INFINITY, f64::NEG_INFINITY)), |m, p| (v2(m.0.x.min(p.0.x), m.0.y.min(p.0.y)), v2(m.1.x.max(p.0.x), m.1.y.max(p.0.y))));
            let size = ends.1 - ends.0;
            let high = region.y1 - region.y0;
            let (s, says) = pick_scale(((PICTURE - 10.0) / size.x.max(1e-3)).min((high - 14.0) / size.y.max(1e-3)));
            scale = says.into();
            let mid = (ends.0 + ends.1) * 0.5;
            let on = |p: Vec2| (region.x0 + PICTURE / 2.0 - 3.0 + s * (p.x - mid.x), region.y0 + high / 2.0 - 4.0 - s * (p.y - mid.y));
            for l in &drawn {
                let mut pts: Vec<(f64, f64)> = l.pts.iter().map(|p| on(p.0)).collect();
                if l.closed {
                    pts.push(pts[0]);
                }
                b.line(pts, Pen::Iso);
                if !kinds[0] {
                    let (a, z) = (on(l.pts[0].0), 0.8);
                    b.line(vec![(a.0 - z, a.1 - z), (a.0 + z, a.1 + z)], Pen::Thin);
                    b.line(vec![(a.0 - z, a.1 + z), (a.0 + z, a.1 - z)], Pen::Thin);
                }
            }
            b.label(region.x0 + PICTURE / 2.0 - 3.0, region.y0 + high / 2.0 + s * size.y / 2.0 + 2.0, if kinds[0] { "CUT THROUGH ITS MIDDLE" } else { "OUTLINES (x WHERE EACH STARTS)" }, 2.5, Anchor::Middle, false);
            x += PICTURE;
        }
        title_block(&mut b, paper.title, model, part, opts, &scale);
        while x + COLUMN <= region.x1 + 1e-6 && !left.is_empty() {
            let (now, rest) = left.split_at(rows.min(left.len()));
            for (k, row) in now.iter().enumerate() {
                for (says, bold, dx, anchor) in row {
                    let room = (COLUMN - 2.0 - dx) / text_w(says, 1.0).max(1e-6) / 1.08;
                    b.label(x + dx, region.y0 + ROW * (k + 1) as f64, says, if *anchor == Anchor::Start { SIZE.min(room.max(0.8)) } else { SIZE }, *anchor, *bold);
                }
            }
            left = rest;
            x += COLUMN;
        }
        layout::write_notes(&mut b, &paper, &notes);
        out.push(Doc { w: paper.w, h: paper.h, items: b.items, scale });
    }
    out
}
