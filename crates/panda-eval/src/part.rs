//! Parts: each feature line becomes a tool solid placed by its clauses, combined with the
//! part's body by an exact boolean.

use crate::expr::{R, as_len};
use crate::value::{PartRef, ShapeKind, Value};
use crate::{Ev, FeatInfo, FeatureReport, Fail, Inst, PartModel, Status};
use panda_geom::{Frame, Vec3, v2, v3};
use panda_kernel::{BoolOp, Body, ExtrudeNames, FacePlace, Profile, Tag, boolean, extrude, face_place, mass_props, ray_hits};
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
        };
        for f in &p.features {
            let t = Instant::now();
            let path = format!("{}.{}", p.name.name, f.name.name);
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
            let volume = pm.body.as_ref().map(|b| mass_props(b).volume);
            pm.features.push(FeatureReport { name: f.name.name.clone(), summary, status, volume, ms: t.elapsed().as_secs_f64() * 1e3 });
        }
        pm
    }

    /// Build one feature into the part. Returns the digest summary, or the summary and the failure.
    fn feature(&mut self, pm: &mut PartModel, f: &Feature) -> Result<String, (String, Fail)> {
        let name = f.name.name.as_str();
        match &f.op {
            FeatureOp::Dress { kind, .. } => Err((
                kind.name.clone(),
                Fail::D(
                    Diag::warning("E0901", format!("{} is not built yet", kind.name), kind.span)
                        .fix("fillets and chamfers arrive with kernel stage K2; the part is built without it"),
                ),
            )),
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
        let mut on: Option<(Value, Span)> = None;
        let mut at: Option<(Value, Span)> = None;
        let mut through: Option<(bool, Span)> = None; // (wall only, span)
        let mut up_to: Option<(Value, Span)> = None;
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

        // Where: one placement per face instance named by `on` (or the part origin).
        let mut targets: Vec<Placed> = Vec::new();
        match &on {
            None => targets.push(Placed { frame: Frame::WORLD, lo: v2(0.0, 0.0), hi: v2(0.0, 0.0) }),
            Some((v, s)) => {
                for fp in self.faces(pm, v, *s)? {
                    targets.push(Placed { frame: fp.frame, lo: fp.lo, hi: fp.hi });
                }
            }
        }
        // `at`: points on each placement face.
        let mut frames: Vec<(Frame, &Placed)> = Vec::new();
        for t in &targets {
            let n = t.frame.z;
            let onto = |p: Vec3| p - n * n.dot(p - t.frame.origin);
            let pts: Vec<Vec3> = match &at {
                None => vec![t.frame.origin],
                Some((v, s)) => self.points(pm, v, *s, &t.frame)?.into_iter().map(onto).collect(),
            };
            for p in pts {
                frames.push((Frame { origin: p, ..t.frame }, t));
            }
        }
        if frames.is_empty() {
            return Err(Fail::D(Diag::error("E0504", "this feature has no placement", span)));
        }

        // Profile in each frame.
        let profile_for = |t: &Placed, fr: &Frame| -> R<(Profile, Frame)> {
            match &sh.kind {
                ShapeKind::Prism(p) => Ok((p.clone(), *fr)),
                ShapeKind::Pocket { inset, r } => {
                    if on.is_none() {
                        return Err(Fail::D(Diag::error("E0505", "a pocket is cut into a face: add `on <face>`", span)));
                    }
                    let (w, d) = (t.hi.x - t.lo.x - 2.0 * inset, t.hi.y - t.lo.y - 2.0 * inset);
                    if w <= 0.0 || d <= 0.0 {
                        return Err(Fail::D(Diag::error("E0506", format!("inset {} leaves nothing of a {} x {} face", trim(*inset), trim(t.hi.x - t.lo.x), trim(t.hi.y - t.lo.y)), span)));
                    }
                    let c = t.frame.to_world(v3((t.lo.x + t.hi.x) / 2.0, (t.lo.y + t.hi.y) / 2.0, 0.0));
                    Ok((Profile::rounded_rect(w, d, r.min(w / 2.0).min(d / 2.0)), Frame { origin: c, ..*fr }))
                }
            }
        };

        let cutting = matches!(mode, Mode::Cut | Mode::Intersect);
        let mut tools: Vec<Body> = Vec::new();
        let mut insts: Vec<Inst> = Vec::new();
        let multi = frames.len() > 1;
        let mut extra = String::new();
        for (k, (fr, t)) in frames.iter().enumerate() {
            let (profile, fr) = profile_for(t, fr)?;
            let tool = if cutting {
                let depth = match through {
                    Some((false, _)) => {
                        let b = pm.body.as_ref().and_then(|b| b.bounds());
                        b.map_or(1000.0, |(lo, hi)| (hi - lo).length() + 2.0 * MARGIN)
                    }
                    Some((true, ts)) => self.wall(pm, &fr, ts)?,
                    None => sh.h.ok_or_else(|| {
                        Fail::D(Diag::error("E0507", "how deep? this cut has no depth", span).fix("add `depth: <length>` to the shape, or `through`"))
                    })?,
                };
                let start = Frame { origin: fr.origin - fr.z * depth, ..fr };
                let names = ExtrudeNames { feature: name, top: "opening", bottom: "floor" };
                extrude(&start, &profile, depth + MARGIN, &names).map_err(|e| kernel(e, span))?
            } else {
                let h = match (&up_to, sh.h) {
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
                extrude(&fr, &profile, h, &ExtrudeNames::new(name)).map_err(|e| kernel(e, span))?
            };
            let mut tool = tool;
            if multi {
                for face in &mut tool.faces {
                    face.tag.instance = k as u32 + 1;
                }
            }
            insts.push(instance(&tool, fr, cutting, if multi { k as u32 + 1 } else { 0 }));
            tools.push(tool);
        }
        if multi {
            extra = format!(" x{}", frames.len());
        }

        // Combine tools, then apply to the body.
        let mut tool = tools.remove(0);
        for t in tools {
            tool = boolean(&tool, &t, BoolOp::Union).map_err(|e| kernel(e, span))?;
        }
        let before = pm.body.as_ref().map(|b| (mass_props(b).volume, b.shells.len()));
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
            if (v1 - v0).abs() < 1e-9 * v0.abs().max(1.0) {
                self.diags.push(
                    Diag::warning("W0510", format!("`{name}` does not change the part"), span)
                        .path(format!("{}.{name}", pm.name))
                        .fix(if cutting { "the cutter misses the body: check `on`/`at` and the depth" } else { "the added shape lies inside the body" }),
                );
            } else if new_body.shells.len() > shells0 && !cutting {
                self.diags.push(
                    Diag::warning("W0511", format!("`{name}` is not connected to the rest of the part"), span)
                        .path(format!("{}.{name}", pm.name))
                        .fix("place it on a face of the part (`on …`), or check its position"),
                );
            }
        }
        pm.body = Some(new_body);
        pm.feats.push(FeatInfo { name: name.to_string(), instances: insts });
        let placed: Vec<String> = clauses
            .iter()
            .filter(|c| c.kw.name != "at" || !multi)
            .map(|c| match &c.value {
                Some(v) => format!("{} {}", c.kw.name, crate::expr::render(v)),
                None => c.kw.name.clone(),
            })
            .collect();
        let placed = if placed.is_empty() { String::new() } else { format!(" {}", placed.join(" ")) };
        Ok(format!("{placed}{extra}"))
    }

    /// Flat faces named by an `on`/`up_to` value, one per instance, as built by their feature.
    fn faces(&self, pm: &PartModel, v: &Value, s: Span) -> R<Vec<FacePlace>> {
        let Value::Faces(pr, feat, roles) = v else {
            return Err(Fail::D(Diag::error("E0512", format!("expected a face like `body.top`, got {}", v.describe()), s)));
        };
        if *pr != PartRef::Current {
            return Err(Fail::D(
                Diag::error("E0513", format!("`{feat}` belongs to another part"), s).fix("place features on faces of this part; relate parts in the assembly"),
            ));
        }
        let fi = pm.feats.iter().find(|f| &f.name == feat).expect("resolved feature");
        let body = pm.body.as_ref();
        let mut out = Vec::new();
        for role in roles {
            let known: Vec<&str> = fi.instances[0].faces.iter().map(|(r, _)| r.as_str()).collect();
            if !known.contains(&role.as_str()) {
                let d = Diag::error("E0514", format!("`{feat}` has no face `{role}`"), s);
                return Err(Fail::D(match suggest(role, known.iter().copied()) {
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
                let fp = fp.ok_or_else(|| {
                    Fail::D(Diag::error("E0516", format!("`{feat}.{role}` is curved; features are placed on flat faces"), s))
                })?;
                out.push(fp);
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
                fi.instances.iter().map(|i| i.frame.origin).collect()
            }
            other => {
                return Err(Fail::D(
                    Diag::error("E0517", format!("`at` takes coordinates or points, got {}", other.describe()), s).fix("e.g. at {x: 10, y: -5} or at corners(60, 40)"),
                ));
            }
        })
    }

    /// Thickness of the wall under a placement: distance to the next surface along -z.
    fn wall(&self, pm: &PartModel, fr: &Frame, s: Span) -> R<f64> {
        let body = pm.body.as_ref().ok_or_else(|| Fail::D(Diag::error("E0518", "`through wall` needs a body to cut", s)))?;
        let hits = ray_hits(body, fr.origin + fr.z * 1e-3, -fr.z);
        let d = hits.iter().map(|h| h.0 - 1e-3).find(|&d| d > 1e-4).ok_or_else(|| {
            Fail::D(Diag::error("E0519", "no wall behind this face", s).fix("use `through` to cut through everything"))
        })?;
        Ok(d + MARGIN)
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
                FacePlace { frame: fr, lo, hi, area: p.area }
            });
        }
        faces.push((f.tag.role.clone(), fp));
    }
    Inst { frame, faces, centroid: mass_props(tool).centroid, number }
}

fn kernel(e: panda_kernel::KernelError, span: Span) -> Fail {
    let mut d = Diag::error("E0520", e.message, span);
    if let Some(h) = e.hint {
        d = d.fix(h);
    }
    Fail::D(d)
}
