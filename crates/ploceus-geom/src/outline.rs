//! What of some faces is meant: a stretch along the axes, or what lies within an outline drawn on a flat one.

use crate::vec::Vec3;
use std::sync::Arc;

/// An outline on a flat face, seen along an axis.
#[derive(Clone, Debug)]
pub struct Outline {
    /// The two axes it is drawn along (0 to 2).
    pub axes: (usize, usize),
    /// Its outer ring and its holes.
    pub rings: Vec<Vec<(f64, f64)>>,
    /// The pieces of them that run across the face, not along its own edge.
    pub across: Vec<[(f64, f64); 2]>,
}

pub fn along(p: Vec3, axis: usize) -> f64 {
    [p.x, p.y, p.z][axis]
}

/// How far `p` is from the line from `a` to `b`.
fn off(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (d, q) = ((b.0 - a.0, b.1 - a.1), (p.0 - a.0, p.1 - a.1));
    let long = d.0 * d.0 + d.1 * d.1;
    let t = if long > 0.0 { ((q.0 * d.0 + q.1 * d.1) / long).clamp(0.0, 1.0) } else { 0.0 };
    ((q.0 - t * d.0).powi(2) + (q.1 - t * d.1).powi(2)).sqrt()
}

/// The points of a line that say where it goes to within `tol`, its ends with them.
fn fewer(p: &[(f64, f64)], tol: f64, out: &mut Vec<(f64, f64)>) {
    let (Some(a), Some(b)) = (p.first(), p.last()) else { return };
    let far = p.iter().enumerate().map(|(i, q)| (off(*q, *a, *b), i)).fold((0.0, 0), |m, x| if x.0 > m.0 { x } else { m });
    if far.0 > tol {
        fewer(&p[..=far.1], tol, out);
        fewer(&p[far.1..], tol, out);
    } else {
        out.push(*a);
    }
}

impl Outline {
    /// `rings` on a face that looks along `n` and whose own edge is `edge`.
    pub fn new(rings: &[Vec<Vec3>], n: Vec3, edge: &[[Vec3; 2]]) -> Outline {
        let drop = (0..3).fold(0, |m, k| if along(n, k).abs() > along(n, m).abs() { k } else { m });
        let axes = ((drop + 1) % 3, (drop + 2) % 3);
        let flat = |p: &Vec3| (along(*p, axes.0), along(*p, axes.1));
        let rings: Vec<Vec<(f64, f64)>> = rings.iter().map(|r| r.iter().map(flat).collect::<Vec<_>>()).filter(|r| r.len() > 2).collect();
        let edge: Vec<[(f64, f64); 2]> = edge.iter().map(|e| [flat(&e[0]), flat(&e[1])]).collect();
        let (lo, hi) = rings.iter().flatten().fold(((f64::INFINITY, f64::INFINITY), (f64::NEG_INFINITY, f64::NEG_INFINITY)), |(l, h), p| ((l.0.min(p.0), l.1.min(p.1)), (h.0.max(p.0), h.1.max(p.1))));
        let long = ((hi.0 - lo.0).powi(2) + (hi.1 - lo.1).powi(2)).sqrt();
        // (The face's edge and the outline follow the same curve by pieces of their own.)
        let on_edge = |p: (f64, f64)| edge.iter().any(|e| off(p, e[0], e[1]) < (0.01 * long).clamp(0.02, 0.12));
        let mut out = Outline { axes, rings: Vec::new(), across: Vec::new() };
        for r in rings {
            let n = r.len();
            let runs_along = |i: usize| { let (a, b) = (r[i], r[(i + 1) % n]); on_edge(a) && on_edge(b) && on_edge((0.5 * (a.0 + b.0), 0.5 * (a.1 + b.1))) };
            let free: Vec<bool> = (0..n).map(|i| !runs_along(i)).collect();
            // From where it comes in from the edge; one that never does, from a corner of it.
            let from = (0..n).find(|&i| free[i] && !free[(i + n - 1) % n]).unwrap_or(0);
            let mut ring = Vec::new();
            let mut k = 0;
            while k < n {
                let i = (from + k) % n;
                if !free[i] {
                    ring.push(r[i]);
                    k += 1;
                    continue;
                }
                let many = (0..n - k).take_while(|j| free[(i + j) % n]).count();
                let run: Vec<(f64, f64)> = (0..=many).map(|j| r[(i + j) % n]).collect();
                let mut few = Vec::new();
                fewer_of(&run, (0.004 * long).clamp(0.01, 0.1), &mut few);
                let end = *run.last().expect("two at the least");
                out.across.extend(few.windows(2).map(|w| [w[0], w[1]]).chain(few.last().map(|a| [*a, end])).filter(|s| s[0] != s[1]));
                ring.append(&mut few);
                k += many;
            }
            out.rings.push(ring);
        }
        out
    }

    /// Whether what is at `p` lies within it.
    pub fn has(&self, p: Vec3) -> bool {
        let p = (along(p, self.axes.0), along(p, self.axes.1));
        let mut odd = false;
        for r in &self.rings {
            for (i, a) in r.iter().enumerate() {
                let b = r[(i + 1) % r.len()];
                if (a.1 > p.1) != (b.1 > p.1) && p.0 < a.0 + (p.1 - a.1) / (b.1 - a.1) * (b.0 - a.0) {
                    odd = !odd;
                }
            }
        }
        odd
    }
}

/// [`fewer`], also of a line that ends where it began.
fn fewer_of(p: &[(f64, f64)], tol: f64, out: &mut Vec<(f64, f64)>) {
    if p.first() == p.last() && p.len() > 3 {
        let d = |q: &(f64, f64)| (q.0 - p[0].0).powi(2) + (q.1 - p[0].1).powi(2);
        let far = (0..p.len()).fold(0, |m, i| if d(&p[i]) > d(&p[m]) { i } else { m });
        fewer(&p[..=far], tol, out);
        fewer(&p[far..], tol, out);
    } else {
        fewer(p, tol, out);
    }
}

/// Whether the edge of `cut` runs through what lies within `rings`, on a face that looks along `n`: not all of that is in it.
pub fn runs_into(cut: &[Vec<Vec3>], rings: &[Vec<Vec3>], n: Vec3) -> bool {
    let o = Outline::new(rings, n, &[]);
    let of = |r: &[Vec<Vec3>]| -> Vec<[(f64, f64); 2]> {
        r.iter().flat_map(|r| (0..r.len()).map(|i| [r[i], r[(i + 1) % r.len()]].map(|p| (along(p, o.axes.0), along(p, o.axes.1))))).collect()
    };
    let (cut, sides) = (of(cut), of(rings));
    let (lo, hi) = sides.iter().flatten().fold(((f64::INFINITY, f64::INFINITY), (f64::NEG_INFINITY, f64::NEG_INFINITY)), |(l, h), p| ((l.0.min(p.0), l.1.min(p.1)), (h.0.max(p.0), h.1.max(p.1))));
    // (Both follow a curve by pieces of their own.)
    let near = 0.02 + 0.003 * ((hi.0 - lo.0).powi(2) + (hi.1 - lo.1).powi(2)).sqrt();
    let inside = |p: (f64, f64)| {
        let odd = sides.iter().filter(|[a, b]| (a.1 > p.1) != (b.1 > p.1) && p.0 < a.0 + (p.1 - a.1) / (b.1 - a.1) * (b.0 - a.0)).count() % 2 == 1;
        odd && sides.iter().all(|[a, b]| off(p, *a, *b) > near)
    };
    cut.iter().any(|[p, q]| {
        let d = (q.0 - p.0, q.1 - p.1);
        // Where the sides cross it: between two of those it is in or out all along.
        let mut at = vec![0.0, 1.0];
        for [a, b] in &sides {
            let e = (b.0 - a.0, b.1 - a.1);
            let turn = d.0 * e.1 - d.1 * e.0;
            if turn.abs() > 1e-12 {
                let t = ((a.0 - p.0) * e.1 - (a.1 - p.1) * e.0) / turn;
                if (0.0..1.0).contains(&t) {
                    at.push(t);
                }
            }
        }
        at.sort_by(f64::total_cmp);
        at.windows(2).any(|w| { let t = 0.5 * (w[0] + w[1]); inside((p.0 + d.0 * t, p.1 + d.1 * t)) })
    })
}

/// What of some faces is meant. (Nothing in it: all of them.)
#[derive(Clone, Debug, Default)]
pub struct Within {
    /// Axis (0 to 2), from, to.
    pub axes: Vec<(usize, f64, f64)>,
    pub outlines: Vec<Arc<Outline>>,
}

impl From<Vec<(usize, f64, f64)>> for Within {
    fn from(axes: Vec<(usize, f64, f64)>) -> Within {
        Within { axes, outlines: Vec::new() }
    }
}

impl Within {
    /// Whether what is at `p` on one of the faces is meant.
    pub fn has(&self, p: Vec3) -> bool {
        self.axes.iter().all(|&(k, lo, hi)| (lo..=hi).contains(&along(p, k))) && self.outlines.iter().all(|o| o.has(p))
    }
    /// What is in both.
    pub fn and(&self, other: &Within) -> Within {
        Within { axes: [&self.axes[..], &other.axes].concat(), outlines: [&self.outlines[..], &other.outlines].concat() }
    }
    /// How far it goes along the axes: axis, from, to.
    pub fn ends(&self) -> Vec<(usize, f64, f64)> {
        let of = |o: &Outline, k: usize, get: fn(&(f64, f64)) -> f64| o.rings.iter().flatten().map(get).fold((k, f64::INFINITY, f64::NEG_INFINITY), |(k, l, h), x| (k, l.min(x), h.max(x)));
        self.axes.iter().copied().chain(self.outlines.iter().flat_map(|o| [of(o, o.axes.0, |p| p.0), of(o, o.axes.1, |p| p.1)])).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{math::Math, v3};

    /// A disc of 10 half on a plate that ends at x = 0: its round runs across the plate, what is past it along the edge.
    #[test]
    fn an_outline_is_cut_only_where_it_runs_across_the_face() {
        let ring: Vec<Vec3> = (0..96).map(|i| { let a = i as f64 / 96.0 * std::f64::consts::TAU; v3(10.0 * a.dcos(), 10.0 * a.dsin(), 5.0) }).collect();
        // The face: the plate to x = 0 and the disc's half past it.
        let mut edge: Vec<[Vec3; 2]> = (0..48).filter(|i| *i < 24).map(|i| [ring[i], ring[i + 1]]).chain((72..96).map(|i| [ring[i], ring[(i + 1) % 96]])).collect();
        edge.push([v3(0.0, 10.0, 5.0), v3(-60.0, 10.0, 5.0)]);
        edge.push([v3(0.0, -10.0, 5.0), v3(-60.0, -10.0, 5.0)]);
        edge.push([v3(-60.0, -10.0, 5.0), v3(-60.0, 10.0, 5.0)]);
        let o = Outline::new(&[ring], Vec3::Z, &edge);
        assert!((6..30).contains(&o.across.len()), "{}", o.across.len());
        assert!(o.across.iter().flatten().all(|p| p.0 < 1e-9), "{:?}", o.across);
        assert!(o.has(v3(9.9, 0.1, 5.0)) && o.has(v3(-9.7, 0.1, 5.0)) && !o.has(v3(-10.1, 0.1, 5.0)) && !o.has(v3(-7.5, 7.5, 5.0)));
        let area = |r: &Vec<(f64, f64)>| 0.5 * r.iter().enumerate().map(|(i, a)| { let b = r[(i + 1) % r.len()]; a.0 * b.1 - b.0 * a.1 }).sum::<f64>();
        assert!((area(&o.rings[0]) / 314.16 - 1.0).abs() < 0.015, "{}", area(&o.rings[0]));
    }

    /// A cut runs into it; its own edge, a face larger than it and one beside it do not.
    #[test]
    fn a_cut_is_told_from_an_edge_shared() {
        let square = |x: f64, y: f64, w: f64, h: f64| vec![v3(x, y, 0.0), v3(x + w, y, 0.0), v3(x + w, y + h, 0.0), v3(x, y + h, 0.0)];
        let own = [square(0.0, 0.0, 60.0, 40.0)];
        let into = |cut: &[Vec<Vec3>]| runs_into(cut, &own, Vec3::Z);
        assert!(!into(&own) && !into(&[square(-10.0, -10.0, 90.0, 60.0)]) && !into(&[square(60.0, 0.0, 20.0, 40.0)]));
        // Of the face it is in: a slot in from the edge, a strip off it, a hole.
        assert!(into(&[square(-10.0, 0.0, 30.0, 40.0)]) && into(&[square(-10.0, -10.0, 90.0, 60.0), square(20.0, 15.0, 5.0, 5.0)]) && into(&[square(-5.0, 10.0, 90.0, 20.0)]));
    }
}
