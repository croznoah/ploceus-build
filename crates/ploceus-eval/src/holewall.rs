//! A cut that breaks into the wall of a hole something goes through (W0731).
//!
//! A bolt, a screw or a hinge pin bears on the wall of its hole. A cut (a cable groove, a
//! pocket, a slot), before or after the hole in the part, that opens into that wall, or leaves
//! less than a millimetre of it, splits what clamps or turns there. Holes something goes through: those a `hardware`
//! screw is placed in or passes along, screw holes (`hole(M3 clearance)`), and holes on a
//! hinge's axis. Cuts on the hole's own axis (a nut trap, a counterbore), slits right across
//! it (a clamp's slot the bolt pulls closed) and mouths open along its whole length (a snap-in
//! cradle, a collar's slit) are meant to meet it, and a bore much wider than the screw in it is not its hole.

use crate::{Ev, Model};
use ploceus_geom::{Surface, Vec3};
use ploceus_kernel::FaceId;
use ploceus_lang::Diag;
use ploceus_lang::ast::{FeatureOp, File, Item, Mode};
use ploceus_lang::units::trim;

/// The least wall left round a hole something bears on, mm.
const WALL: f64 = 1.0;
/// What a slot across a bore may leave of it and still be across it, mm.
const SLIVER: f64 = 0.5;

fn r1(x: f64) -> String {
    trim((x * 10.0).round() / 10.0)
}

/// A hole this much wider (radius, mm) than all that turns in it is room for it.
const ROOM: f64 = 0.4;

fn on_line(p: Vec3, o: Vec3, d: Vec3, tol: f64) -> bool {
    let off = p - o;
    (off - d * off.dot(d)).length() < tol
}

/// How thick the screw in a label is (`the M8x50 socket head screw`), if it says.
fn screw_d(what: &str) -> Option<f64> {
    let size = what.split_whitespace().find_map(|w| w.strip_prefix('M').filter(|r| r.starts_with(|c: char| c.is_ascii_digit())))?;
    size.split(['x', '×']).next()?.parse().ok()
}

fn range(lo: Vec3, hi: Vec3) -> String {
    format!("x {}..{}, y {}..{}, z {}..{}", r1(lo.x), r1(hi.x), r1(lo.y), r1(hi.y), r1(lo.z), r1(hi.z))
}

/// `bolts`: each `hardware` screw's entry point, direction and what it is.
pub(crate) fn check(ev: &mut Ev, file: &File, model: &Model, bolts: &[(Vec3, Vec3, String)]) {
    // The lines something goes along: a point, a direction, what it is.
    let mut axes: Vec<(Vec3, Vec3, String)> = bolts.iter().map(|(o, d, w)| (*o, *d, format!("the {w}"))).collect();
    for j in &model.joints {
        if matches!(j.kind, crate::motion::JointKind::Hinge | crate::motion::JointKind::Screw) {
            let label = j.label.as_ref().map(|l| format!(" \"{l}\"")).unwrap_or_default();
            axes.push((j.point, j.axis.normalized(), format!("the `{}` hinge{label}", j.part)));
        }
    }
    for q in &ev.parts {
        for (_, size, _, frames) in &q.screws {
            for fr in frames {
                axes.push((fr.origin, -fr.z, format!("the {size} screw")));
            }
        }
    }
    // The pockets nuts sit in (`nut: cap.trap`).
    let traps: Vec<String> = file
        .items
        .iter()
        .filter_map(|i| if let Item::Hardware { clauses, .. } = i { Some(clauses) } else { None })
        .flatten()
        .filter(|c| c.kw.name == "nut")
        .filter_map(|c| c.value.as_ref())
        .map(crate::expr::render)
        .collect();
    let mut found: Vec<Diag> = Vec::new();
    for pm in &ev.parts {
        if pm.given {
            continue;
        }
        let Some(b) = pm.body.as_ref() else { continue };
        let Some(part) = file.items.iter().find_map(|i| match i {
            Item::Part(p) if p.name.name == pm.name => Some(p),
            _ => None,
        }) else {
            continue;
        };
        // The cuts, in order, each with its line.
        let cuts: Vec<(&str, ploceus_lang::Span)> = part
            .features
            .iter()
            .filter(|f| matches!(f.op, FeatureOp::Shape { mode: Mode::Cut, .. }))
            .map(|f| (f.name.name.as_str(), f.span))
            .collect();
        let extent = |n: &str| pm.features.iter().find(|f| f.name == n).and_then(|f| f.extent);
        let mut mesh: Option<ploceus_kernel::Mesh> = None;
        // Each cut's bore on a line something goes along, if it is one.
        let bores: Vec<Option<(f64, Vec3, Vec3, String)>> = cuts
            .iter()
            .map(|(hole, _)| {
                (0..b.faces.len()).find_map(|i| {
                    if b.faces[i].tag.feature != *hole {
                        return None;
                    }
                    let Surface::Cylinder { frame, radius } = b.surface_of(FaceId(i as u32)) else { return None };
                    axes.iter().find(|(o, d, _)| frame.z.dot(*d).abs() > 0.999 && on_line(frame.origin, *o, *d, 0.3)).map(|a| (*radius, frame.z, frame.origin, a.2.clone()))
                })
            })
            .collect();
        for (ih, (hole, _)) in cuts.iter().enumerate() {
            let Some((_, ax, ao, what)) = bores[ih].clone() else { continue };
            // A bore half as wide again as the screw is room for it, not what it bears on.
            if screw_d(&what).is_some_and(|d| 2.0 * bores[ih].as_ref().map_or(0.0, |b| b.0) > 1.5 * d) {
                continue;
            }
            if what.ends_with("hinge") || what.contains("` hinge \"") {
                let r = bores[ih].as_ref().map_or(0.0, |b| b.0);
                // What turns in it, or on it: round things of the other parts on that line.
                let inside: Vec<f64> = ev
                    .parts
                    .iter()
                    .filter(|q| q.name != pm.name)
                    .filter_map(|q| q.body.as_ref())
                    .flat_map(|b| (0..b.faces.len()).filter_map(|i| match b.surface_of(FaceId(i as u32)) {
                        Surface::Cylinder { frame, radius } if frame.z.dot(ax).abs() > 0.999 && on_line(frame.origin, ao, ax, 0.3) => Some(*radius),
                        _ => None,
                    }))
                    .filter(|x| *x < r + 0.01)
                    .collect();
                // Well clear of all of it, it is room to turn in, not what it bears on: that is
                // a smaller hole on the same line, or something else.
                let smaller = bores.iter().flatten().any(|b| b.0 < 0.8 * r && b.1.dot(ax).abs() > 0.999 && on_line(b.2, ao, ax, 0.3));
                if !inside.iter().any(|x| r - x < ROOM) && (smaller || !inside.is_empty()) {
                    continue;
                }
            }
            let Some((hlo, hhi)) = extent(hole) else { continue };
            // Every other cut, before or after it: the wall is split the same either way. One
            // bore against another is said once, by the later.
            for (jc, (cut, span)) in cuts.iter().enumerate() {
                if jc == ih || (jc < ih && bores[jc].is_some()) {
                    continue;
                }
                let Some((clo, chi)) = extent(cut) else { continue };
                // Near enough to matter.
                let w = Vec3 { x: WALL, y: WALL, z: WALL };
                let (elo, ehi) = (hlo - w, hhi + w);
                if chi.x < elo.x || clo.x > ehi.x || chi.y < elo.y || clo.y > ehi.y || chi.z < elo.z || clo.z > ehi.z {
                    continue;
                }
                // Where the line of the screw puts its nut: it has to come out in the bore.
                if traps.iter().any(|t| crate::value::split_copy(t).0 == format!("{}.{cut}", pm.name)) {
                    continue;
                }
                // On the hole's own axis: a nut trap, a counterbore, a countersink.
                if pm.feats.iter().filter(|f| f.name == *cut).flat_map(|f| &f.instances).any(|i| i.frame.z.dot(ax).abs() > 0.999 && on_line(i.frame.origin, ao, ax, 0.5)) {
                    continue;
                }
                // A round hole straight at the bore's middle: a set screw to the shaft, a drain, an
                // oil hole. It has to come out in the bore.
                if pm.features.iter().any(|f| f.name == *cut && (f.summary.starts_with("hole") || f.summary.starts_with("cylinder")))
                    && pm.feats.iter().filter(|f| f.name == *cut).flat_map(|f| &f.instances).all(|i| {
                        let (z, off) = (i.frame.z, i.frame.origin - ao);
                        let n = z.cross(ax);
                        n.length() > 0.9 && off.dot(n.normalized()).abs() < 0.3
                    })
                {
                    continue;
                }
                // Right across the bore (a clamp's slit, a fork's slot): it closes on the bolt. A
                // slot ending within half a millimetre of the bore's far side leaves a sliver of it,
                // not a wall anything bears on: across all the same.
                let across = [(hlo.x, hhi.x, clo.x, chi.x, ax.x), (hlo.y, hhi.y, clo.y, chi.y, ax.y), (hlo.z, hhi.z, clo.z, chi.z, ax.z)]
                    .iter()
                    .filter(|t| t.4.abs() < 0.99)
                    .all(|&(hl, hh, cl, ch, _)| cl <= hl + SLIVER && ch >= hh - SLIVER);
                if across {
                    continue;
                }
                let m = mesh.get_or_insert_with(|| ploceus_kernel::tessellate(b, &ploceus_kernel::MeshParams { chord_tol: 0.02, max_angle: 0.2 }));
                let mine = crate::sub_mesh(m, |f| b.faces[f.ix()].tag.feature == *hole && matches!(b.surface_of(f), Surface::Cylinder { .. }));
                let theirs = crate::sub_mesh(m, |f| b.faces[f.ix()].tag.feature == *cut);
                if mine.triangles.is_empty() || theirs.triangles.is_empty() {
                    continue;
                }
                let mut touch = Vec::new();
                let (d1, p1) = crate::nearest(&mine, &theirs, WALL, &mut touch);
                let (d2, p2) = crate::nearest(&theirs, &mine, WALL, &mut touch);
                let (d, p) = if d1 <= d2 { (d1, p1) } else { (d2, p2) };
                if d >= WALL - 1e-6 {
                    continue;
                }
                let opens = d < 0.02;
                // Open along the bore's whole length: a C-shaped seat on purpose (a snap-in
                // cradle whose mouth is narrower than the shaft, a clamp collar's slit), not a
                // window into a bearing that is meant to be whole. A thin wall there still counts.
                let full_length = [(hlo.x, hhi.x, clo.x, chi.x, ax.x), (hlo.y, hhi.y, clo.y, chi.y, ax.y), (hlo.z, hhi.z, clo.z, chi.z, ax.z)]
                    .iter()
                    .any(|&(hl, hh, cl, ch, a)| a.abs() > 0.99 && cl <= hl + SLIVER && ch >= hh - SLIVER);
                if opens && full_length {
                    continue;
                }
                // Where the bore comes out into the cut, all the way round: its mouth.
                if opens {
                    let (u, w) = { let u = ax.any_perpendicular().normalized(); (u, ax.cross(u).normalized()) };
                    let mut round = [false; 8];
                    for q in mine.positions.iter().filter(|q| theirs.positions.iter().any(|t| t.distance(**q) < 0.02)) {
                        let r = *q - ao;
                        round[((r.dot(u) >= 0.0) as usize) | (((r.dot(w) >= 0.0) as usize) << 1) | (((r.dot(u).abs() >= r.dot(w).abs()) as usize) << 2)] = true;
                    }
                    if round == [true; 8] {
                        continue;
                    }
                }
                // A thin web is material between them, not air.
                if !opens {
                    let solid = [(0.31, 0.52, 0.795), (0.31, 0.52, -0.795), (-0.62, 0.41, 0.3)]
                        .iter()
                        .any(|&(x, y, z)| ploceus_kernel::ray_hits(b, p, ploceus_geom::v3(x, y, z).normalized()).len() % 2 == 1);
                    if !solid {
                        continue;
                    }
                }
                // The least move that keeps a wall: one face of the cut back by that much.
                let mut moves: Vec<(f64, String)> = Vec::new();
                for (k, n) in ["x", "y", "z"].iter().enumerate() {
                    let g = |v: Vec3| [v.x, v.y, v.z][k];
                    if g(ax).abs() > 0.99 {
                        continue;
                    }
                    let lower = g(chi) - (g(hlo) - WALL);
                    let raise = (g(hhi) + WALL) - g(clo);
                    moves.push((lower, format!("its {n} {} from {} to {} or less", if k == 2 { "top" } else { "high side" }, r1(g(chi)), r1(g(hlo) - WALL))));
                    moves.push((raise, format!("its {n} {} from {} to {} or more", if k == 2 { "bottom" } else { "low side" }, r1(g(clo)), r1(g(hhi) + WALL))));
                }
                // (A ring of holes has no one side to move.)
                let many = pm.feats.iter().any(|f| f.name == crate::value::split_copy(cut).0 && f.instances.len() > 1);
                let best = moves.into_iter().filter(|_| !many).filter(|m| m.0 > 0.0).min_by(|a, c| a.0.total_cmp(&c.0)).map(|m| format!(" (the least change: {})", m.1)).unwrap_or_default();
                let at = format!("near ({}, {}, {})", r1(p.x), r1(p.y), r1(p.z));
                let msg = if opens {
                    format!("`{cut}` breaks into the wall of `{hole}` (the hole on the axis of {what}) {at}: it bears on a split wall there and the part cracks or works loose")
                } else {
                    format!("`{cut}` leaves only {} mm of wall around `{hole}` (the hole on the axis of {what}) {at}: that thin a wall cracks under the load", trim((d * 100.0).round() / 100.0))
                };
                found.push(
                    Diag::warning("W0731", msg, *span)
                        .path(format!("{}.{cut}", pm.name))
                        .fix(format!("move or shrink `{cut}` to stay {} mm or more clear of `{hole}`{best}: `{cut}` spans {}, `{hole}` {}", trim(WALL), range(clo, chi), range(hlo, hhi))),
                );
            }
        }
    }
    ev.diags.extend(found);
}
