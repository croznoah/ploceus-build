//! Stable face names through later changes of topology.
//!
//! A flat face keeps its name when later features change it: trimmed, grown, merged with a
//! coplanar face (the merged face answers to both names). When a later feature splits it into
//! separate pieces (a slot across a top face), the name still works wherever it is used with a
//! point (`on body.top at {x: 30}` lands on whichever piece is there). Used alone, it would put
//! the feature in the middle of the face as it was built, which may now be in the gap: then the
//! build refuses with the pieces it was split into and their names, `body.top.piece(+x)`, so the
//! agent picks one.

use ploceus_geom::math::Math;
use crate::Fail;
use crate::value::{PartRef, Value};
use crate::{Ev, PartModel};
use ploceus_geom::{Surface, Vec3};
use ploceus_kernel::uvpoly::{FacePoly, face_loops, point_on_face};
use ploceus_kernel::{Body, FaceId, FacePlace, Tag, face_place};
use ploceus_lang::units::trim;
use ploceus_lang::Diag;
use ploceus_lang::diag::Span;

/// One piece of a face that a later feature split: a separate face carrying the same name.
#[derive(Clone, Debug)]
pub(crate) struct Piece {
    pub face: FaceId,
    pub place: FacePlace,
    pub lo: Vec3,
    pub hi: Vec3,
}

/// The faces of `body` named `tag` (their own name or one merged into them) lying in the plane
/// of `fp` (the face as its feature built it), each a piece.
pub(crate) fn pieces(body: &Body, tag: &Tag, fp: &FacePlace) -> Vec<Piece> {
    let n = fp.frame.z;
    let mut out = Vec::new();
    for (i, f) in body.faces.iter().enumerate() {
        if !(f.tag == *tag || f.merged.contains(tag)) {
            continue;
        }
        let id = FaceId(i as u32);
        let Some(place) = face_place(body, id) else { continue };
        let same_plane = place.frame.z.dot(n) > 1.0 - 1e-9 && n.dot(place.frame.origin - fp.frame.origin).abs() < 1e-6;
        if !same_plane {
            continue;
        }
        let (lo, hi) = (place.frame.to_world(ploceus_geom::v3(place.lo.x, place.lo.y, 0.0)), place.frame.to_world(ploceus_geom::v3(place.hi.x, place.hi.y, 0.0)));
        out.push(Piece { face: id, place, lo: lo.min(hi), hi: lo.max(hi) });
    }
    out
}

/// Is `p` on face `f` of `body` (inside its outline, not in a hole)?
pub(crate) fn on_face(body: &Body, f: FaceId, p: Vec3) -> bool {
    let s: Surface = body.surface_of(f).clone();
    let loops = face_loops(body, f);
    let poly = FacePoly::new(&loops, &s);
    point_on_face(&s, &poly, p, 1e-6)
}

const AXES: [(&str, Vec3); 6] = [("+x", Vec3::X), ("-x", Vec3 { x: -1.0, y: 0.0, z: 0.0 }), ("+y", Vec3::Y), ("-y", Vec3 { x: 0.0, y: -1.0, z: 0.0 }), ("+z", Vec3::Z), ("-z", Vec3 { x: 0.0, y: 0.0, z: -1.0 })];

/// The way each piece is named: the world direction it is furthest toward, when it alone is
/// (`+x`); otherwise its number (`2`), counting along the direction the pieces spread most.
pub(crate) fn labels(ps: &[Piece]) -> Vec<String> {
    let c: Vec<Vec3> = ps.iter().map(|p| p.place.frame.origin).collect();
    // Directions in which the pieces spread out (not across the face's normal).
    let spread = |d: Vec3| {
        let v: Vec<f64> = c.iter().map(|p| p.dot(d)).collect();
        v.iter().cloned().fold(f64::NEG_INFINITY, f64::max) - v.iter().cloned().fold(f64::INFINITY, f64::min)
    };
    let mut out: Vec<Option<String>> = vec![None; ps.len()];
    let mut axes: Vec<(&str, Vec3)> = AXES.iter().copied().filter(|(_, d)| spread(*d) > 1e-3).collect();
    axes.sort_by(|a, b| spread(b.1).total_cmp(&spread(a.1)));
    for (name, d) in &axes {
        let v: Vec<f64> = c.iter().map(|p| p.dot(*d)).collect();
        let best = v.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        let at: Vec<usize> = (0..v.len()).filter(|&i| v[i] > best - 1e-3).collect();
        if let [i] = at[..]
            && out[i].is_none()
        {
            out[i] = Some(name.to_string());
        }
    }
    let order = numbered(ps);
    out.into_iter().enumerate().map(|(i, l)| l.unwrap_or_else(|| (order.iter().position(|&k| k == i).unwrap_or(i) + 1).to_string())).collect()
}

/// Piece indices in the order they come along the direction the pieces spread most.
fn numbered(ps: &[Piece]) -> Vec<usize> {
    let c: Vec<Vec3> = ps.iter().map(|p| p.place.frame.origin).collect();
    let d = [Vec3::X, Vec3::Y, Vec3::Z].into_iter().max_by(|a, b| {
        let s = |d: &Vec3| c.iter().map(|p| p.dot(*d)).fold(f64::NEG_INFINITY, f64::max) - c.iter().map(|p| p.dot(*d)).fold(f64::INFINITY, f64::min);
        s(a).total_cmp(&s(b))
    });
    let d = d.unwrap_or(Vec3::X);
    let mut idx: Vec<usize> = (0..ps.len()).collect();
    idx.sort_by(|&a, &b| c[a].dot(d).total_cmp(&c[b].dot(d)));
    idx
}

/// `x 5..40, y -10..10` for a piece's extent in the world (the axis it is flat in left out).
fn extent(p: &Piece) -> String {
    let r = |v: f64| trim((v * 10.0).round() / 10.0);
    let mut parts = Vec::new();
    for (k, (lo, hi)) in [("x", (p.lo.x, p.hi.x)), ("y", (p.lo.y, p.hi.y)), ("z", (p.lo.z, p.hi.z))] {
        if hi - lo > 1e-6 {
            parts.push(format!("{k} {}..{}", r(lo), r(hi)));
        } else {
            parts.push(format!("{k} {}", r(lo)));
        }
    }
    parts.join(", ")
}

/// The features (other than the face's own) whose faces now border the gap between the pieces:
/// what split it, as far as the body says.
fn splitters(body: &Body, ps: &[Piece], own: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for p in ps {
        for &l in &body.faces[p.face.ix()].loops {
            for &ce in &body.loops[l.ix()].coedges {
                let e = body.coedges[ce.ix()].edge;
                for g in body.edge_faces(e) {
                    let t = &body.faces[g.ix()].tag;
                    if t.feature != own && !out.contains(&t.feature) {
                        out.push(t.feature.clone());
                    }
                }
            }
        }
    }
    out
}

/// The text naming a piece in the language: `body.top.piece(+x)`.
pub(crate) fn piece_name(feat: &str, role: &str, label: &str) -> String {
    format!("{feat}.{role}.piece({label})")
}

/// `top#piece(+x)` → (`top`, Some(`+x`)).
pub(crate) fn split_role(role: &str) -> (&str, Option<&str>) {
    match role.split_once("#piece(") {
        Some((r, rest)) => (r, Some(rest.trim_end_matches(')'))),
        None => (role, None),
    }
}

/// The role written for `feat.role.piece(label)`.
pub(crate) fn piece_role(role: &str, label: &str) -> String {
    format!("{role}#piece({label})")
}

impl Ev {
    /// `on <face>` with no `at`: refuse when a later feature split the face and the middle of
    /// the face as it was built is in the gap between the pieces (a feature put there would
    /// stand on nothing). The refusal names each piece and how to pick it.
    pub(crate) fn split_refusal(&self, pm: &PartModel, v: &Value, s: Span) -> Result<(), Fail> {
        if let Value::List(xs) = v {
            for x in xs {
                self.split_refusal(pm, x, s)?;
            }
            return Ok(());
        }
        let Value::Faces(PartRef::Current, feat, roles) = v else { return Ok(()) };
        let Some(body) = pm.body.as_ref() else { return Ok(()) };
        let (base, copy) = crate::value::split_copy(feat);
        let Some(fi) = pm.feats.iter().find(|f| f.name == base) else { return Ok(()) };
        for role in roles.iter().filter(|r| split_role(r).1.is_none()) {
            for inst in fi.copies(copy) {
                let Some((_, fp)) = inst.faces.iter().find(|(r, _)| r == role) else { continue };
                let Some(fp) = fp else {
                    let tag = Tag { feature: base.to_string(), role: role.clone(), instance: inst.number };
                    round_split(body, &tag, feat, s)?;
                    continue;
                };
                let tag = Tag { feature: base.to_string(), role: role.clone(), instance: inst.number };
                let ps = pieces(body, &tag, fp);
                if ps.len() < 2 || ps.iter().any(|p| on_face(body, p.face, fp.frame.origin)) {
                    continue;
                }
                let labels = labels(&ps);
                let shown = if fi.instances.len() > 1 && copy.is_none() { format!("{base}[{}]", inst.number) } else { feat.clone() };
                let list: Vec<String> = ps.iter().zip(&labels).map(|(p, l)| format!("`{}` ({})", piece_name(&shown, role, l), extent(p))).collect();
                let by = splitters(body, &ps, base);
                let by = if by.is_empty() { String::new() } else { format!(" by {}", by.iter().map(|b| format!("`{b}`")).collect::<Vec<_>>().join(", ")) };
                let listed = match list.len() {
                    2 => format!("{} and {}", list[0], list[1]),
                    _ => list.join(", "),
                };
                let c = fp.frame.origin;
                return Err(Fail::D(
                    Diag::error(
                        "E0545",
                        format!(
                            "`{shown}.{role}` was split{by} into {} pieces: {listed}; its middle as built, ({}, {}, {}), is in the gap between them, so pick one",
                            ps.len(),
                            trim((c.x * 100.0).round() / 100.0),
                            trim((c.y * 100.0).round() / 100.0),
                            trim((c.z * 100.0).round() / 100.0)
                        ),
                        s,
                    )
                    .fix(format!("write `on {}` (or keep `on {shown}.{role}` and give `at` a point on the piece you mean). For one feature across all of them (a second groove crossing the first), leave `on` out and place it in the part: `at {{x: {}, y: {}, z: {}}}`, with `along` the way it goes", piece_name(&shown, role, &labels[0]), trim((c.x * 100.0).round() / 100.0), trim((c.y * 100.0).round() / 100.0), trim((c.z * 100.0).round() / 100.0))),
                ));
            }
        }
        Ok(())
    }

    /// The piece `label` of face `tag` (`+x`: the one furthest toward +x; `2`: the second along
    /// the way the pieces spread), as a flat placement target.
    pub(crate) fn piece_target(&self, body: &Body, tag: &Tag, fp: &FacePlace, label: &str, written: &str, s: Span) -> Result<FacePlace, Fail> {
        let ps = pieces(body, tag, fp);
        let names = labels(&ps);
        let fail = |msg: String| {
            let list: Vec<String> = names.iter().map(|l| format!("`{}`", piece_name(written, &tag.role, l))).collect();
            Fail::D(Diag::error("E0545", msg, s).fix(if list.is_empty() { format!("`{written}.{}` is gone: place it on a face that is still there", tag.role) } else { format!("its pieces are: {}", list.join(", ")) }))
        };
        if ps.is_empty() {
            return Err(fail(format!("`{written}.{}` is not on the part any more", tag.role)));
        }
        if let Some(i) = names.iter().position(|l| l == label) {
            return Ok(ps[i].place.clone());
        }
        // A direction picks the piece furthest that way, named or not, when one alone is; when
        // several are as far (`+y` on pieces side by side along x), it does not say which.
        if let Some((_, d)) = AXES.iter().find(|(n, _)| *n == label) {
            let v: Vec<f64> = ps.iter().map(|p| p.place.frame.origin.dot(*d)).collect();
            let best = v.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
            let at: Vec<usize> = (0..v.len()).filter(|&i| v[i] > best - 1e-3).collect();
            if let [i] = at[..] {
                return Ok(ps[i].place.clone());
            }
            return Err(fail(format!("`{written}.{}` has {} pieces, and {} of them are as far toward {label}, so `piece({label})` does not pick one", tag.role, ps.len(), at.len())));
        }
        if let Ok(k) = label.parse::<usize>()
            && (1..=ps.len()).contains(&k)
        {
            return Ok(ps[numbered(&ps)[k - 1]].place.clone());
        }
        Err(fail(format!("`{written}.{}` has {} piece{}, and none is `{label}`", tag.role, ps.len(), if ps.len() == 1 { "" } else { "s" })))
    }
}

/// The fix for a flat face no longer on the part: the face that faces the same way over the
/// middle of where it was (the face that covered it, or the floor a cut left), as a name to
/// write; else the general advice.
pub(crate) fn gone_fix(body: Option<&Body>, fp: Option<&FacePlace>) -> String {
    let general = "a later feature removed it, or it was never in the part (a cut that runs out of the part leaves no floor: start it at the outer face, going in); place this feature on a face that is there".to_string();
    let (Some(body), Some(fp)) = (body, fp) else { return general };
    let n = fp.frame.z;
    let c = fp.frame.origin;
    let mut best: Option<(f64, String)> = None;
    for (i, f) in body.faces.iter().enumerate() {
        let id = FaceId(i as u32);
        let Some(place) = face_place(body, id) else { continue };
        if place.frame.z.dot(n) < 1.0 - 1e-9 {
            continue;
        }
        let off = n.dot(place.frame.origin - c);
        // Over the old middle: the point taken along the normal onto this face's plane.
        if !on_face(body, id, c + n * off) {
            continue;
        }
        if best.as_ref().is_none_or(|(b, _)| off.abs() < b.abs()) {
            let t = &f.tag;
            let name = if t.instance > 0 { format!("{}[{}].{}", t.feature, t.instance, t.role) } else { format!("{}.{}", t.feature, t.role) };
            best = Some((off, name));
        }
    }
    match best {
        Some((off, name)) => {
            let r = trim((off.abs() * 100.0).round() / 100.0);
            let where_ = if off.abs() < 1e-6 { "in the same plane".to_string() } else if off > 0.0 { format!("{r} mm further out") } else { format!("{r} mm further in") };
            format!("a later feature covered or cut it away, or the cut ran out of the part there and left no such face; over its middle the face facing the same way is now `{name}` ({where_}): write `on {name}`, or place this feature before the one that removed it")
        }
        None => general,
    }
}

/// The box round the edges of a face.
fn face_box(body: &Body, f: FaceId) -> (Vec3, Vec3) {
    let mut lo = Vec3 { x: f64::INFINITY, y: f64::INFINITY, z: f64::INFINITY };
    let mut hi = -lo;
    for &l in &body.faces[f.ix()].loops {
        for &ce in &body.loops[l.ix()].coedges {
            let e = &body.edges[body.coedges[ce.ix()].edge.ix()];
            let (a, b) = e.curve.bounds(e.t0, e.t1);
            lo = lo.min(a).min(b);
            hi = hi.max(a).max(b);
        }
    }
    (lo, hi)
}

/// A round face (a cylinder's or cone's side) used alone, split by a later feature so that
/// the middle where the feature would go is on none of its pieces: refuse, naming the pieces by
/// where they are; a point (`at {angle: …, z: …}`) picks one.
fn round_split(body: &Body, tag: &Tag, written: &str, s: Span) -> Result<(), Fail> {
    let ids: Vec<FaceId> = (0..body.faces.len()).map(|i| FaceId(i as u32)).filter(|&f| { let face = &body.faces[f.ix()]; face.tag == *tag || face.merged.contains(tag) }).collect();
    if ids.len() < 2 {
        return Ok(());
    }
    let Some(rp) = ploceus_kernel::round_place(body, &ids) else { return Ok(()) };
    let rp = crate::part::canonical(rp);
    let spot = rp.frame_at(rp.mid.dot(rp.axis.y).datan2(rp.mid.dot(rp.axis.x)), (rp.h0 + rp.h1) / 2.0).origin;
    if ids.iter().any(|&f| on_face(body, f, spot)) {
        return Ok(());
    }
    let r = |v: f64| trim((v * 10.0).round() / 10.0);
    let list: Vec<String> = ids
        .iter()
        .map(|&f| {
            let (lo, hi) = face_box(body, f);
            format!("[x {}..{}, y {}..{}, z {}..{}]", r(lo.x), r(hi.x), r(lo.y), r(hi.y), r(lo.z), r(hi.z))
        })
        .collect();
    Err(Fail::D(
        Diag::error(
            "E0545",
            format!("`{written}.{}` was split into {} pieces, {}; its middle, ({}, {}, {}), is in the gap between them, so pick one", tag.role, ids.len(), list.join(" and "), r(spot.x), r(spot.y), r(spot.z)),
            s,
        )
        .fix(format!("keep `on {written}.{}` and give `at` a spot on the piece you mean (`at {{angle: 90, z: 5}}`)", tag.role)),
    ))
}
