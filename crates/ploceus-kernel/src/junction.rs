//! Checks on a blend's result, and corners where inside and outside edges meet.
//!
//! A fillet only takes material away at outside edges and adds it in inside corners, so its
//! result never reaches outside the part, never makes a new hole through it, and never
//! splits it or leaves a void. A result that does any of these is wrong, and is refused.
//!
//! Where outside (convex) and inside (concave) edges of one blend meet at a corner (a box
//! standing on a crossing, the inner corner of a step), the single pass may fail or come out
//! wrong there. Rounding them in two passes, one kind and then the other (each running on
//! into the rounds of the first), builds most of these: both orders are tried, and the first
//! right result kept.

use crate::KernelError;
use crate::blend::{BlendKind, blend_sized_raw, edge_is_sharp_outside, follow};
use crate::check::check;
use crate::rollball::Size;
use crate::topo::{Body, EdgeId, VertexId};
use ploceus_geom::Vec3;
use ploceus_geom::math::Math as _;

/// The blend in one pass, by each way there is of making it; an error is the plain way's.
fn one_pass(b: &Body, edges: &[EdgeId], kind: BlendKind, size: Size, feature: &str) -> Result<Body, KernelError> {
    let first = blend_sized_raw(b, edges, kind, size, feature);
    // With leave to be cut off (`blend_sized`), and the leave changed nothing: nor will it for
    // the other ways, which have been tried without.
    if first.as_ref().is_err_and(|e| crate::blend::fails_with_no_leave(b, edges, kind, size, feature, e)) {
        return first;
    }
    // A face too narrow somewhere along an edge: where a hole or a cut is in the way the blend
    // runs out into the open and is right, as if it had been made before the cut; where
    // something stands there, or nothing would be left of the face, it is not.
    if first.as_ref().is_err_and(|e| e.is(crate::FaultKind::FaceTooNarrow) || e.is(crate::FaultKind::ReachesPast))
        && !crate::budget::over("running a blend out over a face's edge")
    {
        let once = || blend_sized_raw(b, edges, kind, size, feature);
        for on_faces in [false, true] {
            let out = crate::blend::running_out(|| if on_faces { crate::blend_end::with(once) } else { once() });
            if std::env::var_os("PLOCEUS_DEBUG_ROUND").is_some() {
                eprintln!("  running out: {}", match &out { Ok(o) => wrong(b, o).map_or_else(|| "no fault seen".into(), |w| w.text), Err(e) => e.message.clone() });
            }
            if let Ok(out) = out
                && runs_out_right(b, edges, kind, size, &out, false)
            {
                return Ok(out);
            }
        }
    }
    // Curved edges that meet at a sharp corner: carried on past it.
    if first.as_ref().is_err_and(|e| {
        use crate::FaultKind as K;
        ![K::FaceTooNarrow, K::TooTight, K::Cusp, K::ReachesPast, K::Budget].iter().any(|&k| e.is(k))
            // (Where a crease does not meet the edge standing at its corner square, the ball leaves
            // the face there just before the corner, at any size.)
            || e.is(K::ReachesPast) && e.fault.at.is_some_and(|p| crate::carry::corner_by(b, edges, p, size.start.max(size.end)))
    })
    {
        let mut why = None;
        if let Some(out) = carried_past(b, edges, kind, size, feature, &mut why) {
            return Ok(out);
        }
        if let (Err(f), Some(e)) = (&first, why)
            && crate::blend::bend_not_corner(b, edges, f, &e)
        {
            return Err(e);
        }
    }
    first
}

/// `one_pass`, or, where what that builds is no right blend, the blend carried on past its
/// corners if that is one. (Two rounds meeting walls that lean differently leave a step on the
/// plane halving their corner: carried on past it they cut each other where they really meet.
/// So do two fills that meet round the outside of a rim, a bar's side between a round body's
/// wall and its flat end: each stops at the other's face, and what both fill past it is filled.
/// And a round that stops flat at a corner whose wall leans outward going down leaves a horn of
/// that wall standing: carried on, it takes that too.)
fn right_pass(b: &Body, edges: &[EdgeId], kind: BlendKind, size: Size, feature: &str) -> Result<Body, KernelError> {
    let first = one_pass(b, edges, kind, size, feature);
    let right = |o: &Body| wrong(b, o).is_none() && left_sharp(b, edges, size, o).is_none() && horn(b, edges, o).is_none();
    if first.as_ref().is_ok_and(|o| !right(o))
        && let Some(out) = carried_past(b, edges, kind, size, feature, &mut None).filter(right)
    {
        return Ok(out);
    }
    if std::env::var_os("PLOCEUS_DEBUG_ROUND").is_some()
        && let Ok(o) = &first
        && let Some(p) = horn(b, edges, o)
    {
        eprintln!("  a horn is left at {}", show(p));
    }
    first
}

/// Where a blend left the tip of a corner standing, or open: the point where a picked edge ends
/// and only outside edges meet, which any blend along that edge cuts off, or only inside ones,
/// which any blend fills.
pub(crate) fn horn(b: &Body, edges: &[EdgeId], out: &Body) -> Option<Vec3> {
    let outside = |e: EdgeId| edge_is_sharp_outside(b, e);
    let creased = |e: EdgeId| !crate::blend::edge_is_smooth(b, e);
    edges.iter().filter(|e| creased(**e)).flat_map(|&e| [(e, b.edges[e.ix()].start), (e, b.edges[e.ix()].end)]).find_map(|(e, v)| {
        let p = b.vertices[v.ix()].point;
        let there = b.edges_at(v);
        (there.len() == 3 && out.vertices.iter().any(|w| w.point.distance(p) < 1e-6) && there.iter().all(|&x| creased(x) && outside(x) == outside(e))).then_some(p)
    })
}

/// The blend carried on past the sharp corners its edges make along curved edges or beside curved
/// faces (`carry`), where that is a right blend; else why the first way of it failed, in `why`.
fn carried_past(b: &Body, edges: &[EdgeId], kind: BlendKind, size: Size, feature: &str, why: &mut Option<KernelError>) -> Option<Body> {
    // (A size that each run of edges starts anew steps at every corner, carried on or not.)
    let steps = size.varies() && !size.by_position();
    if !(crate::carry::any(b, edges) || !steps && crate::carry::any_leans(b, edges)) || crate::budget::over("carrying a blend on past a corner") {
        return None;
    }
    use crate::carry::How;
    // Where an edge leaves the part with no other to meet: out through the face there, or else
    // ending on it.
    let leaves = crate::carry::any_leaves(b, edges);
    let ways: &[How] = if leaves { &[How::Out, How::Corners] } else { &[How::Out] };
    // Chamfers first measured to meet at one height: they cut each other cleanly where chords
    // leave a neck, which is slow to fail.
    let even: &[How] = match (kind, leaves) {
        (BlendKind::Fillet, _) => &[],
        (BlendKind::Chamfer, true) => &[How::OutEven, How::CornersEven],
        (BlendKind::Chamfer, false) => &[How::OutEven],
    };
    let near: &[How] = if crate::carry::any_turns_in(b, edges) { &[How::Near] } else { &[] };
    for &how in even.iter().chain(ways).chain(near) {
        let out = crate::blend::running_out(|| crate::carry::with(how, || blend_sized_raw(b, edges, kind, size, feature)));
        if std::env::var_os("PLOCEUS_DEBUG_ROUND").is_some() {
            eprintln!("  carried on: {}", match &out { Ok(o) => wrong(b, o).map_or_else(|| "no fault seen".into(), |w| w.text), Err(e) => e.message.clone() });
        }
        match out {
            Ok(out) if runs_out_right(b, edges, kind, size, &out, true) => return Some(out),
            Ok(_) => {}
            Err(e) => {
                why.get_or_insert(e);
            }
        }
    }
    None
}

/// Do two ways of making a blend fail at one thing: of one kind, at one place?
pub(crate) fn same_failure(a: &KernelError, b: &KernelError) -> bool {
    let near = match (a.fault.at, b.fault.at) {
        (Some(p), Some(q)) => p.distance(q) < 1e-6,
        (None, None) => a.message == b.message,
        _ => false,
    };
    near && a.fault.signature() == b.fault.signature()
}

pub(crate) fn guarded(b: &Body, edges: &[EdgeId], kind: BlendKind, size: Size, feature: &str) -> Result<Body, KernelError> {
    let first = right_pass(b, edges, kind, size, feature);
    let why = match &first {
        Ok(out) => match wrong(b, out).or_else(|| left_sharp(b, edges, size, out)).or_else(|| end_too_big(b, edges, kind, size, feature, out)) {
            None => return first,
            w => w,
        },
        Err(_) => None,
    };
    let corner = mixed_corner(b, edges);
    if corner.is_some() {
        // (Not where the flat end of a bevel's tool shows: a hole's bevel that stops inside what an
        // edge beside it was filled with. Nor a round's, where three outside and three inside
        // edges meet: each inside one's would stop short of the corner.)
        let many = corner.is_some_and(|(_, n)| n >= 6);
        let ends: &[&str] = match kind {
            BlendKind::Chamfer => &["bottom", "top"],
            BlendKind::Fillet if many => &["start", "end"],
            BlendKind::Fillet => &[],
        };
        let shows = |out: &Body| out.faces.iter().any(|f| f.tag.feature == feature && ends.contains(&f.tag.role.as_str()));
        for outside_first in [true, false] {
            if let Some(out) = staged(b, edges, kind, size, feature, outside_first, false)
                && !shows(&out)
                && meshes(&out)
                && left_sharp(b, edges, size, &out).is_none()
                && end_too_big(b, edges, kind, size, feature, &out).is_none()
            {
                return Ok(out);
            }
        }
        // Or outline by outline: the corners of one flat face whole, then the rest.
        for (one, rest) in outline_first(b, edges) {
            if let Some(out) = passes(b, &one, &rest, kind, size, feature, guarded)
                && !shows(&out)
                && meshes(&out)
                && left_sharp(b, edges, size, &out).is_none()
                && end_too_big(b, edges, kind, size, feature, &out).is_none()
            {
                return Ok(out);
            }
        }
    }
    if let Err(e) = &first
        && let Some(out) = group_by_group(b, edges, kind, size, feature, e)
    {
        return Ok(out);
    }
    if corner.is_none()
        && first.as_ref().is_err_and(|e| e.is(crate::FaultKind::ZeroThickness))
        && let Some(out) = apart(b, edges, kind, size, feature)
    {
        return Ok(out);
    }
    match (first, why) {
        (Err(e), _) => Err(cusps(b, edges, kind, size, feature).unwrap_or(e)),
        (Ok(_), w) => {
            let w = w.unwrap_or(Wrong { text: String::new(), kind: crate::FaultKind::NotBuilt, at: None, face: None });
            let at = corner.map(|(v, _)| b.vertices[v.ix()].point).or_else(|| busiest_corner(b, edges).map(|v| b.vertices[v.ix()].point));
            let mut e = match at {
                Some(p) => KernelError::new(format!(
                    "the {k}s meet at a corner where {n} of these edges meet near {}, and the result there would {w}: a {k} through that corner is not built yet",
                    show(p),
                    k = kind.name(),
                    n = corner.map(|c| c.1).or_else(|| busiest_corner(b, edges).map(|v| at_vertex(b, edges, v).len())).unwrap_or(0),
                )).place(p),
                None => KernelError::new(format!("the {} would {w}: it is not built yet for these edges", kind.name())),
            };
            e = e.at_stage(crate::FaultOp::of_blend(kind), crate::Stage::JunctionCheck, w.kind).consequence(w.text.clone());
            if e.fault.at.is_none()
                && let Some(p) = w.at
            {
                e = e.place(p);
            }
            if let Some(f) = w.face.clone() {
                e = e.entity(f);
            }
            if let Some((_, n)) = corner {
                e = e.num("edges at corner", n as f64);
            }
            // Without the edges at that corner, does it build?
            let v = corner.map(|c| c.0).or_else(|| busiest_corner(b, edges));
            if let Some(v) = v {
                let near = at_vertex(b, edges, v);
                let rest: Vec<EdgeId> = edges.iter().copied().filter(|e| !near.contains(e)).collect();
                if !rest.is_empty() && blend_sized_raw(b, &rest, kind, size, feature).is_ok_and(|o| wrong(b, &o).is_none()) {
                    e = e.hint(format!(
                        "without the {} edges that meet at that corner the {} builds: leave them out of the selection, or round them with a smaller size first",
                        near.len(),
                        kind.name()
                    ));
                } else if !size.varies() && let Some(h) = smaller(b, edges, kind, size.start, feature) {
                    e = e.hint(format!("a {} of {h} mm builds through that corner", kind.name()));
                } else if let Some((n, m)) = without_hard_corners(b, edges, kind, size, feature) {
                    e = e.hint(format!(
                        "without the {n} edges that meet at the {m} corners like it (where outside and inside edges, or four or more edges, meet) the {} builds: leave them out of the selection",
                        kind.name()
                    ));
                } else {
                    let out: Vec<EdgeId> = edges.iter().copied().filter(|&x| edge_is_sharp_outside(b, x)).collect();
                    if !out.is_empty() && out.len() < edges.len() && blend_sized_raw(b, &out, kind, size, feature).is_ok_and(|o| wrong(b, &o).is_none()) {
                        e = e.hint(format!("the {} outside edges alone build: {} only those (`{} outside <size>` picks them)", out.len(), kind.name(), kind.name()));
                    }
                }
            }
            Err(e)
        }
    }
}

/// Picked edges that fail in one go, `why`, made one connected run of them after the other (the
/// outline of a top, then that of its bottom): None where they are one run, where some run fails
/// by itself, or where what stops them is their size.
fn group_by_group(b: &Body, edges: &[EdgeId], kind: BlendKind, size: Size, feature: &str, why: &KernelError) -> Option<Body> {
    use crate::FaultKind as K;
    if [K::FaceTooNarrow, K::TooTight, K::Cusp, K::Budget].iter().any(|&k| why.is(k)) || crate::budget::over("blending edges run by run") {
        return None;
    }
    let ends = |e: EdgeId| [b.edges[e.ix()].start, b.edges[e.ix()].end];
    let run_from = |from: EdgeId| {
        let mut run = vec![from];
        let mut i = 0;
        while i < run.len() {
            let at = ends(run[i]);
            run.extend(edges.iter().copied().filter(|&o| ends(o).iter().any(|v| at.contains(v))).filter(|o| !run.contains(o)).collect::<Vec<_>>());
            i += 1;
        }
        run
    };
    // (First the one it failed at: where that fails by itself too, nothing else is tried.)
    let far = |e: EdgeId| {
        let ed = &b.edges[e.ix()];
        why.fault.at.map_or(0.0, |p| crate::mesh_gap::dist_to_edge(&ed.curve, ed.t0, ed.t1, p))
    };
    let first = run_from(edges.iter().copied().min_by(|&x, &y| far(x).total_cmp(&far(y)))?);
    let rest: Vec<EdgeId> = edges.iter().copied().filter(|e| !first.contains(e)).collect();
    let out = passes(b, &first, &rest, kind, size, feature, guarded)?;
    (left_sharp(b, edges, size, &out).is_none() && end_too_big(b, edges, kind, size, feature, &out).is_none() && meshes(&out)).then_some(out)
}

/// Is `out`, blended with the checks of the room beside its edges put off, a right blend of `b`:
/// a sound solid (its mesh too), nothing of its tools or of the edges left in it, some of every face beside
/// them, and no more taken off or filled in than such a blend can (`changes_as_much`)?
fn runs_out_right(b: &Body, edges: &[EdgeId], kind: BlendKind, size: Size, out: &Body, carried: bool) -> bool {
    if !crate::blend::changes_as_much(b, edges, kind, size.start.max(size.end), out) {
        return false;
    }
    let left = |f: &crate::topo::FaceId| {
        let tag = &b.faces[f.ix()].tag;
        out.faces.iter().any(|g| g.tag == *tag || g.merged.contains(tag))
    };
    let gone = edges.iter().flat_map(|&e| b.edge_faces(e)).find(|f| !left(f));
    let mut problems = if gone.is_none() { crate::validate::validate(out).problems } else { Vec::new() };
    // (What was wrong with the part before, and is so still, is not the blend's doing.)
    if !problems.is_empty() {
        let before = crate::validate::validate(b).problems;
        problems.retain(|p| !before.iter().any(|q| q.kind == p.kind && q.faces == p.faces && q.message == p.message));
    }
    // Two blends carried on past a corner reach its upright edge at heights that may differ by
    // a hair where the walls lean: a tiny edge, but where it belongs.
    if carried {
        problems.retain(|p| !p.is_short_edge());
    }
    // Nor is a narrow face of the blend's own where one picked edge runs on smoothly into the next:
    // the stretch in which the blend has come to the next face on one side and not yet on the
    // other, as long as the edge leans from square to the line between those faces.
    if problems.iter().any(|p| p.kind == crate::validate::Kind::Sliver) {
        let smooth: Vec<Vec3> = crate::rollball::chains(b, edges)
            .iter()
            .flat_map(|c| c.segs.iter().skip(usize::from(!c.closed)).map(|s| b.edges[s.edge.ix()].curve.eval(s.ta)).collect::<Vec<_>>())
            .collect();
        let near = 2.0 * size.start.max(size.end);
        problems.retain(|p| {
            let own = p.kind == crate::validate::Kind::Sliver && !p.is_short_edge() && p.faces.first().is_some_and(|t| b.faces.iter().all(|f| f.tag != *t));
            !own || !p.at.is_some_and(|q| smooth.iter().any(|v| v.distance(q) < near))
        });
    }
    if std::env::var_os("PLOCEUS_DEBUG_ROUND").is_some() {
        eprintln!("  run out: face gone {:?}, sound {}, edges left {}, {:?}", gone.map(|f| b.faces[f.ix()].tag.to_string()), check(out).is_valid(), follow(b, edges, out, "").len(), problems.first());
    }
    gone.is_none()
        && follow(b, edges, out, "").is_empty()
        && wrong(b, out).is_none()
        && check(out).is_valid()
        && problems.is_empty()
        && meshes(out)
}

/// Does `b` have a closed, sound mesh?
fn meshes(b: &Body) -> bool {
    crate::validate::validate_mesh(&crate::mesh::tessellate_clean(b, &crate::MeshParams { chord_tol: 0.02, max_angle: 0.3 }), Some(b)).is_valid()
}

/// Why a result cannot be a blend of the body it was made from: in words (finishing "the
/// result there would …"), as a kind, and where.
pub(crate) struct Wrong {
    pub text: String,
    pub kind: crate::FaultKind,
    pub at: Option<Vec3>,
    /// The face that shows it (a tool's side face left in the result).
    pub face: Option<crate::Entity>,
}

impl std::fmt::Display for Wrong {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text)
    }
}

/// Why `after` cannot be a blend of `before`, if it cannot.
pub(crate) fn wrong(before: &Body, after: &Body) -> Option<Wrong> {
    use crate::FaultKind as K;
    let w = |text: String, kind: K, at: Option<Vec3>| Some(Wrong { text, kind, at, face: None });
    if let (Some((lo, hi)), Some((alo, ahi))) = (before.bounds(), after.bounds()) {
        let past = (lo - alo).max(ahi - hi);
        let tol = 1e-6 * (1.0 + (hi - lo).length());
        if past.x.max(past.y).max(past.z) > tol {
            // The corner of the result farthest outside, as the place to look.
            let out = |p: Vec3| (lo - p).max(p - hi).max(Vec3::ZERO).length();
            let at = after.vertices.iter().map(|v| v.point).max_by(|a, c| out(*a).total_cmp(&out(*c))).filter(|p| out(*p) > tol).unwrap_or(if (lo - alo).max(Vec3::ZERO).length() > (ahi - hi).max(Vec3::ZERO).length() { alo } else { ahi });
            return w(format!("reach outside the part (to {})", show(at)), K::ReachesOutside, Some(at));
        }
    }
    // A blend tool's own side faces lie on the faces it rounds and vanish into them; one
    // left in the result is a step or sliver where the tool reached past them.
    if let Some(f) = after.faces.iter().position(|f| f.tag.role.starts_with("tool") && !before.faces.iter().any(|g| g.tag == f.tag)) {
        let (_, c) = crate::mass::face_area_centroid(after, crate::topo::FaceId(f as u32));
        let face = crate::fault::face_entity(after, crate::topo::FaceId(f as u32), "tool face");
        return Some(Wrong { text: format!("leave a step where a round's edge stops short (near {})", show(c)), kind: K::ToolStep, at: Some(c), face: Some(face) });
    }
    if after.shells.len() != before.shells.len() {
        return w(format!("come apart into {} pieces or hollows (from {})", after.shells.len(), before.shells.len()), K::ComesApart, None);
    }
    let (gb, ga) = (check(before).genus, check(after).genus);
    match (gb, ga) {
        (Some(gb), Some(ga)) if ga > gb => w(format!("have {} holes or loops through it (from {gb})", ga), K::NewHoles, None),
        (Some(_), None) => w("not be a closed solid".into(), K::NotClosed, None),
        _ => None,
    }
}

/// A picked edge that `out` still has, sharp from end to end: its round was lost on the way
/// (its tool cut off with a corner's, or the edge not found again after a first pass). Or sharp
/// along a stretch farther from its ends than what is left at a corner reaches: the round
/// stopped short of the corner (cut off by the plane halving it, where the edge bends back
/// over that plane).
pub(crate) fn left_sharp(b: &Body, edges: &[EdgeId], size: Size, out: &Body) -> Option<Wrong> {
    let far = 2.0 * size.start.max(size.end);
    // Three points of each edge and how long it is, worked out once: no point of an edge is farther
    // from its middle than that, which tells most pairs apart.
    let of_edge = |x: &crate::topo::Edge| ([0.0, 0.5, 1.0].map(|s| x.curve.eval(x.t0 + (x.t1 - x.t0) * s)), x.curve.length(x.t0, x.t1).abs());
    let known: Vec<([Vec3; 3], f64)> = crate::par::map(&out.edges, of_edge);
    let reach = |len: f64| 1.05 * len + 1e-3;
    edges.iter().filter(|&&e| !crate::blend::edge_is_smooth(b, e)).find_map(|&e| {
        let ed = &b.edges[e.ix()];
        let (own, own_len) = of_edge(ed);
        let at = |s: f64| ed.curve.eval(ed.t0 + (ed.t1 - ed.t0) * s);
        let ps = [0.1, 0.3, 0.5, 0.7, 0.9].map(at);
        let on = |x: &crate::topo::Edge, p: Vec3| crate::mesh_gap::dist_to_edge(&x.curve, x.t0, x.t1, p) <= 1e-6;
        let sharp = |i: usize| !crate::blend::edge_is_smooth(out, EdgeId(i as u32));
        let mut there = out.edges.iter().enumerate().filter(|(i, x)| known[*i].0[1].distance(ps[2]) <= reach(known[*i].1) && on(x, ps[2]));
        let whole = there.any(|(i, x)| ps.iter().all(|&p| on(x, p)) && sharp(i)).then_some(ps[2]);
        let ends = [b.vertices[ed.start.ix()].point, b.vertices[ed.end.ix()].point];
        let past = |p: &Vec3| ed.start == ed.end || ends.iter().all(|v| p.distance(*v) > far);
        let part = || {
            out.edges.iter().enumerate().find_map(|(i, x)| {
                let (of, len) = known[i];
                if of[1].distance(own[1]) > reach(own_len) {
                    return None;
                }
                let p = of.into_iter().find(past)?;
                (x.start != x.end && len > 0.5 * size.start.max(size.end) && of.iter().all(|&q| on(ed, q)) && sharp(i)).then_some(p)
            })
        };
        whole.or_else(part).map(|p| Wrong { text: format!("leave a picked edge sharp (near {})", show(p)), kind: crate::FaultKind::NotBuilt, at: Some(p), face: None })
    })
}

/// A flat end of the blend larger than its section is: a cut through more than the blend, where
/// its tool came apart from what it was to join. (Two blends side by side that end on one plane
/// share one end twice that size; and an end `b` has already, of a blend of this name made edge by
/// edge, is not this one's.)
fn end_too_big(b: &Body, edges: &[EdgeId], kind: BlendKind, size: Size, feature: &str, out: &Body) -> Option<Wrong> {
    let end = |f: &crate::topo::Face| f.tag.feature == feature && matches!(f.tag.role.as_str(), "start" | "end");
    if !out.faces.iter().any(end) {
        return None;
    }
    let s = size.start.max(size.end);
    let most = edges.iter().fold(0.0f64, |most, &e| {
        let (ed, fs) = (&b.edges[e.ix()], b.edge_faces(e));
        let [f, g] = fs[..] else { return most };
        (0..=8).fold(most, |most, i| {
            let p = ed.curve.eval(ed.t0 + (ed.t1 - ed.t0) * i as f64 / 8.0);
            let n = [f, g].map(|f| {
                let uv = b.surface_of(f).project(p);
                b.face_normal(f, uv.x, uv.y)
            });
            let a = n[0].dot(n[1]).clamp(-1.0, 1.0).dacos();
            most.max(if kind == BlendKind::Fillet { (a / 2.0).dtan() - a / 2.0 } else { 0.5 * a.dsin() })
        })
    });
    let ends = |b: &Body| -> Vec<crate::topo::FaceId> { b.faces.iter().enumerate().filter(|(_, f)| end(f)).map(|(i, _)| crate::topo::FaceId(i as u32)).collect() };
    let had: Vec<&ploceus_geom::Surface> = ends(b).into_iter().map(|f| b.surface_of(f)).collect();
    let old = |c: Vec3| had.iter().any(|h| { let uv = h.project(c); h.eval(uv.x, uv.y).distance(c) < 1e-6 });
    let (area, c) = ends(out).into_iter().map(|f| crate::mass::face_area_centroid(out, f)).filter(|&(_, c)| !old(c)).max_by(|x, y| x.0.total_cmp(&y.0))?;
    (area > 2.05 * most * s * s + 1e-6).then(|| {
        Wrong { text: format!("end in a flat larger than the {} is (near {})", kind.name(), show(c)), kind: crate::FaultKind::ToolStep, at: Some(c), face: None }
    })
}

/// Picked edges where two faces touch tangent back to back (a block on the flat where a round
/// begins, overhanging it): no size fits there, so "a smaller size" is no fix. Says which
/// faces, and whether the rest of the selection builds.
fn cusps(b: &Body, edges: &[EdgeId], kind: BlendKind, size: Size, feature: &str) -> Option<KernelError> {
    let cusp: Vec<EdgeId> = edges.iter().copied().filter(|&e| crate::blend::edge_is_cusp(b, e)).collect();
    let first = *cusp.first()?;
    let names: Vec<String> = b.edge_faces(first).iter().map(|f| format!("`{}`", b.faces[f.ix()].tag)).collect();
    let ed = &b.edges[first.ix()];
    let at = ed.curve.eval((ed.t0 + ed.t1) / 2.0);
    let k = kind.name();
    let e = KernelError::new(format!(
        "{} of these edges ({} near {}) are where two faces touch tangent with a gap between them that closes to nothing: no {k} of any size fits there",
        cusp.len(),
        names.join(" and "),
        show(at)
    ))
    .at_stage(crate::FaultOp::of_blend(kind), crate::Stage::BlendSize, crate::FaultKind::Cusp)
    .edge(b, first, "cusp")
    .num("cusps", cusp.len() as f64)
    .place(at);
    let rest: Vec<EdgeId> = edges.iter().copied().filter(|e| !cusp.contains(e)).collect();
    let builds = !rest.is_empty() && guarded(b, &rest, kind, size, feature).is_ok();
    Some(if builds {
        e.hint(format!(
            "leave those {} edges out and the rest builds: select by the faces you mean (`edges([face, face], feature)`), not including {}",
            cusp.len(),
            names.join(" or ")
        ))
    } else {
        e.hint(format!("leave those {} edges out of the selection, or fill the gap under the overhang first", cusp.len()))
    })
}

/// The picked edges that end at `v`.
fn at_vertex(b: &Body, edges: &[EdgeId], v: VertexId) -> Vec<EdgeId> {
    edges.iter().copied().filter(|e| b.edges[e.ix()].start == v || b.edges[e.ix()].end == v).collect()
}

/// A corner where picked outside and inside edges meet, with how many picked edges meet
/// there (the corner with the most).
fn mixed_corner(b: &Body, edges: &[EdgeId]) -> Option<(VertexId, usize)> {
    let mut best: Option<(VertexId, usize)> = None;
    for v in (0..b.vertices.len() as u32).map(VertexId) {
        let es = at_vertex(b, edges, v);
        if es.len() < 2 {
            continue;
        }
        let outside = es.iter().filter(|&&e| edge_is_sharp_outside(b, e)).count();
        if outside > 0 && outside < es.len() && best.is_none_or(|(_, n)| es.len() > n) {
            best = Some((v, es.len()));
        }
    }
    best
}

/// The corner where the most picked edges meet (four or more).
fn busiest_corner(b: &Body, edges: &[EdgeId]) -> Option<VertexId> {
    (0..b.vertices.len() as u32).map(VertexId).map(|v| (v, at_vertex(b, edges, v).len())).filter(|x| x.1 >= 4).max_by_key(|x| x.1).map(|x| x.0)
}

/// The outside edges, then the inside ones on the result (or the other way round): each pass
/// by every way there is of making it, a step it leaves looked for as in the whole blend
/// (`right_pass`), or (`quick`, for a hint) only the plain one.
fn staged(b: &Body, edges: &[EdgeId], kind: BlendKind, size: Size, feature: &str, outside_first: bool, quick: bool) -> Option<Body> {
    let (out, inn): (Vec<EdgeId>, Vec<EdgeId>) = edges.iter().partition(|&&e| edge_is_sharp_outside(b, e));
    let (first, second) = if outside_first { (out, inn) } else { (inn, out) };
    passes(b, &first, &second, kind, size, feature, if quick { blend_sized_raw } else { right_pass })
}

/// Where picked outside edges of one flat face meet picked inside ones at its corners (a box
/// flush with the end of a cylinder: the outline of the two, and the uprights between them):
/// the edges of that face with the inside ones at its corners, and the others.
fn outline_first(b: &Body, edges: &[EdgeId]) -> Vec<(Vec<EdgeId>, Vec<EdgeId>)> {
    let mut found = Vec::new();
    for f in (0..b.faces.len() as u32).map(crate::topo::FaceId) {
        if !matches!(b.surface_of(f), ploceus_geom::Surface::Plane { .. }) {
            continue;
        }
        let ends = |e: EdgeId| [b.edges[e.ix()].start, b.edges[e.ix()].end];
        let of: Vec<EdgeId> = edges.iter().copied().filter(|&e| b.edge_faces(e).contains(&f)).collect();
        let turns = |v: VertexId| of.iter().filter(|&&e| ends(e).contains(&v) && edge_is_sharp_outside(b, e)).count() == 2;
        let (one, rest): (Vec<EdgeId>, Vec<EdgeId>) = edges.iter().partition(|&&e| of.contains(&e) || (!edge_is_sharp_outside(b, e) && ends(e).into_iter().any(turns)));
        if one.len() > of.len() && !rest.is_empty() {
            found.push((one, rest));
        }
    }
    found
}

/// Outside edges alone, three to a corner where walls lean: the outlines of flat faces that do
/// not meet (a top's and a bottom's) whole, then the rest up to them.
fn apart(b: &Body, edges: &[EdgeId], kind: BlendKind, size: Size, feature: &str) -> Option<Body> {
    let (one, rest) = outlines_apart(b, edges)?;
    let out = passes(b, &one, &rest, kind, size, feature, guarded)?;
    (meshes(&out) && horn(b, edges, &out).is_none() && left_sharp(b, edges, size, &out).is_none() && end_too_big(b, edges, kind, size, feature, &out).is_none()).then_some(out)
}

/// Picked edges, all outside ones: those round flat faces whose whole outline is picked, taking
/// faces that share no corner (the flattest-lying first), and the others.
fn outlines_apart(b: &Body, edges: &[EdgeId]) -> Option<(Vec<EdgeId>, Vec<EdgeId>)> {
    if !edges.iter().all(|&e| edge_is_sharp_outside(b, e)) {
        return None;
    }
    let ends = |e: EdgeId| [b.edges[e.ix()].start, b.edges[e.ix()].end];
    let mut faces: Vec<(f64, Vec<EdgeId>)> = (0..b.faces.len() as u32)
        .map(crate::topo::FaceId)
        .filter_map(|f| {
            let ploceus_geom::Surface::Plane { frame } = b.surface_of(f) else { return None };
            let all: Vec<EdgeId> = (0..b.edges.len() as u32).map(EdgeId).filter(|&e| b.edge_faces(e).contains(&f)).collect();
            (all.len() >= 3 && all.iter().all(|e| edges.contains(e))).then(|| (frame.z.z.abs(), all))
        })
        .collect();
    faces.sort_by(|x, y| y.0.total_cmp(&x.0));
    let mut one: Vec<EdgeId> = Vec::new();
    for (_, of) in faces {
        if !of.iter().any(|&e| one.iter().any(|&o| ends(o).iter().any(|v| ends(e).contains(v)))) {
            one.extend(of);
        }
    }
    let rest: Vec<EdgeId> = edges.iter().copied().filter(|e| !one.contains(e)).collect();
    (!one.is_empty() && !rest.is_empty()).then_some((one, rest))
}

/// A way of making a blend.
type Pass = fn(&Body, &[EdgeId], BlendKind, Size, &str) -> Result<Body, KernelError>;

/// The `first` edges, then the `second` ones on the result, each by `pass`.
fn passes(b: &Body, first: &[EdgeId], second: &[EdgeId], kind: BlendKind, size: Size, feature: &str, pass: Pass) -> Option<Body> {
    if first.is_empty() || second.is_empty() {
        return None;
    }
    let mid = pass(b, first, kind, size, feature).ok()?;
    if wrong(b, &mid).is_some() {
        return None;
    }
    let mut next = follow(b, second, &mid, feature);
    // (A bevel is no round that later ones roll on through: only what is left of the edges
    // themselves, not the edge a first bevel left between two of them.)
    if kind == BlendKind::Chamfer {
        let of = |x: EdgeId| {
            let ed = &mid.edges[x.ix()];
            let p = ed.curve.eval(0.5 * (ed.t0 + ed.t1));
            second.iter().any(|&e| {
                let o = &b.edges[e.ix()];
                crate::mesh_gap::dist_to_edge(&o.curve, o.t0, o.t1, p) <= 1e-6
            })
        };
        next.retain(|&x| of(x));
    }
    if next.is_empty() {
        return None;
    }
    let then = |next: &[EdgeId]| pass(&mid, next, kind, size, feature).ok().filter(|done| wrong(b, done).is_none());
    let done = then(&next);
    // The last hair of a crease the first pass made, where it runs out along one of these
    // edges, is rounded with the edge as a piece of it; or, where that gives no right result,
    // left out, and the edge's round runs on past its end by itself.
    let ends = crate::blend::crease_ends(&mid, &next, feature);
    if ends.is_empty() || ends.len() == next.len() || done.as_ref().is_some_and(meshes) {
        return done;
    }
    let rest: Vec<EdgeId> = next.iter().copied().filter(|e| !ends.contains(e)).collect();
    then(&rest).or(done)
}

/// Every picked edge at a corner where outside and inside picked edges meet, or four or
/// more: left out, does the rest build? (How many edges left out, at how many corners.)
fn without_hard_corners(b: &Body, edges: &[EdgeId], kind: BlendKind, size: Size, feature: &str) -> Option<(usize, usize)> {
    let mut drop: Vec<EdgeId> = Vec::new();
    let mut corners = 0;
    for v in (0..b.vertices.len() as u32).map(VertexId) {
        let es = at_vertex(b, edges, v);
        let outside = es.iter().filter(|&&e| edge_is_sharp_outside(b, e)).count();
        if es.len() >= 4 || (es.len() >= 2 && outside > 0 && outside < es.len()) {
            corners += 1;
            drop.extend(es.into_iter().filter(|e| !drop.contains(e)).collect::<Vec<_>>());
        }
    }
    let rest: Vec<EdgeId> = edges.iter().copied().filter(|e| !drop.contains(e)).collect();
    if rest.is_empty() || drop.is_empty() {
        return None;
    }
    blend_sized_raw(b, &rest, kind, size, feature).is_ok_and(|o| wrong(b, &o).is_none()).then_some((drop.len(), corners))
}

/// The largest of a few smaller sizes (3/4, 1/2, 1/4 of `r`) that builds right, if any.
fn smaller(b: &Body, edges: &[EdgeId], kind: BlendKind, r: f64, feature: &str) -> Option<String> {
    [0.75, 0.5, 0.25].iter().map(|k| r * k).find(|&s| {
        let one = blend_sized_raw(b, edges, kind, Size::constant(s), feature).is_ok_and(|o| wrong(b, &o).is_none());
        one || (mixed_corner(b, edges).is_some() && [true, false].iter().any(|&o| staged(b, edges, kind, Size::constant(s), feature, o, true).is_some()))
    }).map(|s| format!("{}", (s * 1000.0).round() / 1000.0))
}

fn show(p: Vec3) -> String {
    let c = |x: f64| if x.abs() < 5e-4 { 0.0 } else { x };
    format!("({:.2}, {:.2}, {:.2})", c(p.x), c(p.y), c(p.z))
}
