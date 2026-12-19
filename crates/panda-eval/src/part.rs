//! Parts: each feature line becomes a tool solid placed by its clauses, combined with the
//! part's body by an exact boolean.

use crate::expr::{R, as_len};
use crate::value::{EdgeSel, FaceSel, Head, PartRef, ShapeKind, Value};
use crate::{Ev, FeatInfo, FeatureReport, Fail, Inst, PartModel, Status};
use panda_geom::{Frame, Vec3, v2, v3};
use panda_kernel::{BlendKind, BoolOp, Body, Size, blend_sized, EdgeId, ExtrudeNames, ProfileLoop, RevolveNames, RoundPlace, Seg, revolve, FaceId, FacePlace, Profile, Tag, blend, boolean, edge_is_smooth, extrude, face_place, mass_props, ray_hits, round_place};
use panda_lang::Diag;
use panda_lang::ast::{Clause, ExprKind, Feature, FeatureOp, Mode, Part};
use panda_lang::diag::{Span, suggest};
use panda_lang::units::trim;
use std::time::Instant;

/// How far a cutter starts outside the face it cuts into, so its top never lies in the face.
const MARGIN: f64 = 0.25;

struct Placed {
    frame: Frame,
    lo: panda_geom::Vec2,
    hi: panda_geom::Vec2,
    /// The flat face's area (0 when there is no face).
    area: f64,
    /// Set for a round face: features stand on its surface, facing out from the axis.
    round: Option<RoundPlace>,
    /// A straight-sided flat face's corners, in `frame`'s x and y.
    outline: Option<Vec<panda_geom::Vec2>>,
}

/// A face named by `on`: flat, or round (a cylinder or cone).
enum Target {
    Flat(FacePlace),
    Round(RoundPlace),
}

impl Ev {
    pub fn part(&mut self, p: &Part) -> PartModel {
        let mut pm = PartModel {
            name: p.name.name.clone(),
            reference: p.modifiers.iter().any(|(k, _)| k.name == "reference"),
            material: p.modifiers.iter().find(|(k, _)| k.name == "material").and_then(|(_, v)| v.as_ref().map(|v| v.name.clone())),
            body: None,
            features: Vec::new(),
            feats: Vec::new(),
            failed: Vec::new(),
            screws: Vec::new(),
            last_extent: None,
            last_volume: None,
            added: Vec::new(),
            threads: Vec::new(),
        };
        for f in &p.features {
            let t = Instant::now();
            let path = format!("{}.{}", p.name.name, f.name.name);
            pm.last_extent = None;
            pm.last_volume = None;
            let (summary, status) = match self.feature(&mut pm, f) {
                Ok(s) => (s, Status::Ok),
                Err((summary, Fail::Cascade(dep))) => {
                    pm.failed.push(f.name.name.clone());
                    (summary, Status::Skipped(dep))
                }
                Err((summary, Fail::D(d))) => {
                    let unsupported = d.code.starts_with("E09");
                    if !unsupported {
                        pm.failed.push(f.name.name.clone());
                    }
                    self.report(Fail::D(d), Some(&path));
                    (summary, if unsupported { Status::Unsupported } else { Status::Failed })
                }
            };
            // The feature usually measured the new body already.
            let volume = match pm.last_volume.take() {
                Some(v) if matches!(status, Status::Ok) => Some(v),
                _ => pm.body.as_ref().map(|b| mass_props(b).volume),
            };
            let extent = if matches!(status, Status::Ok) { pm.last_extent.take() } else { None };
            pm.features.push(FeatureReport { name: f.name.name.clone(), summary, status, volume, ms: t.elapsed().as_secs_f64() * 1e3, extent });
        }
        pm
    }

    /// Build one feature into the part. Returns the digest summary, or the summary and the failure.
    fn feature(&mut self, pm: &mut PartModel, f: &Feature) -> Result<String, (String, Fail)> {
        let name = f.name.name.as_str();
        match &f.op {
            FeatureOp::Dress { kind, edges, size, clauses } => {
                let label = kind.name.clone();
                self.dress(pm, name, &kind.name, edges, size, clauses, f.span).map_err(|e| (label, e))
            }
            FeatureOp::Shape { mode, shape, clauses } => {
                let shape_v = self.eval(shape, Some(pm), false).map_err(|e| (crate::expr::render(shape), e))?;
                let Value::Shape(sh) = shape_v else {
                    return Err((
                        "?".into(),
                        Fail::D(Diag::error("E0501", format!("expected a shape, got {}", shape_v.describe()), shape.span).fix("e.g. box(20, 10, h: 5)")),
                    ));
                };
                let summary = sh.desc.clone();
                let r = self.build_feature(pm, name, *mode, &sh, clauses, f.span);
                match r {
                    Ok(extra) => Ok(format!("{summary}{extra}")),
                    Err(e) => Err((summary, e)),
                }
            }
        }
    }

    fn build_feature(&mut self, pm: &mut PartModel, name: &str, mode: Mode, sh: &crate::value::Shape, clauses: &[Clause], span: Span) -> R<String> {
        let fit = matches!(sh.kind, ShapeKind::Fit { .. });
        let comp: Option<Body> = match &sh.kind {
            ShapeKind::Component { name: cn, args } => Some(self.component_body(cn, args, name, span)?),
            ShapeKind::Fit { part, clearance } => {
                let other = self.parts.get(*part).and_then(|p| p.body.as_ref()).ok_or_else(|| Fail::D(Diag::error("E0328", "that part did not build (or is written below this one)", span).fix("write the part to fit around above this one")))?;
                if clauses.iter().any(|c| matches!(c.kw.name.as_str(), "on" | "at" | "along")) {
                    return Err(Fail::D(Diag::error("E0328", "`fit` is made where the other part is: leave out `on`, `at` and `along`", span)));
                }
                let mut g = if *clearance > 0.0 {
                    panda_kernel::offset_faces(other, |_| *clearance).map_err(|e| kernel(e, span))?
                } else {
                    other.clone()
                };
                // Its faces are this feature's, named after the faces of the part they follow.
                for f in &mut g.faces {
                    f.tag.feature = name.to_string();
                    f.merged.clear();
                }
                Some(g)
            }
            ShapeKind::Freeform(spec) => Some(crate::freeform::build(spec, sh.h, name, matches!(mode, Mode::Cut | Mode::Intersect), span)?),
            _ => None,
        };
        // A component stands in for its footprint where the code below needs a profile.
        let comp_profile = comp.as_ref().and_then(|b| b.bounds()).map(|(lo, hi)| Profile::rounded_rect((hi.x - lo.x).max(1e-3), (hi.y - lo.y).max(1e-3), 0.0));
        let mut on: Option<(Value, Span)> = None;
        let mut at: Option<(Value, Span)> = None;
        let mut through: Option<(bool, Span)> = None; // (wall only, span)
        let mut up_to: Option<(Value, Span)> = None;
        let mut tilt: Option<(Value, Span)> = None;
        let mut spin: Option<(Value, Span)> = None;
        let mut toward: Option<(Value, Span)> = None;
        let mut along: Option<(Value, Span)> = None;
        let mut mirror: Option<(Value, Span)> = None;
        let mut draft: Option<(Value, Span)> = None;
        for c in clauses {
            let kw = c.kw.name.as_str();
            let val = |ev: &Ev| -> R<(Value, Span)> {
                let e = c.value.as_ref().ok_or_else(|| Fail::D(Diag::error("E0502", format!("`{kw}` needs a value"), c.kw.span)))?;
                Ok((ev.eval(e, Some(pm), false)?, e.span))
            };
            match kw {
                "on" => on = Some(val(self)?),
                "at" => at = Some(val(self)?),
                "up_to" => up_to = Some(val(self)?),
                "tilt" => tilt = Some(val(self)?),
                "spin" => spin = Some(val(self)?),
                "toward" => toward = Some(val(self)?),
                "along" => along = Some(val(self)?),
                "mirror" => mirror = Some(val(self)?),
                "draft" => draft = Some(val(self)?),
                "repeat" => {
                    return Err(Fail::D(
                        Diag::error("E0541", "copies are placed with `at`: `at row(4, 20)`, `at grid(3, 2, 20, 15)`, `at circle(6, d: 40)`, `at corners(50, 30)`, or on a round face `at around(8)`", c.kw.span)
                            .fix("replace `repeat …` with `at` and a point set; `mirror x` adds a mirrored copy"),
                    ));
                }
                "through" => {
                    let wall = match &c.value {
                        None => false,
                        Some(e) if matches!(&e.kind, ExprKind::Name(n) if n == "wall") => true,
                        Some(e) => {
                            return Err(Fail::D(Diag::error("E0503", "`through` is written alone or as `through wall`", e.span)));
                        }
                    };
                    through = Some((wall, c.kw.span));
                }
                other => {
                    return Err(Fail::D(
                        Diag::warning("E0903", format!("`{other}` is not built yet"), c.kw.span).fix("place each instance with `at` for now"),
                    ));
                }
            }
        }

        // A later feature with no placement at all stands at the origin: rarely meant.
        if !matches!(mode, Mode::Base) && on.is_none() && at.is_none() && along.is_none() && !fit {
            self.diags.push(
                Diag::warning("W0513", format!("`{name}` is not placed: it stands at the part's origin (0, 0, 0)"), span)
                    .path(format!("{}.{name}", pm.name))
                    .fix("place it on a face with `on …` (and `at …`), or give its point with `at {x: …, y: …, z: …}`"),
            );
        }
        // Where: one placement per face instance named by `on` (or the part origin).
        let mut targets: Vec<Placed> = Vec::new();
        match &on {
            None => targets.push(Placed { frame: Frame::WORLD, lo: v2(0.0, 0.0), hi: v2(0.0, 0.0), area: 0.0, round: None, outline: None }),
            Some((v, s)) => {
                for t in self.targets(pm, v, *s)? {
                    targets.push(match t {
                        Target::Flat(fp) => Placed { frame: fp.frame, lo: fp.lo, hi: fp.hi, area: fp.area, round: None, outline: fp.outline.clone() },
                        Target::Round(rp) => {
                            let rp = canonical(rp);
                            Placed { frame: rp.frame_at(rp.mid.dot(rp.axis.y).atan2(rp.mid.dot(rp.axis.x)), (rp.h0 + rp.h1) / 2.0), lo: v2(0.0, 0.0), hi: v2(0.0, 0.0), area: 0.0, round: Some(rp), outline: None }
                        }
                    });
                }
            }
        }
        // `at`: points on each placement face.
        let mut frames: Vec<(Frame, &Placed)> = Vec::new();
        for t in &targets {
            if let Some(rp) = &t.round {
                if matches!(sh.kind, ShapeKind::Pocket { .. }) {
                    return Err(Fail::D(Diag::error("E0534", "a pocket follows a flat face; this face is round", on.as_ref().unwrap().1).fix("cut a box or slot of the size you want instead")));
                }
                let spots = match &at {
                    // The middle of the face: half way up, and half way round a part-way face.
                    None => vec![rp.frame_at(rp.mid.dot(rp.axis.y).atan2(rp.mid.dot(rp.axis.x)), (rp.h0 + rp.h1) / 2.0)],
                    Some((v, s)) => round_frames(rp, v, *s)?,
                };
                for fr in spots {
                    frames.push((fr, t));
                }
                continue;
            }
            let n = t.frame.z;
            // Points land on the face; a sphere's centre keeps all three coordinates, and so
            // does a feature placed without `on` (it stands at that height, growing up +z).
            let ball = matches!(sh.kind, ShapeKind::Ball { .. });
            let keep = ball || on.is_none();
            let onto = |p: Vec3| if keep { p } else { p - n * n.dot(p - t.frame.origin) };
            let pts: Vec<Vec3> = match &at {
                None => vec![t.frame.origin],
                Some((v, s)) => {
                    let raw = self.points(pm, v, *s, &t.frame)?;
                    // A coordinate off the face's plane is dropped: say so, it is rarely meant.
                    // Only for coordinates written out (`{x: …, z: …}`); points borrowed from
                    // other features are meant to be projected.
                    let written = match v {
                        Value::Record(_) => true,
                        Value::List(xs) => xs.iter().all(|x| matches!(x, Value::Record(_))),
                        _ => false,
                    };
                    if !keep && written && let Some(p) = raw.iter().find(|p| n.dot(**p - t.frame.origin).abs() > 1e-6) {
                        let off = n.dot(*p - t.frame.origin);
                        self.diags.push(
                            Diag::warning("W0512", format!("`at` puts this point {} mm off the face it is placed on (it faces {}); the feature starts on the face instead", trim(off), world_dir_name(n)), *s)
                                .path(format!("{}.{name}", pm.name))
                                .fix("on a face, give only the coordinates across it (on a top face: x and y); to start away from a face, leave out `on` and give x, y and z"),
                        );
                    }
                    raw.into_iter().map(onto).collect()
                }
            };
            for p in pts {
                frames.push((Frame { origin: p, ..t.frame }, t));
            }
        }
        // `along <direction>`: placed freely, its axis from the `at` point (all three
        // coordinates kept) along the direction, instead of standing on a face.
        let free = along.is_some();
        let mut free_through = 0.0;
        if let Some((dv, ds)) = &along {
            if let Some((_, os)) = &on {
                return Err(Fail::D(
                    Diag::error("E0540", "`along` places a shape freely in the part, not on a face", *os)
                        .fix("leave out `on …` and give the start point with `at {x: …, y: …, z: …}`; to lean a feature on a face use `tilt`"),
                ));
            }
            let dir = match dv {
                Value::Dir(d) => {
                    let sign = if d.starts_with('-') { -1.0 } else { 1.0 };
                    match d.trim_start_matches(['+', '-']) {
                        "x" => Vec3::X * sign,
                        "y" => Vec3::Y * sign,
                        _ => Vec3::Z * sign,
                    }
                }
                other => return Err(Fail::D(Diag::error("E0540", format!("`along` takes a direction like +x or -y, got {}", other.describe()), *ds))),
            };
            if matches!(through, Some((true, _))) {
                return Err(Fail::D(Diag::error("E0540", "`through wall` needs a face to measure the wall from", *ds).fix("give `depth:` or use plain `through`")));
            }
            if matches!(sh.kind, ShapeKind::Pocket { .. }) {
                return Err(Fail::D(Diag::error("E0540", "a pocket follows a face: place it `on` one", *ds)));
            }
            let cutting = matches!(mode, Mode::Cut | Mode::Intersect);
            // Cutters sink along -z of their frame: point z back against the direction.
            let z = if cutting { -dir } else { dir };
            let x_hint = if dir.x.abs() > 0.5 { Vec3::Y } else { Vec3::X };
            let pts = match &at {
                None => vec![Vec3::ZERO],
                Some((v, s)) => self.points(pm, v, *s, &Frame::WORLD)?,
            };
            if cutting && matches!(through, Some((false, _))) {
                // Through everything on the line: start far back, run twice as far.
                // Far enough from every point to clear the whole body, wherever the point is.
                free_through = pm.body.as_ref().and_then(|b| b.bounds()).map_or(1000.0, |(lo, hi)| {
                    let far = pts.iter().map(|p| (p.x - lo.x).abs().max((p.x - hi.x).abs()).hypot((p.y - lo.y).abs().max((p.y - hi.y).abs())).hypot((p.z - lo.z).abs().max((p.z - hi.z).abs()))).fold(0.0, f64::max);
                    far + 2.0 * MARGIN
                });
            }
            frames = pts
                .into_iter()
                .map(|p| (Frame::new(p - dir * free_through, z, x_hint), &targets[0]))
                .collect();
        }
        if frames.is_empty() {
            return Err(Fail::D(Diag::error("E0504", "this feature has no placement", span)));
        }
        // `spin <angle>`: turn the feature about its own axis, counter-clockwise seen from
        // outside the face (or looking back down its `along` direction).
        if let Some((sv, ss)) = &spin {
            let a = match sv {
                Value::Num(a, None) => a.to_radians(),
                Value::Num(a, Some(d)) if *d == panda_lang::units::Dim::ANGLE => *a,
                other => return Err(Fail::D(Diag::error("E0539", format!("`spin` is an angle, got {}", other.describe()), *ss).fix("e.g. spin 45"))),
            };
            if matches!(sh.kind, ShapeKind::Pocket { .. }) {
                return Err(Fail::D(Diag::error("E0539", "a pocket follows its face and cannot be spun", *ss).fix("cut a box or rounded_box of the size you want, with `spin`")));
            }
            let (s_, c_) = a.sin_cos();
            for (fr, _) in frames.iter_mut() {
                *fr = Frame { origin: fr.origin, x: fr.x * c_ + fr.y * s_, y: fr.y * c_ - fr.x * s_, z: fr.z };
            }
        }
        // `tilt <angle> toward <direction>`: lean the feature's axis; its far end (the top of an
        // added shape, the bottom of a cut) moves towards the direction.
        let cutting_mode = matches!(mode, Mode::Cut | Mode::Intersect);
        let mut lean = 0.0;
        let mut lean_dirs: Vec<Vec3> = Vec::new();
        if let Some((tv, ts)) = &tilt {
            let theta = match tv {
                Value::Num(a, None) => a.to_radians(),
                Value::Num(a, Some(d)) if *d == panda_lang::units::Dim::ANGLE => *a,
                other => return Err(Fail::D(Diag::error("E0538", format!("`tilt` is an angle, got {}", other.describe()), *ts).fix("e.g. tilt 30 toward +x"))),
            };
            if !(theta > 0.0 && theta <= 75f64.to_radians()) {
                return Err(Fail::D(Diag::error("E0538", format!("`tilt` must be more than 0 and at most 75 degrees (got {})", trim(theta.to_degrees())), *ts)));
            }
            let Some((dv, ds)) = &toward else {
                return Err(Fail::D(Diag::error("E0538", "`tilt` needs a direction to lean in", *ts).fix("add `toward +x` (or -x, +y, -y, +z, -z)")));
            };
            let dir = match dv {
                Value::Dir(d) => {
                    let sign = if d.starts_with('-') { -1.0 } else { 1.0 };
                    match d.trim_start_matches(['+', '-']) {
                        "x" => Vec3::X * sign,
                        "y" => Vec3::Y * sign,
                        _ => Vec3::Z * sign,
                    }
                }
                other => return Err(Fail::D(Diag::error("E0538", format!("`toward` takes a direction like +x or -y, got {}", other.describe()), *ds))),
            };
            if matches!(sh.kind, ShapeKind::Cone { .. } | ShapeKind::Hole { .. } | ShapeKind::Revolve { .. } | ShapeKind::Pocket { .. }) {
                return Err(Fail::D(
                    Diag::warning("E0906", "tilted cones, countersinks, counterbores, revolves and pockets are not built yet", *ts)
                        .fix("tilt a plain hole, cylinder, box or slot; or leave out the tilt"),
                ));
            }
            for (fr, _) in frames.iter_mut() {
                let d = dir - fr.z * dir.dot(fr.z);
                if d.length() < 1e-6 {
                    let facing = world_dir_name(fr.z);
                    return Err(Fail::D(
                        Diag::error("E0538", format!("`toward` points straight out of the face it is placed on (that face faces {facing}), so it gives no way to lean"), *ds)
                            .fix(format!("pick a direction along the face, square to {facing}; note that a feature's `top` is its far end, the way it grew, which need not be up")),
                    ));
                }
                let d = d.normalized();
                lean_dirs.push(d);
                // Rotate the frame about the axis in the face square to d.
                let axis = fr.z.cross(d).normalized();
                let ang = if cutting_mode { -theta } else { theta };
                let rot = |v: Vec3| v * ang.cos() + axis.cross(v) * ang.sin() + axis * (axis.dot(v) * (1.0 - ang.cos()));
                *fr = Frame { origin: fr.origin, x: rot(fr.x), y: rot(fr.y), z: rot(fr.z) };
            }
            lean = theta.tan();
        }
        let _ = cutting_mode;

        // An outline placed `along` a level direction is drawn as seen from the side: its
        // second coordinate is up (+z) whichever way it runs. Where the frame would point it
        // down, extrude the same slab from its far end instead (the outline then reads upright).
        let upright = free && spin.is_none() && tilt.is_none() && matches!(sh.kind, ShapeKind::Prism(_));
        let flip_up = |fr: &Frame| upright && fr.y.dot(Vec3::Z) < -0.5;
        let flipped = |start: &Frame, len: f64| Frame { origin: start.origin + start.z * len, x: start.x, y: -start.y, z: -start.z };
        // Profile in each frame.
        let profile_for = |t: &Placed, fr: &Frame| -> R<(Profile, Frame)> {
            match &sh.kind {
                ShapeKind::Prism(p) => Ok((p.clone(), *fr)),
                ShapeKind::Component { .. } | ShapeKind::Fit { .. } | ShapeKind::Freeform(_) => Ok((comp_profile.clone().unwrap_or_else(|| Profile::circle(1.0, "side")), *fr)),
                // Revolved shapes build their own profile; this one only fixes the frame.
                ShapeKind::Cone { r0, .. } => Ok((Profile::circle(*r0, "side"), *fr)),
                ShapeKind::Hole { r, .. } => Ok((Profile::circle(*r, "bore"), *fr)),
                ShapeKind::Revolve { profile, .. } => Ok((profile.clone(), *fr)),
                ShapeKind::Ball { r } => Ok((Profile::circle(*r, "side"), *fr)),
                ShapeKind::Dome { a, .. } => Ok((Profile::circle(*a, "side"), *fr)),
                ShapeKind::Pocket { inset, r } => {
                    if on.is_none() {
                        return Err(Fail::D(Diag::error("E0505", "a pocket is cut into a face: add `on <face>`", span)));
                    }
                    let (w, d) = (t.hi.x - t.lo.x - 2.0 * inset, t.hi.y - t.lo.y - 2.0 * inset);
                    if w <= 0.0 || d <= 0.0 {
                        return Err(Fail::D(Diag::error("E0506", format!("inset {} leaves nothing of a {} x {} face", trim(*inset), trim(t.hi.x - t.lo.x), trim(t.hi.y - t.lo.y)), span)));
                    }
                    // A straight-sided face that is not an upright rectangle (a hexagon, an L,
                    // a triangle): its outline moved in by `inset`, corners mitred.
                    if let Some(pts) = &t.outline
                        && !(pts.len() == 4 && pts.iter().all(|p| ((p.x - t.lo.x).abs() < 1e-6 || (p.x - t.hi.x).abs() < 1e-6) && ((p.y - t.lo.y).abs() < 1e-6 || (p.y - t.hi.y).abs() < 1e-6)))
                    {
                        let inner = inset_outline(pts, *inset).ok_or_else(|| {
                            Fail::D(Diag::error("E0506", format!("inset {} leaves nothing of this face's outline (its narrowest part is under {} across)", trim(*inset), trim(2.0 * inset)), span))
                        })?;
                        let corners: Vec<(panda_geom::Vec2, f64)> = inner.iter().map(|&p| (p, *r)).collect();
                        let prof = panda_kernel::polygon(&corners).map_err(|e| Fail::D(Diag::error("E0506", format!("the pocket's outline: {e}"), span).fix("use a smaller `r` or `inset`")))?;
                        return Ok((prof, Frame { origin: t.frame.origin, ..*fr }));
                    }
                    let c = t.frame.to_world(v3((t.lo.x + t.hi.x) / 2.0, (t.lo.y + t.hi.y) / 2.0, 0.0));
                    // Follow the face's outline: a round face gets a round pocket, a face with
                    // rounded corners (told by its area) a pocket whose corners stay `inset`
                    // from them.
                    let (fw, fd) = (t.hi.x - t.lo.x, t.hi.y - t.lo.y);
                    let rel = |a: f64, b: f64| (a - b).abs() <= 1e-6 * b.abs().max(1.0);
                    if rel(fw, fd) && rel(t.area, std::f64::consts::PI * fw * fw / 4.0) {
                        return Ok((Profile::circle(w / 2.0, "side"), Frame { origin: c, ..*fr }));
                    }
                    let cut = fw * fd - t.area;
                    let rc = (cut / (4.0 - std::f64::consts::PI)).max(0.0).sqrt();
                    let corner = if cut > 1e-6 * fw * fd && rc <= fw.min(fd) / 2.0 + 1e-9 { (rc - inset).max(0.0) } else { 0.0 };
                    Ok((Profile::rounded_rect(w, d, r.max(corner).min(w / 2.0).min(d / 2.0)), Frame { origin: c, ..*fr }))
                }
            }
        };

        let cutting = matches!(mode, Mode::Cut | Mode::Intersect);
        // `draft <angle>`: the sides lean in going away from the face (out of an added shape,
        // into a cut), the outline as written at the face.
        let taper = match &draft {
            None => None,
            Some((v, ds)) => Some(crate::freeform::draft_taper(v, *ds, &sh.kind, frames.iter().any(|(f, _)| flip_up(f)))?),
        };
        let mut tools: Vec<Body> = Vec::new();
        let mut insts: Vec<Inst> = Vec::new();
        let multi = frames.len() > 1;
        let mut extra = String::new();
        for (k, (fr, t)) in frames.iter().enumerate() {
            let (profile, fr) = profile_for(t, fr)?;
            // On a round face the surface falls away from the tangent plane at the feature's
            // sides: added shapes start that much lower so they meet it, cutters stick out
            // that much further (the inside of a bore curves the other way).
            let ext = profile_extent(&profile);
            let sag = match &t.round {
                None => 0.0,
                Some(rp) => {
                    let r = rp.radius_at((fr.origin - rp.axis.origin).dot(rp.axis.z));
                    // As wide as the round face (a bar as thick as its post): start on the
                    // axis plane exactly; any lower would poke out of the far side.
                    if ext.x >= r - 1e-6 {
                        r
                    } else {
                        let w = ext.x;
                        r - (r * r - w * w).max(0.0).sqrt() + 1e-3
                    }
                }
            };
            // A tilted feature's end is no longer in the face: one side dips below it by up to
            // the profile's reach times tan(tilt). Extend the tool so it still meets the face.
            // Only the reach along the lean counts: a wide plate leaning back drops by its
            // thickness, not its width.
            let reach = match lean_dirs.get(k) {
                Some(d) => {
                    let dl = v2(fr.x.dot(*d), fr.y.dot(*d));
                    let dl = if dl.length() > 1e-9 { dl.normalized() } else { v2(1.0, 0.0) };
                    (ext.x * dl.x).abs() + (ext.y * dl.y).abs()
                }
                None => ext.length(),
            };
            let sag = sag + if lean > 0.0 { reach * lean + 1e-3 } else { 0.0 };
            let tool = if let Some(cb) = &comp {
                // Added: stands on the face, its +z out of it. Cut: sunk into the face, its +z
                // going in (turned over about its x axis).
                // A sweep or loft on a round face starts that much lower, so it meets it.
                let sunk = if matches!(sh.kind, ShapeKind::Freeform(_)) && t.round.is_some() && !cutting { Frame { origin: fr.origin - fr.z * sag, ..fr } } else { fr };
                if let ShapeKind::Freeform(spec) = &sh.kind
                    && let crate::freeform::Spec::Thread { d, pitch, len, real, size } = spec.as_ref()
                {
                    pm.threads.push(crate::checks::ThreadRec::new(name, size, *d, *pitch, *real, cutting, &fr, sh.h.unwrap_or(*len)));
                }
                cb.placed(&if cutting && !fit { fr.flipped() } else { sunk })
            } else if cutting {
                let revolved = matches!(sh.kind, ShapeKind::Revolve { .. } | ShapeKind::Ball { .. } | ShapeKind::Dome { .. });
                let depth = match through {
                    _ if revolved => 0.0,
                    Some((false, _)) if free => 2.0 * free_through,
                    Some((false, _)) => {
                        let b = pm.body.as_ref().and_then(|b| b.bounds());
                        b.map_or(1000.0, |(lo, hi)| (hi - lo).length() + 2.0 * MARGIN)
                    }
                    Some((true, ts)) => self.wall(pm, &fr, profile_extent(&profile), sag, ts)?,
                    None => sh.h.ok_or_else(|| {
                        Fail::D(Diag::error("E0507", "how deep? this cut has no depth", span).fix("add `depth: <length>` to the shape, or `through`"))
                    })?,
                };
                match turned(&sh.kind, true, depth, span)? {
                    Some((p, angle)) => revolve(&turn_start(&fr, &sh.kind), &p, angle, &RevolveNames::new(name)).map_err(|e| kernel(e, span))?,
                    None => {
                        let names = ExtrudeNames { feature: name, top: "opening", bottom: "floor" };
                        let (start, len) = if on.is_none() && !free {
                            // Not on a face: like an added shape, the cutter stands at its point
                            // and reaches up +z; `through` runs through everything up and down.
                            match through {
                                Some((false, _)) => (Frame { origin: fr.origin - fr.z * depth, ..fr }, 2.0 * depth),
                                _ => (fr, depth),
                            }
                        } else {
                            let margin = if free { 0.0 } else { MARGIN };
                            (Frame { origin: fr.origin - fr.z * depth, ..fr }, depth + margin + sag)
                        };
                        if flip_up(&fr) {
                            let names = ExtrudeNames { feature: name, top: "floor", bottom: "opening" };
                            extrude(&flipped(&start, len), &profile, len, &names).map_err(|e| kernel(e, span))?
                        } else {
                            match taper {
                                Some(t) => panda_kernel::extrude_drafted(&start, &profile, len, -t, (fr.origin - start.origin).dot(fr.z), &names),
                                None => extrude(&start, &profile, len, &names),
                            }
                            .map_err(|e| kernel(e, span))?
                        }
                    }
                }
            } else {
                let h = match (&up_to, sh.h) {
                    _ if matches!(sh.kind, ShapeKind::Revolve { .. } | ShapeKind::Dome { .. }) => 0.0,
                    // A first-feature ball stands on z = 0; elsewhere it is centred on its spot.
                    _ if let ShapeKind::Ball { r } = sh.kind => if matches!(mode, Mode::Base) || pm.body.is_none() { r } else { 0.0 },
                    (Some((v, s)), _) => {
                        let target = self.faces(pm, v, *s)?;
                        let tp = target[0].frame;
                        let h = (tp.origin - fr.origin).dot(fr.z);
                        if h <= 0.0 {
                            return Err(Fail::D(Diag::error("E0508", format!("`up_to` face is {} mm below the start", trim(-h)), *s).fix("pick a face above the one this feature is on")));
                        }
                        h
                    }
                    (None, Some(h)) => h,
                    (None, None) => {
                        return Err(Fail::D(Diag::error("E0509", "how tall? this shape has no height", span).fix("add `h: <length>` to the shape, or `up_to <face>`")));
                    }
                };
                match turned(&sh.kind, false, h, span)? {
                    Some((p, angle)) => revolve(&turn_start(&fr, &sh.kind), &p, angle, &RevolveNames::new(name)).map_err(|e| kernel(e, span))?,
                    None => {
                        let start = Frame { origin: fr.origin - fr.z * sag, ..fr };
                        if flip_up(&fr) {
                            let names = ExtrudeNames { feature: name, top: "bottom", bottom: "top" };
                            extrude(&flipped(&start, h + sag), &profile, h + sag, &names).map_err(|e| kernel(e, span))?
                        } else {
                            match taper {
                                Some(t) => panda_kernel::extrude_drafted(&start, &profile, h + sag, t, sag, &ExtrudeNames::new(name)),
                                None => extrude(&start, &profile, h + sag, &ExtrudeNames::new(name)),
                            }
                            .map_err(|e| kernel(e, span))?
                        }
                    }
                }
            };
            let mut tool = tool;
            world_sides(&mut tool, cutting);
            if multi {
                for face in &mut tool.faces {
                    face.tag.instance = k as u32 + 1;
                }
            }
            let mut inst = instance(&tool, fr, cutting, if multi { k as u32 + 1 } else { 0 });
            if t.round.is_none() && on.is_some() {
                inst.entry = (fr.origin, t.frame.z * if fr.z.dot(t.frame.z) < 0.0 { -1.0 } else { 1.0 });
            }
            insts.push(inst);
            tools.push(tool);
        }
        if multi {
            extra = format!(" x{}", frames.len());
        }

        // `mirror x` (or `[x, y]`, or a flat face): each plane adds the mirror image of every
        // copy so far. Axis planes go through the middle of the part's first shape.
        if let Some((mv, ms)) = &mirror {
            let mid = pm.features.first().and_then(|f| f.extent).map_or(Vec3::ZERO, |(lo, hi)| (lo + hi) * 0.5);
            let mut planes: Vec<panda_geom::frame::Mirror> = Vec::new();
            let items: Vec<&Value> = match mv {
                Value::List(xs) => xs.iter().collect(),
                v => vec![v],
            };
            for it in items {
                match it {
                    Value::Dir(d) => {
                        let n = match d.trim_start_matches(['+', '-']) {
                            "x" => Vec3::X,
                            "y" => Vec3::Y,
                            _ => Vec3::Z,
                        };
                        planes.push(panda_geom::frame::Mirror::new(if pm.features.is_empty() { Vec3::ZERO } else { mid }, n));
                    }
                    Value::Faces(..) => {
                        let fs = self.faces(pm, it, *ms)?;
                        planes.push(panda_geom::frame::Mirror::new(fs[0].frame.origin, fs[0].frame.z));
                    }
                    other => {
                        return Err(Fail::D(
                            Diag::error("E0542", format!("`mirror` takes x, y or z (the plane through the middle of the part across that axis), a list like [x, y], or a flat face; got {}", other.describe()), *ms)
                                .fix("e.g. `mirror x` for a copy on the other side of the part"),
                        ));
                    }
                }
            }
            for m in &planes {
                let n = tools.len();
                for k in 0..n {
                    let mt = tools[k].mirrored(m);
                    let mf = m.frame(&frames[k].0);
                    let mut inst = instance(&mt, mf, cutting, 0);
                    inst.entry = (m.point(insts[k].entry.0), m.dir(insts[k].entry.1));
                    insts.push(inst);
                    frames.push((mf, frames[k].1));
                    tools.push(mt);
                }
            }
            for (k, (t, i)) in tools.iter_mut().zip(insts.iter_mut()).enumerate() {
                for face in &mut t.faces {
                    face.tag.instance = k as u32 + 1;
                }
                i.number = k as u32 + 1;
            }
            extra = format!(" x{}{}", tools.len(), if planes.len() == 1 { ", mirrored" } else { "" });
        }
        // Copies on the very same spot: usually points given once for a placement on several faces.
        if frames.len() > 1 {
            let same = |a: &Frame, b: &Frame| (a.origin - b.origin).length() < 1e-6 && a.z.dot(b.z) > 1.0 - 1e-9;
            let dup: Vec<usize> = (1..frames.len()).filter(|&i| (0..i).any(|j| same(&frames[i].0, &frames[j].0))).map(|i| i + 1).collect();
            if !dup.is_empty() {
                let list = dup.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(", ");
                self.diags.push(
                    Diag::warning("W0515", format!("copies {list} of `{name}` sit exactly on earlier copies: {} of the x{} are real", frames.len() - dup.len(), frames.len()), span)
                        .path(format!("{}.{name}", pm.name))
                        .fix("points you write are used on every face the feature is placed on; to put one at the middle of each face leave out `at`, or write a feature per face"),
                );
            }
        }
        // Combine tools, then apply to the body.
        let mut tool = tools.remove(0);
        for t in tools {
            tool = boolean(&tool, &t, BoolOp::Union).map_err(|e| kernel(e, span))?;
        }
        // Where it lands: the tool's box, clipped to the part for cuts.
        pm.last_extent = tool.bounds().map(|(lo, hi)| match (cutting, pm.body.as_ref().and_then(|b| b.bounds())) {
            (true, Some((blo, bhi))) => (lo.max(blo), hi.min(bhi)),
            _ => (lo, hi),
        });
        let known = pm.features.iter().rev().find(|f| matches!(f.status, Status::Ok)).and_then(|f| f.volume);
        let before = pm.body.as_ref().map(|b| (known.unwrap_or_else(|| mass_props(b).volume), b.shells.len()));
        let new_body = match (mode, pm.body.take()) {
            (Mode::Base, _) | (_, None) => tool,
            (m, Some(body)) => {
                let op = match m {
                    Mode::Add => BoolOp::Union,
                    Mode::Cut => BoolOp::Subtract,
                    _ => BoolOp::Intersect,
                };
                match boolean(&body, &tool, op) {
                    Ok(b) => b,
                    Err(e) => {
                        pm.body = Some(body);
                        return Err(kernel(e, span));
                    }
                }
            }
        };
        if let Some((v0, shells0)) = before {
            let v1 = mass_props(&new_body).volume;
            pm.last_volume = Some(v1);
            if (v1 - v0).abs() < 1e-9 * v0.abs().max(1.0) {
                self.diags.push(
                    Diag::warning("W0510", format!("`{name}` does not change the part"), span)
                        .path(format!("{}.{name}", pm.name))
                        .fix(if cutting { "the cutter misses the body: check `on`/`at` and the depth" } else { "the added shape lies inside the body" }),
                );
            } else if new_body.shells.len() > shells0 && !cutting && !pm.reference {
                self.diags.push(
                    Diag::warning("W0511", format!("`{name}` is not connected to the rest of the part"), span)
                        .path(format!("{}.{name}", pm.name))
                        .fix("place it on a face of the part (`on …`), or check its position"),
                );
            }
        }
        // A blind cut that also opens through some other face (a hole running out of the
        // end of a block, a slot breaking into a cavity) is often a mistake: say which.
        let mut breaks: Vec<String> = Vec::new();
        if matches!(mode, Mode::Cut) && on.is_some() && through.is_none() {
            let starts: Vec<Vec3> = frames.iter().map(|(f, _)| f.origin).collect();
            let b = &new_body;
            for (fi, f) in b.faces.iter().enumerate() {
                if f.tag.feature != name {
                    continue;
                }
                for l in &f.loops {
                    for c in &b.loops[l.ix()].coedges {
                        let e = b.coedges[c.ix()].edge;
                        for g in b.edge_faces(e) {
                            if g.ix() == fi {
                                continue;
                            }
                            let gf = &b.faces[g.ix()];
                            if gf.tag.feature == name {
                                continue;
                            }
                            // The face it was cut into holds the start point of some instance.
                            let entry = starts.iter().any(|p| b.surface_of(g).implicit(*p).is_some_and(|(v, gr)| v.abs() <= 1e-6 * gr.length().max(1.0)));
                            let label = gf.tag.to_string();
                            if !entry && !breaks.contains(&label) {
                                breaks.push(label);
                            }
                        }
                    }
                }
            }
        }
        // A pocket is its face's outline taken straight down: on a body whose sides lean in
        // (a cone, a dome, a chamfered or filleted rim) it runs out through them.
        if matches!(sh.kind, ShapeKind::Pocket { .. }) && !breaks.is_empty() {
            self.diags.push(
                Diag::warning("W0523", format!("pocket `{name}` breaks out through {}: a pocket goes straight down from its face's outline, so where the sides lean in it cuts through them", breaks.join(", ")), span)
                    .path(format!("{}.{name}", pm.name))
                    .fix("to hollow a body following its sides (a tapered cup, a dome), use `shell <open face> <wall>` instead; or use a larger `inset`, or a shallower `depth`"),
            );
        }
        // Copies of a cut that removed nothing left no faces in the part (copies sitting on
        // other copies are reported on their own, W0515).
        if matches!(mode, Mode::Cut) && frames.len() > 1 && before.is_some() {
            let same = |a: &Frame, b: &Frame| (a.origin - b.origin).length() < 1e-6 && a.z.dot(b.z) > 1.0 - 1e-9;
            let missed: Vec<usize> = (0..frames.len())
                .filter(|&k| !(0..k).any(|j| same(&frames[k].0, &frames[j].0)))
                .filter(|&k| !new_body.faces.iter().any(|f| f.tag.feature == name && f.tag.instance == k as u32 + 1))
                .map(|k| k + 1)
                .collect();
            if !missed.is_empty() && missed.len() < frames.len() {
                let list = missed.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(", ");
                // Say where the missed copies went in, and which way they faced: a face named
                // `top` on a block laid sideways faces sideways, a common reason to miss.
                let at: Vec<String> = missed
                    .iter()
                    .take(3)
                    .map(|&k| {
                        let f = &frames[k - 1].0;
                        format!("copy {k} at ({}, {}, {}) going in toward {}", trim(f.origin.x), trim(f.origin.y), trim(f.origin.z), lean_name(-f.z))
                    })
                    .collect();
                self.diags.push(
                    Diag::warning("W0514", format!("{} of the {} copies of `{name}` cut nothing ({}): they are in the air", missed.len(), frames.len(), at.join("; ")), span)
                        .path(format!("{}.{name}", pm.name))
                        .fix(&format!("check the face and the points: copy {list} starts off the body or goes in the wrong way. Name a face by the way it faces if unsure (`block.facing(+z)`), or move or drop those points")),
                );
            }
        }
        // Where it landed: the faces it left in the part (exact for flat, cylindrical and
        // conical faces), else the cutter's box clipped to the part.
        if let Some((mut lo, mut hi)) = feature_extent(&new_body, name) {
            // A cut that left a single flat face is flat in one axis: say how far it reached
            // there from the cutter's box.
            if let Some((tlo, thi)) = pm.last_extent {
                for i in 0..3 {
                    if hi[i] - lo[i] < 1e-6 {
                        lo = v3(if i == 0 { tlo.x } else { lo.x }, if i == 1 { tlo.y } else { lo.y }, if i == 2 { tlo.z } else { lo.z });
                        hi = v3(if i == 0 { thi.x } else { hi.x }, if i == 1 { thi.y } else { hi.y }, if i == 2 { thi.z } else { hi.z });
                    }
                }
            }
            pm.last_extent = Some((lo, hi));
        }
        // An added shape placed by coordinates (not on a face) that stops just short of
        // another feature: usually an off-by-half in a hand-worked coordinate (a brace 1.5 mm
        // off the plate it should hold). Said with what it does touch.
        let mut joins = String::new();
        if matches!(mode, Mode::Add) && on.is_none() && before.is_some() && !pm.reference {
            const NEAR: f64 = 3.0;
            let g = crate::feature_gaps(&new_body, name, &pm.added, NEAR);
            let touches: Vec<&str> = g.iter().filter(|(_, d, _)| *d < 0.03).map(|(n, _, _)| n.as_str()).collect();
            // Only gaps of air: across a wall the nearest face of another feature is its far
            // side, and that is not a miss. The gap's midpoint is outside the material then.
            let dir = v3(0.31, 0.52, 0.795).normalized();
            let solid = |p: Vec3| ray_hits(&new_body, p, dir).len() % 2 == 1;
            let near: Vec<&(String, f64, Vec3)> = g.iter().filter(|(_, d, p)| *d >= 0.03 && !solid(*p)).collect();
            if !near.is_empty() {
                let list: Vec<String> = near.iter().map(|(n, d, p)| format!("{} mm short of `{n}` near ({}, {}, {})", trim((d * 100.0).round() / 100.0), trim((p.x * 10.0).round() / 10.0), trim((p.y * 10.0).round() / 10.0), trim((p.z * 10.0).round() / 10.0))).collect();
                let t = if touches.is_empty() { String::new() } else { format!("touches `{}`; ", touches.join("`, `")) };
                joins = format!(", {t}{}", list.join(", "));
                self.diags.push(
                    Diag::warning("W0526", format!("`{name}` stops {} without touching it", list.join(", ")), span)
                        .path(format!("{}.{name}", pm.name))
                        .fix("if it should join there, close the gap: check the coordinates against the digest's [x … y … z …] ranges (a part's first feature is centred on 0), or place it `on` that feature's face"),
                );
            }
        }
        if matches!(mode, Mode::Base | Mode::Add) {
            pm.added.push(name.to_string());
        }
        // A countersink or counterbore deeper than the material: the head goes through and
        // has nothing to clamp on. Then its seat (the counterbore's floor, the bore below a
        // countersink) is not in the part.
        if matches!(mode, Mode::Cut)
            && let ShapeKind::Hole { r, head } = &sh.kind
        {
            let (seat, deep, rh) = match *head {
                Head::Cbore { r: rc, depth } => ("seat", depth, rc),
                Head::Csk { r: rc } => ("bore", rc - r, rc),
            };
            let missing: Vec<usize> = (0..frames.len())
                .filter(|&k| {
                    let inst = if frames.len() > 1 { k as u32 + 1 } else { 0 };
                    !new_body.faces.iter().any(|f| f.tag.feature == name && f.tag.role == seat && f.tag.instance == inst)
                })
                .collect();
            if let Some(&k) = missing.first() {
                let fr = frames[k].0;
                // Just outside the head: the plate it was cut through.
                let o = fr.origin + fr.x * (rh + 0.5) + fr.z * 1e-3;
                let th = ray_hits(&new_body, o, -fr.z).into_iter().map(|(t, _)| t).filter(|t| *t > 2e-3).fold(f64::INFINITY, f64::min);
                let _ = r;
                let thick = if th.is_finite() { format!(" the material there is {} mm thick, and", trim((th * 100.0).round() / 100.0)) } else { String::new() };
                let what = if seat == "seat" { "counterbore" } else { "countersink" };
                self.diags.push(
                    Diag::warning("W0528", format!("the {what} of `{name}` goes right through ({} of {} holes):{thick} the {what} is {} deep, so the screw head has nothing to sit on", missing.len(), frames.len(), trim((deep * 100.0).round() / 100.0)), span)
                        .path(format!("{}.{name}", pm.name))
                        .fix("make the material under the head thicker (a lid 2 mm thicker than the head's depth, or a boss under each hole), or use a pan-head screw in a plain clearance hole"),
                );
            }
        }
        // A hole too near an edge or another hole: the web left would crack.
        if matches!(mode, Mode::Cut) && sh.desc.starts_with("hole") && sh.desc.contains("(M") && !pm.reference
            && let Some((d, p)) = crate::web_around(&new_body, name, frames[0].0.z, 1.0)
        {
            self.diags.push(
                Diag::warning("W0527", format!("only {} mm of material is left around screw hole `{name}` (to the part's edge or another hole), near ({}, {}, {})", trim((d * 100.0).round() / 100.0), trim((p.x * 10.0).round() / 10.0), trim((p.y * 10.0).round() / 10.0), trim((p.z * 10.0).round() / 10.0)), span)
                    .path(format!("{}.{name}", pm.name))
                    .fix("that thin a web cracks when a screw is tightened or the part is knocked: leave 2 mm or more (a larger pad or boss, or move the hole)"),
            );
        }
        // An opening through a wall: what stands close behind it inside (a post in front of
        // a port, a rib across a vent). Looked for along the opening's axis, across its middle.
        let mut behind = String::new();
        if matches!(mode, Mode::Cut) && matches!(through, Some((true, _))) && !free {
            let mut near: Option<(f64, String)> = None;
            for (fr, t) in &frames {
                let Ok((profile, pf)) = profile_for(t, fr) else { continue };
                let e = profile_extent(&profile);
                for (sx, sy) in [(0.0, 0.0), (0.7, 0.0), (-0.7, 0.0), (0.0, 0.7), (0.0, -0.7)] {
                    let o = pf.origin + pf.x * (e.x * sx) + pf.y * (e.y * sy) + pf.z * 1e-3;
                    for (d, f) in ray_hits(&new_body, o, -pf.z) {
                        let feat = &new_body.faces[f.ix()].tag.feature;
                        if d > 0.01 && d < 15.0 && feat != name && near.as_ref().is_none_or(|(n, _)| d < *n) {
                            near = Some((d, feat.clone()));
                        }
                    }
                }
            }
            if let Some((d, f)) = near {
                behind = format!(", `{f}` is {} mm in from the outside, behind the opening", trim((d * 10.0).round() / 10.0));
            }
        }
        pm.body = Some(new_body);
        // Screws pass through clearance, countersunk and counterbored holes: remember where.
        if matches!(mode, Mode::Cut)
            && let Some(i) = sh.desc.find("(M")
        {
            let spec = &sh.desc[i + 1..];
            let size: String = spec.chars().take_while(|c| !c.is_whitespace() && *c != ')' && *c != ',').collect();
            let passes = ["clearance", "countersunk", "counterbore"].iter().any(|w| spec.split(')').next().unwrap_or("").contains(w));
            if passes && let Ok(d) = size[1..].parse::<f64>() {
                pm.screws.push((name.to_string(), size, d, frames.iter().map(|(f, _)| *f).collect()));
            }
        }
        pm.feats.push(FeatInfo { name: name.to_string(), instances: insts });
        let placed: Vec<String> = clauses
            .iter()
            .filter(|c| c.kw.name != "at" || !multi)
            .map(|c| match &c.value {
                Some(v) => {
                    let text = crate::expr::render(v);
                    // Say which way the face points when its name does not: `front.top`
                    // of a block laid along -y faces -y, and that is where the feature goes.
                    let mut facing = String::new();
                    if c.kw.name == "on" {
                        let mut dirs: Vec<String> = Vec::new();
                        for (_, t) in &frames {
                            if t.round.is_none() && t.area > 0.0 {
                                let d = lean_name(t.frame.z);
                                if !dirs.contains(&d) {
                                    dirs.push(d);
                                }
                            }
                        }
                        let expected = |d: &str| {
                            let named = text.contains(&format!("({d})"));
                            let up = d == "+z" && (text.contains("top") || text.contains("floor") || text.contains("opening"));
                            let down = d == "-z" && text.contains("bottom");
                            named || up || down
                        };
                        if !dirs.is_empty() && !dirs.iter().all(|d| expected(d)) {
                            facing = format!(" (facing {})", dirs.join(", "));
                        }
                    }
                    format!("{} {text}{facing}", c.kw.name)
                }
                None => c.kw.name.clone(),
            })
            .collect();
        let placed = if placed.is_empty() { String::new() } else { format!(" {}", placed.join(" ")) };
        let breaks = if breaks.is_empty() { String::new() } else { format!(", also opens through {}", breaks.join(", ")) };
        // Which way a countersunk or counterbored hole takes its screw: the head side.
        let mut heads = String::new();
        if let ShapeKind::Hole { head: Head::Csk { .. } | Head::Cbore { .. }, .. } = sh.kind {
            let mut dirs: Vec<String> = Vec::new();
            for (f, _) in &frames {
                let d = lean_name(f.z);
                if !dirs.contains(&d) {
                    dirs.push(d);
                }
            }
            heads = format!(", screw heads on the {} side, screws pointing {}", dirs.join(" / "), dirs.iter().map(|d| lean_name(-dir_of(d))).collect::<Vec<_>>().join(" / "));
        }
        let drafted = draft.as_ref().and(taper).map(|t| format!(", draft {}°", trim(t.atan().to_degrees()))).unwrap_or_default();
        Ok(format!("{placed}{extra}{drafted}{breaks}{heads}{behind}{joins}"))
    }

    /// `fillet <edges> <size>` / `chamfer <edges> <size>`.
    #[allow(clippy::too_many_arguments)]
    fn dress(&mut self, pm: &mut PartModel, name: &str, kind: &str, edges: &panda_lang::ast::Expr, size: &panda_lang::ast::Expr, clauses: &[Clause], span: Span) -> R<String> {
        if let Some(c) = clauses.first() {
            return Err(Fail::D(Diag::error("E0530", format!("`{kind}` takes no `{}`", c.kw.name), c.kw.span).fix(format!("write `{name} = {kind} <edges> <size>`"))));
        }
        // `lo..hi`: from lo to hi along the edges.
        let (size_lo, size_hi) = match &size.kind {
            panda_lang::ast::ExprKind::Range { lo, hi } => {
                let a = as_len(&self.eval(lo, Some(pm), false)?, lo.span)?;
                let z = as_len(&self.eval(hi, Some(pm), false)?, hi.span)?;
                if matches!(&edges.kind, panda_lang::ast::ExprKind::Name(n) if n == "outside") {
                    return Err(Fail::D(
                        Diag::error("E0543", format!("`{kind} outside` takes one size, not a range"), size.span)
                            .fix(format!("give one size (`{kind} outside {}`), or pick the edges to vary along (`{kind} body.top.edges(along: x) {}..{}`)", trim(a.max(z)), trim(a), trim(z))),
                    ));
                }
                (a, z)
            }
            _ => {
                let v = as_len(&self.eval(size, Some(pm), false)?, size.span)?;
                (v, v)
            }
        };
        let size_mm = size_lo.max(size_hi);
        if kind == "shell" {
            return self.shell(pm, name, edges, size_mm, span);
        }
        if matches!(&edges.kind, panda_lang::ast::ExprKind::Name(n) if n == "outside") {
            return self.round_outside(pm, name, kind, size_mm, span);
        }
        let ev = self.eval(edges, Some(pm), false)?;
        let mut sels: Vec<EdgeSel> = Vec::new();
        let sels_ref = &mut sels;
        flatten_edges(ev, edges.span, sels_ref)?;
        let shown: Vec<String> = sels.iter().map(show_sel).collect();
        let body = pm.body.as_ref().ok_or_else(|| Fail::D(Diag::error("E0531", format!("there is no body to {kind} yet"), span)))?;
        for sel in &mut sels {
            let mut planes = Vec::new();
            for fs in sel.a.iter_mut().chain(sel.b.iter_mut().flatten()) {
                self.check_roles(pm, fs, edges.span)?;
                // A face outside the part (a cut's `opening`, an added feature's `bottom`)
                // stands for its rim: the feature's edges in the face it was placed on.
                let Some(roles) = &fs.roles else { continue };
                if roles.iter().all(|r| r == "opening" || r == "bottom")
                    && !roles.iter().any(|r| body.has_tag(&Tag { feature: fs.feature.clone(), role: r.clone(), instance: 0 }) || body.has_tag(&Tag { feature: fs.feature.clone(), role: r.clone(), instance: 1 }))
                {
                    let fi = pm.feats.iter().find(|f| f.name == fs.feature).expect("resolved feature");
                    planes.extend(fi.instances.iter().map(|i| i.entry));
                    fs.roles = None;
                }
            }
            sel.planes = planes;
        }
        let ids = select_edges(body, &sels);
        if ids.is_empty() {
            return Err(Fail::D(
                Diag::error("E0532", format!("`{}` matches no sharp edges of the part", shown.join(", ")), edges.span)
                    .fix("the faces may not meet, may meet smoothly, or a later feature removed them; `body.top.edges` selects a face's edges, `edges(a, b)` where two meet"),
            ));
        }
        // Which features the chosen edges run along: a face's edges include the rims of holes
        // and slots later cut into it, which is easy to miss.
        let mine: Vec<&str> = sels.iter().flat_map(|s| s.a.iter().chain(s.b.iter().flatten())).map(|f| f.feature.as_str()).collect();
        let mut groups: Vec<(String, usize)> = Vec::new();
        for &id in &ids {
            let fs = body.edge_faces(id);
            let feats: Vec<&str> = fs.iter().map(|f| body.faces[f.ix()].tag.feature.as_str()).collect();
            let other = feats.iter().find(|f| !mine.contains(f)).or(feats.last()).copied().unwrap_or("?").to_string();
            match groups.iter_mut().find(|(g, _)| *g == other) {
                Some(g) => g.1 += 1,
                None => groups.push((other, 1)),
            }
        }
        let breakdown = if groups.len() > 1 {
            format!(" ({})", groups.iter().map(|(g, n)| format!("{n} along `{g}`")).collect::<Vec<_>>().join(", "))
        } else {
            String::new()
        };
        // Features whose faces the chosen edges lie between: a blend meeting one of these is a
        // thin wall, not something in its way.
        let mut adjacent: Vec<&str> = mine.clone();
        for &id in &ids {
            for f in body.edge_faces(id) {
                let feat = body.faces[f.ix()].tag.feature.as_str();
                if !adjacent.contains(&feat) {
                    adjacent.push(feat);
                }
            }
        }
        let k = if kind == "fillet" { BlendKind::Fillet } else { BlendKind::Chamfer };
        let new_body = blend_sized(body, &ids, k, Size { start: size_lo, end: size_hi }, name).map_err(|e| {
            if e.message.contains("not built yet") {
                // Not built: the part lacks something asked for, so it counts as an error.
                let mut d = Diag::error("E0904", e.message, edges.span);
                if let Some(h) = e.hint {
                    d = d.fix(h);
                }
                Fail::D(d)
            } else if e.message.contains("zero thickness")
                && let Some(other) = point_in(&e.message).and_then(|q| feature_near(body, q, 2.0 * size_mm, &mine))
            {
                // Two blends (or a blend and another feature) meet in a gap narrower than the
                // blend needs: a thin wall, or a boss close to a wall.
                Fail::D(Diag::error("E0520", readable_points(&e.message), span).fix(format!(
                    "there, `{}` and `{other}` are less than {} mm apart (twice the {kind}), so the {kind} has no room: use a {kind} under half that gap, leave out the edges along `{other}` (`edges(face, feature)` picks edges between two features), or {kind} before `{other}` is made",
                    mine.first().copied().unwrap_or("the part"),
                    trim(2.0 * size_mm)
                )))
            } else if e.message.contains("zero thickness") {
                // Blends on both sides of a thin wall (or rib) meet in the middle.
                let fix = format!(
                    "a wall or rib there is no more than twice the {kind} ({} mm) thick, so the {kind}s on its two sides meet: use a {kind} under half the wall's thickness, or {kind} only the outer edges",
                    trim(size_mm)
                );
                Fail::D(Diag::error("E0520", e.message, span).fix(fix))
            } else if let Some(other) = e.message.strip_prefix("could not rebuild face ").and_then(|r| r.split(['.', ':']).next()).filter(|f| !adjacent.contains(f)) {
                // The blend runs into another feature's face: say so, rather than "smaller".
                let other = other.to_string();
                let mut d = Diag::error("E0520", readable_points(&e.message), span);
                d = d.fix(format!(
                    "the {kind} runs into `{other}` there: {kind} before adding `{other}`, leave out the edges next to it (`edges(face, feature)` picks them), or move `{other}` clear of the edge"
                ));
                Fail::D(d)
            } else {
                kernel(e, span)
            }
        })?;
        // The new faces, as targets for later features.
        let mut faces: Vec<(String, Option<FacePlace>)> = Vec::new();
        for (i, f) in new_body.faces.iter().enumerate() {
            if f.tag.feature == name && !faces.iter().any(|(r, _)| *r == f.tag.role) {
                faces.push((f.tag.role.clone(), face_place(&new_body, FaceId(i as u32))));
            }
        }
        let centroid = mass_props(&new_body).centroid;
        pm.body = Some(new_body);
        pm.feats.push(FeatInfo { name: name.to_string(), instances: vec![Inst { frame: Frame::WORLD, faces, centroid, number: 0, entry: (Vec3::ZERO, Vec3::Z) }] });
        let n = ids.len();
        let shown_size = if size_lo == size_hi { trim(size_mm) } else { format!("{}..{}", trim(size_lo), trim(size_hi)) };
        Ok(format!("{kind} {shown_size} on {n} edge{}{breakdown}", if n == 1 { "" } else { "s" }))
    }

    /// Build a component for these arguments (once; later uses reuse the body), in its own
    /// frame. Its faces are renamed for the feature using it: the faces of the component's first
    /// feature keep their names (`posts.top`), the others are prefixed by the inner feature
    /// (`posts.bore.bore`; `posts.bore` names them all).
    fn component_body(&mut self, cn: &str, args: &[(String, Value)], feature: &str, span: Span) -> R<Body> {
        let key = format!("{cn}{args:?}");
        let built = match self.comp_cache.get(&key) {
            Some(r) => r.clone(),
            None => {
                if self.building.iter().any(|b| b == cn) {
                    return Err(Fail::D(Diag::error("E0561", format!("component `{cn}` uses itself"), span)));
                }
                let c = self.components.get(cn).cloned().expect("dispatched only for components");
                let saved = self.vars.clone();
                for (p, def) in &c.params {
                    let v = match args.iter().find(|(k, _)| *k == p.name) {
                        Some((_, v)) => v.clone(),
                        None => match def {
                            Some(e) => self.eval(e, None, true)?,
                            None => unreachable!("checked when called"),
                        },
                    };
                    self.vars.insert(p.name.clone(), v);
                }
                self.building.push(cn.to_string());
                let n0 = self.diags.len();
                let errs0 = self.diags.iter().filter(|d| d.severity == panda_lang::diag::Severity::Error).count();
                let part = Part { name: c.name.clone(), modifiers: Vec::new(), features: c.features.clone(), span: c.span };
                let pm = self.part(&part);
                self.building.pop();
                self.vars = saved;
                let errs = self.diags.iter().filter(|d| d.severity == panda_lang::diag::Severity::Error).count() - errs0;
                // From another file: its spans are in that file. Say it once, at the `use` line.
                if let Some((file, text, at)) = self.comp_origin.get(cn).cloned() {
                    let new = self.diags.split_off(n0);
                    if let Some(d) = new.iter().find(|d| d.severity == panda_lang::diag::Severity::Error) {
                        let line = text[..(d.span.start as usize).min(text.len())].matches('\n').count() + 1;
                        let mut e = Diag::error("E0563", format!("component `{cn}` from `{file}` failed at its line {line}: {}", d.message), at);
                        if let Some(f) = &d.fix {
                            e = e.fix(f.clone());
                        }
                        self.diags.push(e);
                    }
                }
                let r = match pm.body {
                    Some(mut b) if errs == 0 && pm.failed.is_empty() => {
                        let first = c.features.first().map(|f| f.name.name.clone()).unwrap_or_default();
                        let rename = |t: &mut Tag| {
                            if t.feature != first {
                                t.role = format!("{}.{}", t.feature, t.role);
                            }
                            t.instance = 0;
                        };
                        for f in &mut b.faces {
                            rename(&mut f.tag);
                            for m in &mut f.merged {
                                rename(m);
                            }
                        }
                        Ok(b)
                    }
                    _ if self.comp_origin.contains_key(cn) => Err(format!("component `{cn}` did not build: the error is shown at the `use` line")),
                    _ => Err(format!("component `{cn}` did not build: its errors are shown on its own lines")),
                };
                self.comp_cache.insert(key, r.clone());
                r
            }
        };
        built
            .map(|mut b| {
                for f in &mut b.faces {
                    f.tag.feature = feature.to_string();
                    for m in &mut f.merged {
                        m.feature = feature.to_string();
                    }
                }
                b
            })
            .map_err(|m| Fail::D(Diag::error("E0562", m, span)))
    }

    /// `fillet outside <size>`: every sharp outside edge of the part but hole rims, in whatever
    /// order builds. All at once first; then the upright edges before the rest (a rounded
    /// outline needs its corners rounded first); then each connected group of edges on its
    /// own, leaving sharp only the groups the kernel cannot round, and saying where and why.
    fn round_outside(&mut self, pm: &mut PartModel, name: &str, kind: &str, size: f64, span: Span) -> R<String> {
        let body0 = pm.body.clone().ok_or_else(|| Fail::D(Diag::error("E0531", format!("there is no body to {kind} yet"), span)))?;
        let k = if kind == "fillet" { BlendKind::Fillet } else { BlendKind::Chamfer };
        // Holes keep sharp rims: a screw seats on them, a pin slides in them.
        let holes: Vec<String> = pm.features.iter().filter(|f| f.summary.starts_with("hole")).map(|f| f.name.clone()).collect();
        let mid = |b: &Body, e: EdgeId| {
            let ed = &b.edges[e.ix()];
            ed.curve.eval((ed.t0 + ed.t1) / 2.0)
        };
        // Edges that could not be rounded, by a point on them: ids change with every blend.
        let mut skipped: Vec<(Vec3, String)> = Vec::new();
        let cands = |b: &Body, skipped: &[(Vec3, String)]| -> Vec<EdgeId> {
            (0..b.edges.len() as u32)
                .map(EdgeId)
                .filter(|&e| panda_kernel::edge_is_sharp_outside(b, e))
                .filter(|&e| !b.edge_faces(e).iter().any(|f| holes.contains(&b.faces[f.ix()].tag.feature)))
                .filter(|&e| {
                    let ed = &b.edges[e.ix()];
                    !skipped.iter().any(|(p, _)| ed.curve.eval(ed.curve.project(*p)).distance(*p) < 1e-4 && {
                        let t = ed.curve.project(*p);
                        let (a, z) = if ed.t0 < ed.t1 { (ed.t0, ed.t1) } else { (ed.t1, ed.t0) };
                        t >= a - 1e-6 && t <= z + 1e-6
                    })
                })
                .collect()
        };
        let all = cands(&body0, &skipped);
        if all.is_empty() {
            return Err(Fail::D(Diag::error("E0532", "the part has no sharp outside edges to round", span)));
        }
        let total = all.len();
        let dbg = std::env::var_os("PANDA_DEBUG_ROUND").is_some();
        let upright = |b: &Body, e: EdgeId| matches!(b.edges[e.ix()].curve, panda_geom::Curve::Line { dir, .. } if dir.normalized().z.abs() > 1.0 - 1e-6);
        // Edges joined end to end with `seed` among `pool`: one outline or rim.
        let _group_of = |b: &Body, pool: &[EdgeId], seed: &[EdgeId]| -> Vec<EdgeId> {
            let mut g: Vec<EdgeId> = seed.to_vec();
            let mut grew = true;
            while grew {
                grew = false;
                for &e in pool {
                    if g.contains(&e) {
                        continue;
                    }
                    let ed = &b.edges[e.ix()];
                    if g.iter().any(|x| {
                        let xd = &b.edges[x.ix()];
                        [xd.start, xd.end].iter().any(|v| *v == ed.start || *v == ed.end)
                    }) {
                        g.push(e);
                        grew = true;
                    }
                }
            }
            g
        };
        // Which candidate edges a kernel error is about: by the faces it names, or the point.
        let locate = |b: &Body, pool: &[EdgeId], msg: &str| -> Vec<EdgeId> {
            let tags: Vec<String> = pool.iter().flat_map(|&e| b.edge_faces(e).into_iter().map(|f| b.faces[f.ix()].tag.to_string())).collect();
            let named: Vec<&String> = {
                let mut v: Vec<&String> = tags.iter().filter(|t| msg.contains(t.as_str())).collect();
                v.sort();
                v.dedup();
                v
            };
            if named.len() >= 2 {
                let hit: Vec<EdgeId> = pool
                    .iter()
                    .copied()
                    .filter(|&e| {
                        let fs: Vec<String> = b.edge_faces(e).into_iter().map(|f| b.faces[f.ix()].tag.to_string()).collect();
                        fs.iter().filter(|t| named.contains(t)).count() >= 2
                    })
                    .collect();
                if !hit.is_empty() {
                    return hit;
                }
            }
            if let Some(q) = point_in(msg) {
                let near: Vec<(f64, EdgeId)> = pool
                    .iter()
                    .map(|&e| {
                        let ed = &b.edges[e.ix()];
                        let d = (0..=16).map(|j| ed.curve.eval(ed.t0 + (ed.t1 - ed.t0) * j as f64 / 16.0).distance(q)).fold(f64::INFINITY, f64::min);
                        (d, e)
                    })
                    .collect();
                let best = near.iter().map(|x| x.0).fold(f64::INFINITY, f64::min);
                if best < 4.0 * size + 1.0 {
                    return near.into_iter().filter(|(d, _)| *d <= best + 1e-6).map(|(_, e)| e).collect();
                }
            }
            if named.len() == 1 {
                return pool.iter().copied().filter(|&e| b.edge_faces(e).into_iter().any(|f| b.faces[f.ix()].tag.to_string() == *named[0])).collect();
            }
            Vec::new()
        };
        // Set aside, by points on them, the outlines that would not round with the rest.
        let mut aside: Vec<Vec<Vec3>> = Vec::new();
        let flat_aside = |aside: &Vec<Vec<Vec3>>| -> Vec<(Vec3, String)> { aside.iter().flatten().map(|p| (*p, String::new())).collect() };
        let mut body: Option<Body> = None;
        for _ in 0..40 {
            let c = cands(&body0, &flat_aside(&aside));
            if c.is_empty() {
                body = Some(body0.clone());
                break;
            }
            match blend(&body0, &c, k, size, name) {
                Ok(b) => {
                    // A face rounded away from both its outline and an inner rim (the top of a
                    // thin wall): the rounds met in a ridge. Round the rim on its own, smaller.
                    let mut rims: Vec<EdgeId> = Vec::new();
                    let mut seen: Vec<FaceId> = Vec::new();
                    for &e in &c {
                        for f in body0.edge_faces(e) {
                            if seen.contains(&f) || b.has_tag(&body0.faces[f.ix()].tag) {
                                continue;
                            }
                            seen.push(f);
                            let loops: Vec<Vec<EdgeId>> = body0.faces[f.ix()]
                                .loops
                                .iter()
                                .map(|l| body0.loops[l.ix()].coedges.iter().map(|ce| body0.coedges[ce.ix()].edge).filter(|x| c.contains(x)).collect::<Vec<_>>())
                                .filter(|v: &Vec<EdgeId>| !v.is_empty())
                                .collect();
                            if loops.len() < 2 {
                                continue;
                            }
                            // The outline is the loop reaching furthest; the others are rims.
                            let reach = |v: &Vec<EdgeId>| {
                                v.iter()
                                    .map(|x| {
                                        let (lo, hi) = body0.edges[x.ix()].curve.bounds(body0.edges[x.ix()].t0, body0.edges[x.ix()].t1);
                                        (hi - lo).length() + hi.length() + lo.length()
                                    })
                                    .fold(0.0, f64::max)
                            };
                            let outer = (0..loops.len()).max_by(|&i, &j| reach(&loops[i]).partial_cmp(&reach(&loops[j])).unwrap_or(std::cmp::Ordering::Equal)).unwrap_or(0);
                            for (i, l) in loops.into_iter().enumerate() {
                                if i != outer {
                                    rims.extend(l);
                                }
                            }
                        }
                    }
                    if !rims.is_empty() {
                        if dbg {
                            eprintln!("round {}: rounds met across a face; setting {} rim edges aside", c.len(), rims.len());
                        }
                        aside.push(rims.iter().map(|&x| mid(&body0, x)).collect());
                        continue;
                    }
                    body = Some(b);
                    break;
                }
                Err(e) => {
                    if dbg {
                        eprintln!("round {}: {}", c.len(), e.message);
                    }
                    let hit = locate(&body0, &c, &e.message);
                    if hit.is_empty() || hit.len() == c.len() {
                        // Not placeable: the upright edges first, then the rest, then give up
                        // on what is left.
                        let ups: Vec<EdgeId> = c.iter().copied().filter(|&x| upright(&body0, x)).collect();
                        if !ups.is_empty() && ups.len() < c.len()
                            && let Ok(b1) = blend(&body0, &ups, k, size, name)
                        {
                            let rest = cands(&b1, &flat_aside(&aside));
                            match blend(&b1, &rest, k, size, name) {
                                Ok(b2) => body = Some(b2),
                                Err(e2) => {
                                    if dbg {
                                        eprintln!("round rest {}: {}", rest.len(), e2.message);
                                    }
                                    aside.push(rest.iter().map(|&x| mid(&b1, x)).collect());
                                    body = Some(b1);
                                }
                            }
                        } else {
                            aside.push(c.iter().map(|&x| mid(&body0, x)).collect());
                            body = Some(body0.clone());
                        }
                        break;
                    }
                    // The outline the failing edges belong to: of the two faces each lies on,
                    // the loop through it with the most edges to round (a cavity's rim is an
                    // inner loop of the top face; the outer outline is another).
                    let mut g: Vec<EdgeId> = Vec::new();
                    for &h in &hit {
                        let mut best: Vec<EdgeId> = vec![h];
                        // "body.top is only 2.5 mm wide": that face's loop is the one with no room.
                        let narrow = e.message.split(" is only ").next().and_then(|a| a.rsplit(' ').next()).map(str::to_string);
                        let fs = body0.edge_faces(h);
                        let fs: Vec<FaceId> = match fs.iter().find(|f| narrow.as_deref() == Some(body0.faces[f.ix()].tag.to_string().as_str())) {
                            Some(f) => vec![*f],
                            None => fs,
                        };
                        for f in fs {
                            for &l in &body0.faces[f.ix()].loops {
                                let es: Vec<EdgeId> = body0.loops[l.ix()].coedges.iter().map(|ce| body0.coedges[ce.ix()].edge).collect();
                                if !es.contains(&h) {
                                    continue;
                                }
                                let inter: Vec<EdgeId> = es.into_iter().filter(|x| c.contains(x)).collect();
                                if inter.len() > best.len() {
                                    best = inter;
                                }
                            }
                        }
                        for x in best {
                            if !g.contains(&x) {
                                g.push(x);
                            }
                        }
                    }
                    aside.push(g.iter().map(|&x| mid(&body0, x)).collect());
                }
            }
        }
        let mut body = body.unwrap_or_else(|| body0.clone());
        // The outlines set aside: the biggest size that fits there, else left sharp.
        let mut smaller: Vec<(usize, f64)> = Vec::new();
        for pts in &aside {
            let find = |b: &Body| -> Vec<EdgeId> {
                cands(b, &skipped)
                    .into_iter()
                    .filter(|&x| {
                        let ed = &b.edges[x.ix()];
                        pts.iter().any(|p| ed.curve.eval(ed.curve.project(*p)).distance(*p) < 1e-4)
                    })
                    .collect()
            };
            let edges_here = find(&body);
            if edges_here.is_empty() {
                continue;
            }
            let mut ok = false;
            let mut why = String::new();
            for f in [1.0, 0.5, 0.25] {
                let s2 = size * f;
                if s2 < 0.2 {
                    break;
                }
                match blend(&body, &edges_here, k, s2, name) {
                    Ok(b) => {
                        body = b;
                        if f < 1.0 {
                            smaller.push((edges_here.len(), s2));
                        }
                        ok = true;
                        break;
                    }
                    Err(e) => {
                        if dbg {
                            eprintln!("aside {} at {s2}: {}", edges_here.len(), e.message);
                        }
                        why = if let Some(w) = e.message.split(": ").last().filter(|w| w.contains(" is only ")) {
                            format!("no room: {}", w.trim_end_matches(" there"))
                        } else if e.message.contains("zero thickness") {
                            "no room: the rounds on either side would meet".to_string()
                        } else if e.message.contains("leans away from the edge") {
                            "not built yet: the line between the faces beside it leans away from it".to_string()
                        } else if e.message.contains("not built yet") {
                            "a corner the kernel cannot round yet".to_string()
                        } else {
                            "the kernel could not round it".to_string()
                        };
                    }
                }
            }
            if !ok {
                let e0 = edges_here[0];
                let faces: Vec<String> = body.edge_faces(e0).iter().map(|f| body.faces[f.ix()].tag.to_string()).collect();
                for &x in &edges_here {
                    skipped.push((mid(&body, x), format!("between {} ({why})", faces.join(" and "))));
                }
            }
        }
        let note_smaller = if smaller.is_empty() {
            String::new()
        } else {
            {
                let mut sizes: Vec<f64> = smaller.iter().map(|(_, s)| *s).collect();
                sizes.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
                sizes.dedup();
                format!(", {} where there is less room at {}", smaller.iter().map(|(n, _)| n).sum::<usize>(), sizes.iter().map(|s| trim(*s)).collect::<Vec<_>>().join(" or "))
            }
        };
        // Report.
        let left = skipped.len();
        let mut d_extra = String::new();
        if left > 0 {
            // By where and why: "10 between body.top and cavity.side(-y) (no room: …), near (x, y, z)".
            let mut by: Vec<(String, usize, Vec3)> = Vec::new();
            for (p, why) in &skipped {
                match by.iter_mut().find(|(w, _, _)| w == why) {
                    Some(g) => g.1 += 1,
                    None => by.push((why.clone(), 1, *p)),
                }
            }
            let show: Vec<String> = by
                .iter()
                .take(4)
                .map(|(why, n, p)| format!("{n} {why}, near ({}, {}, {})", trim((p.x * 10.0).round() / 10.0), trim((p.y * 10.0).round() / 10.0), trim((p.z * 10.0).round() / 10.0)))
                .collect();
            self.diags.push(
                Diag::warning("W0524", format!("{left} outside edge{} left sharp: {}{}", if left == 1 { "" } else { "s" }, show.join("; "), if by.len() > 4 { "; …" } else { "" }), span)
                    .path(format!("{}.{name}", pm.name))
                    .fix(&format!("where there is no room the part is thinner than two {kind}s: leave them sharp, use a smaller {kind} for the whole part, or make the wall thicker")),
            );
            d_extra = format!(", {left} left sharp");
        }
        let d_extra = format!("{note_smaller}{d_extra}");
        // The new faces, as targets for later features.
        let mut faces: Vec<(String, Option<FacePlace>)> = Vec::new();
        for (i, f) in body.faces.iter().enumerate() {
            if f.tag.feature == name && !faces.iter().any(|(r, _)| *r == f.tag.role) {
                faces.push((f.tag.role.clone(), face_place(&body, FaceId(i as u32))));
            }
        }
        if !body.faces.iter().any(|f| f.tag.feature == name) {
            let fix = if !skipped.is_empty() && skipped.iter().all(|(_, why)| !why.contains("no room")) {
                format!("the kernel cannot round these edges yet (see the warning): leave the {kind} out, or pick other edges")
            } else {
                format!("try a smaller {kind}")
            };
            return Err(Fail::D(Diag::error("E0520", format!("no outside edge could be rounded with a {kind} of {}", trim(size)), span).fix(&fix)));
        }
        let centroid = mass_props(&body).centroid;
        pm.body = Some(body);
        pm.feats.push(FeatInfo { name: name.to_string(), instances: vec![Inst { frame: Frame::WORLD, faces, centroid, number: 0, entry: (Vec3::ZERO, Vec3::Z) }] });
        let holes_note = if holes.is_empty() { String::new() } else { ", hole rims left sharp".to_string() };
        Ok(format!("{kind} {} on outside: {} edges{d_extra}{holes_note}", trim(size), total))
    }

    /// `shell <open faces> <thickness>`: hollow the part, removing the open faces.
    fn shell(&mut self, pm: &mut PartModel, name: &str, faces: &panda_lang::ast::Expr, t: f64, span: Span) -> R<String> {
        let fv = self.eval(faces, Some(pm), false)?;
        let mut sels: Vec<FaceSel> = Vec::new();
        fn flat(v: Value, s: Span, out: &mut Vec<FaceSel>) -> R<()> {
            match v {
                Value::List(xs) => {
                    for x in xs {
                        flat(x, s, out)?;
                    }
                }
                Value::Faces(PartRef::Current, n, r) => out.push(FaceSel { feature: n, roles: Some(r) }),
                other => {
                    return Err(Fail::D(
                        Diag::error("E0541", format!("`shell` opens faces of the part, got {}", other.describe()), s)
                            .fix("e.g. `box = shell body.top 2` (open at the top), or `shell 2` for a closed hollow"),
                    ));
                }
            }
            Ok(())
        }
        flat(fv, faces.span, &mut sels)?;
        for fs in &sels {
            self.check_roles(pm, fs, faces.span)?;
        }
        let body = pm.body.as_ref().ok_or_else(|| Fail::D(Diag::error("E0531", "there is no body to shell yet", span)))?;
        let open: Vec<FaceId> = (0..body.faces.len() as u32)
            .map(FaceId)
            .filter(|&f| {
                let face = &body.faces[f.ix()];
                std::iter::once(&face.tag)
                    .chain(face.merged.iter())
                    .any(|tg| sels.iter().any(|s| tg.feature == s.feature && s.roles.as_ref().is_none_or(|r| r.contains(&tg.role))))
            })
            .collect();
        if !sels.is_empty() && open.is_empty() {
            return Err(Fail::D(Diag::error("E0541", "the faces to open are not on the part any more", faces.span)));
        }
        let new_body = panda_kernel::shell(body, t, &open, name).map_err(|e| kernel(e, span))?;
        let mut fs: Vec<(String, Option<FacePlace>)> = Vec::new();
        for (i, f) in new_body.faces.iter().enumerate() {
            if f.tag.feature == name && !fs.iter().any(|(r, _)| *r == f.tag.role) {
                fs.push((f.tag.role.clone(), face_place(&new_body, FaceId(i as u32))));
            }
        }
        let centroid = mass_props(&new_body).centroid;
        pm.body = Some(new_body);
        pm.feats.push(FeatInfo { name: name.to_string(), instances: vec![Inst { frame: Frame::WORLD, faces: fs, centroid, number: 0, entry: (Vec3::ZERO, Vec3::Z) }] });
        let what: Vec<String> = sels.iter().map(FaceSel::show).collect();
        Ok(if what.is_empty() { format!("shell {} closed", trim(t)) } else { format!("shell {} open {}", trim(t), what.join(", ")) })
    }

    /// Roles named in a selector must exist on their feature.
    fn check_roles(&self, pm: &PartModel, fs: &FaceSel, s: Span) -> R<()> {
        let Some(roles) = &fs.roles else { return Ok(()) };
        let fi = pm.feats.iter().find(|f| f.name == fs.feature).expect("resolved feature");
        let known: Vec<&str> = fi.instances[0].faces.iter().map(|(r, _)| r.as_str()).collect();
        for role in roles {
            if !known.contains(&role.as_str()) {
                let d = Diag::error("E0514", format!("`{}` has no face `{role}`", fs.feature), s);
                return Err(Fail::D(match role_hint(role, &known) {
                    Some(x) => d.fix(format!("did you mean `{}.{x}`?", fs.feature)),
                    None => d.fix(format!("its faces are: {}", known.join(", "))),
                }));
            }
        }
        Ok(())
    }

    /// Flat faces named by an `up_to` value, one per instance.
    fn faces(&self, pm: &PartModel, v: &Value, s: Span) -> R<Vec<FacePlace>> {
        self.targets(pm, v, s)?
            .into_iter()
            .map(|t| match t {
                Target::Flat(fp) => Ok(fp),
                Target::Round(_) => Err(Fail::D(Diag::error("E0516", "`up_to` needs a flat face; this one is round", s))),
            })
            .collect()
    }

    /// Faces named by an `on` value, one per instance: flat ones as built by their feature,
    /// round ones as they are now in the body.
    fn targets(&self, pm: &PartModel, v: &Value, s: Span) -> R<Vec<Target>> {
        // A list of faces: the feature goes on each of them.
        if let Value::List(xs) = v {
            let mut out = Vec::new();
            for x in xs {
                out.extend(self.targets(pm, x, s)?);
            }
            return Ok(out);
        }
        let Value::Faces(pr, feat, roles) = v else {
            return Err(Fail::D(Diag::error("E0512", format!("expected a face like `body.top`, got {}", v.describe()), s)));
        };
        if let PartRef::Other(k) = *pr {
            // A part's first feature may stand on another part's face: a phone in a stand's
            // slot, a lid on a box, a pot on its saucer. The other part is already built.
            let other = self.parts.get(k).filter(|o| o.body.is_some());
            return match other {
                Some(o) if pm.body.is_none() => self.targets(o, &Value::Faces(PartRef::Current, feat.clone(), roles.clone()), s),
                Some(o) => Err(Fail::D(
                    Diag::error("E0513", format!("`{feat}` belongs to part `{}`", o.name), s)
                        .fix(format!("only a part's first feature can stand on another part's face (its body then starts there); place this one on a face of `{}`", pm.name)),
                )),
                None => Err(Fail::D(
                    Diag::error("E0513", format!("`{feat}` belongs to a part that is not built yet"), s)
                        .fix("write the part this one stands on above it in the file"),
                )),
            };
        }
        let fi = pm.feats.iter().find(|f| &f.name == feat).expect("resolved feature");
        let body = pm.body.as_ref();
        let mut out = Vec::new();
        for role in roles {
            let known: Vec<&str> = fi.instances[0].faces.iter().map(|(r, _)| r.as_str()).collect();
            if !known.contains(&role.as_str()) {
                let d = Diag::error("E0514", format!("`{feat}` has no face `{role}`"), s);
                return Err(Fail::D(match role_hint(role, &known) {
                    Some(x) => d.fix(format!("did you mean `{feat}.{x}`?")),
                    None => d.fix(format!("its faces are: {}", known.join(", "))),
                }));
            }
            for inst in &fi.instances {
                let tag = Tag { feature: feat.clone(), role: role.clone(), instance: inst.number };
                if !body.is_some_and(|b| b.has_tag(&tag)) {
                    let first = pm.feats.first().is_some_and(|f| &f.name == feat);
                    if role == "bottom" && !first {
                        return Err(Fail::D(
                            Diag::error("E0515", format!("`{feat}.bottom` is the face `{feat}` stands on, so it is inside the part"), s)
                                .fix(format!("`{feat}.top` is its far end; to work on the face below it, use the face `{feat}` was placed on")),
                        ));
                    }
                    return Err(Fail::D(
                        Diag::error("E0515", format!("face `{tag}` no longer exists"), s).fix("a later feature removed it; place this feature on a face that is still there"),
                    ));
                }
                let (_, fp) = inst.faces.iter().find(|(r, _)| r == role).unwrap();
                match fp {
                    Some(fp) => out.push(Target::Flat(fp.clone())),
                    None => {
                        let b = body.expect("checked above");
                        let ids: Vec<FaceId> = (0..b.faces.len())
                            .map(|i| FaceId(i as u32))
                            .filter(|&f| { let face = &b.faces[f.ix()]; face.tag == tag || face.merged.contains(&tag) })
                            .collect();
                        let rp = round_place(b, &ids).ok_or_else(|| {
                            Fail::D(Diag::error("E0516", format!("`{feat}.{role}` is curved, and only flat faces and the sides of cylinders and cones take features"), s))
                        })?;
                        out.push(Target::Round(rp));
                    }
                }
            }
        }
        Ok(out)
    }

    /// Points for `at`, in part space.
    fn points(&self, pm: &PartModel, v: &Value, s: Span, fr: &Frame) -> R<Vec<Vec3>> {
        Ok(match v {
            Value::Record(fs) => {
                let mut p = fr.origin;
                for (k, x) in fs {
                    if k == "angle" {
                        return Err(Fail::D(
                            Diag::error("E0535", "`angle` places features around a round face; this face is flat", s)
                                .fix("give x, y or z on a flat face; for points around a circle use circle(n, d: …)"),
                        ));
                    }
                    let x = as_len(x, s)?;
                    match k.as_str() {
                        "x" => p.x = x,
                        "y" => p.y = x,
                        _ => p.z = x,
                    }
                }
                vec![p]
            }
            Value::Point(p) => vec![*p],
            Value::Points(ps) => ps.clone(),
            Value::LocalPoints(ps) => ps.iter().map(|q| fr.to_world(v3(q.x, q.y, 0.0))).collect(),
            Value::List(xs) => {
                let mut out = Vec::new();
                for x in xs {
                    out.extend(self.points(pm, x, s, fr)?);
                }
                out
            }
            Value::Feature(pr, name) => {
                let part = match pr {
                    PartRef::Current => pm,
                    PartRef::Other(i) => &self.parts[*i],
                };
                let fi = part.feats.iter().find(|f| &f.name == name).expect("resolved feature");
                // Square to this face (holes through a board, under a lid): its axis point.
                // Otherwise its centre (a connector seen from the side wall it comes out of),
                // so the opening is centred on it rather than on its base.
                fi.instances
                    .iter()
                    .map(|i| if i.frame.z.cross(fr.z).length() < 1e-6 { i.frame.origin } else { i.centroid })
                    .collect()
            }
            other => {
                return Err(Fail::D(
                    Diag::error("E0517", format!("`at` takes coordinates or points, got {}", other.describe()), s).fix("e.g. at {x: 10, y: -5} or at corners(60, 40)"),
                ));
            }
        })
    }

    /// Thickness of the wall under a placement: how far along -z the material behind the face
    /// goes, at the centre and at the edges of the profile (half widths `ext`), whichever is
    /// deepest; a round face or a curved far wall makes them differ. `sag` is how far the face
    /// falls below the placement plane at those edges.
    fn wall(&self, pm: &PartModel, fr: &Frame, ext: panda_geom::Vec2, sag: f64, s: Span) -> R<f64> {
        let body = pm.body.as_ref().ok_or_else(|| Fail::D(Diag::error("E0518", "`through wall` needs a body to cut", s)))?;
        let lift = 1.0 + sag;
        let mut deepest: Option<f64> = None;
        for (k, (dx, dy)) in [(0.0, 0.0), (1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)].into_iter().enumerate() {
            let o = fr.origin + fr.x * (dx * ext.x * 0.999) + fr.y * (dy * ext.y * 0.999) + fr.z * lift;
            let hits = ray_hits(body, o, -fr.z);
            // Into the material at the face, out of it at the far side of the wall.
            let mut ts = hits.iter().map(|h| h.0).filter(|&t| t > 1e-4);
            let (Some(_), Some(out)) = (ts.next(), ts.next()) else {
                if k == 0 {
                    let p = fr.origin;
                    let span_txt = body.bounds().map(|(lo, hi)| format!("the part spans x {}..{}, y {}..{}, z {}..{}", trim(lo.x), trim(hi.x), trim(lo.y), trim(hi.y), trim(lo.z), trim(hi.z))).unwrap_or_default();
                    return Err(Fail::D(
                        Diag::error("E0519", format!("no wall behind this point: going into the face at ({}, {}, {}) meets no material, so the point is off the face", trim(p.x), trim(p.y), trim(p.z)), s)
                            .fix(format!("move the point onto the face ({span_txt}); a notch that opens at the rim is a cut whose shape reaches past the edge, centred inside it")),
                    ));
                }
                continue;
            };
            let d = out - lift;
            deepest = Some(deepest.map_or(d, |x: f64| x.max(d)));
        }
        Ok(deepest.unwrap() + MARGIN)
    }
}

/// Half the profile's extent along its x and y.
fn profile_extent(p: &Profile) -> panda_geom::Vec2 {
    let mut e = v2(0.0, 0.0);
    for seg in &p.outer.segs {
        match seg {
            Seg::Line { a, b, .. } => e = v2(e.x.max(a.x.abs()).max(b.x.abs()), e.y.max(a.y.abs()).max(b.y.abs())),
            Seg::Arc { c, r, .. } => e = v2(e.x.max(c.x.abs() + r), e.y.max(c.y.abs() + r)),
            Seg::Spline { .. } => {
                for p in seg.sample(64) {
                    e = v2(e.x.max(p.x.abs()), e.y.max(p.y.abs()));
                }
            }
        }
    }
    e
}


/// A face role close to `role` among `known`: by spelling, or by meaning for the words models
/// reach for (a tube's round outer face is `outside`, a hole's wall is `bore`).
fn role_hint(role: &str, known: &[&str]) -> Option<String> {
    const SAME: &[(&str, &[&str])] = &[
        ("side", &["outside", "bore"]),
        ("outer", &["outside"]),
        ("outer_side", &["outside"]),
        ("inside", &["bore"]),
        ("inner", &["bore"]),
        ("wall", &["bore", "side", "outside"]),
        ("hole", &["bore"]),
        ("bottom", &["floor"]),
        ("base", &["floor", "bottom"]),
    ];
    if let Some((_, alts)) = SAME.iter().find(|(w, _)| *w == role)
        && let Some(a) = alts.iter().find(|a| known.contains(a))
    {
        return Some(a.to_string());
    }
    suggest(role, known.iter().copied()).map(|x| x.to_string())
}

/// The same round face with its axis turned to point along +x, +y or +z (whichever it is
/// closest to) and its frame's x on the first part axis across it, so angles read the same
/// way whichever way the feature was built.
fn canonical(rp: RoundPlace) -> RoundPlace {
    let a = rp.axis.z;
    let big = if a.x.abs() >= a.y.abs() && a.x.abs() >= a.z.abs() { a.x } else if a.y.abs() >= a.z.abs() { a.y } else { a.z };
    let flip = big < 0.0;
    let z = if flip { -a } else { a };
    let reference = [Vec3::X, Vec3::Y, Vec3::Z].into_iter().find(|r| r.dot(z).abs() < 0.9).unwrap();
    let x = (reference - z * reference.dot(z)).normalized();
    let axis = Frame { origin: rp.axis.origin, x, y: z.cross(x), z };
    if flip {
        RoundPlace { axis, slope: -rp.slope, h0: -rp.h1, h1: -rp.h0, ..rp }
    } else {
        RoundPlace { axis, ..rp }
    }
}

/// Spots on a round face for `at`: records with `angle` (degrees around the axis, right-handed
/// about it, from the part's +x, or +y for an axis along x) and/or part coordinates. A
/// coordinate along the axis sets the height; coordinates across it give the direction from
/// the axis.
fn round_frames(rp: &RoundPlace, v: &Value, s: Span) -> R<Vec<Frame>> {
    let one = |fs: &[(String, Value)]| -> R<Frame> {
        let f = &rp.axis;
        let mut h = (rp.h0 + rp.h1) / 2.0;
        let mut angle: Option<f64> = None;
        let mut across: Vec<(Vec3, f64)> = Vec::new();
        for (k, x) in fs {
            if k == "angle" {
                angle = Some(match x {
                    Value::Num(a, None) => a.to_radians(),
                    Value::Num(a, Some(d)) if *d == panda_lang::units::Dim::ANGLE => *a,
                    other => return Err(Fail::D(Diag::error("E0535", format!("`angle` is an angle, got {}", other.describe()), s))),
                });
                continue;
            }
            let e = match k.as_str() {
                "x" => Vec3::X,
                "y" => Vec3::Y,
                "z" => Vec3::Z,
                other => return Err(Fail::D(Diag::error("E0535", format!("`{other}` is not a coordinate"), s).fix("use x, y, z or angle"))),
            };
            let c = as_len(x, s)?;
            if e.dot(f.z).abs() > 0.999 {
                // Along the axis: the height of the spot.
                h = (c - f.origin.dot(e)) / f.z.dot(e);
            } else {
                across.push((e, c));
            }
        }
        if h < rp.h0 - 1e-6 || h > rp.h1 + 1e-6 {
            return Err(Fail::D(
                Diag::error("E0536", "that spot is beyond the end of the round face", s)
                    .fix(format!("the face runs {} to {} mm along its axis", trim(f.origin.dot(f.z) + rp.h0), trim(f.origin.dot(f.z) + rp.h1))),
            ));
        }
        let a = match (angle, across.is_empty()) {
            (Some(a), true) => a,
            (None, true) => 0.0,
            (None, false) => {
                // Coordinates left out are the axis point's.
                let c = f.origin + f.z * h;
                let mut p = c;
                for (e, x) in &across {
                    p = p + *e * (x - p.dot(*e));
                }
                let d = p - c;
                let d = d - f.z * d.dot(f.z);
                if d.length() < 1e-6 {
                    return Err(Fail::D(Diag::error("E0537", "that point is on the axis, so it gives no side to face", s).fix("give a coordinate off the axis, or `angle`")));
                }
                d.dot(f.y).atan2(d.dot(f.x))
            }
            (Some(_), false) => {
                return Err(Fail::D(Diag::error("E0537", "give `angle` or coordinates across the axis, not both", s)));
            }
        };
        Ok(rp.frame_at(a, h))
    };
    match v {
        Value::Record(fs) => Ok(vec![one(fs)?]),
        Value::List(xs) => {
            let mut out = Vec::new();
            for x in xs {
                out.extend(round_frames(rp, x, s)?);
            }
            Ok(out)
        }
        other => Err(Fail::D(
            Diag::error("E0517", format!("on a round face, `at` takes coordinates or angles, got {}", other.describe()), s)
                .fix("e.g. at {angle: 90, z: 10}, or at around(4, z: 10)"),
        )),
    }
}

/// Placement data for the faces a tool creates; for cutters the faces end up reversed.
fn instance(tool: &Body, frame: Frame, cutting: bool, number: u32) -> Inst {
    let mut faces: Vec<(String, Option<FacePlace>)> = Vec::new();
    for (i, f) in tool.faces.iter().enumerate() {
        if faces.iter().any(|(r, _)| *r == f.tag.role) {
            continue;
        }
        let mut fp = face_place(tool, panda_kernel::FaceId(i as u32));
        if cutting {
            fp = fp.map(|p| {
                let fr = Frame::from_normal(p.frame.origin, -p.frame.z);
                let corners = [v2(p.lo.x, p.lo.y), v2(p.hi.x, p.lo.y), v2(p.hi.x, p.hi.y), v2(p.lo.x, p.hi.y)];
                let (mut lo, mut hi) = (v2(f64::INFINITY, f64::INFINITY), v2(f64::NEG_INFINITY, f64::NEG_INFINITY));
                for c in corners {
                    let q = fr.to_local(p.frame.to_world(v3(c.x, c.y, 0.0)));
                    lo = v2(lo.x.min(q.x), lo.y.min(q.y));
                    hi = v2(hi.x.max(q.x), hi.y.max(q.y));
                }
                FacePlace { frame: fr, lo, hi, area: p.area, outline: None }
            });
        }
        // Other names the face goes by (a revolve's flat end is `top` and `side(i)`).
        for m in f.merged.iter().filter(|m| m.feature == f.tag.feature) {
            faces.push((m.role.clone(), fp.clone()));
        }
        faces.push((f.tag.role.clone(), fp));
    }
    Inst { frame, faces, centroid: mass_props(tool).centroid, number, entry: (frame.origin, frame.z) }
}

fn kernel(e: panda_kernel::KernelError, span: Span) -> Fail {
    let mut d = Diag::error("E0520", readable_points(&e.message), span);
    match e.hint {
        Some(h) => d = d.fix(h),
        // Rebuild failures come from near-tangent geometry: a size a little different
        // almost always builds.
        None if e.message.contains("could not rebuild face") || e.message.contains("cross without") => {
            d = d.fix("the kernel lost track of two curves meeting almost tangentially at that point; change the size there a little (a fillet of 1.25 instead of 1.2) and build again")
        }
        None => {}
    }
    Fail::D(d)
}

/// `Vec3 { x: 1.0000001, y: 2.0, z: 3.0 }` in a kernel message, as `(1, 2, 3)`.
fn readable_points(m: &str) -> String {
    let mut out = String::new();
    let mut rest = m;
    while let Some(i) = rest.find("Vec3 { x: ") {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let Some(j) = tail.find('}') else { break };
        let nums: Vec<String> = tail[..j]
            .split(|c: char| c == ',' || c == ':')
            .filter_map(|t| t.trim().parse::<f64>().ok())
            .map(|v| trim((v * 1000.0).round() / 1000.0))
            .collect();
        out.push_str(&format!("({})", nums.join(", ")));
        rest = &tail[j + 1..];
    }
    out.push_str(rest);
    out
}

fn flatten_edges(v: Value, s: Span, out: &mut Vec<EdgeSel>) -> R<()> {
    match v {
        Value::Edges(e) => out.extend(e),
        Value::List(xs) => {
            for x in xs {
                flatten_edges(x, s, out)?;
            }
        }
        Value::Feature(PartRef::Current, n) => out.push(EdgeSel { a: vec![FaceSel { feature: n, roles: None }], b: None, along: None, planes: vec![] }),
        Value::Faces(PartRef::Current, n, r) => out.push(EdgeSel { a: vec![FaceSel { feature: n, roles: Some(r) }], b: None, along: None, planes: vec![] }),
        other => {
            return Err(Fail::D(
                Diag::error("E0533", format!("expected edges, got {}", other.describe()), s)
                    .fix("e.g. `body.top.edges`, `body.edges(along: z)` or `edges(plate.top, holes)`"),
            ));
        }
    }
    Ok(())
}

fn show_sel(e: &EdgeSel) -> String {
    let show = |v: &[FaceSel]| {
        let parts: Vec<String> = v.iter().map(FaceSel::show).collect();
        if parts.len() == 1 { parts[0].clone() } else { format!("[{}]", parts.join(", ")) }
    };
    let base = match &e.b {
        None => format!("{}.edges", show(&e.a)),
        Some(b) => format!("edges({}, {})", show(&e.a), show(b)),
    };
    match &e.along {
        None => base,
        Some(a) => format!("{base} along {a}"),
    }
}

/// Sharp edges of the body matching any selector.
fn select_edges(body: &Body, sels: &[EdgeSel]) -> Vec<EdgeId> {
    let is = |f: FaceId, sels: &[FaceSel]| {
        let face = &body.faces[f.ix()];
        std::iter::once(&face.tag)
            .chain(face.merged.iter())
            .any(|t| sels.iter().any(|s| t.feature == s.feature && s.roles.as_ref().is_none_or(|r| r.contains(&t.role))))
    };
    let mut out = Vec::new();
    for (i, e) in body.edges.iter().enumerate() {
        let id = EdgeId(i as u32);
        let fs = body.edge_faces(id);
        if fs.len() != 2 {
            continue;
        }
        let hit = sels.iter().any(|sel| {
            let faces_ok = match &sel.b {
                None => fs.iter().any(|&f| is(f, &sel.a)),
                Some(b) => (is(fs[0], &sel.a) && is(fs[1], b)) || (is(fs[1], &sel.a) && is(fs[0], b)),
            };
            let along_ok = sel.along.as_ref().is_none_or(|a| {
                let axis = match a.as_str() {
                    "x" => v3(1.0, 0.0, 0.0),
                    "y" => v3(0.0, 1.0, 0.0),
                    _ => v3(0.0, 0.0, 1.0),
                };
                matches!(e.curve, panda_geom::Curve::Line { dir, .. } if dir.dot(axis).abs() > 1.0 - 1e-9)
            });
            let in_plane = sel.planes.is_empty()
                || sel.planes.iter().any(|&(o, n)| {
                    (0..=4).all(|k| (e.curve.eval(e.t0 + (e.t1 - e.t0) * k as f64 / 4.0) - o).dot(n).abs() < 1e-6)
                });
            faces_ok && along_ok && in_plane
        });
        if hit && !edge_is_smooth(body, id) {
            out.push(id);
        }
    }
    out
}

/// The (radius, height) profile of a revolved shape, heights measured from the placement face
/// (negative into the part for cutters, which also stick out MARGIN above the face).
fn turned(kind: &ShapeKind, cutting: bool, len: f64, span: Span) -> R<Option<(Profile, f64)>> {
    let poly = |pts: &[(f64, f64, &str)]| {
        let n = pts.len();
        let segs = (0..n)
            .map(|i| Seg::Line { a: v2(pts[i].0, pts[i].1), b: v2(pts[(i + 1) % n].0, pts[(i + 1) % n].1), role: pts[i].2.to_string() })
            .collect();
        Profile { outer: ProfileLoop { segs }, holes: vec![] }
    };
    if let ShapeKind::Revolve { profile, angle, .. } = kind {
        let p = if cutting { flip_y(profile) } else { profile.clone() };
        return Ok(Some((p, *angle)));
    }
    let arc = |c: panda_geom::Vec2, r: f64, a0: f64, a1: f64, role: &str| Seg::Arc { c, r, a0, sweep: a1 - a0, role: role.into() };
    let line = |a: (f64, f64), b: (f64, f64), role: &str| Seg::Line { a: v2(a.0, a.1), b: v2(b.0, b.1), role: role.into() };
    let loop_of = |segs: Vec<Seg>| Profile { outer: ProfileLoop { segs }, holes: vec![] };
    use std::f64::consts::FRAC_PI_2;
    match *kind {
        // Centred `len` above the face (a first feature) or on it.
        ShapeKind::Ball { r } => {
            let segs = vec![arc(v2(0.0, len), r, -FRAC_PI_2, FRAC_PI_2, "side"), line((0.0, len + r), (0.0, len - r), "axis")];
            return Ok(Some((loop_of(segs), std::f64::consts::TAU)));
        }
        ShapeKind::Dome { a, h } => {
            let big = (a * a + h * h) / (2.0 * h); // the sphere's radius
            let segs = if cutting {
                let c = v2(0.0, big - h);
                vec![
                    arc(c, big, -FRAC_PI_2, (h - big).atan2(a), "side"),
                    line((a, 0.0), (a, MARGIN), "opening"),
                    line((a, MARGIN), (0.0, MARGIN), "top"),
                    line((0.0, MARGIN), (0.0, -h), "axis"),
                ]
            } else {
                let c = v2(0.0, h - big);
                vec![line((0.0, 0.0), (a, 0.0), "bottom"), arc(c, big, (big - h).atan2(a), FRAC_PI_2, "side"), line((0.0, h), (0.0, 0.0), "axis")]
            };
            return Ok(Some((loop_of(segs), std::f64::consts::TAU)));
        }
        _ => {}
    }
    Ok(Some((match *kind {
        ShapeKind::Cone { r0, r1 } if cutting => poly(&[(0.0, -len, "floor"), (r1, -len, "side"), (r0, 0.0, "rim"), (r0, MARGIN, "opening"), (0.0, MARGIN, "axis")]),
        ShapeKind::Cone { r0, r1 } => poly(&[(0.0, 0.0, "bottom"), (r0, 0.0, "side"), (r1, len, "top"), (0.0, len, "axis")]),
        ShapeKind::Hole { .. } if !cutting => {
            return Err(Fail::D(Diag::error("E0521", "a hole is cut: write `cut hole(…)`", span)));
        }
        ShapeKind::Hole { r, head: Head::Csk { r: rc } } => {
            let k = rc - r; // 90 degrees: as deep as it is wide
            if k >= len - 1e-6 {
                return Err(Fail::D(Diag::error("E0522", format!("the countersink ({} deep) is deeper than the hole ({})", trim(k), trim(len)), span)));
            }
            poly(&[(0.0, -len, "floor"), (r, -len, "bore"), (r, -k, "countersink"), (rc, 0.0, "rim"), (rc, MARGIN, "opening"), (0.0, MARGIN, "axis")])
        }
        ShapeKind::Hole { r, head: Head::Cbore { r: rc, depth } } => {
            if depth >= len - 1e-6 {
                return Err(Fail::D(Diag::error("E0522", format!("the counterbore ({} deep) is as deep as the hole ({})", trim(depth), trim(len)), span)));
            }
            poly(&[(0.0, -len, "floor"), (r, -len, "bore"), (r, -depth, "seat"), (rc, -depth, "counterbore"), (rc, MARGIN, "opening"), (0.0, MARGIN, "axis")])
        }
        _ => return Ok(None),
    }, std::f64::consts::TAU)))
}

/// Mirror a profile in its x axis (heights become depths).
fn flip_y(p: &Profile) -> Profile {
    let f = |v: panda_geom::Vec2| v2(v.x, -v.y);
    let segs = p
        .outer
        .segs
        .iter()
        .map(|s| match s {
            Seg::Line { a, b, role } => Seg::Line { a: f(*a), b: f(*b), role: role.clone() },
            Seg::Arc { c, r, a0, sweep, role } => Seg::Arc { c: f(*c), r: *r, a0: -a0, sweep: -sweep, role: role.clone() },
            s @ Seg::Spline { .. } => s.mapped(f),
        })
        .collect();
    Profile { outer: ProfileLoop { segs }, holes: vec![] }.normalized()
}

/// A feature placed on a side face (or turned by `along`) has its own x and y; its flat sides
/// are named by the world direction they face when that is a main axis, so `arm.side(+z)` is
/// the arm's upper side whichever face it grew from. (A cut's walls face into the hole, so
/// they are named by the direction the cutter's side faced.)
fn world_sides(tool: &mut Body, cutting: bool) {
    const LOCAL: [&str; 4] = ["side(+x)", "side(-x)", "side(+y)", "side(-y)"];
    let axes = [(v3(1.0, 0.0, 0.0), "x"), (v3(0.0, 1.0, 0.0), "y"), (v3(0.0, 0.0, 1.0), "z")];
    for i in 0..tool.faces.len() {
        let f = FaceId(i as u32);
        if !LOCAL.contains(&tool.faces[i].tag.role.as_str()) {
            continue;
        }
        let panda_geom::Surface::Plane { frame } = *tool.surface_of(f) else { continue };
        let n = if tool.faces[i].sense { frame.z } else { -frame.z };
        let _ = cutting;
        if let Some((a, name)) = axes.iter().find(|(a, _)| n.dot(*a).abs() > 1.0 - 1e-9) {
            let sign = if n.dot(*a) > 0.0 { "+" } else { "-" };
            tool.faces[i].tag.role = format!("side({sign}{name})");
        }
    }
    // A polygon's numbered sides that face straight along an axis also go by that direction,
    // where only one side faces that way (`side(+z)` for the top of a side outline).
    let mut named: Vec<(usize, String)> = Vec::new();
    for (i, f) in tool.faces.iter().enumerate() {
        let r = &f.tag.role;
        if !(r.starts_with("side(") && r[5..r.len() - 1].chars().all(|c| c.is_ascii_digit())) {
            continue;
        }
        let panda_geom::Surface::Plane { frame } = *tool.surface_of(FaceId(i as u32)) else { continue };
        let n = if f.sense { frame.z } else { -frame.z };
        if let Some((a, name)) = axes.iter().find(|(a, _)| n.dot(*a).abs() > 1.0 - 1e-9) {
            let sign = if n.dot(*a) > 0.0 { "+" } else { "-" };
            named.push((i, format!("side({sign}{name})")));
        }
    }
    for (i, role) in &named {
        let taken = tool.faces.iter().any(|f| f.tag.role == *role);
        if !taken && named.iter().filter(|(_, r)| r == role).count() == 1 {
            let t = panda_kernel::Tag { role: role.clone(), ..tool.faces[*i].tag.clone() };
            tool.faces[*i].merged.push(t);
        }
    }
}

/// A part-way revolve starts `start` round from the frame's x axis.
fn turn_start(fr: &Frame, kind: &ShapeKind) -> Frame {
    let ShapeKind::Revolve { start, .. } = *kind else { return *fr };
    if start == 0.0 {
        return *fr;
    }
    let (s, c) = start.sin_cos();
    Frame { x: fr.x * c + fr.y * s, y: fr.y * c - fr.x * s, ..*fr }
}

/// The axis direction a name like `+y` stands for (anything else: +z).
fn dir_of(d: &str) -> Vec3 {
    let sign = if d.starts_with('-') { -1.0 } else { 1.0 };
    match d.get(1..2) {
        Some("x") if d.len() == 2 => Vec3::X * sign,
        Some("y") if d.len() == 2 => Vec3::Y * sign,
        _ => Vec3::Z * sign,
    }
}

/// `+x`, `-z`, … for a unit vector along an axis; otherwise its components.
/// A direction as an axis, or the nearest axis tilted toward another: "+z tilted 15° toward +y".
pub(crate) fn lean_name(v: Vec3) -> String {
    let axes = [(Vec3::X, "x"), (Vec3::Y, "y"), (Vec3::Z, "z")];
    let (i, _) = axes.iter().enumerate().map(|(i, (a, _))| (i, v.dot(*a).abs())).fold((0, -1.0), |b, c| if c.1 > b.1 { c } else { b });
    let main = v.dot(axes[i].0);
    let sign = |d: f64| if d > 0.0 { "+" } else { "-" };
    let ang = main.abs().clamp(-1.0, 1.0).acos().to_degrees();
    if ang < 0.05 {
        return format!("{}{}", sign(main), axes[i].1);
    }
    let rest = v - axes[i].0 * main;
    let (j, _) = axes.iter().enumerate().filter(|(j, _)| *j != i).map(|(j, (a, _))| (j, rest.dot(*a).abs())).fold((0, -1.0), |b, c| if c.1 > b.1 { c } else { b });
    let towards = rest.dot(axes[j].0);
    let pure = rest.length() - towards.abs() < 1e-6;
    if pure {
        format!("{}{} tilted {}° toward {}{}", sign(main), axes[i].1, trim((ang * 10.0).round() / 10.0), sign(towards), axes[j].1)
    } else {
        world_dir_name(v)
    }
}

fn world_dir_name(v: Vec3) -> String {
    for (a, n) in [(Vec3::X, "x"), (Vec3::Y, "y"), (Vec3::Z, "z")] {
        let d = v.dot(a);
        if d.abs() > 1.0 - 1e-6 {
            return format!("{}{n}", if d > 0.0 { "+" } else { "-" });
        }
    }
    format!("({}, {}, {})", trim((v.x * 1000.0).round() / 1000.0), trim((v.y * 1000.0).round() / 1000.0), trim((v.z * 1000.0).round() / 1000.0))
}

/// Bounds of the faces a feature left in a body.
fn feature_extent(b: &Body, name: &str) -> Option<(Vec3, Vec3)> {
    let mut acc: Option<(Vec3, Vec3)> = None;
    for (i, f) in b.faces.iter().enumerate() {
        if f.tag.feature != name {
            continue;
        }
        if let Some((lo, hi)) = b.spline_face_bounds(panda_kernel::FaceId(i as u32)) {
            acc = Some(acc.map_or((lo, hi), |(a, bb)| (a.min(lo), bb.max(hi))));
        }
        for l in &f.loops {
            for c in &b.loops[l.ix()].coedges {
                let e = &b.edges[b.coedges[c.ix()].edge.ix()];
                let (lo, hi) = e.curve.bounds(e.t0, e.t1);
                acc = Some(match acc {
                    None => (lo, hi),
                    Some((a, bb)) => (a.min(lo), bb.max(hi)),
                });
            }
        }
    }
    acc
}

/// The first point `Vec3 { x: …, y: …, z: … }` in a kernel message.
fn point_in(m: &str) -> Option<Vec3> {
    let (i, close) = match m.find("Vec3 { x: ") {
        Some(i) => (i, '}'),
        None => (m.find("near (")? + 5, ')'),
    };
    let tail = &m[i..];
    let j = tail.find(close)?;
    let n: Vec<f64> = tail[..j].split([',', ':', '(']).filter_map(|t| t.trim().parse::<f64>().ok()).collect();
    (n.len() == 3).then(|| v3(n[0], n[1], n[2]))
}

/// A feature other than `mine` with an edge within `reach` of `q`: the nearest one.
fn feature_near(b: &Body, q: Vec3, reach: f64, mine: &[&str]) -> Option<String> {
    let mut best: Option<(f64, String)> = None;
    for (i, e) in b.edges.iter().enumerate() {
        let k = 32;
        let d = (0..=k).map(|j| e.curve.eval(e.t0 + (e.t1 - e.t0) * j as f64 / k as f64).distance(q)).fold(f64::INFINITY, f64::min);
        if d > reach {
            continue;
        }
        for f in b.edge_faces(panda_kernel::EdgeId(i as u32)) {
            let feat = &b.faces[f.ix()].tag.feature;
            if !mine.contains(&feat.as_str()) && best.as_ref().is_none_or(|(bd, _)| d < *bd) {
                best = Some((d, feat.clone()));
            }
        }
    }
    best.map(|(_, f)| f)
}

/// An anticlockwise outline moved inwards by `d`, corners mitred; `None` if an edge would turn
/// round or vanish (the inset is too big for the shape).
fn inset_outline(pts: &[panda_geom::Vec2], d: f64) -> Option<Vec<panda_geom::Vec2>> {
    let n = pts.len();
    let lines: Vec<(panda_geom::Vec2, panda_geom::Vec2)> = (0..n)
        .map(|i| {
            let (p, q) = (pts[i], pts[(i + 1) % n]);
            let dir = (q - p).normalized();
            let inward = panda_geom::v2(-dir.y, dir.x);
            (p + inward * d, dir)
        })
        .collect();
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let (p0, d0) = lines[(i + n - 1) % n];
        let (p1, d1) = lines[i];
        let den = d0.cross(d1);
        if den.abs() < 1e-12 {
            out.push(p1);
            continue;
        }
        let t = (p1 - p0).cross(d1) / den;
        out.push(p0 + d0 * t);
    }
    // Each edge keeps its direction and length > 0.
    for i in 0..n {
        let e = out[(i + 1) % n] - out[i];
        if e.dot(lines[i].1) <= 1e-9 {
            return None;
        }
    }
    Some(out)
}
