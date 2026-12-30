//! What the parts menu (`menu.rs`) measures. A face gives its area, perimeter, size, and the
//! diameter of a round one. A whole feature gives its size, or the diameter its holes or
//! shafts share. (From one place to another the ruler measures: `ruler.rs`.) Values are of the design as assembled (joints posed), drawn where the parts are
//! on screen.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use egui::{Align2, Color32, Pos2, Rect, Stroke, StrokeKind, Ui, pos2, vec2};
use glam::{Quat, Vec3};

use super::peek::{From, Sight};
use super::hand::trace::Of;
use super::traced::{self, Shell, Show};
use super::{ORANGE, PickPart, UNITS, length_text, thousands, trimmed};
use crate::data::ModelKind;
use crate::theme::{Theme, alpha, mono, sans};
use crate::viewer::Camera;
use crate::widgets::{self, cr, galley, put};

/// What a measurement was worked out for: the design, the face, and the poses.
#[derive(Clone, PartialEq)]
pub(crate) struct MeasureKey {
    kind: ModelKind,
    face: Option<(&'static str, u32)>,
    feature: Option<(&'static str, String)>,
    poses: Vec<u32>,
}

impl MeasureKey {
    pub(crate) fn new(kind: ModelKind, face: Option<(&'static str, u32)>, feature: Option<(&'static str, String)>, rotations: &[(&'static str, Quat)], offsets: &[(&'static str, Vec3)]) -> Self {
        let mut poses = vec![];
        for (_, q) in rotations {
            poses.extend(q.to_array().map(f32::to_bits));
        }
        for (_, o) in offsets {
            poses.extend(o.to_array().map(f32::to_bits));
        }
        Self { kind, face, feature, poses }
    }
}

/// One measured face.
#[derive(Clone)]
pub(crate) struct FaceGeo {
    pub part: &'static str,
    /// "Plane", "Cylinder", ...
    pub surface: String,
    pub area: f32,
    pub perimeter: f32,
    pub centroid: Vec3,
    /// A flat face's outward normal.
    pub normal: Option<Vec3>,
    pub radius: Option<f32>,
    /// A cylinder's axis: a point on it (level with the face's centre) and its direction.
    pub axis: Option<(Vec3, Vec3)>,
    /// A flat face's extent in its own plane, lined up with its longest edge (or
    /// the axes, for a face square to one): a corner and the two sides from it.
    pub rect: Option<(Vec3, Vec3, Vec3)>,
    /// A cylinder's length along its axis, from the axis point: where it starts and ends.
    pub axis_span: Option<(f32, f32)>,
    /// A round flat face: its radius, about its centre.
    pub disc: Option<f32>,
    /// Less than half of a cylinder or ball, as a rounded corner is: it has a radius, not a
    /// diameter.
    pub arc: bool,
    /// Its axis is outside of it: a hole, not a shaft.
    pub hollow: bool,
    /// Its edges: of a flat face, not those of the holes in it.
    pub outline: Arc<Vec<[Vec3; 2]>>,
}

impl FaceGeo {
    fn toward(&self, b: &mut FaceGeo, k: f32) {
        let mix = |a: f32, b: f32| a + (b - a) * k;
        b.centroid = self.centroid.lerp(b.centroid, k);
        b.radius = self.radius.zip(b.radius).map(|(a, b)| mix(a, b)).or(b.radius);
        b.disc = self.disc.zip(b.disc).map(|(a, b)| mix(a, b)).or(b.disc);
        b.axis = self.axis.zip(b.axis).map(|(a, b)| (a.0.lerp(b.0, k), b.1)).or(b.axis);
        b.axis_span = self.axis_span.zip(b.axis_span).map(|(a, b)| (mix(a.0, b.0), mix(a.1, b.1))).or(b.axis_span);
        // (Lined up the other way it is not the same corner.)
        b.rect = match (self.rect, b.rect) {
            (Some(a), Some(b)) if a.1.dot(b.1) > 0.9 * a.1.length() * b.1.length() && a.2.dot(b.2) > 0.9 * a.2.length() * b.2.length() => Some((a.0.lerp(b.0, k), a.1.lerp(b.1, k), a.2.lerp(b.2, k))),
            (_, b) => b,
        };
    }
}

/// A feature measured whole.
#[derive(Clone)]
pub(crate) struct Whole {
    pub part: &'static str,
    pub lo: Vec3,
    pub hi: Vec3,
    pub area: f32,
    /// How many of it a pattern made.
    pub count: usize,
    /// The size of each of them, where that is the same, and where the first is.
    pub each: Option<Vec3>,
    pub first: (Vec3, Vec3),
    /// The middle of each.
    pub places: Vec<Vec3>,
    /// How much it added or took away, mm³, and the shape of that.
    pub volume: Option<f32>,
    pub shell: Arc<Shell>,
    /// A whole ball: its radius.
    pub ball: Option<f32>,
    /// Its only face, or the first of several alike: holes, shafts or corners of one radius.
    pub one: Option<FaceGeo>,
}

/// Something measured, in words: what it is, and how much.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Fact {
    pub name: &'static str,
    pub value: String,
    /// It can be copied: a word says nothing elsewhere.
    pub number: bool,
    /// Which it is, for the view.
    pub show: Show,
}

#[derive(Clone, Default)]
pub(crate) struct Measurement {
    pub face: Option<FaceGeo>,
    pub whole: Option<Whole>,
    /// Of a face: how much what it is a side of comes to, mm³, and the shape of that.
    pub solid: Option<(f32, Arc<Shell>)>,
}

impl Measurement {
    /// The one face measured, or the one a whole feature comes down to.
    /// `k` of the way from this to the same of another build, for what is drawn of it.
    pub fn toward(&self, to: &Measurement, k: f32) -> Measurement {
        let mut out = to.clone();
        if let (Some(a), Some(b)) = (&self.face, &mut out.face) {
            a.toward(b, k);
        }
        if let (Some(a), Some(b)) = (&self.whole, &mut out.whole) {
            (b.lo, b.hi) = (a.lo.lerp(b.lo, k), a.hi.lerp(b.hi, k));
            b.first = (a.first.0.lerp(b.first.0, k), a.first.1.lerp(b.first.1, k));
            b.ball = a.ball.zip(b.ball).map(|(a, b)| a + (b - a) * k).or(b.ball);
            if a.places.len() == b.places.len() {
                b.places.iter_mut().zip(&a.places).for_each(|(b, a)| *b = a.lerp(*b, k));
            }
            if let (Some(a), Some(b)) = (&a.one, &mut b.one) {
                a.toward(b, k);
            }
        }
        out
    }

    fn one(&self) -> Option<&FaceGeo> {
        match &self.whole {
            Some(w) => w.one.as_ref(),
            None => self.face.as_ref(),
        }
    }

    /// The two to read first, and then everything else there is to say.
    pub(crate) fn facts(&self, unit: usize) -> (Vec<Fact>, Vec<Fact>) {
        let number = |name, show, value| Fact { name, value, number: true, show };
        let sym = UNITS[unit].0;
        let len = |d: f32| format!("{} {sym}", length_text(d, unit));
        let size = |d: &[f32]| format!("{} {sym}", d.iter().map(|d| length_text(*d, unit)).collect::<Vec<_>>().join(" × "));
        let mut out: Vec<Fact> = vec![];
        let volume = self.whole.as_ref().and_then(|w| Some(number(if w.count > 1 { "Total volume" } else { "Volume" }, Show::Volume, volume_text(w.volume?, unit))));
        let volume = volume.or(self.solid.as_ref().map(|s| number("Volume", Show::Volume, volume_text(s.0, unit))));
        let many = self.whole.as_ref().filter(|w| w.count > 1);
        let Some(f) = self.one() else {
            let Some(w) = &self.whole else { return (vec![], vec![]) };
            let whole = size(&(w.hi - w.lo).to_array());
            match many {
                Some(w) => {
                    match w.each {
                        Some(e) => out.push(number("Size of each", Show::Size, size(&e.to_array()))),
                        None => out.push(number("Size over all", Show::Overall, whole.clone())),
                    }
                    out.push(number("Count", Show::Count, w.count.to_string()));
                    out.extend(w.each.map(|_| number("Size over all", Show::Overall, whole)));
                }
                None => match w.ball {
                    Some(r) => out.push(number("Diameter", Show::Diameter, len(2.0 * r))),
                    None => out.push(number("Size", Show::Size, whole)),
                },
            }
            out.push(number("Total area", Show::Area, area_text(w.area, unit)));
            out.extend(w.ball.map(|r| number("Radius", Show::Radius, len(r))));
            out.extend(volume);
            let rest = out.split_off(2);
            return (out, rest);
        };
        let area = number(if self.whole.as_ref().is_some_and(|w| w.area > 1.001 * f.area) { "Total area" } else { "Area" }, Show::Area, area_text(self.whole.as_ref().map_or(f.area, |w| w.area), unit));
        let long = f.axis_span.map(|(a, b)| number(if f.hollow { "Depth" } else { "Length" }, Show::Length, len(b - a)));
        let count = many.map(|w| number("Count", Show::Count, w.count.to_string()));
        let round = |r: f32| if f.arc { number("Radius", Show::Radius, len(r)) } else { number("Diameter", Show::Diameter, len(2.0 * r)) };
        if let Some(r) = f.bore() {
            out.push(round(r));
            out.extend(count);
            out.extend(long);
            out.push(area);
            if !f.arc {
                out.push(number("Radius", Show::Radius, len(r)));
            }
        } else {
            match (f.disc, f.normal.and(f.rect)) {
                (Some(r), _) => out.push(number("Diameter", Show::Diameter, len(2.0 * r))),
                (_, Some((_, u, v))) => out.push(number("Size", Show::Size, size(&[u.length(), v.length()]))),
                _ => {}
            }
            out.extend(count);
            out.push(area);
        }
        // (Of a hole it would be both its rims.)
        if f.perimeter > 0.0 && many.is_none() && f.bore().is_none() {
            out.push(number("Perimeter", Show::Perimeter, len(f.perimeter)));
        }
        out.extend(volume);
        let rest = out.split_off(out.len().min(2));
        (out, rest)
    }
}

impl Measurement {
    /// What there is to see of what one card says, for the view to turn to; `off`: how far its part
    /// is from where it was measured.
    pub(super) fn sight(&self, what: Show, off: &dyn Fn(&str) -> Vec3) -> Option<Sight> {
        let whole = self.whole.as_ref();
        let e = off(whole.map(|w| w.part).or(self.face.as_ref().map(|f| f.part))?);
        let ring = |c: Vec3, n: Vec3, r: f32| {
            let u = n.any_orthonormal_vector();
            let v = n.cross(u);
            (0..16).map(|i| { let (s, k) = (i as f32 / 16.0 * std::f32::consts::TAU).sin_cos(); c + e + (u * k + v * s) * r }).collect::<Vec<_>>()
        };
        let filled = |s: &Shell| { let (lo, hi) = s.points().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), v| (lo.min(v), hi.max(v))); (lo.x <= hi.x).then(|| Sight::span(lo + e, hi + e, From::Any)) };
        if let (Some(f), true) = (self.one(), matches!(what, Show::Area | Show::Perimeter | Show::Diameter | Show::Radius | Show::Length | Show::Size)) {
            let rim: Vec<Vec3> = f.outline.iter().flatten().map(|v| *v + e).collect();
            return match (what, f.disc.zip(f.normal), f.axis, f.radius) {
                (Show::Diameter, Some((r, n)), ..) => Sight::new(ring(f.centroid, n, r), From::Front(n)),
                (Show::Length, _, Some((c, d)), r) => {
                    let (t0, t1) = f.axis_span?;
                    let mut pts = ring(c + d * t0, d, r.unwrap_or(0.0));
                    pts.extend(ring(c + d * t1, d, r.unwrap_or(0.0)));
                    Sight::new(pts, From::Across(d))
                }
                (Show::Diameter | Show::Radius, _, Some((c, d)), Some(r)) => Sight::new(ring(c, d, r), From::Along(d)),
                // (Of a round side: at the middle of a rounded corner, or all along it.)
                _ => Sight::new(rim, match (f.normal, f.axis) {
                    (Some(n), _) => From::Front(n),
                    (_, Some((c, d))) if f.arc => {
                        let out = f.centroid - c;
                        let out = (out - d * out.dot(d)).normalize_or_zero();
                        From::Front(if f.hollow { -out } else { out })
                    }
                    (_, Some((_, d))) if !f.hollow => From::Across(d),
                    _ => From::Any,
                }),
            };
        }
        match (what, whole) {
            (Show::Volume, _) => filled(whole.map(|w| &w.shell).or(self.solid.as_ref().map(|s| &s.1))?),
            (Show::Count, Some(w)) => Sight::of(w.places.iter().map(|v| *v + e).collect()),
            (Show::Size, Some(w)) if w.each.is_some() => Some(Sight::span(w.first.0 + e, w.first.1 + e, From::Any)),
            (_, Some(w)) => Some(Sight::span(w.lo + e, w.hi + e, From::Any)),
            _ => None,
        }
    }
}

impl FaceGeo {
    /// The radius of a hole, a shaft or a ball: what one asks of it first.
    fn bore(&self) -> Option<f32> {
        self.radius.filter(|_| matches!(self.surface.as_str(), "Cylinder" | "Sphere"))
    }
}

fn area_number(a: f32, unit: usize) -> String {
    let (sym, _, scale, dec) = UNITS[unit];
    if sym == "mm" {
        return trimmed(thousands(a as f64, if a >= 100.0 { 1 } else { 2 }));
    }
    trimmed(format!("{:.*}", dec + 1, a / (scale * scale)))
}

pub(super) fn area_text(a: f32, unit: usize) -> String {
    format!("{} {}²", area_number(a, unit), UNITS[unit].0)
}

pub(super) fn volume_text(v: f32, unit: usize) -> String {
    let (sym, _, scale, dec) = UNITS[unit];
    let n = if sym == "mm" { trimmed(thousands(v as f64, if v >= 100.0 { 1 } else { 2 })) } else { trimmed(format!("{:.*}", dec + if scale > 100.0 { 4 } else { 0 }, v / scale.powi(3))) };
    format!("{n} {sym}³")
}

/// Measure the face picked.
pub(crate) fn measure(picks: &[PickPart], real: Option<&crate::real::Build>, (part, face): (&'static str, u32), rotations: &[(&'static str, Quat)], offsets: &[(&'static str, Vec3)]) -> Measurement {
    let Some(pp) = picks.iter().find(|p| p.name == part) else { return Measurement::default() };
    let rot = rotations.iter().find(|x| x.0 == part).map_or(Quat::IDENTITY, |x| x.1);
    let off = offsets.iter().find(|x| x.0 == part).map_or(Vec3::ZERO, |x| x.1);
    let rp = real.and_then(|b| b.part(part));
    let geo = face_geo(pp, face, rot, off, rp);
    // (A rounded corner is of nothing by itself.)
    let solid = geo.as_ref().filter(|f| !f.arc).and_then(|_| {
        let rp = rp?;
        let me = rp.faces.get(face as usize)?;
        let made = || rp.faces.iter().enumerate().filter(|(_, f)| f.feature == me.feature);
        // (Of a pattern, the one it is of.)
        let of: HashSet<u32> = made().filter(|(_, f)| f.instance == me.instance).map(|(i, _)| i as u32).collect();
        let many = made().map(|(_, f)| f.instance).collect::<HashSet<_>>().len();
        solid(pp, rp, &of, &me.feature, 1.0 / many as f32, |v| rot * v + off)
    });
    Measurement { face: geo, whole: None, solid }
}

/// What is left of what the feature `name` made, of which `of` are the faces and `share` the part of
/// it they are: how much, mm³, and its shape. What later features took out of it is gone.
fn solid(pp: &PickPart, rp: &crate::real::Part, of: &HashSet<u32>, name: &str, share: f32, place: impl Fn(Vec3) -> Vec3) -> Option<(f32, Arc<Shell>)> {
    let i = rp.features.iter().position(|f| f.name == name)?;
    let made = rp.features[i].volume.map(|v| v as f32 * share).filter(|v| *v > 5e-3)?;
    let tris = |of: &HashSet<u32>| pp.tris.iter().zip(&pp.face).filter(|(_, f)| of.contains(f)).map(|(t, f)| (t.map(&place), *f)).collect::<Vec<_>>();
    let after: HashSet<&str> = if rp.features[i].cuts { HashSet::new() } else { rp.features[i + 1..].iter().filter(|f| f.cuts).map(|f| f.name.as_str()).collect() };
    let mut taken: HashSet<u32> = HashSet::new();
    if !after.is_empty() {
        // From its own faces on, over those of what was taken away.
        let beside = traced::beside_each_other(&pp.tris, &pp.face);
        let mut to: Vec<u32> = of.iter().copied().collect();
        while let Some(f) = to.pop() {
            for n in beside.get(&f).into_iter().flatten() {
                if !of.contains(n) && rp.faces.get(*n as usize).is_some_and(|f| after.contains(f.feature.as_str())) && taken.insert(*n) {
                    to.push(*n);
                }
            }
        }
    }
    let own = tris(of);
    if taken.is_empty() {
        return Some((made, Arc::new(Shell::new(own.into_iter()))));
    }
    let shell = Shell::less(own, tris(&taken));
    let by: HashSet<&str> = taken.iter().map(|f| rp.faces[*f as usize].feature.as_str()).collect();
    let exact = made - rp.features.iter().filter(|f| by.contains(f.name.as_str())).filter_map(|f| f.volume).sum::<f64>() as f32;
    // (The mesh falls a little short of what is round. Further off, something else was cut as well,
    // and only the mesh knows how much of it was this.)
    let left = if (exact - shell.volume).abs() < 0.01 * shell.volume { exact } else { shell.volume };
    (left > 5e-3 && left <= made * 1.001).then(|| (left, Arc::new(shell)))
}

/// Measure all of `faces`, those of one feature of `part`.
pub(crate) fn measure_feature(picks: &[PickPart], real: &crate::real::Build, part: &'static str, faces: &[u32], rotations: &[(&'static str, Quat)], offsets: &[(&'static str, Vec3)]) -> Option<Measurement> {
    let pp = picks.iter().find(|p| p.name == part)?;
    let rp = real.part(part)?;
    let rot = rotations.iter().find(|x| x.0 == part).map_or(Quat::IDENTITY, |x| x.1);
    let off = offsets.iter().find(|x| x.0 == part).map_or(Vec3::ZERO, |x| x.1);
    let of: HashSet<u32> = faces.iter().copied().collect();
    let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
    for v in pp.tris.iter().zip(&pp.face).filter(|(_, f)| of.contains(f)).flat_map(|(t, _)| t) {
        let v = rot * *v + off;
        (lo, hi) = (lo.min(v), hi.max(v));
    }
    if lo.x > hi.x {
        return None;
    }
    let made: Vec<&crate::real::Face> = faces.iter().filter_map(|&f| rp.faces.get(f as usize)).collect();
    let first = made.first()?;
    let alike = first.surface == "cylinder" && made.iter().all(|f| f.surface == first.surface && matches!((f.radius, first.radius), (Some(a), Some(b)) if (a - b).abs() < 1e-4));
    let one = if alike || made.len() == 1 { face_geo(pp, faces[0], rot, off, Some(rp)) } else { None };
    // (A pattern numbers what it makes; corners rounded together are counted one by one.)
    let instances = made.iter().map(|f| f.instance).collect::<HashSet<_>>().len();
    let count = if instances == 1 && one.as_ref().is_some_and(|o| o.arc) { made.len() } else { instances };
    let area = made.iter().map(|f| f.area as f32).sum();
    // (Each of a pattern by itself: they may be turned, and then have no one size.)
    let mut own: HashMap<u32, (Vec3, Vec3)> = HashMap::new();
    for (t, f) in pp.tris.iter().zip(&pp.face).filter(|(_, f)| of.contains(f)) {
        let Some(made) = rp.faces.get(*f as usize) else { continue };
        let b = own.entry(made.instance as u32).or_insert((Vec3::MAX, Vec3::MIN));
        for v in t {
            let v = rot * *v + off;
            *b = (b.0.min(v), b.1.max(v));
        }
    }
    let mut sizes = own.values().map(|b| b.1 - b.0);
    let each = sizes.next().filter(|s| count > 1 && own.len() == count && sizes.all(|o| (o - *s).abs().max_element() < 0.01));
    // (The mesh of a ball falls a little short of it.)
    let ball = first.radius.map(|r| r as f32).filter(|r| {
        count == 1 && made.iter().all(|f| f.surface == "sphere" && f.radius == first.radius) && (hi - lo - Vec3::splat(2.0 * r)).abs().max_element() < 0.04 * r
    });
    if let Some(r) = ball {
        let c = (lo + hi) / 2.0;
        (lo, hi) = (c - Vec3::splat(r), c + Vec3::splat(r));
    }
    // (A hole with a floor and a peg with an end are round too: nothing of them is wider than that.)
    let bore = made.iter().position(|f| f.surface == "cylinder").filter(|_| one.is_none()).and_then(|i| {
        let same = made.iter().all(|f| match f.surface {
            "cylinder" => f.radius == made[i].radius,
            s => matches!(s, "plane" | "cone"),
        });
        let g = face_geo(pp, faces[i], rot, off, Some(rp)).filter(|_| same)?;
        let (size, (_, d), r) = (if count == 1 { hi - lo } else { each? }, g.axis?, g.radius?);
        let along = (0..3).find(|&i| d[i].abs() > 0.9999)?;
        (0..3).all(|i| i == along || (size[i] - 2.0 * r).abs() < 0.04 * r).then_some(g)
    });
    let one = one.or(bore).filter(|_| ball.is_none());
    let mut own: Vec<(u32, (Vec3, Vec3))> = own.into_iter().collect();
    own.sort_by_key(|o| o.0);
    // (Corners rounded together are each a face of one instance.)
    let places = if own.len() == count {
        own.iter().map(|o| (o.1.0 + o.1.1) / 2.0).collect()
    } else {
        faces.iter().filter_map(|&f| face_geo(pp, f, rot, off, Some(rp))).map(|g| g.centroid).collect()
    };
    let solid = solid(pp, rp, &of, &first.feature, 1.0, |v| rot * v + off);
    let (volume, shell) = (solid.as_ref().map(|s| s.0), solid.map(|s| s.1).unwrap_or_default());
    let first = own.first().map_or((lo, hi), |o| o.1);
    Some(Measurement { whole: Some(Whole { part, lo, hi, area, count, each, first, places, volume, shell, ball, one }), ..Default::default() })
}

fn face_geo(pp: &PickPart, face: u32, rot: Quat, off: Vec3, real: Option<&crate::real::Part>) -> Option<FaceGeo> {
    let tris: Vec<[Vec3; 3]> = pp.tris.iter().zip(&pp.face).filter(|(_, f)| **f == face).map(|(t, _)| t.map(|v| rot * v + off)).collect();
    if tris.is_empty() {
        return None;
    }
    let (mut area, mut c, mut facing) = (0.0f32, Vec3::ZERO, Vec3::ZERO);
    let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    let mut normals = vec![];
    // Edges keyed by their ends (to a thousandth of a mm): those used once are the outline.
    let key = |v: Vec3| ((v.x * 1000.0).round() as i64, (v.y * 1000.0).round() as i64, (v.z * 1000.0).round() as i64);
    let mut edges: HashMap<_, (u32, [Vec3; 2])> = HashMap::new();
    for t in &tris {
        let cr = (t[1] - t[0]).cross(t[2] - t[0]);
        let a = cr.length() / 2.0;
        area += a;
        facing += cr / 2.0;
        c += (t[0] + t[1] + t[2]) / 3.0 * a;
        if a > 1e-9 {
            normals.push((cr.normalize(), (t[0] + t[1] + t[2]) / 3.0));
        }
        for v in t {
            lo = lo.min(*v);
            hi = hi.max(*v);
        }
        for (u, v) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let (ku, kv) = (key(u), key(v));
            let k = if ku < kv { (ku, kv) } else { (kv, ku) };
            edges.entry(k).or_insert((0, [u, v])).0 += 1;
        }
    }
    let outline: Vec<[Vec3; 2]> = edges.into_values().filter(|e| e.0 == 1).map(|e| e.1).collect();
    let centroid = if area > 0.0 { c / area } else { (lo + hi) / 2.0 };
    let n0 = normals.first().map(|n| n.0);
    let flat = n0.filter(|n0| normals.iter().all(|n| n.0.dot(*n0) > 0.9999));
    let rf = real.and_then(|p| p.faces.get(face as usize));
    // (Round a hole in it is not round it. The way round it reaches the furthest.)
    let rim = flat.and_then(|_| {
        let reach = |r: &Vec<Vec3>| {
            let (lo, hi) = r.iter().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
            lo.distance(hi)
        };
        traced::runs(&outline).into_iter().max_by(|a, b| reach(a).total_cmp(&reach(b)))
    });
    let rim: Vec<[Vec3; 2]> = rim.map_or_else(|| outline.clone(), |r| r.windows(2).map(|w| [w[0], w[1]]).collect());
    let perimeter = rim.iter().map(|e| e[0].distance(e[1])).sum();
    let normal = rf.and_then(|f| f.plane).map(|(_, n)| (rot * n).normalize()).or(flat);
    let surface = match rf {
        Some(f) => f.surface[..1].to_uppercase() + &f.surface[1..],
        None if normal.is_some() => "Plane".into(),
        None => "Surface".into(),
    };
    let radius = rf.and_then(|f| f.radius).map(|r| r as f32);
    // A cylinder's axis runs square to all its normals: across the two most
    // different ones. A point on it is each triangle's centre moved in by the radius.
    let axis = match (radius, n0) {
        (Some(r), Some(n0)) if surface == "Cylinder" => {
            let nk = normals.iter().map(|n| n.0).min_by(|a, b| a.dot(n0).abs().total_cmp(&b.dot(n0).abs()))?;
            let dir = n0.cross(nk).normalize_or_zero();
            (dir != Vec3::ZERO).then(|| {
                let mut p = Vec3::ZERO;
                for (n, cen) in &normals {
                    let radial = (*n - dir * n.dot(dir)).normalize_or_zero();
                    p += *cen - radial * r;
                }
                let p = p / normals.len() as f32;
                // Level with the face's centre.
                (p + dir * (centroid - p).dot(dir), dir)
            })
        }
        _ => None,
    };
    // The face's extent, for the dimensions drawn on it.
    let verts = || tris.iter().flatten().copied();
    let rect = normal.and_then(|n| {
        let u = match (0..3).find(|&i| n[i].abs() > 0.9999) {
            // Square to an axis: its sides run along the other two, as Size reads.
            Some(i) => [Vec3::X, Vec3::Y, Vec3::Z][if i == 0 { 1 } else { 0 }],
            None => {
                let e = outline.iter().max_by(|a, b| a[0].distance_squared(a[1]).total_cmp(&b[0].distance_squared(b[1])))?;
                let d = e[1] - e[0];
                (d - n * d.dot(n)).normalize_or_zero()
            }
        };
        if u == Vec3::ZERO {
            return None;
        }
        let v = n.cross(u).normalize();
        let (mut u0, mut u1, mut v0, mut v1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for q in verts() {
            let (a, b) = (q.dot(u), q.dot(v));
            (u0, u1, v0, v1) = (u0.min(a), u1.max(a), v0.min(b), v1.max(b));
        }
        let corner = u * u0 + v * v0 + n * centroid.dot(n);
        Some((corner, u * (u1 - u0), v * (v1 - v0)))
    });
    let axis_span = axis.map(|(p, d)| verts().map(|q| (q - p).dot(d)).fold((f32::MAX, f32::MIN), |(a, b), t| (a.min(t), b.max(t))));
    let disc = normal.and_then(|n| disc(&outline, centroid, n));
    // (All the way round, the ways it faces cancel out; over half of it they come to 0.64.)
    let arc = radius.is_some() && facing.length() > 0.7 * area;
    let area = rf.map(|f| f.area as f32).unwrap_or(area);
    // (A hole's side looks in at its axis.)
    let hollow = axis.is_some_and(|(p, d)| normals.iter().map(|(n, c)| n.dot(*c - p - d * (*c - p).dot(d))).sum::<f32>() < 0.0);
    Some(FaceGeo { part: pp.name, surface, area, perimeter, centroid, normal, radius, axis, rect, axis_span, disc, arc, hollow, outline: Arc::new(rim) })
}

/// The radius of a flat face with a round rim about `c`: the outermost of its outline is as far
/// from `c` all the way round. (Holes in it are no matter.)
fn disc(outline: &[[Vec3; 2]], c: Vec3, n: Vec3) -> Option<f32> {
    let r = outline.iter().map(|e| e[0].distance(c)).fold(0.0, f32::max);
    let u = n.any_orthonormal_vector();
    let v = n.cross(u);
    const PARTS: usize = 16;
    let mut seen = [false; PARTS];
    for e in outline {
        for p in e {
            if p.distance(c) > r * 0.998 {
                let d = *p - c;
                let turn = d.dot(v).atan2(d.dot(u)) / std::f32::consts::TAU + 0.5;
                seen[((turn * PARTS as f32) as usize).min(PARTS - 1)] = true;
            }
        }
    }
    (r > 1e-3 && seen.iter().all(|s| *s)).then_some(r)
}

/// The point of triangle `t` closest to `p` (Ericson, Real-Time Collision Detection 5.1.5).
pub(super) fn closest_on_tri(p: Vec3, t: &[Vec3; 3]) -> Vec3 {
    let [a, b, c] = *t;
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return a + ab * (d1 / (d1 - d3));
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return a + ac * (d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6)));
    }
    let denom = 1.0 / (va + vb + vc);
    a + ab * (vb * denom) + ac * (vc * denom)
}

// ---------------------------------------------------------------- on the model

/// What is measured, drawn on the model as dimensions are in CAD (SolidWorks' Measure):
/// on a face, dimensions spanning it (its two sides, across a round one, or a
/// cylinder's diameter and length), and on a whole feature its box's three. `show` is how much of it
/// all is there yet. With `on` it is only what that card measures, `run` of the way along. `marks`:
/// the sizes that can be typed over; where each of them is comes back.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_measure(ui: &Ui, t: &Theme, ws: Rect, cam: &Camera, m: &Measurement, explode_of: &dyn Fn(&str) -> Vec3, unit: usize, show: f32, on: Option<Show>, run: f32, marks: &Marks, sight: &dyn Fn(Vec3) -> f32) -> Vec<Tag> {
    let mut p = ui.painter().with_clip_rect(ws.intersect(ui.clip_rect()));
    p.multiply_opacity(show);
    let to = |v: Vec3| cam.project(v, ws.size()).map(|q| q + ws.min.to_vec2());
    let len = |d: f32| format!("{} {}", length_text(d, unit), UNITS[unit].0);
    let dims = Dims { marks: Some(marks), ..Dims::new(ui, t, &p, run) };
    // (What the ruler measures is what one looks for; else they stay behind the model.)
    let dims = if on.is_none() { dims.quiet() } else { dims };
    marks.keep.iter().for_each(|r| dims.keep_clear(*r));
    let has = |s: Show| on.is_none_or(|o| o == s);
    if let Some(what) = on {
        let (first, more) = m.facts(unit);
        if let Some(f) = first.iter().chain(&more).find(|f| f.show == what) {
            traced::draw(&dims, cam, &to, m, explode_of, (what, &f.value), run);
        }
    }
    if let Some(w) = m.whole.as_ref().filter(|w| w.one.is_none()) {
        let e = explode_of(w.part);
        if let Some(r) = w.ball {
            // Across it as it is seen; or from its middle out.
            let c = (w.lo + w.hi) / 2.0 + e;
            let side = (cam.eye() - c).cross(Vec3::Z).try_normalize().unwrap_or(Vec3::X) * r;
            let half = on == Some(Show::Radius);
            if let (Some(a), Some(b)) = (to(if half { c } else { c - side }), to(c + side))
                && (half || has(Show::Diameter))
            {
                dims.of.set((!half).then_some(Of::Diameter));
                dims.dimension(a, b, &if half { format!("R {}", len(r)) } else { format!("⌀ {}", len(2.0 * r)) });
            }
        } else if has(Show::Size) || on == Some(Show::Overall) {
            let (lo, hi) = if on == Some(Show::Overall) || w.each.is_none() { (w.lo, w.hi) } else { w.first };
            dims.size(cam, &to, lo + e, hi + e, &len, sight);
        }
    } else if let Some(f) = m.one() {
        // (Of several, one that is in sight has them.)
        let aside = m.whole.as_ref().filter(|w| w.count > 1 && w.places.len() == w.count).and_then(|w| {
            let (size, own) = (w.each?.length(), (w.first.0 + w.first.1) / 2.0);
            let seen = |c: &Vec3| sight(*c + explode_of(w.part)) > cam.eye().distance(*c + explode_of(w.part)) - 0.6 * size;
            Some(*w.places.iter().find(|c| c.distance(own) < 1e-3 && seen(c)).or_else(|| w.places.iter().find(|c| seen(c)))? - own)
        });
        let e = explode_of(f.part) + aside.unwrap_or_default();
        // A round face: its radius and the way it looks.
        let round = f.disc.zip(f.normal);
        match (f.rect, f.axis, f.radius, f.axis_span) {
            // Across it, along its long way on screen, set out past its rim.
            _ if round.is_some() => 'one: {
                if !has(Show::Diameter) {
                    break 'one;
                }
                let ((r, n), c) = (round.unwrap_or_default(), f.centroid + e);
                let w = match n.cross(cam.eye() - c).normalize_or_zero() {
                    Vec3::ZERO => n.any_orthonormal_vector(),
                    w => w,
                };
                let v = n.cross(w) * r;
                if let (Some(a), Some(b), Some(mid), Some(rim)) = (to(c - w * r), to(c + w * r), to(c), to(c + v))
                    && a.distance(b) >= 24.0
                {
                    // The side the face looks to, off the part behind it; lower left if it looks at one.
                    let u = (b - a).normalized();
                    let side = vec2(-u.y, u.x);
                    let out = to(c + n * r).map_or(0.0, |q| (q - mid).dot(side));
                    let flip = if out.abs() > 2.0 { out < 0.0 } else { side.y - side.x * 0.5 < 0.0 };
                    let side = if flip { -side } else { side };
                    dims.of.set(Some(Of::Diameter));
                    dims.set_out(a, b, side * ((rim - mid).dot(side).abs() + 22.0), &format!("⌀ {}", len(2.0 * r)));
                }
            }
            (Some((c, su, sv)), _, _, _) if has(Show::Size) => {
                // The two sides: each along whichever of its two edges sits lower
                // left on screen, pushed out from the face.
                let c = c + e;
                for (of, side, across) in [(Of::U, su, sv), (Of::V, sv, su)] {
                    if side.length() < 1e-3 {
                        continue;
                    }
                    let edges = [(c, c + side), (c + across, c + across + side)];
                    let scored = edges.map(|(x, y)| Some((to(x)?, to(y)?)));
                    let pick = scored.iter().flatten().max_by(|a, b| {
                        let s = |q: &(Pos2, Pos2)| (q.0.y + q.1.y) - (q.0.x + q.1.x) * 0.5;
                        s(a).total_cmp(&s(b))
                    });
                    let Some(&(a, b)) = pick else { continue };
                    // Too small on screen to hold a dimension: the card has it.
                    if a.distance(b) < 40.0 {
                        continue;
                    }
                    let centre = to(c + (su + sv) / 2.0).unwrap_or(pos2((a.x + b.x) / 2.0, (a.y + b.y) / 2.0));
                    dims.of.set(Some(of));
                    dims.offset_dimension(a, b, centre, &len(side.length()));
                }
            }
            (None, Some((ax, d)), Some(r), span) => {
                let ax = ax + e;
                // Diameter: across the axis, square to it and to the line of sight. Of a rounded
                // corner, its radius: from the axis to its middle.
                let w = if f.arc { (f.centroid + e - ax).normalize_or_zero() } else { d.cross(cam.eye() - ax).normalize_or_zero() };
                if f.arc || on == Some(Show::Radius) {
                    if has(Show::Radius)
                        && let (Some(a), Some(b)) = (to(ax), to(ax + w * r))
                    {
                        dims.of.set(f.arc.then_some(Of::Radius));
                        dims.dimension(a, b, &format!("R {}", len(r)));
                    }
                } else if w != Vec3::ZERO
                    && has(Show::Diameter)
                    && let (Some(a), Some(b)) = (to(ax - w * r), to(ax + w * r))
                {
                    dims.of.set(Some(Of::Diameter));
                    let text = format!("⌀ {}", len(2.0 * r));
                    // (A small one keeps its middle clear, to be taken hold of there.)
                    match to(ax + cam.up() * r) {
                        Some(top) if a.distance(b) < 120.0 => {
                            let c = a + (b - a) / 2.0;
                            dims.set_out(a, b, (c - top).normalized() * (c.distance(top) + 20.0), &text);
                        }
                        _ => dims.dimension(a, b, &text),
                    }
                }
                // Length: along the side nearest the lower left, pushed out.
                // (How deep a hole goes that goes all through is not of it.)
                let its = on.is_some() || !f.hollow || marks.own.contains(&Of::Length);
                if let Some((t0, t1)) = span.filter(|(t0, t1)| its && has(Show::Length) && t1 - t0 > 1e-3)
                    && w != Vec3::ZERO
                {
                    let sides = [w * r, if f.arc { w * r } else { -w * r }].map(|o| Some((to(ax + d * t0 + o)?, to(ax + d * t1 + o)?)));
                    let pick = sides.iter().flatten().max_by(|a, b| {
                        let s = |q: &(Pos2, Pos2)| (q.0.y + q.1.y) - (q.0.x + q.1.x) * 0.5;
                        s(a).total_cmp(&s(b))
                    });
                    if let (Some(&(a, b)), Some(centre)) = (pick, to(ax + d * (t0 + t1) / 2.0))
                        && a.distance(b) >= 40.0
                    {
                        dims.of.set(Some(Of::Length));
                        dims.offset_dimension(a, b, centre, &len(t1 - t0));
                    }
                }
            }
            _ => {}
        }
    }
    dims.own.take()
}

/// A size as it was drawn: where its value is, and its two ends.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Tag {
    pub r: Rect,
    pub of: Of,
    pub ends: [Pos2; 2],
}

/// How the sizes on the model look that can be typed over.
#[derive(Default)]
pub(crate) struct Marks {
    /// They can be.
    pub can: Vec<Of>,
    /// And are its own: how deep something goes that goes all through is not.
    pub own: Vec<Of>,
    /// The pointer is on it, so far.
    pub hot: Vec<(Of, f32)>,
    /// The same of one of its ends.
    pub hot_end: Vec<(Of, usize, f32)>,
    /// What it is said as, and is to be: as it is written in the design.
    pub says: Vec<(Of, String, String)>,
    /// It is being typed, and what: its tag is as wide as that, and drawn by the field.
    /// And where it is to stay.
    pub typing: Option<(Of, String, Option<Pos2>)>,
    /// A check does not hold with it.
    pub bad: Option<Of>,
    /// Something to take hold of is there: no size is said over it.
    pub keep: Vec<Rect>,
}

/// How far a design or a part goes along one of its ways, drawn as its box's side there; `run` of
/// the way along.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_side(ui: &Ui, t: &Theme, ws: Rect, cam: &Camera, (lo, hi): (Vec3, Vec3), way: usize, value: &str, show: f32, run: f32) {
    let mut p = ui.painter().with_clip_rect(ws.intersect(ui.clip_rect()));
    p.multiply_opacity(show);
    let to = |v: Vec3| cam.project(v, ws.size()).map(|q| q + ws.min.to_vec2());
    Dims::new(ui, t, &p, run).side(cam, &to, lo, hi, way, value, 8.0);
}

/// A number on the model, and on what lists it.
pub(super) fn badge(ui: &Ui, p: &egui::Painter, at: Pos2, i: usize, ring: bool) {
    badge_in(ui, p, at, i, ring, 1.0);
}

/// The same, `k` of the way to its full size as it comes in.
pub(super) fn badge_in(ui: &Ui, p: &egui::Painter, at: Pos2, i: usize, ring: bool, k: f32) {
    p.circle(at, 9.0 * k, ORANGE, if ring { Stroke::new(2.0 * k, Color32::WHITE) } else { Stroke::NONE });
    put(p, at, Align2::CENTER_CENTER, galley(ui, (i + 1).to_string(), sans(10.5, 700), alpha(Color32::WHITE, (k * 2.0 - 1.0).clamp(0.0, 1.0))));
}

/// Dimensions drawn over the view: hairlines with slim arrowheads, or the dots one pulls them by, and
/// the value on a tag that the line stops for.
pub(crate) struct Dims<'a> {
    pub ui: &'a Ui,
    t: &'a Theme,
    pub p: &'a egui::Painter,
    /// Where the values are, for nothing else to cover them.
    tags: std::cell::RefCell<Vec<Rect>>,
    /// How far along its lines are, as they are drawn on.
    run: f32,
    /// Which size the next value is, how those that can be changed look, and where they are.
    of: std::cell::Cell<Option<Of>>,
    marks: Option<&'a Marks>,
    own: std::cell::RefCell<Vec<Tag>>,
    ink: Color32,
    /// The two ends of what the next value is of.
    ends: std::cell::Cell<[Pos2; 2]>,
}

/// `r` moved the shortest way off `taken`, with a small gap.
pub(super) fn clear_of(mut r: Rect, taken: &[Rect]) -> Rect {
    const GAP: f32 = 3.0;
    // (Off one may be onto the next: a few goes, then it stays where it got to.)
    for _ in 0..4 {
        let Some(t) = taken.iter().map(|t| t.expand(GAP - 0.5)).find(|t| t.intersects(r)) else { break };
        let ways = [vec2(t.left() - r.right() - 0.5, 0.0), vec2(t.right() - r.left() + 0.5, 0.0), vec2(0.0, t.top() - r.bottom() - 0.5), vec2(0.0, t.bottom() - r.top() + 0.5)];
        r = r.translate(ways.into_iter().min_by(|a, b| a.length().total_cmp(&b.length())).unwrap_or_default());
    }
    r
}

impl<'a> Dims<'a> {
    pub fn new(ui: &'a Ui, t: &'a Theme, p: &'a egui::Painter, run: f32) -> Self {
        Self { ui, t, p, tags: Default::default(), run, of: Default::default(), marks: None, own: Default::default(), ink: ORANGE, ends: Default::default() }
    }

    /// In the ink of the text, for what is only to be read by the way.
    pub fn quiet(self) -> Self {
        Self { ink: widgets::lerp_color(self.t.text, self.t.viewer, 0.25), ..self }
    }

    fn can(&self, of: Option<Of>) -> bool {
        of.zip(self.marks).is_some_and(|(of, m)| m.can.contains(&of))
    }

    /// `r`, clear of the values.
    pub fn clear(&self, r: Rect) -> Rect {
        clear_of(r, &self.tags.borrow())
    }

    /// Where the values are.
    pub fn tags(&self) -> Vec<Rect> {
        self.tags.borrow().clone()
    }

    /// A line through all of these.
    pub fn run_through(&self, on: Vec<Pos2>, w: f32) {
        self.p.line(on.clone(), Stroke::new(w + 1.6, alpha(self.t.viewer, 0.6)));
        self.p.line(on, Stroke::new(w, self.ink));
    }

    pub fn line(&self, a: Pos2, b: Pos2, w: f32) {
        self.p.line_segment([a, b], Stroke::new(w + 1.6, alpha(self.t.viewer, 0.6)));
        self.p.line_segment([a, b], Stroke::new(w, self.ink));
    }

    /// An arrowhead with its tip at `tip`, pointing along `dir`.
    pub fn arrow(&self, tip: Pos2, dir: egui::Vec2) {
        let n = vec2(-dir.y, dir.x);
        let pts = vec![tip, tip - dir * 7.0 + n * 2.3, tip - dir * 7.0 - n * 2.3];
        self.p.add(egui::Shape::convex_polygon(pts, self.ink, Stroke::NONE));
    }

    /// The end `e` of a size that can be pulled: a dot, that opens as the pointer comes to it.
    fn grip(&self, of: Of, e: usize, at: Pos2) {
        let hot = self.marks.and_then(|m| m.hot_end.iter().find(|h| h.0 == of && h.1 == e)).map_or(0.0, |h| h.2);
        self.p.circle_filled(at, 4.0 + 5.0 * hot, alpha(self.t.viewer, 0.6 * (1.0 - hot)));
        if hot > 0.0 {
            self.p.circle_filled(at, 9.0 * hot, alpha(ORANGE, 0.2 * hot));
        }
        self.p.circle(at, 2.7 + 2.3 * hot, widgets::lerp_color(self.ink, Color32::WHITE, hot), Stroke::new(1.8 * hot, ORANGE));
    }

    /// An extension line from the geometry at `from` out to a dimension's end at
    /// `to`, running a little past it, with a small gap at the geometry.
    pub fn extension(&self, from: Pos2, to: Pos2) {
        let d = to - from;
        if d.length() < 4.0 {
            return;
        }
        let u = d.normalized();
        // (Out before the line between the two has come far.)
        self.line(from + u * 3.0, from + u * (3.0 + (d.length() + 1.0) * (self.run * 3.0).min(1.0)), 0.6);
    }

    /// The value on a tag at `at`.
    pub fn tag(&self, at: Pos2, text: &str) {
        let of = self.of.take().filter(|_| self.marks.is_some());
        let marks = of.zip(self.marks);
        let says = marks.and_then(|(of, m)| m.says.iter().find(|s| s.0 == of && text.contains(&s.1)));
        let exact = says.map(|(_, was, is)| text.replacen(was, is, 1));
        let text = exact.as_deref().unwrap_or(text);
        let typed = marks.and_then(|(of, m)| m.typing.as_ref().filter(|t| t.0 == of)).map(|t| (&t.1, t.2));
        let bad = marks.is_some_and(|(of, m)| m.bad == Some(of));
        let g = galley(self.ui, text, mono(11.5, 560), if bad { Color32::WHITE } else { self.t.text });
        let mut size = g.size() + vec2(14.0, 7.0);
        if let Some((typed, _)) = typed {
            // (Its unit and what is before it stay; what is between them is what is typed.)
            let wide = |s: &str| widgets::text_width(self.ui, s, mono(11.5, 600));
            let rest: String = text.chars().filter(|c| !c.is_ascii_digit() && !matches!(c, '.' | ',' | '-')).collect();
            size.x = (wide(typed) + wide(&rest) + 40.0).max(78.0);
        }
        // (It gets there, as it gets longer.)
        if let Some(of) = of {
            size.x = widgets::tween(self.ui.ctx(), egui::Id::NULL.with(("size-wide", of)), size.x, 0.12, widgets::ease);
        }
        let r = match typed.and_then(|t| t.1) {
            Some(at) => Rect::from_center_size(at, size),
            None => clear_of(Rect::from_center_size(at, size), &self.tags.borrow()),
        };
        self.tags.borrow_mut().push(r);
        if let Some(of) = of {
            self.own.borrow_mut().push(Tag { r, of, ends: self.ends.get() });
        }
        let hot = marks.and_then(|(of, m)| m.hot.iter().find(|h| h.0 == of)).map_or(0.0, |h| h.1);
        let tint = |id: &str, c: Color32| match of {
            Some(of) => widgets::tween_color(self.ui.ctx(), egui::Id::NULL.with((id, of)), c, 0.18, widgets::css_ease),
            None => c,
        };
        // (It stands off whatever is behind it: the view is nearly as light as it is.)
        let fill = tint("size-fill", if bad { self.t.bad } else if self.t.dark { self.t.raised } else { self.t.surface });
        let round = cr(r.height() / 2.0);
        let deep = |a: f32| alpha(Color32::BLACK, if self.t.dark { 2.6 * a } else { a });
        widgets::shadows(self.p, r, round, &[crate::theme::sh(0, 3, 10, 0, deep(0.16)), crate::theme::sh(0, 1, 3, 0, deep(0.14))]);
        if hot > 0.0 {
            self.p.rect_filled(r.expand(3.0 * hot), cr(r.height() / 2.0 + 3.0), alpha(ORANGE, 0.16 * hot));
        }
        let line = if self.t.dark { Color32::from_white_alpha(26) } else { Color32::from_black_alpha(16) };
        self.p.rect(r, round, fill, Stroke::new(1.0 + 0.4 * hot, if bad { Color32::TRANSPARENT } else { widgets::lerp_color(line, ORANGE, hot) }), StrokeKind::Inside);
        if typed.is_none() {
            put(self.p, r.center(), Align2::CENTER_CENTER, g);
        }
    }

    /// Nothing is said over this.
    pub fn keep_clear(&self, r: Rect) {
        self.tags.borrow_mut().push(r);
    }

    /// A dimension from `a` to `b`: the line, arrows at both ends (inside, or
    /// outside pointing in when it is too short for them), the value on it.
    pub fn dimension(&self, a: Pos2, b: Pos2, text: &str) {
        self.dimension_out(a, b, None, text, self.run);
    }

    /// The same, `run` of the way from `a` to `b`.
    pub fn dimension_run(&self, a: Pos2, b: Pos2, text: &str, run: f32) {
        self.dimension_out(a, b, None, text, run);
    }

    /// The same, with the value on the side `out` when it does not fit on the line.
    fn dimension_out(&self, a: Pos2, b: Pos2, out: Option<egui::Vec2>, text: &str, run: f32) {
        let d = b - a;
        let l = d.length();
        self.ends.set([a, b]);
        if l < 1.0 {
            self.tag(a, text);
            return;
        }
        let u = d / l;
        let of = self.of.get().filter(|of| self.can(Some(*of)) && *of != Of::Radius);
        if let Some(of) = of.filter(|_| l >= 26.0) {
            // One that can be changed has dots for ends, to be pulled by.
            let b = a + u * (18.0 + (l - 18.0) * run);
            self.line(a, b, 1.0);
            self.grip(of, 0, a);
            self.grip(of, 1, b);
        } else if l >= 26.0 {
            // (From one arrow, the other goes off with the end of the line.)
            let b = a + u * (18.0 + (l - 18.0) * run);
            self.line(a + u * 5.0, b - u * 5.0, 1.0);
            self.arrow(a, -u);
            self.arrow(b, u);
        } else {
            // Too short: arrows outside, pointing in, with short leaders.
            self.line(a - u * 15.0, b + u * 15.0, 1.0);
            self.arrow(a, u);
            self.arrow(b, -u);
        }
        self.value(a, b, out, text);
    }

    /// The value of the line from `a` to `b`: on it when it is long enough to hold it clear of its
    /// ends; beside it otherwise, on the side `out` if that is given.
    pub fn value(&self, a: Pos2, b: Pos2, out: Option<egui::Vec2>, text: &str) {
        let d = b - a;
        let (l, mid) = (d.length(), a + d / 2.0);
        let u = d.normalized();
        let tag_w = galley(self.ui, text, mono(11.5, 560), Color32::WHITE).size().x + 14.0;
        let along = (u.x * tag_w).abs() + (u.y * 22.0).abs();
        if l > along + 24.0 {
            self.tag(mid, text);
        } else {
            let n = vec2(-u.y, u.x);
            let flip = match out {
                Some(out) => n.dot(out) < 0.0,
                None => n.y > 0.0 || (n.y == 0.0 && n.x > 0.0),
            };
            let n = if flip { -n } else { n };
            let off = (n.x * tag_w / 2.0).abs() + (n.y * 11.0).abs() + 8.0;
            self.tag(mid + n * off, text);
        }
    }

    /// A dimension of the edge `a`–`b`, set out 22px from it away from
    /// `centre` (the face's middle), with extension lines from the edge.
    fn offset_dimension(&self, a: Pos2, b: Pos2, centre: Pos2, text: &str) {
        let d = b - a;
        if d.length() < 2.0 {
            return;
        }
        let u = d.normalized();
        let mut n = vec2(-u.y, u.x);
        let mid = a + d / 2.0;
        if (mid - centre).dot(n) < 0.0 {
            n = -n;
        }
        self.set_out(a, b, n * 20.0, text);
    }

    /// A box's three sides.
    fn size(&self, cam: &Camera, to: &dyn Fn(Vec3) -> Option<Pos2>, lo: Vec3, hi: Vec3, len: &dyn Fn(f32) -> String, sight: &dyn Fn(Vec3) -> f32) {
        let near = (hi - lo).length() * 0.02 + 0.2;
        let shows = |v: Vec3| sight(v) > cam.eye().distance(v) - near;
        for i in 0..3 {
            // Too small on screen to hold a dimension: the card has it.
            self.of.set(Some(Of::Box(i)));
            self.side_seen(cam, to, lo, hi, i, &len(hi[i] - lo[i]), 40.0, Some(&shows));
            self.of.set(None);
        }
    }

    /// A box's side `i`, along an edge of its outline on screen: the one lower left. Not where that
    /// is shorter there than `least`.
    #[allow(clippy::too_many_arguments)]
    pub fn side(&self, cam: &Camera, to: &dyn Fn(Vec3) -> Option<Pos2>, lo: Vec3, hi: Vec3, i: usize, value: &str, least: f32) {
        self.side_seen(cam, to, lo, hi, i, value, least, None);
    }

    /// The same along one that is in sight, where there is one: of what is cut out, at its mouth.
    #[allow(clippy::too_many_arguments)]
    fn side_seen(&self, cam: &Camera, to: &dyn Fn(Vec3) -> Option<Pos2>, lo: Vec3, hi: Vec3, i: usize, value: &str, least: f32, shows: Option<&dyn Fn(Vec3) -> bool>) {
        let Some(centre) = to((lo + hi) / 2.0) else { return };
        let eye = cam.eye();
        // Whether the box's side at the low or high end of axis `i` looks at the eye.
        let seen = |i: usize, high: bool| if high { eye[i] > hi[i] } else { eye[i] < lo[i] };
        let (j, k) = ((i + 1) % 3, (i + 2) % 3);
        let edges = [(false, false), (false, true), (true, false), (true, true)].map(|(hj, hk)| {
            let mut a = lo;
            a[j] = if hj { hi[j] } else { lo[j] };
            a[k] = if hk { hi[k] } else { lo[k] };
            let mut b = a;
            b[i] = hi[i];
            // On the outline, one of the two sides it joins is seen and the other is not.
            Some(((shows.is_none_or(|s| s(a.lerp(b, 0.5))), seen(j, hj) != seen(k, hk)), to(a)?, to(b)?))
        });
        let low = |q: &((bool, bool), Pos2, Pos2)| (q.1.y + q.2.y) - (q.1.x + q.2.x) * 0.5;
        let pick = edges.iter().flatten().max_by(|a, b| a.0.cmp(&b.0).then(low(a).total_cmp(&low(b))));
        if let Some(&(_, a, b)) = pick.filter(|(s, a, b)| a.distance(*b) >= least && (s.0 || self.marks.is_none_or(|m| self.of.get().is_none_or(|of| m.own.contains(&of))))) {
            self.offset_dimension(a, b, centre, value);
        }
    }

    /// A dimension of `a`–`b` moved out by `by`, with extension lines back to them.
    fn set_out(&self, a: Pos2, b: Pos2, by: egui::Vec2, text: &str) {
        self.extension(a, a + by);
        self.extension(b, b + by);
        // (Away from what it measures, not back over it.)
        self.dimension_out(a + by, b + by, Some(by), text, self.run);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::vec3;

    /// A w × h square in the plane z = `z`, facing up, as two triangles.
    fn square(w: f32, h: f32, z: f32) -> Vec<[Vec3; 3]> {
        let (a, b, c, d) = (vec3(0.0, 0.0, z), vec3(w, 0.0, z), vec3(w, h, z), vec3(0.0, h, z));
        vec![[a, b, c], [a, c, d]]
    }

    /// What it says at once, and what more there is to see.
    fn said(m: &Measurement, unit: usize) -> String {
        let (first, more) = m.facts(unit);
        [first, more].map(|v| v.iter().map(|f| format!("{} {}", f.name, f.value)).collect::<Vec<_>>().join(", ")).join(" | ")
    }

    #[test]
    fn closest_points() {
        let t = [vec3(0.0, 0.0, 0.0), vec3(10.0, 0.0, 0.0), vec3(0.0, 10.0, 0.0)];
        let near = |a: Vec3, b: Vec3| a.distance(b) < 1e-4;
        assert!(near(closest_on_tri(vec3(2.0, 2.0, 5.0), &t), vec3(2.0, 2.0, 0.0)), "{}", closest_on_tri(vec3(2.0, 2.0, 5.0), &t));
        assert!(near(closest_on_tri(vec3(-3.0, -3.0, 0.0), &t), vec3(0.0, 0.0, 0.0)));
        assert!(near(closest_on_tri(vec3(8.0, 8.0, 0.0), &t), vec3(5.0, 5.0, 0.0)));
    }

    #[test]
    fn a_flat_face_has_a_size() {
        let picks = [PickPart { core: vec![], name: "plate", reference: false, face: vec![0; 2], tris: square(20.0, 10.0, 0.0) }];
        let m = measure(&picks, None, ("plate", 0), &[], &[]);
        let f = m.face.as_ref().unwrap();
        assert!((f.area - 200.0).abs() < 1e-3 && (f.perimeter - 60.0).abs() < 1e-3);
        assert_eq!((f.surface.as_str(), f.disc), ("Plane", None));
        assert_eq!(said(&m, 0), "Size 20 × 10 mm, Area 200 mm² | Perimeter 60 mm");
        assert_eq!(said(&m, 1), "Size 2 × 1 cm, Area 2 cm² | Perimeter 6 cm");
    }

    #[test]
    fn a_round_face_has_a_diameter_and_a_square_one_has_none() {
        // A ring, 11 mm across with a 4 mm hole, as a fan of quads.
        let at = |r: f32, i: usize| {
            let a = i as f32 / 48.0 * std::f32::consts::TAU;
            vec3(3.0 + r * a.cos(), r * a.sin(), 1.0)
        };
        let tris: Vec<[Vec3; 3]> = (0..48).flat_map(|i| [[at(2.0, i), at(5.5, i), at(5.5, i + 1)], [at(2.0, i), at(5.5, i + 1), at(2.0, i + 1)]]).collect();
        let picks = [PickPart { core: vec![], name: "washer", reference: false, face: vec![0; tris.len()], tris }];
        let m = measure(&picks, None, ("washer", 0), &[], &[]);
        assert!((m.face.as_ref().unwrap().disc.unwrap() - 5.5).abs() < 1e-3);
        assert!(said(&m, 0).starts_with("Diameter 11 mm, Area "), "{}", said(&m, 0));
        let square = square(10.0, 10.0, 0.0);
        let picks = [PickPart { core: vec![], name: "tile", reference: false, face: vec![0; 2], tris: square }];
        assert_eq!(measure(&picks, None, ("tile", 0), &[], &[]).face.unwrap().disc, None);
    }

    #[test]
    fn a_feature_is_measured_whole() {
        let src = "part plate material PLA {\n  body = box(40, 20, h: 5)\n  holes = cut hole(d: 4) on body.top at [{x: -10}, {x: 10}] through\n  feet = add cylinder(d: 6, h: 4) on body.bottom at [{x: -10}, {x: 10}]\n  pit = cut hole(d: 6, depth: 3) on body.top\n  ribs = add box(2, 8, h: 3) on body.top at [{x: -15}, {x: 15}]\n}\n";
        let b = crate::real::build(src, std::path::Path::new("measure.weave"));
        assert_eq!(b.errors, 0, "{}", b.digest);
        let p = b.part("plate").unwrap();
        let picks = [PickPart { core: vec![], name: "plate", reference: false, face: p.tri_face.clone(), tris: p.tris.clone() }];
        let whole = |f: &str| measure_feature(&picks, &b, "plate", &super::super::faces_of(p, f), &[], &[]).unwrap();
        let body = whole("body");
        assert!(said(&body, 0).starts_with("Size 40 × 20 × 5 mm, Total area "), "{}", said(&body, 0));
        // Two holes of one size: that, and how many.
        let holes = whole("holes");
        assert!(said(&holes, 0).starts_with("Diameter 4 mm, Count 2 | Depth 5 mm, Total area "), "{}", said(&holes, 0));
        // Each card shows something of its own on the model.
        for m in [&body, &holes] {
            let (a, b) = m.facts(0);
            let all: HashSet<Show> = a.iter().chain(&b).map(|f| f.show).collect();
            assert_eq!(all.len(), a.len() + b.len());
        }
        // 40 × 20 × 5 less the holes and the pit in it, but not what stands on it; and two holes of 4 mm.
        assert!(said(&body, 0).ends_with("Volume 3,789.5 mm³") && said(&holes, 0).ends_with("Total volume 125.7 mm³"), "{} {}", said(&body, 0), said(&holes, 0));
        assert_eq!((holes.whole.as_ref().unwrap().places.len(), volume_text(4000.0, 1), volume_text(4000.0, 3)), (2, "4 cm³".into(), "0.244 in³".into()));
        // A hole with a floor, and pegs.
        let pit = whole("pit");
        assert!(said(&pit, 0).starts_with("Diameter 6 mm, Depth 3 mm | Total area "), "{}", said(&pit, 0));
        let feet = whole("feet");
        assert!(said(&feet, 0).starts_with("Diameter 6 mm, Count 2 | Length 4 mm, Total area "), "{}", said(&feet, 0));
        // A pattern of what is not round: each by itself.
        let ribs = whole("ribs");
        assert!(said(&ribs, 0).starts_with("Size of each 2 × 8 × 3 mm, Count 2 | Size over all 32 × 8 × 3 mm"), "{}", said(&ribs, 0));
    }

    #[test]
    fn a_side_says_how_much_it_is_of_and_how_far_round_it_is() {
        // The bore goes down through the boss and on through the plate under it.
        let src = "part plate material PLA {\n  body = box(40, 20, h: 5)\n  boss = add cylinder(d: 10, h: 10) on body.top\n  holes = cut hole(d: 4) on body.top at [{x: -14}, {x: 14}] through\n  bore = cut hole(d: 4) on boss.top through\n}\n";
        let b = crate::real::build(src, std::path::Path::new("measure.weave"));
        assert_eq!(b.errors, 0, "{}", b.digest);
        let p = b.part("plate").unwrap();
        let picks = [PickPart { core: vec![], name: "plate", reference: false, face: p.tri_face.clone(), tris: p.tris.clone() }];
        let side = |feature: &str, role: &str| {
            let i = p.faces.iter().position(|f| f.feature == feature && f.role.starts_with(role)).unwrap_or_else(|| panic!("{:?}", p.faces.iter().map(|f| (&f.feature, &f.role)).collect::<Vec<_>>()));
            measure(&picks, Some(&b), ("plate", i as u32), &[], &[])
        };
        let near = |m: &Measurement, v: f32| {
            let got = m.solid.as_ref().unwrap().0;
            assert!((got - v).abs() < 0.003 * v, "{got} is not {v}");
        };
        // Round the plate, not round the boss and the holes; and what is left of the plate alone.
        let top = side("body", "top");
        assert!(said(&top, 0).contains("Perimeter 120 mm") && said(&top, 0).contains("Volume "), "{}", said(&top, 0));
        near(&top, 4000.0 - 3.0 * std::f32::consts::PI * 4.0 * 5.0);
        near(&side("boss", "top"), std::f32::consts::PI * (25.0 - 4.0) * 10.0);
        // Of a hole, that one.
        near(&side("holes", ""), std::f32::consts::PI * 4.0 * 5.0);
    }

    #[test]
    fn a_ball_has_a_diameter() {
        let b = crate::real::build("part knob material PLA { ball = sphere(d: 24) }\n", std::path::Path::new("measure.weave"));
        let p = b.part("knob").unwrap();
        let picks = [PickPart { core: vec![], name: "knob", reference: false, face: p.tri_face.clone(), tris: p.tris.clone() }];
        let m = measure_feature(&picks, &b, "knob", &super::super::faces_of(p, "ball"), &[], &[]).unwrap();
        assert!(said(&m, 0).starts_with("Diameter 24 mm, Total area ") && said(&m, 0).contains("| Radius 12 mm, Volume 7,238."), "{}", said(&m, 0));
    }

    #[test]
    fn nothing_covers_a_value() {
        let tag = Rect::from_center_size(pos2(100.0, 100.0), vec2(80.0, 24.0));
        let badge = Rect::from_center_size(pos2(110.0, 104.0), vec2(22.0, 22.0));
        let moved = clear_of(badge, &[tag]);
        assert!(!moved.intersects(tag) && moved.center().x == 110.0 && moved.top() > tag.bottom(), "{moved:?}");
        // One already clear stays.
        assert_eq!(clear_of(moved, &[tag]), moved);
    }
}
