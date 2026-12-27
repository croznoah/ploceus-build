//! Where everything goes on a part's sheet.
//!
//! Each view is drawn on its own first, with all that belongs to it: sizes under it and to its
//! left, what is said of its holes and faces in a column beside it (a turned part's steps in a row
//! over it). Then the views are set out as third-angle projection has them, at the largest scale
//! at which they fit with all they carry, and the paper left over is shared between them.
//!
//! A size is given once, on the view with room for it; a view with the same lines as another is
//! left out; and a long part lies along the sheet.
//!
//! What the sheet has to say for the part to be made from it alone is worked out first (`cover`).
//! What would crowd a view goes on a larger one of its own, on a sheet after this, and shapes with
//! no sizes to give follow as tables of points (`sections`).

use super::*;
use crate::cover::{self, Cover};
use ploceus_kernel::par::map;

/// A view on the way to the sheet, drawn with its outline's top left corner at (0, 0).
struct Group<'a> {
    b: Builder,
    p: Placed<'a>,
    calls: Vec<Call>,
    /// Steps of a turned part, said over it.
    over: Vec<Over>,
    ords: (Vec<f64>, Vec<f64>),
}

/// A place along a view, given from its zero.
pub(crate) struct Mark {
    /// Where on the paper.
    pub at: f64,
    pub says: String,
    pub exact: bool,
    /// How near the view's side what is there comes; none for a middle, which has its own line.
    pub from: Option<f64>,
}

/// A place on the view that shows it best, in the view's own directions.
struct Stand {
    at: f64,
    middle: bool,
    /// How far what is there goes, the other way.
    span: Option<(f64, f64)>,
}

impl Stand {
    /// Whether it is among those off the sheet: its edges and steps from 1, its middles from 2.
    fn off(&self, off: u8) -> bool {
        off >= if self.middle { 2 } else { 1 }
    }
}

/// Something pointed out.
pub(crate) struct Call {
    rows: Vec<Row>,
    /// Which of the design's lines it says.
    from: Vec<usize>,
    spots: Vec<Spot>,
}

/// A step of a turned part: where its size across meets the outline, above and below.
struct Over {
    rows: Vec<Row>,
    from: Vec<usize>,
    top: (f64, f64),
    bottom: (f64, f64),
    long: f64,
}

/// How tall each row of a block is, how wide the block, and how far down it a leader meets it.
fn block(rows: &[Row]) -> (Vec<f64>, f64, f64) {
    // (A frame or a triangle under text keeps a little off it.)
    let tall: Vec<f64> = rows.iter().enumerate().map(|(i, r)| r.size().1 + if matches!(r, Row::Text(_)) && matches!(rows.get(i + 1), Some(Row::Frame(..) | Row::Datum(_))) { 0.8 } else { 0.0 }).collect();
    let wide = rows.iter().map(|r| r.size().0).fold(0.0, f64::max);
    let meets = match &rows[0] {
        _ if rows.iter().all(|r| matches!(r, Row::Text(_))) => tall.iter().sum::<f64>() / 2.0,
        Row::Datum(_) => 0.0,
        r => r.size().1 / 2.0,
    };
    (tall, wide, meets)
}

/// Blocks this tall, wanted with their tops here (in order), set apart by `gap` and moved as little
/// as that allows.
fn stack(want: &[f64], tall: &[f64], gap: f64) -> Vec<f64> {
    let mut before = 0.0;
    let offs: Vec<f64> = tall.iter().map(|t| { let o = before; before += t + gap; o }).collect();
    let free: Vec<f64> = want.iter().zip(&offs).map(|(w, o)| w - o).collect();
    spread(&free, 0.0).iter().zip(&offs).map(|(f, o)| f + o).collect()
}

fn cross(a: ((f64, f64), (f64, f64)), b: ((f64, f64), (f64, f64))) -> bool {
    let side = |p: (f64, f64), q: (f64, f64), r: (f64, f64)| (q.0 - p.0) * (r.1 - p.1) - (q.1 - p.1) * (r.0 - p.0);
    side(a.0, a.1, b.0) * side(a.0, a.1, b.1) < 0.0 && side(b.0, b.1, a.0) * side(b.0, b.1, a.1) < 0.0
}

/// Whether a line goes through a box.
fn through(a: (f64, f64), z: (f64, f64), r: &Rect) -> bool {
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for (p, d, lo, hi) in [(a.0, z.0 - a.0, r.x0, r.x1), (a.1, z.1 - a.1, r.y0, r.y1)] {
        if d.abs() < 1e-9 {
            if p <= lo || p >= hi {
                return false;
            }
            continue;
        }
        let (u, v) = ((lo - p) / d, (hi - p) / d);
        t0 = t0.max(u.min(v));
        t1 = t1.min(u.max(v));
    }
    t0 < t1
}

fn off_line(p: (f64, f64), a: (f64, f64), z: (f64, f64)) -> f64 {
    let d = (z.0 - a.0, z.1 - a.1);
    let t = (((p.0 - a.0) * d.0 + (p.1 - a.1) * d.1) / (d.0 * d.0 + d.1 * d.1).max(1e-12)).clamp(0.0, 1.0);
    (a.0 + d.0 * t - p.0).dhypot(a.1 + d.1 * t - p.1)
}

impl Builder {
    pub(crate) fn local(view: Rect) -> Builder {
        Builder { items: Vec::new(), taken: Vec::new(), views: vec![view] }
    }
    /// All that is drawn so far.
    pub(crate) fn extent(&self) -> Rect {
        let mut e = self.views[0];
        let mut add = |r: Rect| e = Rect { x0: e.x0.min(r.x0), y0: e.y0.min(r.y0), x1: e.x1.max(r.x1), y1: e.y1.max(r.y1) };
        for i in &self.items {
            match i {
                Item::Line { pts, .. } => pts.iter().for_each(|p| add(Rect { x0: p.0, y0: p.1, x1: p.0, y1: p.1 })),
                Item::Fill { pts } => pts.iter().for_each(|p| add(Rect { x0: p.0, y0: p.1, x1: p.0, y1: p.1 })),
                Item::Text { x, y, s, size, anchor, vertical, .. } => add(Builder::text_rect(*x, *y, s, *size, *anchor, *vertical)),
                Item::Arrow { .. } => {}
            }
        }
        e
    }
    /// Its items, moved.
    pub(crate) fn moved(self, dx: f64, dy: f64) -> impl Iterator<Item = Item> {
        self.items.into_iter().map(move |i| match i {
            Item::Line { pts, pen } => Item::Line { pts: pts.into_iter().map(|p| (p.0 + dx, p.1 + dy)).collect(), pen },
            Item::Arrow { tip, dir } => Item::Arrow { tip: (tip.0 + dx, tip.1 + dy), dir },
            Item::Fill { pts } => Item::Fill { pts: pts.map(|p| (p.0 + dx, p.1 + dy)) },
            Item::Text { x, y, s, size, anchor, vertical, bold, kind } => Item::Text { x: x + dx, y: y + dy, s, size, anchor, vertical, bold, kind },
        })
    }

    /// Places along the bottom of the view (or its top), each from one zero, `drop` further off it.
    pub(crate) fn places_along(&mut self, all: &[Mark], over: bool, drop: f64) {
        // (Drawn as they are under it, and turned over.)
        let (y, k) = if over { (self.views[0].y0, -1.0) } else { (self.views[0].y1, 1.0) };
        let want: Vec<f64> = all.iter().map(|a| a.at).collect();
        // (Crowded ones go right, off the corner where the others are.)
        let (mut from, corner) = (f64::NEG_INFINITY, want.first().map_or(0.0, |w| w.min(self.views[0].x0)));
        let mut ats = spread(&want, DIM + 1.2);
        for at in &mut ats {
            *at = at.max(corner).max(from);
            from = *at + DIM + 1.2;
        }
        // (Over it, clear of what is up its right side.)
        let mut to = if over { self.views[0].x1 + 1.0 } else { f64::INFINITY };
        for at in ats.iter_mut().rev() {
            *at = at.min(to);
            to = *at - DIM - 1.2;
        }
        let edge = y;
        let y = y + drop * k;
        for (Mark { at: x, says, exact, from: start }, at) in all.iter().zip(ats) {
            // (One off the view begins under what is beside it.)
            let top = if *x < self.views[0].x0 - 0.5 { y } else { edge };
            self.line(vec![(*x, start.unwrap_or(top) + k), (*x, y + 3.0 * k), (at, y + 5.0 * k)], Pen::Thin);
            self.text(at + DIM * 0.35, y + 6.2 * k, says, DIM, if over { Anchor::Start } else { Anchor::End }, true, TextKind::Dim);
            self.taken.push(Rect { x0: x.min(at) - 0.3, y0: y + (0.5 * k).min(5.0 * k), x1: x.max(at) + 0.3, y1: y + (0.5 * k).max(5.0 * k) });
            if *exact && !over {
                self.boxed(at - 1.9, y + 5.4, at + 1.9, y + 7.0 + text_w(says, DIM));
            }
        }
    }
    /// The same up its left side, or its right (sorted down the page).
    pub(crate) fn places_beside(&mut self, all: &[Mark], right: bool) {
        let (x, k) = if right { (self.views[0].x1, -1.0) } else { (self.views[0].x0, 1.0) };
        let want: Vec<f64> = all.iter().map(|a| a.at).collect();
        // (Crowded ones go up, off the corner.)
        let mut ats = spread(&want, DIM + 1.2);
        let mut to = want.last().map_or(0.0, |w| w.max(self.views[0].y1));
        for at in ats.iter_mut().rev() {
            *at = at.min(to);
            to = *at - DIM - 1.2;
        }
        if right {
            let mut from = self.views[0].y0 - 1.0;
            for at in &mut ats {
                *at = at.max(from);
                from = *at + DIM + 1.2;
            }
        }
        for (Mark { at: y, says, exact, from: start }, at) in all.iter().zip(ats) {
            self.line(vec![(start.unwrap_or(x) - k, *y), (x - 3.0 * k, *y), (x - 5.0 * k, at)], Pen::Thin);
            self.text(x - 6.2 * k, at + DIM * 0.35, says, DIM, if right { Anchor::Start } else { Anchor::End }, false, TextKind::Dim);
            self.taken.push(Rect { x0: x + (-5.0 * k).min(-0.5 * k), y0: y.min(at) - 0.3, x1: x + (-5.0 * k).max(-0.5 * k), y1: y.max(at) + 0.3 });
            if *exact && !right {
                self.boxed(x - 7.0 - text_w(says, DIM), at - 1.9, x - 5.4, at + 1.9);
            }
        }
    }
    pub(crate) fn name_view(&mut self, says: &str, y: f64) {
        let at = ((self.views[0].x0 + self.views[0].x1) / 2.0, y);
        self.items.push(Item::Text { x: at.0, y: at.1, s: says.into(), size: 2.5, anchor: Anchor::Middle, vertical: false, bold: false, kind: TextKind::Label });
        self.taken.push(Builder::text_rect(at.0, at.1, says, 2.5, Anchor::Middle, false));
    }

    /// All that is pointed out in a view, in columns beside it.
    pub(crate) fn callouts(&mut self, calls: Vec<Call>) {
        let (left, right) = sides(calls, &self.views[0]);
        self.column(&right, true);
        self.column(&left, false);
    }

    /// Blocks of rows in a column to the right of all that is drawn (or its left), each with a
    /// leader from the best of its spots.
    fn column(&mut self, calls: &[Call], right: bool) {
        if calls.is_empty() {
            return;
        }
        const GAP: f64 = 3.2;
        let e = self.extent();
        let view = self.views[0];
        let s = if right { 1.0 } else { -1.0 };
        let elbow = if right { e.x1 + 5.0 } else { e.x0 - 5.0 };
        let sizes: Vec<(Vec<f64>, f64, f64)> = calls.iter().map(|c| block(&c.rows)).collect();
        let tall: Vec<f64> = sizes.iter().map(|z| z.0.iter().sum()).collect();
        // Each could be led from any of its spots, at any of these slopes.
        let options: Vec<Vec<(usize, f64)>> = calls
            .iter()
            .map(|c| {
                let of = |(i, q): (usize, &Spot)| {
                    let run = (elbow - q.at.0).abs();
                    [-1.0, -0.6, -0.35, -0.2, 0.0, 0.2, 0.35, 0.6, 1.0].map(|k: f64| (i, q.at.1 + (k * run).clamp(-45.0, 45.0)))
                };
                c.spots.iter().enumerate().flat_map(of).collect()
            })
            .collect();
        let lay = |pick: &[usize]| -> Vec<((f64, f64), (f64, f64), f64)> {
            let want: Vec<f64> = pick.iter().enumerate().map(|(i, &o)| options[i][o].1 - sizes[i].2).collect();
            let mut order: Vec<usize> = (0..pick.len()).collect();
            order.sort_by(|&a, &b| want[a].total_cmp(&want[b]).then(a.cmp(&b)));
            let tops = stack(&order.iter().map(|&i| want[i]).collect::<Vec<_>>(), &order.iter().map(|&i| tall[i]).collect::<Vec<_>>(), GAP);
            let mut out = vec![((0.0, 0.0), (0.0, 0.0), 0.0); pick.len()];
            for (&i, top) in order.iter().zip(tops) {
                let q = &calls[i].spots[options[i][pick[i]].0];
                let end = (elbow, top + sizes[i].2);
                let l = (end.0 - q.at.0).dhypot(end.1 - q.at.1).max(1e-9);
                out[i] = ((q.at.0 + (end.0 - q.at.0) * q.r / l, q.at.1 + (end.1 - q.at.1) * q.r / l), end, top);
            }
            out
        };
        // (Every part of it adds: past `most`, how much no longer matters.)
        let cost = |pick: &[usize], most: f64| -> f64 {
            let at = lay(pick);
            let mut sum = 0.0;
            for (i, (a, z, top)) in at.iter().enumerate() {
                let q = &calls[i].spots[options[i][pick[i]].0];
                let (dx, dy) = (z.0 - a.0, z.1 - a.1);
                let l = dx.dhypot(dy).max(1e-9);
                sum += l + q.worse;
                if sum >= most {
                    return f64::INFINITY;
                }
                // A leader comes from outside, and does not lie along a centre line or stand on end.
                if (dx * q.away.0 + dy * q.away.1) / l < q.least {
                    sum += 200.0;
                }
                let flat = (dy / l).abs();
                if q.end != End::Bare && flat < 0.12 {
                    sum += 12.0;
                }
                if flat > 0.8 {
                    sum += 15.0;
                }
                sum += 1.2 * ((view.y0 - 10.0 - top).max(0.0) + (top + tall[i] - view.y1 - 14.0).max(0.0));
                // (Over a dimension's line is no harm; over words it is.)
                sum += self.taken.iter().filter(|r| through(*a, *z, r)).map(|r| if (r.x1 - r.x0).min(r.y1 - r.y0) < 1.3 { 12.0 } else { 45.0 }).sum::<f64>();
                for (j, (c, y, _)) in at.iter().enumerate() {
                    if j < i && cross((*a, *z), (*c, *y)) {
                        sum += 60.0;
                    }
                    let o = &calls[j].spots[options[j][pick[j]].0];
                    if j != i && o.r > 0.0 && off_line(o.at, *a, *z) < o.r + 0.6 {
                        sum += 9.0;
                    }
                }
            }
            sum
        };
        // Each in turn put where it is best, from a few beginnings.
        let settle = |mut pick: Vec<usize>| {
            let mut best = cost(&pick, f64::INFINITY);
            for _ in 0..8 {
                let was = best;
                for i in 0..calls.len() {
                    for o in 0..options[i].len() {
                        let old = std::mem::replace(&mut pick[i], o);
                        let c = cost(&pick, best);
                        if c < best - 1e-9 { best = c } else { pick[i] = old }
                    }
                }
                if best > was - 1e-9 {
                    break;
                }
            }
            (best, pick)
        };
        let begin = map(&[4usize, 1, 7], |&k| settle(vec![k; calls.len()]));
        let (_, pick) = begin.into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).expect("there are three");
        for (i, (a, z, top)) in lay(&pick).into_iter().enumerate() {
            let q = &calls[i].spots[options[i][pick[i]].0];
            let (rows, wide, _) = &sizes[i];
            let text = z.0 + s * 3.8;
            let x = if right { text } else { text - wide };
            // (A triangle alone stands on the leader's own end.)
            let end = if matches!(calls[i].rows[0], Row::Datum(_)) { text + s * exact::FRAME } else { z.0 + s * 3.0 };
            self.line(vec![a, z, (end, z.1)], Pen::Thin);
            let l = (z.0 - a.0).dhypot(z.1 - a.1).max(1e-9);
            match q.end {
                End::Arrow => self.arrow(a, ((a.0 - z.0) / l, (a.1 - z.1) / l)),
                End::Dot => {
                    let at = |i: usize| { let t = i as f64 * TAU / 8.0; (a.0 + 0.55 * t.dcos(), a.1 + 0.55 * t.dsin()) };
                    self.items.extend((0..8).map(|i| Item::Fill { pts: [a, at(i), at(i + 1)] }));
                }
                End::Bare => {}
            }
            let mut y = top;
            for (row, h) in calls[i].rows.iter().zip(rows) {
                self.row(row, x, y, *wide, (text, if right { Anchor::Start } else { Anchor::End }));
                y += h;
            }
            self.taken.push(Rect { x0: x, y0: top, x1: x + wide, y1: y });
        }
    }

    /// Blocks of rows side by side over the view, or under it, each on a line up from its step.
    fn row_over(&mut self, steps: &[&Over], above: bool) {
        if steps.is_empty() {
            return;
        }
        let e = self.extent();
        let sizes: Vec<(Vec<f64>, f64, f64)> = steps.iter().map(|o| block(&o.rows)).collect();
        let tall = sizes.iter().map(|z| z.0.iter().sum::<f64>()).fold(0.0, f64::max);
        // The line goes up at the left of its block.
        const LEAD: f64 = 3.8;
        // From the middle of its step, or to one side of what stands over that.
        let ends: Vec<((f64, f64), (f64, f64))> = steps.iter().map(|o| {
            let hits = |k: f64| {
                let x = o.top.0 + k * o.long;
                let (a, z) = if above { (o.top.1, e.y0 - 1.0) } else { (o.bottom.1, e.y1 + 1.0) };
                self.taken.iter().filter(|r| (r.y1 - r.y0) > 1.3 && through((x, a), (x, z), &r.grow(0.8))).count()
            };
            let k = [0.0, -0.2, 0.2, -0.3, 0.3, -0.38, 0.38].into_iter().min_by_key(|&k| hits(k)).unwrap_or(0.0);
            ((o.top.0 + k * o.long, o.top.1), (o.bottom.0 + k * o.long, o.bottom.1))
        }).collect();
        let want: Vec<f64> = ends.iter().map(|o| o.0.0).collect();
        let at = stack(&want, &sizes.iter().map(|z| z.1 + LEAD).collect::<Vec<_>>(), 5.0);
        let lean = want.iter().zip(&at).map(|(w, a)| (w - a).abs()).fold(0.0, f64::max);
        let room = 3.0 + (0.5 * lean).min(12.0);
        for (((o, (above_at, below_at)), (rows, wide, meets)), x) in steps.iter().zip(ends).zip(&sizes).zip(at) {
            let (tip, out, top) = if above { (above_at, e.y0, e.y0 - room - tall) } else { (below_at, e.y1, e.y1 + room) };
            let clear = if above { out - room } else { out + room };
            let shelf = top + meets;
            let mut line = vec![tip, (tip.0, out)];
            if (x - tip.0).abs() > 1e-6 {
                line.push((x, clear));
            }
            line.extend([(x, shelf), (x + 3.0, shelf)]);
            self.line(line, Pen::Thin);
            self.line(vec![above_at, below_at], Pen::Thin);
            self.arrow(above_at, (0.0, -1.0));
            self.arrow(below_at, (0.0, 1.0));
            let mut y = top;
            for (row, h) in o.rows.iter().zip(rows) {
                self.row(row, x + LEAD, y, *wide, (x + LEAD, Anchor::Start));
                y += h;
            }
            self.taken.push(Rect { x0: x, y0: top, x1: x + LEAD + wide, y1: y });
        }
    }

    /// The best place for a datum's triangle on these lines (from, to, and which way is out): how
    /// good, where, out, how far.
    fn stand_datum(&self, lines: &[Edge]) -> Option<(f64, (f64, f64), (f64, f64), f64)> {
        let mut cands: Vec<(f64, (f64, f64), (f64, f64), f64)> = Vec::new();
        for (a, b, out, worse) in lines {
            for t in [0.5, 0.25, 0.75, 0.12, 0.88, 0.38, 0.62] {
                let at = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
                // (Not over the end of a short line.)
                let room = (b.0 - a.0).dhypot(b.1 - a.1) * f64::min(t, 1.0 - t);
                for step in 0..24 {
                    let l = 2.4 + 2.0 * step as f64;
                    cands.push((l + worse + 4.0 * (t - 0.5f64).abs() + if room < 1.4 { 20.0 } else { 0.0 }, at, *out, l));
                }
            }
        }
        cands.sort_by(|a, b| a.0.total_cmp(&b.0));
        cands.into_iter().find(|(_, at, out, l)| {
            let h = exact::FRAME / 2.0;
            let far = l + h / out.0.abs().max(out.1.abs()).max(1e-9);
            let m = (at.0 + out.0 * far, at.1 + out.1 * far);
            let rect = Rect { x0: m.0 - h, y0: m.1 - h, x1: m.0 + h, y1: m.1 + h };
            let end = (at.0 + out.0 * l, at.1 + out.1 * l);
            !self.taken.iter().any(|t| t.hits(&rect.grow(0.6)) || through(*at, end, t)) && !self.views[0].hits(&rect.grow(-0.05))
        })
    }
}

/// A line in a view that a face is there: its ends, which way is out, and how much worse than the
/// best it is.
type Edge = ((f64, f64), (f64, f64), (f64, f64), f64);

/// Which way round the part is drawn.
fn turned_to(prep: &Prep, rounds: &[Round], room: (f64, f64)) -> Turn {
    let size = prep.hi - prep.lo;
    let of = |d: Vec3| (size.x * d.x).abs() + (size.y * d.y).abs() + (size.z * d.z).abs();
    // Something turned lies along the sheet, as it does in the lathe.
    let axis = rounds
        .iter()
        .filter(|rd| !rd.concave && rd.coverage >= 0.55)
        .filter(|rd| rd.h1 - rd.h0 >= 0.5 * of(rd.dir) && of(rd.dir) > 1.2 * 2.0 * rd.r_max)
        .find(|rd| {
            let [a, b] = [Vec3::X, Vec3::Y, Vec3::Z].iter().filter(|d| d.dot(rd.dir).abs() < 0.5).map(|d| of(*d)).collect::<Vec<_>>()[..] else { return false };
            let whole = |s: f64| (s - 2.0 * rd.r_max).abs() < 0.02 * s;
            whole(a) && whole(b) && rd.dir.dot(v3(1.0, 1.0, 1.0)).abs() < 1.0 + 1e-6
        })
        .map(|rd| rd.dir);
    let lying = Turn { x: Vec3::Z, y: Vec3::Y, z: -Vec3::X };
    let round = Turn { x: Vec3::Y, y: -Vec3::X, z: Vec3::Z };
    if let Some(d) = axis {
        return if d.z.abs() > 0.5 { lying } else if d.y.abs() > 0.5 { round } else { Turn::PLAIN };
    }
    // So does a post.
    if size.z > 4.0 * size.x.max(size.y) {
        return lying;
    }
    let scale = |w: f64, d: f64| pick_scale(((room.0 - 70.0) / (w + d)).min((room.1 - 50.0) / (d + size.z))).0;
    if size.y > 1.3 * size.x || size.y > size.x && scale(size.y, size.x) > scale(size.x, size.y) { round } else { Turn::PLAIN }
}

/// Whether two views have the same lines.
fn same_lines(a: &Proj, b: &Proj, diag: f64) -> bool {
    let cell = diag / 150.0;
    let marks = |p: &Proj| {
        let all: Vec<Vec2> = p.visible.iter().chain(&p.hidden).flat_map(|l| l.windows(2)).flat_map(|s| {
            let n = ((s[1] - s[0]).length() / (0.5 * cell)).ceil().max(1.0) as usize;
            (0..=n).map(move |i| s[0] + (s[1] - s[0]) * (i as f64 / n as f64)).collect::<Vec<_>>()
        }).collect();
        // (From the middle: how far along each axis it is does not matter.)
        let (mut lo, mut hi) = (v2(f64::INFINITY, f64::INFINITY), v2(f64::NEG_INFINITY, f64::NEG_INFINITY));
        for q in &all {
            lo = v2(lo.x.min(q.x), lo.y.min(q.y));
            hi = v2(hi.x.max(q.x), hi.y.max(q.y));
        }
        let mid = (lo + hi) * 0.5;
        all.iter().map(|q| (((q.x - mid.x) / cell).round() as i64, ((q.y - mid.y) / cell).round() as i64)).collect::<std::collections::HashSet<_>>()
    };
    let (p, q) = (marks(a), marks(b));
    let within = |p: &std::collections::HashSet<(i64, i64)>, q: &std::collections::HashSet<(i64, i64)>| {
        let near = |c: &&(i64, i64)| (-1..=1).any(|i| (-1..=1).any(|j| q.contains(&(c.0 + i, c.1 + j))));
        p.iter().filter(near).count() as f64 >= 0.99 * p.len() as f64
    };
    within(&p, &q) && within(&q, &p)
}

/// A part's sheets: all of it on the first where that is clear, and the views too busy for that each
/// on one of their own.
pub fn drawing(model: &Model, part: &PartModel, opts: &Options) -> Vec<Doc> {
    let _inches = ploceus_eval::precision::in_inches(model.inches);
    let Some(body) = &part.body else { return Vec::new() };
    let prep = Prep::new(body).quiet(cover::teeth(part));
    let rounds = rounds(&prep, Some(part));
    let sheet = Paper::of(opts.sheet);
    let turn = turned_to(&prep, &rounds, (sheet.region.x1 - sheet.region.x0, sheet.region.y1 - sheet.region.y0));
    let view = |kind| View { kind, turn };
    let seen = map(&[ViewKind::Front, ViewKind::Top, ViewKind::Right, ViewKind::Iso], |&k| (view(k), project(&prep, view(k), k != ViewKind::Iso)));
    let Ok([front, top, right, iso]) = <[(View, Proj); 4]>::try_from(seen) else { unreachable!("four asked for") };
    // A view with the same lines as the front one says nothing new, unless a hole faces it.
    let faced = |v: &View| rounds.iter().any(|rd| v.sees(rd) && rd.coverage >= 0.45);
    let twin = |v: &(View, Proj)| !faced(&v.0) && same_lines(&v.1, &front.1, prep.diag);
    let shown: Vec<&(View, Proj)> = if twin(&right) { vec![&front, &top] } else if twin(&top) { vec![&front, &right] } else { vec![&front, &top, &right] };
    let mut job = Job { model, part, opts, prep: &prep, rounds: &rounds, shown, iso: &iso, paper: sheet, cover: None, aims: Vec::new(), stands: Vec::new() };
    let cover = Cover::of(&prep, part, &rounds, turn, &|rd| job.called(rd), &|rd| job.is_turned(rd), &|rd| job.shown.iter().any(|v| v.0.sees(rd) && job.whole(v.0, rd.centre())));
    job.aims = job.shown.iter().map(|v| cover.aims(&prep, v.0)).collect();
    job.stands = job.stand(&cover);
    job.cover = Some(cover);
    let mut out = Vec::new();
    // The largest scale it all fits at. Many callouts want a smaller one; past two steps down the
    // rest of them go in the notes.
    let n = job.shown.len();
    // How much of each view's places is on a sheet of its own: none, its edges and steps, or the
    // middles of what is round too.
    let least = |s: f64| -> Vec<u8> { (0..n).map(|i| (0..2).find(|&k| !job.crowded(i, s, k)).unwrap_or(2)).collect() };
    let bare = SCALES.iter().position(|s| job.lay_out(*s, Some(0), &vec![2; n]).is_some()).unwrap_or(SCALES.len() - 1);
    let tries = || SCALES.iter().skip(bare).take(3);
    let full = tries().take(2).find_map(|s| Some((job.lay_out(*s, None, &vec![0; n])?, vec![0; n])));
    let found = full
        .or_else(|| tries().find_map(|s| Some((job.lay_out(*s, None, &least(s.0))?, least(s.0)))))
        .or_else(|| (1..3).find_map(|k| tries().find_map(|s| Some((job.lay_out(*s, None, &vec![k; n])?, vec![k; n])))));
    let ((first, rest), off) = found.unwrap_or_else(|| {
        let last = SCALES[(bare + 1).min(SCALES.len() - 1)];
        let all = vec![2; n];
        let d = (0..12).rev().find_map(|most| job.lay_out(last, Some(most), &all).or_else(|| job.lay_out(SCALES[bare], Some(most), &all)));
        (d.unwrap_or_else(|| job.set_out(SCALES[bare], Some(0), true, &all).expect("forced")), all)
    });
    out.push(first);
    out.extend((0..n).filter(|&i| job.stands[i].iter().flatten().any(|s| s.off(off[i]))).flat_map(|i| job.alone(i, off[i])));
    out.extend(job.more_notes(&rest));
    out.extend(sections::sheets(model, part, opts, &prep, turn, &job.cover.as_ref().expect("set").free));
    out
}

struct Job<'a> {
    model: &'a Model,
    part: &'a PartModel,
    opts: &'a Options,
    prep: &'a Prep<'a>,
    rounds: &'a [Round],
    shown: Vec<&'a (View, Proj)>,
    iso: &'a (View, Proj),
    paper: Paper,
    cover: Option<Cover>,
    /// For each view: where what the cover says can point, and the places it shows (across, up).
    aims: Vec<Vec<Vec<cover::Aim>>>,
    stands: Vec<[Vec<Stand>; 2]>,
}

/// A length inside the part that is given between arrows.
struct Inside {
    line: Option<usize>,
    across: bool,
    span: (f64, f64),
    from: [Option<f64>; 2],
    says: String,
}

impl<'a> Job<'a> {
    fn lay_out(&self, scale: (f64, &str), most: Option<usize>, off: &[u8]) -> Option<(Doc, Vec<String>)> {
        if (0..off.len()).any(|i| off[i] < 2 && self.crowded(i, scale.0, off[i])) {
            return None;
        }
        self.set_out(scale, most, false, off)
    }

    /// Whether something round has a callout of its own.
    fn called(&self, rd: &Round) -> bool {
        (rd.is_hole() || (!rd.concave && rd.dia.is_some() && rd.coverage >= 0.55 && !self.is_turned(rd))) && self.shown.iter().any(|v| v.0.sees(rd))
    }

    /// Each place on the view that shows it best.
    fn stand(&self, cover: &Cover) -> Vec<[Vec<Stand>; 2]> {
        let mut out: Vec<[Vec<Stand>; 2]> = self.shown.iter().map(|_| Default::default()).collect();
        let turn = self.shown[0].0.turn;
        let t = [turn.x, turn.y, turn.z];
        let marks = Marks::of(self.model, self.part);
        let near = |a: f64, b: f64| (a - b).abs() < 0.005;
        for p in &cover.places {
            let d = t[p.dir];
            let mut best: Option<(f64, usize, bool, f64, Option<(f64, f64)>)> = None;
            for (i, (v, proj)) in self.shown.iter().enumerate() {
                let (r, u, look) = v.basis();
                let (h0, h1, v0, v1) = extents(self.prep, *v);
                let (across, sign, (lo, hi)) = if d.dot(r).abs() > 0.5 { (true, d.dot(r), (h0, h1)) } else if d.dot(u).abs() > 0.5 { (false, d.dot(u), (v0, v1)) } else { continue };
                let at = p.at * sign;
                // (Its ends are its size.)
                if near(at, lo) || near(at, hi) {
                    best = None;
                    break;
                }
                let end = |x: f64| near(x * sign, lo) || near(x * sign, hi);
                if !p.middle && marks.lengths(d).iter().any(|l| (near(l.1, p.at) && end(l.2)) || (near(l.2, p.at) && end(l.1))) {
                    best = None;
                    break;
                }
                let (long, span) = line_at(proj, across, at);
                let shows = p.seen.is_none_or(|s| look.dot(t[s]).abs() > 0.5);
                let worth = if shows { 1e6 } else { 0.0 } + long - 1e-6 * i as f64;
                if best.is_none_or(|b| worth > b.0) {
                    best = Some((worth, i, across, at, span));
                }
            }
            let Some((_, i, across, at, span)) = best else { continue };
            let on = &mut out[i][if across { 0 } else { 1 }];
            match on.iter_mut().find(|s| near(s.at, at)) {
                Some(s) => {
                    s.middle |= p.middle;
                    s.span = s.span.filter(|_| !s.middle);
                }
                None => on.push(Stand { at, middle: p.middle, span: span.filter(|_| !p.middle) }),
            }
        }
        for x in out.iter_mut().flatten() {
            x.sort_by(|a, b| a.at.total_cmp(&b.at));
        }
        out
    }

    /// Whether a view has more places along a side than there is room for beside it, at a scale and
    /// with some of them off it.
    fn crowded(&self, i: usize, s: f64, off: u8) -> bool {
        let (h0, h1, v0, v1) = extents(self.prep, self.shown[i].0);
        [h1 - h0, v1 - v0].iter().zip(&self.stands[i]).any(|(long, all)| {
            let n = all.iter().filter(|x| !x.off(off)).count() + 1;
            n > 3 && n as f64 * (DIM + 1.2) > s * long + 14.0
        })
    }

    /// A view on a sheet to itself, as large as fits, with where all its edges and steps are: on
    /// several, a stretch of them each, when that is too many to read.
    fn alone(&self, i: usize, off: u8) -> Vec<Doc> {
        let (v, proj) = self.shown[i];
        let marks = Marks::of(self.model, self.part);
        let (h0, h1, v0, v1) = extents(self.prep, *v);
        let region = &self.paper.region;
        let (aw, ah) = (region.x1 - region.x0, region.y1 - region.y0);
        // (Labels along a side stay short of the corners, where others are.)
        let room = |s: f64, long: f64| ((s * long + 5.0) / (DIM + 1.2)) as usize;
        let count = |k: usize| self.stands[i][k].iter().filter(|x| x.off(off)).count() + 3;
        let made = |(s, scale): (f64, &'static str), (now, of): (usize, usize)| {
            let p = Placed { view: *v, proj, h0, h1, v0, v1, x0: 0.0, y0: 0.0, s };
            let mut g = vec![Group { b: Builder::local(p.rect()), p, calls: Vec::new(), over: Vec::new(), ords: Default::default() }];
            self.lines(&mut g);
            let mut g = g.remove(0);
            let (r, u, t) = v.basis();
            let zero = (marks.zero(r, t).unwrap_or(h0), marks.zero(u, t).unwrap_or(v0));
            let moved = (zero.0 - h0).abs() > 1e-6 || (zero.1 - v0).abs() > 1e-6;
            for (k, (z, lo, hi)) in [(zero.0, h0, h1), (zero.1, v0, v1)].into_iter().enumerate() {
                let steps: Vec<&Stand> = self.stands[i][k].iter().filter(|s| s.off(off)).collect();
                if steps.is_empty() {
                    continue;
                }
                let mut at: Vec<(f64, Option<(f64, f64)>)> = steps.iter().map(|s| (s.at, s.span)).collect();
                at.extend([(z, None), (lo, None), (hi, None)]);
                at.sort_by(|a, b| a.0.total_cmp(&b.0));
                at.dedup_by(|a, b| (a.0 - b.0).abs() < 0.005);
                if of > 1 {
                    let n = at.len();
                    at = at.into_iter().enumerate().filter(|(j, x)| j * of / n == now || (x.0 - z).abs() < 0.005).map(|x| x.1).collect();
                }
                let both = z > lo + 0.005 && z < hi - 0.005;
                let says = |x: f64| num(if both { x - z } else { (x - z).abs() });
                // More than one side holds: every other one across from it.
                let two = at.len() > room(s, hi - lo);
                for far in [false, true] {
                    let mut on: Vec<Mark> = at.iter().enumerate().filter(|(j, _)| (two && j % 2 == 1) == far).map(|(_, (x, span))| {
                        let from = span.map(|(a, b)| if k == 0 { g.p.p(0.0, if far { b } else { a }).1 } else { g.p.p(if far { b } else { a }, 0.0).0 });
                        Mark { at: if k == 0 { g.p.p(*x, 0.0).0 } else { g.p.p(0.0, *x).1 }, says: says(*x), exact: false, from }
                    }).collect();
                    if k == 0 {
                        g.b.places_along(&on, far, 0.0);
                    } else {
                        on.reverse();
                        g.b.places_beside(&on, far);
                    }
                }
            }
            let y = g.b.extent().y1 + 6.0;
            g.b.name_view(&format!("{}: {}", v.kind.label(), if off > 1 { "WHERE EVERYTHING IS" } else { "EDGES AND STEPS" }), y);
            (g.b, scale, moved)
        };
        let fits = |x: &(Builder, &str, bool)| { let e = x.0.extent(); e.x1 - e.x0 <= aw && e.y1 - e.y0 <= ah };
        let on = || SCALES.iter().filter(|s| s.0 * (h1 - h0) <= aw && s.0 * (v1 - v0) <= ah);
        // On as few sheets as hold them, then as large as goes.
        let holds = |s: f64, of: usize| [(0, h1 - h0), (1, v1 - v0)].iter().all(|&(k, long)| (count(k)).div_ceil(of) + (of > 1) as usize <= 2 * room(s, long));
        let (scale, of) = (1..=12)
            .find_map(|of| on().find(|s| holds(s.0, of) && (0..of).all(|j| fits(&made(**s, (j, of))))).map(|s| (*s, of)))
            .unwrap_or_else(|| (pick_scale((0.6 * aw / (h1 - h0)).min(0.6 * ah / (v1 - v0))), 12));
        (0..of).map(|j| {
            let (g, scale, moved) = made(scale, (j, of));
            let mut b = Builder::local(self.paper.region);
            b.line(self.paper.border(), Pen::Frame);
            title_block(&mut b, self.paper.title, self.model, self.part, self.opts, scale);
            let e = g.extent();
            b.items.extend(g.moved(region.x0 + (aw - e.x1 + e.x0) / 2.0 - e.x0, region.y0 + (ah - e.y1 + e.y0) / 2.0 - e.y0));
            let _ = self.notes(&mut b, &marks, Vec::new(), true, moved);
            Doc { w: self.paper.w, h: self.paper.h, items: b.items, scale: scale.to_string() }
        }).collect()
    }

    /// The sheet at a scale, if it fits (or anyway, when `force`d), with at most so many callouts on
    /// each view.
    fn set_out(&self, (s, scale): (f64, &str), most: Option<usize>, force: bool, off: &[u8]) -> Option<(Doc, Vec<String>)> {
        let marks = Marks::of(self.model, self.part);
        let mut groups: Vec<Group> = self.shown.iter().map(|(v, proj)| {
            let (h0, h1, v0, v1) = extents(self.prep, *v);
            let p = Placed { view: *v, proj, h0, h1, v0, v1, x0: 0.0, y0: 0.0, s };
            Group { b: Builder::local(p.rect()), p, calls: Vec::new(), over: Vec::new(), ords: Default::default() }
        }).collect();
        let region = &self.paper.region;
        let (aw, ah) = (region.x1 - region.x0, region.y1 - region.y0);
        // (Too big before anything is written on it.)
        if !force && groups.iter().any(|g| { let r = g.p.rect(); r.x1 > aw || r.y1 > ah }) {
            return None;
        }

        let mut placed_from_datums = false;
        self.lines(&mut groups);
        self.gather(&mut groups, &marks);
        self.sizes(&mut groups, &marks, &mut placed_from_datums, off);
        let mut notes: Vec<String> = Vec::new();
        if (0..off.len()).any(|i| self.stands[i].iter().flatten().any(|s| s.off(off[i]))) {
            notes.push(if off.iter().any(|k| *k > 1) { "WHERE EVERYTHING IS: ON THIS PART'S NEXT SHEETS" } else { "THE OTHER EDGES AND STEPS ARE ON THIS PART'S NEXT SHEETS" }.into());
        }
        if self.cover.iter().any(|c| !c.free.is_empty()) {
            notes.push("CURVED SHAPE: OUTLINES AND THEIR POINTS ON THIS PART'S NEXT SHEETS".into());
        }
        notes.extend(self.cover.iter().flat_map(|c| c.notes.iter().cloned()));
        let nowhere = |i: usize| self.aims.iter().all(|a| a[i].is_empty());
        notes.extend(self.cover.iter().flat_map(|c| c.says.iter().enumerate()).filter(|(i, _)| nowhere(*i)).map(|(_, s)| s.says.clone()));
        self.datums(&mut groups, &marks);
        for g in &mut groups {
            if let Some(n) = most
                && g.calls.len() > n
            {
                for c in g.calls.drain(n..) {
                    let said: Vec<&str> = c.rows.iter().filter_map(|r| if let Row::Text(s) = r { Some(s.as_str()) } else { None }).collect();
                    if !said.is_empty() {
                        notes.push(format!("{} ({} VIEW)", said.join(" "), g.p.view.kind.label()));
                    }
                }
            }
            for c in &g.calls {
                c.from.iter().for_each(|&i| marks.drew(i));
            }
            g.b.callouts(std::mem::take(&mut g.calls));
            self.steps(g, &marks);
        }
        notes.extend(marks.notes());

        // Third angle: the top view over the front one, the right view to its right.
        let find = |k: ViewKind| groups.iter().position(|g| g.p.view.kind == k);
        let (front, top, right) = (find(ViewKind::Front)?, find(ViewKind::Top), find(ViewKind::Right));
        // The names of views side by side are level.
        let level = groups.iter().filter(|g| g.p.view.kind != ViewKind::Top).map(|g| g.b.extent().y1 - g.p.rect().y1).fold(0.0, f64::max);
        for g in &mut groups {
            let r = g.p.rect();
            let y = if g.p.view.kind == ViewKind::Top { g.b.extent().y1 } else { r.y1 + level };
            g.b.name_view(g.p.view.kind.label(), y + 6.0);
        }
        let ext: Vec<Rect> = groups.iter().map(|g| g.b.extent()).collect();
        // What stands over a line and under it; to its left and right.
        let over = |x: &[Option<usize>]| x.iter().flatten().fold((0.0f64, 0.0f64), |m, &i| (m.0.max(-ext[i].y0), m.1.max(ext[i].y1)));
        let beside = |x: &[Option<usize>]| x.iter().flatten().fold((0.0f64, 0.0f64), |m, &i| (m.0.max(-ext[i].x0), m.1.max(ext[i].x1)));
        let (r0, mut r1) = (over(&[top]), over(&[Some(front), right]));
        let c0 = beside(&[Some(front), top]);
        let c1 = beside(&[right]);
        const LEAST: f64 = 7.0;
        let (iw, ih) = iso_size(self.prep, self.iso.0);
        // The picture beside the views in one row where they leave it the room; else over the right
        // view, or beside a pair one over the other.
        let least = pick_scale((s / 2.0).min(40.0 / iw).min(30.0 / ih)).0;
        let in_row = top.is_none();
        let (w0, w1, h0) = (c0.0 + c0.1, c1.0 + c1.1, r0.0 + r0.1);
        let third = in_row && aw - w0 - w1 - 4.0 * LEAST >= (iw * least).max(27.0);
        // (How wide and tall the picture's own cell can be.)
        let cell = if third {
            (aw - w0 - w1 - 4.0 * LEAST, ah - LEAST)
        } else if right.is_none() {
            (aw - w0 - 2.0 * LEAST, ah - LEAST)
        } else {
            (aw - w0 - 2.0 * LEAST, ah - (-ext[right?].y0 + r1.1) - LEAST)
        };
        // (With more air round it than it must have, when it is not the smallest.)
        let within = |m: f64| pick_scale(s.min((cell.0 - m) / iw).min((cell.1 - 8.0 - m / 2.0) / ih).max(1e-9));
        let (si, si_txt) = if within(14.0).0 >= least { within(14.0) } else { within(0.0) };
        let (pw, ph) = (iw * si, ih * si + 8.0);
        let col = if third { w1 } else { w1.max(pw) };
        let wide = w0 + col + if third { pw + LEAST } else { 0.0 } + LEAST;
        // (Over the right view, beside what stands over the front one.)
        if in_row && !third && let Some(r) = right {
            r1.0 = r1.0.max(LEAST + ph - ext[r].y0);
        }
        let h1 = r1.0 + r1.1;
        let high = if in_row { h1 } else { h0 + h1 + LEAST };
        let fits = wide <= aw + 1e-6 && high <= ah + 1e-6 && (si >= least - 1e-12 && pw <= cell.0 + 1e-6 && ph <= cell.1 + 1e-6);
        if !fits && !force {
            return None;
        }

        // The paper left over, shared out: no more between two views than looks like one drawing.
        let share = |left: f64, inner: usize, most: f64| {
            let gap = (left / (inner + 2) as f64).clamp(LEAST, most);
            (gap, (left - gap * inner as f64) / 2.0)
        };
        let cols = if third { 2 } else { 1 };
        let used = w0 + col + if third { pw } else { 0.0 };
        let (gx, mx) = share(aw - used, cols, 34.0);
        let (gy, my) = if in_row { (LEAST, (ah - h1) / 2.0) } else { share(ah - h0 - h1, 1, 24.0) };
        let x0 = region.x0 + mx.max(0.0) + c0.0;
        let x1 = region.x0 + mx.max(0.0) + w0 + gx + (col - w1) / 2.0 + c1.0;
        let upper = region.y0 + my.max(0.0);
        let front_y = upper + if in_row { 0.0 } else { h0 + gy } + r1.0;
        // (Further down the sheet, all of it, where the picture over the right view wants the room.)
        let down = match right {
            Some(r) if !third => (region.y0 + ph + LEAST - (front_y + ext[r].y0)).min(region.y1 - (front_y + r1.1)).max(0.0),
            _ => 0.0,
        };
        let (upper, front_y) = (upper + down, front_y + down);
        // The picture: in the middle of its column, and of the height it has there.
        let (cx, cy) = if third {
            (region.x0 + mx.max(0.0) + w0 + gx + col + gx + pw / 2.0, front_y + (r1.1 - r1.0) / 2.0)
        } else if let Some(r) = right {
            let floor = front_y + ext[r].y0 - gy;
            (region.x0 + mx.max(0.0) + w0 + gx + col / 2.0, ((upper + floor) / 2.0).min(floor - ph / 2.0).max(region.y0 + ph / 2.0))
        } else {
            (region.x0 + mx.max(0.0) + w0 + gx + col / 2.0, upper + (h0 + gy + h1) / 2.0)
        };

        let mut b = Builder::local(self.paper.region);
        b.line(self.paper.border(), Pen::Frame);
        title_block(&mut b, self.paper.title, self.model, self.part, self.opts, scale);
        let holes = groups.iter().any(|g| !g.ords.0.is_empty() || !g.ords.1.is_empty());
        for (i, g) in groups.into_iter().enumerate() {
            let at = if i == front { (x0, front_y) } else if Some(i) == top { (x0, upper + r0.0) } else { (x1, front_y) };
            b.items.extend(g.b.moved(at.0, at.1));
        }
        picture(&mut b, self.prep, self.iso, (cx, cy - 4.0), si, if si_txt == scale { None } else { Some(si_txt) });
        let rest = self.notes(&mut b, &marks, notes, holes, placed_from_datums);
        Some((Doc { w: self.paper.w, h: self.paper.h, items: b.items, scale: scale.to_string() }, rest))
    }

    /// The views' own lines: hidden, centre, visible.
    fn lines(&self, groups: &mut [Group]) {
        for g in groups {
            let ppl = |pl: &[Vec2]| pl.iter().map(|q| g.p.p(q.x, q.y)).collect::<Vec<_>>();
            for pl in &g.p.proj.hidden {
                g.b.line(ppl(pl), Pen::Hidden);
            }
            centre_lines(&mut g.b, &g.p, self.rounds);
            for pl in &g.p.proj.visible {
                g.b.line(ppl(pl), Pen::Visible);
            }
        }
    }

    /// The rounds that are turned steps along `v`'s own right.
    fn turned(&self, v: View) -> impl Iterator<Item = &'a Round> {
        let (r, _, _) = v.basis();
        let long = (self.prep.hi - self.prep.lo).dot(v3(r.x.abs(), r.y.abs(), r.z.abs()));
        self.rounds.iter().filter(move |rd| rd.turned() && rd.dir.dot(r).abs() > 1.0 - 1e-6 && rd.h1 - rd.h0 >= 0.5 * long)
    }
    /// Whether it is a step or steps shown across the front view.
    fn is_turned(&self, rd: &Round) -> bool {
        self.turned(self.shown[0].0).any(|t| std::ptr::eq(t, rd))
    }
    /// Round over all of a view, so its middle needs no place given.
    fn whole(&self, v: View, c: Vec3) -> bool {
        let (r, u, t) = v.basis();
        let (h0, h1, v0, v1) = extents(self.prep, v);
        self.rounds.iter().any(|rd| {
            let d = 2.0 * rd.r_max;
            !rd.concave && rd.coverage >= 0.55 && rd.dir.dot(t).abs() > 1.0 - 1e-6 && (d - (h1 - h0)).abs() < 0.02 * d && (d - (v1 - v0)).abs() < 0.02 * d && (rd.o - c).cross(rd.dir).length() < 1e-3
        }) && (c.dot(r) - (h0 + h1) / 2.0).abs() < 1e-2 * (h1 - h0) && (c.dot(u) - (v0 + v1) / 2.0).abs() < 1e-2 * (v1 - v0)
    }

    /// What is said of round things seen end on, and of faces: which view each goes on, and where.
    fn gather(&self, groups: &mut [Group], marks: &Marks) {
        // A turned part's steps.
        let front = &mut groups[0];
        let (r, u, _) = front.p.view.basis();
        for rd in self.turned(front.p.view) {
            for at in rd.steps() {
                let faces = rd.step_faces(at);
                let limits = marks.across(faces, at.0);
                let (about, from) = marks.about(faces);
                if limits.is_empty() && about.is_empty() {
                    continue;
                }
                let mut rows = vec![Row::Text(format!("Ø{}", sized(at.0, &limits)))];
                rows.extend(about);
                from.iter().for_each(|&i| marks.drew(i));
                let c = rd.o + rd.dir * ((at.1 + at.2) / 2.0);
                let of = |k: f64| front.p.p(c.dot(r), c.dot(u) + k * at.0 / 2.0);
                front.over.push(Over { rows, from, top: of(1.0), bottom: of(-1.0), long: (at.2 - at.1) * front.p.s });
            }
        }
        front.over.sort_by(|a, b| a.top.0.total_cmp(&b.top.0));

        for g in groups.iter_mut() {
            let (r, u, _) = g.p.view.basis();
            let vr = g.p.rect();
            let mut all: Vec<(Vec<Row>, Vec<&Round>, Vec<usize>)> = Vec::new();
            for rd in self.rounds.iter().filter(|rd| g.p.view.sees(rd)) {
                if !self.called(rd) || self.cover.as_ref().is_some_and(|c| rd.faces.iter().all(|f| c.named[*f])) {
                    continue;
                }
                let mut key: Vec<Row> = rd.callout_with(&|d| marks.across(&rd.faces, d)).into_iter().map(Row::Text).collect();
                let (rows, from) = marks.about(&rd.faces);
                key.extend(rows);
                match all.iter_mut().find(|x| x.0 == key) {
                    Some(x) => x.1.push(rd),
                    None => all.push((key, vec![rd], from)),
                }
            }
            // Holes first, then bosses; bigger first.
            all.sort_by(|a, b| b.1[0].concave.cmp(&a.1[0].concave).then(b.1[0].r_max.total_cmp(&a.1[0].r_max)));
            for (mut rows, members, from) in all {
                if members.len() > 1
                    && let Row::Text(first) = &mut rows[0]
                {
                    *first = format!("{}x {first}", members.len());
                }
                let mut spots: Vec<Spot> = members
                    .iter()
                    .map(|rd| {
                        let c = rd.centre();
                        let at = g.p.p(c.dot(r), c.dot(u));
                        let rp = g.p.s * rd.dia.unwrap_or(2.0 * rd.r_max) / 2.0;
                        let rp = if rd.concave { rd.csk.map_or(rp, |c| g.p.s * c.0 / 2.0).max(rd.cbore.map_or(rp, |c| g.p.s * c.0 / 2.0)) } else { rp };
                        Spot { at, r: rp, away: (1.0, 0.0), least: -2.0, worse: 0.0, end: End::Arrow }
                    })
                    .collect();
                outermost(&mut spots, &vr);
                g.calls.push(Call { rows, from, spots });
            }
        }

        // Rounded and cut edges, and the like: on the view that shows most of them from the side.
        for (i, s) in self.cover.iter().flat_map(|c| c.says.iter().enumerate()) {
            let worth = |v: usize| self.aims[v][i].iter().map(|a| if a.2 { 0.3 } else { 1.0 } * a.3).sum::<f64>() / (4.0 + groups[v].calls.len() as f64);
            let Some(v) = (0..groups.len()).filter(|&v| !self.aims[v][i].is_empty()).max_by(|&a, &b| worth(a).total_cmp(&worth(b)).then(b.cmp(&a))) else { continue };
            let g = &mut groups[v];
            let mut spots: Vec<Spot> = self.aims[v][i].iter().map(|(at, out, behind, _)| Spot { at: g.p.p(at.x, at.y), r: 0.0, away: (out.x, -out.y), least: if *behind { -2.0 } else { 0.1 }, worse: if *behind { 25.0 } else { 0.0 }, end: End::Arrow }).collect();
            spots.sort_by(|a, b| a.worse.total_cmp(&b.worse));
            let seen = spots.iter().filter(|s| s.worse == 0.0).count();
            spots.truncate(if seen > 0 { seen } else { spots.len() });
            outermost(&mut spots, &g.p.rect());
            let says = if s.count > 1 { format!("{}x {}", s.count, s.says) } else { s.says.clone() };
            g.calls.push(Call { rows: vec![Row::Text(says)], from: Vec::new(), spots });
        }

        // Flat faces, and round ones seen from the side: on the line each is there, or else on the
        // face itself.
        let mut taken: Vec<usize> = groups.iter().flat_map(|g| g.calls.iter()).flat_map(|c| c.from.iter().copied()).collect();
        for (shape, faces, rows, from) in marks.left() {
            if from.iter().any(|i| taken.contains(i)) || matches!(rows.as_slice(), [Row::Datum(_)]) {
                continue;
            }
            let on_line = |g: &Group| -> Vec<Spot> {
                self.edges(g, shape, faces).iter().flat_map(|(a, z, out, worse)| {
                    [0.5, 0.25, 0.75, 0.1, 0.9].map(|t| Spot { at: (a.0 + (z.0 - a.0) * t, a.1 + (z.1 - a.1) * t), r: 0.0, away: *out, least: 0.3, worse: worse + 4.0 * (t - 0.5f64).abs(), end: End::Arrow })
                }).collect()
            };
            let on_face = |g: &Group| -> Vec<Spot> {
                exact::seen_face_on(self.prep, g.p.view, faces).into_iter().map(|q| Spot { at: g.p.p(q.x, q.y), r: 0.0, away: (1.0, 0.0), least: -2.0, worse: 0.0, end: End::Dot }).collect()
            };
            // The view that has least to say already, where it faces the column if it can.
            let rank = |g: &Group, s: &[Spot]| {
                let facing = s.iter().map(|q| if q.end == End::Dot { 0.0 } else if q.away.0 > 0.5 { 0.0 } else if q.away.1 < -0.5 { 3.0 } else if q.away.1 > 0.5 { 9.0 } else { 14.0 }).fold(f64::INFINITY, f64::min);
                facing + 6.0 * g.calls.len() as f64
            };
            let best = |of: &dyn Fn(&Group) -> Vec<Spot>| groups.iter().enumerate().map(|(i, g)| (i, of(g))).filter(|x| !x.1.is_empty()).min_by(|a, b| rank(&groups[a.0], &a.1).total_cmp(&rank(&groups[b.0], &b.1)));
            if let Some((i, spots)) = best(&on_line).or_else(|| best(&on_face)) {
                taken.extend(&from);
                groups[i].calls.push(Call { rows, from, spots });
            }
        }
    }

    /// Where a face is a line in a view, on its paper: longest first.
    fn edges(&self, g: &Group, shape: &ploceus_eval::precision::Shape, faces: &[usize]) -> Vec<Edge> {
        let seen = exact::seen_as_line(self.prep, g.p.proj, g.p.view, shape, faces);
        let longest = seen.first().map_or(1.0, |s| (s.1 - s.0).length());
        seen.iter().take(4).map(|(a, z, out)| (g.p.p(a.x, a.y), g.p.p(z.x, z.y), (out.x, -out.y), 6.0 * (1.0 - (*z - *a).length() / longest))).collect()
    }

    /// Triangles for the datums that nothing else is said of.
    fn datums(&self, groups: &mut [Group], marks: &Marks) {
        let mut taken: Vec<usize> = groups.iter().flat_map(|g| g.calls.iter()).flat_map(|c| c.from.iter().copied()).collect();
        for (shape, faces, rows, from) in marks.left() {
            let [Row::Datum(c)] = rows.as_slice() else { continue };
            if taken.contains(&from[0]) {
                continue;
            }
            taken.push(from[0]);
            let best = groups.iter().enumerate().filter_map(|(i, g)| Some((i, g.b.stand_datum(&self.edges(g, shape, faces))?))).min_by(|a, b| a.1.0.total_cmp(&b.1.0));
            if let Some((i, (_, at, out, l))) = best {
                let b = &mut groups[i].b;
                b.datum(at, out, l, *c);
                let m = (at.0 + out.0 * l, at.1 + out.1 * l);
                b.taken.push(Rect { x0: at.0.min(m.0) - 1.5, y0: at.1.min(m.1) - 1.5, x1: at.0.max(m.0) + 1.5, y1: at.1.max(m.1) + 1.5 });
                marks.drew(from[0]);
                continue;
            }
            let spots = |g: &Group| exact::seen_face_on(self.prep, g.p.view, faces).into_iter().map(|q| Spot { at: g.p.p(q.x, q.y), r: 0.0, away: (1.0, 0.0), least: -2.0, worse: 0.0, end: End::Dot }).collect::<Vec<_>>();
            if let Some((i, spots)) = groups.iter().enumerate().map(|(i, g)| (i, spots(g))).find(|x| !x.1.is_empty()) {
                groups[i].calls.push(Call { rows, from, spots });
            }
        }
    }

    /// Sizes: where its holes and steps are, under a view and to its left; each length of the whole
    /// once, on the view with room for it; and those inside it that have limits.
    fn sizes(&self, groups: &mut [Group], marks: &Marks, from_datums: &mut bool, off: &[u8]) {
        const TIER: f64 = 6.5;
        // (The first stands far enough off for a datum to fit under it.)
        let first = if marks.bare_datum() { 13.0 } else { 8.0 };
        let near = |a: f64, b: f64| (a - b).abs() < 0.005;
        // A step or two with nothing else along that side: between arrows, as the whole is.
        let mut few: Vec<Vec<Inside>> = groups.iter().map(|_| Vec::new()).collect();
        for (i, g) in groups.iter_mut().enumerate() {
            let (r, u, t) = g.p.view.basis();
            let zero = (marks.zero(r, t).unwrap_or(g.p.h0), marks.zero(u, t).unwrap_or(g.p.v0));
            let (mut hs, mut vs, mut exact) = (vec![0.0], vec![0.0], (Vec::new(), Vec::new()));
            for rd in self.rounds.iter().filter(|rd| rd.is_hole() && g.p.view.sees(rd)) {
                let c = rd.centre();
                let at = (c.dot(r) - zero.0, c.dot(u) - zero.1);
                if marks.placed(rd) {
                    exact.0.push(at.0);
                    exact.1.push(at.1);
                    hs.push(at.0);
                    vs.push(at.1);
                }
            }
            for rd in self.turned(g.p.view) {
                hs.extend(rd.breaks.iter().map(|h| (rd.o + rd.dir * *h).dot(r) - zero.0));
            }
            let ends = [(g.p.h0, g.p.h1), (g.p.v0, g.p.v1)];
            for (k, x) in [&mut hs, &mut vs].into_iter().enumerate() {
                let z = if k == 0 { zero.0 } else { zero.1 };
                let (lo, hi) = ends[k];
                x.extend(self.stands[i][k].iter().filter(|s| s.middle && !s.off(off[i])).map(|s| s.at - z));
                let steps: Vec<&Stand> = self.stands[i][k].iter().filter(|s| !s.middle && !s.off(off[i])).collect();
                if x.iter().all(|v| near(*v, 0.0)) && steps.len() <= 2 && near(z, lo) {
                    // From the end it is a wall's thickness from, or else the near one.
                    few[i].extend(steps.iter().map(|s| {
                        let (a, b) = if hi - s.at < 0.2 * (hi - lo) { (s.at, hi) } else { (lo, s.at) };
                        Inside { line: None, across: k == 0, span: (a, b), from: [s.span.map(|q| q.0).filter(|_| a == s.at), s.span.map(|q| q.0).filter(|_| b == s.at)], says: num(b - a) }
                    }));
                } else {
                    x.extend(steps.iter().map(|s| s.at - z));
                }
                // (From a datum inside it, its ends too.)
                if x.len() > 1 && !near(z, lo) && !near(z, hi) {
                    x.extend([lo - z, hi - z]);
                }
                x.sort_by(f64::total_cmp);
                x.dedup_by(|a, b| near(*a, *b));
                if x.len() < 2 {
                    x.clear();
                }
            }
            if !hs.is_empty() && (zero.0 - g.p.h0).abs() > 1e-6 || !vs.is_empty() && (zero.1 - g.p.v0).abs() > 1e-6 {
                *from_datums = true;
            }
            // With no sign where all of them are to one side of the zero.
            let says = |x: &[f64]| -> Vec<String> {
                let both = x.iter().any(|v| *v < -0.005) && x.iter().any(|v| *v > 0.005);
                x.iter().map(|v| num(if both { *v } else { v.abs() })).collect()
            };
            let start = |k: usize, at: f64| self.stands[i][k].iter().find(|s| near(s.at, at)).and_then(|s| s.span).map(|s| s.0);
            let under: Vec<_> = hs.iter().zip(says(&hs)).map(|(x, says)| Mark { at: g.p.p(zero.0 + x, 0.0).0, says, exact: exact.0.iter().any(|e| near(*e, *x)), from: start(0, zero.0 + x).map(|v| g.p.p(0.0, v).1) }).collect();
            let mut left: Vec<_> = vs.iter().zip(says(&vs)).map(|(y, says)| Mark { at: g.p.p(0.0, zero.1 + y).1, says, exact: exact.1.iter().any(|e| near(*e, *y)), from: start(1, zero.1 + y).map(|h| g.p.p(h, 0.0).0) }).collect();
            left.reverse();
            // (Where both go on past the corner, those along it stay clear of the others.)
            let (side, foot) = (g.b.views[0].x0, g.b.views[0].y1);
            let past = left.iter().map(|m| m.at - foot).fold(0.0, f64::max);
            let drop = if past > 0.5 && under.iter().any(|m| m.at < side - 0.5) { past + DIM } else { 0.0 };
            g.b.places_along(&under, false, drop);
            g.b.places_beside(&left, false);
            g.ords = (hs, vs);
        }

        // Which view each length goes on: one with none of those along it.
        let turn = groups[0].p.view.turn;
        for dir in [turn.x, turn.y, turn.z] {
            let mut lines: Vec<Vec<Inside>> = groups.iter().map(|_| Vec::new()).collect();
            for (line, a, z, says) in marks.lengths(dir) {
                let best = groups.iter().enumerate().filter_map(|(i, g)| self.inside(g, dir, line, a, z, &says).map(|x| (i, x))).max_by(|a, b| (a.1.0 - 1e-6 * a.0 as f64).total_cmp(&(b.1.0 - 1e-6 * b.0 as f64)));
                if let Some((i, (_, x))) = best {
                    lines[i].push(x);
                }
            }
            for (g, (lines, few)) in groups.iter().zip(lines.iter_mut().zip(few.iter_mut())) {
                let (r, u, _) = g.p.view.basis();
                let mine = |x: &Inside| dir.dot(if x.across { r } else { u }).abs() > 0.5;
                // (Given as the view has them; they are turned back below.)
                for mut x in few.extract_if(.., |x| mine(x)) {
                    if dir.dot(if x.across { r } else { u }) < 0.0 {
                        x.span = (-x.span.1, -x.span.0);
                        x.from.reverse();
                    }
                    lines.push(x);
                }
            }
            let across = |g: &Group| { let (r, u, _) = g.p.view.basis(); if dir.dot(r).abs() > 0.5 { Some(true) } else if dir.dot(u).abs() > 0.5 { Some(false) } else { None } };
            let busy = |g: &Group, a: bool| !if a { &g.ords.0 } else { &g.ords.1 }.is_empty();
            // The front view has its lengths first, the top one its depth.
            let whole = groups.iter().enumerate().filter_map(|(i, g)| Some((i, across(g)?))).min_by_key(|&(i, a)| (busy(&groups[i], a), i));
            let limits = marks.whole(dir);
            for (i, g) in groups.iter_mut().enumerate() {
                let Some(a) = across(g) else { continue };
                let r = g.p.rect();
                let (r3, u3, _) = g.p.view.basis();
                let flip = if a { dir.dot(r3) < 0.0 } else { dir.dot(u3) < 0.0 };
                // On the far side from the places, if it has those.
                let far = busy(g, a);
                let mut off = if far { 8.0 } else { first };
                let mut inner = std::mem::take(&mut lines[i]);
                inner.sort_by(|a, b| (a.span.1 - a.span.0).total_cmp(&(b.span.1 - b.span.0)));
                for x in inner {
                    x.line.into_iter().for_each(|l| marks.drew(l));
                    let (p, q) = if flip { (-x.span.1, -x.span.0) } else { x.span };
                    let from = if flip { [x.from[1], x.from[0]] } else { x.from };
                    if x.across {
                        let y = from.map(|v| v.filter(|_| !far).map_or(if far { r.y0 } else { r.y1 }, |v| g.p.p(0.0, v).1));
                        g.b.hdim_from(g.p.p(p, 0.0).0, g.p.p(q, 0.0).0, y, if far { r.y0 - off } else { r.y1 + off }, &x.says);
                    } else {
                        let xs = from.map(|v| v.filter(|_| !far).map_or(if far { r.x1 } else { r.x0 }, |v| g.p.p(v, 0.0).0));
                        g.b.vdim_from(g.p.p(0.0, q).1, g.p.p(0.0, p).1, [xs[1], xs[0]], if far { r.x1 + off + 3.0 } else { r.x0 - off }, &x.says, q < g.p.v1 - 1e-6);
                    }
                    off += TIER;
                }
                if whole != Some((i, a)) {
                    continue;
                }
                // (A round part has its size as a diameter; steps along it end at its length.)
                let (lo, hi) = if a { (g.p.h0, g.p.h1) } else { (g.p.v0, g.p.v1) };
                let ords = if a { &g.ords.0 } else { &g.ords.1 };
                let said = ords.len() > 1 && near(ords[ords.len() - 1] - ords[0], hi - lo);
                if limits.is_empty() && (said || self.as_diameter(dir, hi - lo)) {
                    continue;
                }
                let says = sized(hi - lo, &limits);
                if a {
                    let (y, at) = if far { (r.y0, r.y0 - off) } else { (r.y1, r.y1 + off) };
                    g.b.hdim(r.x0, r.x1, y, at, &says);
                } else {
                    let (x, at) = if far { (r.x1, r.x1 + off + 3.0) } else { (r.x0, r.x0 - off) };
                    g.b.vdim(r.y0, r.y1, x, at, &says);
                }
            }
        }
    }

    /// Whether the part's size along `dir` is a diameter said elsewhere.
    fn as_diameter(&self, dir: Vec3, size: f64) -> bool {
        self.rounds.iter().any(|rd| !rd.concave && rd.coverage >= 0.55 && rd.dir.dot(dir).abs() < 1e-6 && rd.dia.is_some_and(|d| (d - size).abs() < 0.005) && self.shown.iter().any(|v| v.0.sees(rd) || self.is_turned(rd)))
    }

    /// A length between two faces in a view: how much of both their lines is drawn there, and how
    /// near those come to where the size goes.
    fn inside(&self, g: &Group, dir: Vec3, line: usize, a: f64, z: f64, says: &str) -> Option<(f64, Inside)> {
        let (r, u, _) = g.p.view.basis();
        let across = dir.dot(r).abs() > 0.5;
        if !across && dir.dot(u).abs() < 0.5 {
            return None;
        }
        let sign = if across { dir.dot(r) } else { dir.dot(u) };
        let (e, f) = (line_at(g.p.proj, across, a * sign), line_at(g.p.proj, across, z * sign));
        Some((e.0.min(f.0), Inside { line: Some(line), across, span: (a, z), from: [e.1.map(|s| s.0), f.1.map(|s| s.0)], says: says.into() }))
    }

    /// A turned part's steps: those with something said of them over it, the rest across it.
    fn steps(&self, g: &mut Group, marks: &Marks) {
        let (r, u, _) = g.p.view.basis();
        for rd in self.turned(g.p.view) {
            for at @ (dia, a, z) in rd.steps() {
                let c = rd.o + rd.dir * ((a + z) / 2.0);
                let (p, q) = (g.p.p(c.dot(r), c.dot(u) + dia / 2.0), g.p.p(c.dot(r), c.dot(u) - dia / 2.0));
                let _ = at;
                if g.over.iter().any(|o| (o.top.0 - p.0).abs() < 1e-6 && (o.top.1 - p.1).abs() < 1e-6) || (z - a) * g.p.s < DIM + 3.0 {
                    continue;
                }
                g.b.vdim(p.1, q.1, p.0, p.0, &format!("Ø{}", num(dia)));
            }
        }
        let over = std::mem::take(&mut g.over);
        // Too many side by side: every other one under it.
        let wide: f64 = over.iter().map(|o| block(&o.rows).1 + 9.0).sum();
        let halves: [Vec<&Over>; 2] = if wide > 235.0 { [over.iter().step_by(2).collect(), over.iter().skip(1).step_by(2).collect()] } else { [over.iter().collect(), Vec::new()] };
        g.b.row_over(&halves[0], true);
        g.b.row_over(&halves[1], false);
        for o in &over {
            o.from.iter().for_each(|&i| marks.drew(i));
        }
    }

    /// What the first sheet had no room to note.
    fn more_notes(&self, rest: &[String]) -> Vec<Doc> {
        let region = self.paper.region;
        const SIZE: f64 = 2.2;
        let mut lines: &[(f64, String)] = &wrapped(rest, 1, SIZE, region.x1 - region.x0);
        let rows = ((region.y1 - region.y0) / (SIZE * 1.8)) as usize - 1;
        let mut out = Vec::new();
        while !lines.is_empty() {
            let (now, later) = lines.split_at(rows.min(lines.len()));
            let mut b = Builder::local(region);
            b.line(self.paper.border(), Pen::Frame);
            title_block(&mut b, self.paper.title, self.model, self.part, self.opts, "NONE");
            b.label(region.x0, region.y0 + SIZE, "MORE NOTES", 2.5, Anchor::Start, true);
            for (i, (x, says)) in now.iter().enumerate() {
                b.label(region.x0 + x, region.y0 + SIZE * (1.0 + 1.8 * (i + 1) as f64), says, SIZE, Anchor::Start, false);
            }
            write_notes(&mut b, &self.paper, &["DIMENSIONS IN MILLIMETRES".into(), sections::XYZ.into()]);
            out.push(Doc { w: self.paper.w, h: self.paper.h, items: b.items, scale: "NONE".into() });
            lines = later;
        }
        out
    }

    /// Notes, bottom left: what the sheet is read by, and what found no room on its views. What
    /// they have no room for themselves is given back.
    fn notes(&self, b: &mut Builder, marks: &Marks, more: Vec<String>, holes: bool, from_datums: bool) -> Vec<String> {
        let mut all = vec![if self.model.inches { "DIMENSIONS IN INCHES" } else { "DIMENSIONS IN MILLIMETRES" }.to_string()];
        if holes {
            all.push(if from_datums { "POSITIONS FROM THE ZEROS OF EACH VIEW, ON ITS DATUMS" } else { "POSITIONS FROM THE LOWER LEFT CORNER OF EACH VIEW" }.into());
        }
        if let Some(g) = ploceus_eval::precision::general(self.model, self.part) {
            all.push(format!("SIZES WITH NO TOLERANCE: ISO 2768-1:1989, CLASS {}", g.letter()));
        }
        if let Some(ra) = marks.overall() {
            all.push(format!("SURFACE FINISH {}{} WHERE NOTHING ELSE IS SAID", ploceus_eval::precision::roughness(ra), if self.model.inches { "" } else { " µm" }));
        }
        all.extend(marks.standards());
        all.extend(more);
        if self.part.given {
            all.push(format!("{} PART: NOT MANUFACTURED FROM THIS DRAWING", if self.part.bought { "BOUGHT" } else { "REFERENCE" }));
        }
        // (Small print is no use to who has to read it.)
        let room = |n: &[String]| wrapped(n, 1, 1.6, self.paper.title.x0 - self.paper.frame.x0 - 6.0).len() as f64 * 1.6 * 1.55 <= 20.8;
        let mut rest = Vec::new();
        if !room(&all) {
            let told = "THE OTHER NOTES ARE ON THIS PART'S NEXT SHEETS".to_string();
            let keep = (0..all.len()).rev().find(|&k| room(&[&all[..k], &[told.clone()]].concat())).unwrap_or(0);
            rest = all.split_off(keep);
            all.push(told);
        }
        write_notes(b, &self.paper, &all);
        rest
    }
}

/// Notes numbered from `first`, on lines no longer than `long`: how far in each stands, and what it says.
fn wrapped(all: &[String], first: usize, size: f64, long: f64) -> Vec<(f64, String)> {
    let mut out: Vec<(f64, String)> = Vec::new();
    for (i, n) in all.iter().enumerate() {
        let head = format!("{}. ", i + first);
        let (mut line, mut at) = (head.clone(), 0.0);
        for w in n.split(' ') {
            let next = if line == head || line.is_empty() { format!("{line}{w}") } else { format!("{line} {w}") };
            if at + text_w(&next, size) > long && line != head && !line.is_empty() {
                out.push((at, std::mem::replace(&mut line, w.into())));
                at = text_w(&head, size);
            } else {
                line = next;
            }
        }
        out.push((at, line));
    }
    out
}

/// Numbered notes left of the title block.
pub(crate) fn write_notes(b: &mut Builder, paper: &Paper, all: &[String]) {
    let (nx, ny, end) = (paper.frame.x0 + 3.0, paper.title.y0 + 4.0, paper.title.x0);
    b.label(nx, ny, "NOTES", 2.5, Anchor::Start, true);
    // As large as they fit in the room there is, long ones on several lines.
    let wrap = |size: f64| wrapped(all, 1, size, end - nx - 3.0);
    let fits = |size: &f64| wrap(*size).len() as f64 * size * 1.55 <= 20.8;
    let size = [2.2, 2.0, 1.8, 1.6, 1.4, 1.2, 1.0, 0.8].into_iter().find(fits).unwrap_or(0.7);
    for (i, (x, says)) in wrap(size).iter().enumerate() {
        b.label(nx + x, ny + size * 1.55 * (i + 1) as f64, says, size, Anchor::Start, false);
    }
}

/// Of many alike, the ones nearest an edge and furthest from the middle.
fn outermost(spots: &mut Vec<Spot>, view: &Rect) {
    let c = ((view.x0 + view.x1) / 2.0, (view.y0 + view.y1) / 2.0);
    spots.sort_by(|a, b| {
        let off = |s: &Spot| ((s.at.0 - c.0).abs(), (s.at.1 - c.1).abs());
        let (p, q) = (off(a), off(b));
        q.0.total_cmp(&p.0).then(q.1.total_cmp(&p.1)).then(b.at.0.total_cmp(&a.at.0)).then(a.at.1.total_cmp(&b.at.1))
    });
    spots.truncate(8);
}

/// What is said of circles (middle, radius on the paper).
pub(crate) fn round_call(says: String, at: Vec<((f64, f64), f64)>, view: &Rect) -> Call {
    let mut spots = at.into_iter().map(|(at, r)| Spot { at, r, away: (1.0, 0.0), least: -2.0, worse: 0.0, end: End::Arrow }).collect();
    outermost(&mut spots, view);
    Call { rows: vec![Row::Text(says)], from: Vec::new(), spots }
}

/// Which callouts stand to the left of a view (what faces that way, or too many for one side), and
/// which to its right.
fn sides(calls: Vec<Call>, view: &Rect) -> (Vec<Call>, Vec<Call>) {
    let wide = view.x1 - view.x0;
    let far = |s: &Spot| s.least < 0.0 && wide > 50.0 && s.at.0 < view.x0 + 0.3 * wide;
    let only_left = |c: &Call| c.spots.iter().all(|s| s.least > 0.0 && s.away.0 < -0.5 || far(s));
    let (mut left, mut right): (Vec<Call>, Vec<Call>) = calls.into_iter().partition(only_left);
    let tall = |c: &[Call]| c.iter().map(|c| block(&c.rows).0.iter().sum::<f64>() + 3.2).sum::<f64>();
    let room = (view.y1 - view.y0 + 26.0).max(44.0);
    // The ones furthest left go first, while that evens them out.
    let reach = |c: &Call| c.spots.iter().map(|s| s.at.0).fold(f64::INFINITY, f64::min);
    while right.len() > 1 && tall(&right) > room {
        let i = (0..right.len()).filter(|&i| right[i].spots.iter().any(|s| s.away.0 < 0.5 || s.least < 0.0)).min_by(|&a, &b| reach(&right[a]).total_cmp(&reach(&right[b])));
        let Some(i) = i else { break };
        let c = right.remove(i);
        if tall(&left) + tall(std::slice::from_ref(&c)) > tall(&right) + 20.0 {
            right.insert(i, c);
            break;
        }
        left.push(c);
    }
    (left, right)
}

/// How much of a line square to a view's side is drawn there (a hidden one counts for less), and how
/// far what comes to it goes.
fn line_at(proj: &Proj, across: bool, at: f64) -> (f64, Option<(f64, f64)>) {
    let (mut long, mut span) = (0.0, None::<(f64, f64)>);
    for (pl, worth) in proj.visible.iter().map(|p| (p, 1.0)).chain(proj.hidden.iter().map(|p| (p, 0.2))) {
        let of = |q: &Vec2| if across { (q.x, q.y) } else { (q.y, q.x) };
        for q in pl.iter().map(of).filter(|q| (q.0 - at).abs() < 5e-3) {
            span = Some(span.map_or((q.1, q.1), |s| (s.0.min(q.1), s.1.max(q.1))));
        }
        for s in pl.windows(2) {
            let (p, q) = (of(&s[0]), of(&s[1]));
            if (p.0 - at).abs() < 5e-3 && (q.0 - at).abs() < 5e-3 {
                long += worth * (p.1 - q.1).abs();
            }
        }
    }
    (long, span)
}

fn extents(prep: &Prep, v: View) -> (f64, f64, f64, f64) {
    let (r, u, _) = v.basis();
    let (lo, hi) = (prep.lo, prep.hi);
    let along = |d: Vec3| {
        let (a, b) = (v3(lo.x * d.x, lo.y * d.y, lo.z * d.z), v3(hi.x * d.x, hi.y * d.y, hi.z * d.z));
        (a.x.min(b.x) + a.y.min(b.y) + a.z.min(b.z), a.x.max(b.x) + a.y.max(b.y) + a.z.max(b.z))
    };
    let ((h0, h1), (v0, v1)) = (along(r), along(u));
    (h0, h1.max(h0 + 1e-3), v0, v1.max(v0 + 1e-3))
}

fn iso_box(prep: &Prep, v: View) -> (Vec2, Vec2) {
    let (r, u, _) = v.basis();
    let (mut lo, mut hi) = (v2(f64::INFINITY, f64::INFINITY), v2(f64::NEG_INFINITY, f64::NEG_INFINITY));
    for q in &prep.mesh.positions {
        let p = v2(q.dot(r), q.dot(u));
        lo = v2(lo.x.min(p.x), lo.y.min(p.y));
        hi = v2(hi.x.max(p.x), hi.y.max(p.y));
    }
    (lo, hi)
}

fn iso_size(prep: &Prep, v: View) -> (f64, f64) {
    let (lo, hi) = iso_box(prep, v);
    ((hi.x - lo.x).max(1e-3), (hi.y - lo.y).max(1e-3))
}

/// The part as it looks, its middle at `at`.
fn picture(b: &mut Builder, prep: &Prep, (v, iso): &(View, Proj), at: (f64, f64), s: f64, scale: Option<&str>) {
    let (lo, hi) = iso_box(prep, *v);
    let mid = (lo + hi) * 0.5;
    let on = |pl: &Vec<Vec2>| pl.iter().map(|q| (at.0 + s * (q.x - mid.x), at.1 - s * (q.y - mid.y))).collect::<Vec<_>>();
    for pl in &iso.tangent {
        b.line(on(pl), Pen::Thin);
    }
    for pl in &iso.visible {
        b.line(on(pl), Pen::Iso);
    }
    let says = scale.map_or("ISOMETRIC".to_string(), |s| format!("ISOMETRIC ({s})"));
    b.label(at.0, at.1 + s * (hi.y - lo.y) / 2.0 + 6.0, &says, 2.5, Anchor::Middle, false);
}

/// A sheet's border, its title block, and the room the views have.
#[derive(Clone, Copy)]
pub(crate) struct Paper {
    pub w: f64,
    pub h: f64,
    pub frame: Rect,
    pub title: Rect,
    pub region: Rect,
}

impl Paper {
    pub fn of(sheet: Sheet) -> Paper {
        let (w, h) = sheet.size();
        let frame = Rect { x0: 10.0, y0: 10.0, x1: w - 10.0, y1: h - 10.0 };
        let title = Rect { x0: frame.x1 - 170.0, y0: frame.y1 - 28.0, x1: frame.x1, y1: frame.y1 };
        Paper { w, h, frame, title, region: Rect { x0: frame.x0 + 5.0, y0: frame.y0 + 4.0, x1: frame.x1 - 5.0, y1: title.y0 - 3.0 } }
    }
    pub fn border(&self) -> Vec<(f64, f64)> {
        let f = &self.frame;
        vec![(f.x0, f.y0), (f.x1, f.y0), (f.x1, f.y1), (f.x0, f.y1), (f.x0, f.y0)]
    }
}
