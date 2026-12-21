//! The evaluator's side of everyday features (`crate::everyday` has the geometry): ribs and
//! gussets placed between two faces, the note on holes shaped for printing, and rows measured
//! from a face.

use super::{Placed, select_edges};
use crate::everyday::{Chosen, GussetGeo, Spec};
use crate::expr::R;
use crate::value::{EdgeSel, FaceSel, ShapeKind, Shape, Value};
use crate::{Ev, Fail, Inst, PartModel};
use ploceus_geom::{Frame, Vec3};
use ploceus_kernel::{BlendKind, Body, Size, blend_sized};
use ploceus_lang::Diag;
use ploceus_lang::diag::Span;
use ploceus_lang::units::trim;

fn gusset_spec(sh: &Shape) -> Option<&crate::everyday::Gusset> {
    match &sh.kind {
        ShapeKind::Everyday(spec) => match spec.as_ref() {
            Spec::Gusset(g) => Some(g),
            _ => None,
        },
        _ => None,
    }
}

impl Ev {
    /// `rib between a and b [at …]`: the frames of each copy along the corner of the two faces.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn gusset_frames<'a>(
        &self,
        pm: &PartModel,
        sh: &Shape,
        between: &Option<(Value, Span)>,
        at: &Option<(Value, Span)>,
        placed: bool,
        t0: &'a Placed,
        frames: &mut Vec<(Frame, &'a Placed)>,
        span: Span,
    ) -> R<Option<GussetGeo>> {
        let g = gusset_spec(sh);
        let (g, (bv, bs)) = match (g, between) {
            (None, None) => return Ok(None),
            (Some(g), None) => {
                return Err(Fail::D(
                    Diag::error("E0651", format!("a {} goes in the corner between two faces: say which", g.word), span)
                        .fix(format!("e.g. `add {}() between base.top and wall.side(-y)`: the face it stands on, then the wall it holds", g.word)),
                ));
            }
            (None, Some((_, s))) => {
                return Err(Fail::D(
                    Diag::error("E0651", "`between` places a rib or gusset in the corner of two faces; this shape is placed with `on` and `at`", *s)
                        .fix("write `add rib() between floor and wall` (or `gusset(…)`), or place this shape `on` a face"),
                ));
            }
            (Some(g), Some(b)) => (g, b),
        };
        if placed {
            return Err(Fail::D(
                Diag::error("E0651", format!("a {} is placed by `between` alone: leave out `on` and `along`", g.word), *bs)
                    .fix("use `at` for where along the corner it goes (`at {x: 10}`, `at row(3, 30)`), or `n:` to spread several"),
            ));
        }
        let items = match bv {
            Value::List(xs) if xs.len() == 2 => xs,
            other => {
                return Err(Fail::D(
                    Diag::error("E0651", format!("`between` takes two faces, `between base.top and wall.side(-y)`; got {}", other.describe()), *bs)
                        .fix("name the face the rib stands on, then `and`, then the wall it holds"),
                ));
            }
        };
        let show = |v: &Value| match v {
            Value::Faces(_, f, r) => format!("{f}.{}", r.join(",")),
            other => other.describe(),
        };
        let fix = "a rib goes in the corner of two flat faces (a floor and a wall standing on it); for a round post, use `boss(d:, h:, root:)` or a rib between flat faces";
        let fa = self.flat_faces(pm, &items[0], *bs, "`between`", fix)?;
        let fb = self.flat_faces(pm, &items[1], *bs, "`between`", fix)?;
        if fa.len() != 1 || fb.len() != 1 {
            return Err(Fail::D(
                Diag::error("E0651", format!("`between` takes one face on each side; `{}` is {} faces and `{}` {}", show(&items[0]), fa.len(), show(&items[1]), fb.len()), *bs)
                    .fix("pick one copy (`posts[2].top`) or write one rib line per corner"),
            ));
        }
        let body = pm.body.as_ref();
        let solid = |p: Vec3| body.is_some_and(|b| crate::inside_body(b, p));
        let geo = crate::everyday::gusset(g, &fa[0], &fb[0], (&show(&items[0]), &show(&items[1])), crate::printer::current().sturdy_wall(), &solid, body.and_then(|b| b.bounds()), *bs)?;
        let positions: Vec<f64> = match at {
            None => geo.spread(g.n.unwrap_or(1)),
            Some((v, s)) => {
                if g.n.is_some() {
                    return Err(Fail::D(Diag::error("E0651", format!("give the {}s' places with `at` or their number with `n:`, not both", g.word), *s)));
                }
                self.points(pm, v, *s, &geo.corner)?.into_iter().map(|p| (p - geo.corner.origin).dot(geo.corner.x)).collect()
            }
        };
        let (lo, hi) = geo.reach;
        for &p in &positions {
            if p < lo - 1e-6 || p > hi + 1e-6 {
                let w = geo.corner.origin + geo.corner.x * p;
                let (a, b) = (geo.corner.origin + geo.corner.x * (lo - geo.t / 2.0), geo.corner.origin + geo.corner.x * (hi + geo.t / 2.0));
                return Err(Fail::D(
                    Diag::error("E0653", format!("a {} at ({}, {}, {}) is past the end of the corner, which runs from ({}, {}, {}) to ({}, {}, {})", g.word, r(w.x), r(w.y), r(w.z), r(a.x), r(a.y), r(a.z), r(b.x), r(b.y), r(b.z)), at.as_ref().map_or(*bs, |x| x.1))
                        .fix(format!("place it within the corner, at least half its thickness ({} mm) from each end", trim(geo.t / 2.0))),
                ));
            }
        }
        frames.clear();
        for p in positions {
            frames.push((geo.frame_at(p), t0));
        }
        Ok(Some(geo))
    }

    /// `root:` on a rib or boss: round where its sides meet the faces it stands on. A round
    /// that cannot be built is left out with a warning (the rib or boss itself stands).
    #[allow(clippy::too_many_arguments)]
    /// With `root: auto` the round is made smaller where the usual one does not fit (a boss
    /// close to a wall); the words for the digest line say so.
    pub(super) fn gusset_root(&mut self, pm: &PartModel, name: &str, sh: &Shape, between: &Option<(Value, Span)>, on: &Option<(Value, Span)>, insts: &[Inst], t: Option<f64>, body: Body, span: Span) -> R<(Body, String)> {
        let ShapeKind::Everyday(spec) = &sh.kind else { return Ok((body, String::new())) };
        let (word, root, faces, half) = match spec.as_ref() {
            Spec::Gusset(g) => (g.word.as_str(), g.root, between.as_ref().map(|b| &b.0), t.unwrap_or(0.0) / 2.0),
            Spec::Boss { root, d } => ("boss", *root, on.as_ref().map(|b| &b.0), d / 2.0),
            _ => return Ok((body, String::new())),
        };
        let auto = root == crate::roots::AUTO;
        // `root: auto`: the usual proportion of the rib's thickness or the boss's diameter.
        let root = match spec.as_ref() {
            Spec::Gusset(_) if root == crate::roots::AUTO => crate::roots::rib_root(t.unwrap_or(2.0)),
            Spec::Boss { d, .. } if root == crate::roots::AUTO => crate::roots::boss_root(*d, sh.h),
            _ => root,
        };
        if root <= 0.0 {
            return Ok((body, String::new()));
        }
        if let (Spec::Boss { d, .. }, Some(h)) = (spec.as_ref(), sh.h)
            && let Some(w) = crate::roots::boss_root_too_tall(name, &pm.name, *d, h, root, span)
        {
            self.diags.push(w);
        }
        let mut others: Vec<FaceSel> = Vec::new();
        let items: Vec<&Value> = match faces {
            Some(Value::List(xs)) => xs.iter().collect(),
            Some(v) => vec![v],
            None => vec![],
        };
        for it in items {
            if let Value::Faces(_, f, r) = it {
                others.push(FaceSel::of(f, Some(r.clone())));
            }
        }
        let sides: Vec<String> = insts.first().map(|i| i.faces.iter().map(|(r, _)| r.clone()).filter(|r| r.starts_with("side") || r == "slope" || r == "crest").collect()).unwrap_or_default();
        let sel = EdgeSel { a: vec![FaceSel { feature: name.to_string(), roles: Some(sides), copy: None }], b: Some(others), along: None, planes: vec![] };
        let ids = select_edges(&body, &[sel]);
        // Why it failed: in words, with the kernel's record when the kernel refused it.
        let res = if ids.is_empty() { Err(("its sides meet neither face along an edge".to_string(), None)) } else { blend_sized(&body, &ids, BlendKind::Fillet, Size::constant(root), name).map_err(|e| (e.message.clone(), Some(e))) };
        // `root: auto` where the usual round does not fit: the largest smaller one that does.
        if res.is_err() && auto && !ids.is_empty() {
            for k in [0.75, 0.5, 0.35, 0.25] {
                let smaller = (root * k * 10.0).floor() / 10.0;
                if smaller < 0.2 {
                    break;
                }
                if let Ok(b) = blend_sized(&body, &ids, BlendKind::Fillet, Size::constant(smaller), name) {
                    return Ok((b, format!(" (root r{} where r{} does not fit)", trim(smaller), trim(root))));
                }
            }
        }
        match res {
            Ok(b) => Ok((b, String::new())),
            Err((why, kernel)) => {
                let d = Diag::warning("W0651", format!("the {word}'s root round ({} mm) could not be built, so `{name}` meets its faces with sharp inside corners: {why}", trim(root)), span)
                    .path(format!("{}.{name}", pm.name))
                    .fix(format!("try a smaller `root:` (under {} mm), or leave it out", trim(half)));
                self.diags.push(match &kernel {
                    Some(e) => super::with_fault(d, e),
                    None => d,
                });
                Ok((body, String::new()))
            }
        }
    }

    /// What everyday shapes became where they were placed, for the feature's digest line:
    /// a print-safe hole's section and which way its point faces; a rib's sizes.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn everyday_note(&mut self, pm: &PartModel, name: &str, sh: &Shape, frames: &[(Frame, &Placed)], up: (Vec3, String), geo: Option<&GussetGeo>, span: Span) -> String {
        if let Some(g) = geo {
            // Only what the kernel worked out: sizes written in the line are in its summary.
            if gusset_spec(sh).is_some_and(|x| x.legs.is_some() && x.t.is_some()) {
                return String::new();
            }
            let word = gusset_spec(sh).map_or("rib", |x| x.word.as_str());
            if g.web {
                return format!(" ({word} across a {} mm gap: {} mm tall, {} mm thick)", trim(r(g.legs.0)), trim(r(g.legs.1)), trim(r(g.t)));
            }
            // Sizes given, thickness worked out: say only the thickness.
            if gusset_spec(sh).is_some_and(|x| x.legs.is_some()) {
                return format!(" ({word} {} mm thick, worked out from its size)", trim(r(g.t)));
            }
            return format!(
                " ({word} sized to its corner: {} x {} mm, {} mm thick)",
                trim(r(g.legs.0)),
                trim(r(g.legs.1)),
                trim(r(g.t)),
            );
        }
        let ShapeKind::Everyday(spec) = &sh.kind else { return String::new() };
        let Spec::PrintHole { r: rad, form } = spec.as_ref() else { return String::new() };
        let chosen: Vec<Chosen> = frames.iter().map(|(f, _)| crate::everyday::print_hole(*rad, *form, f, up.0).1).collect();
        let upright = chosen.iter().filter(|c| **c == Chosen::UprightRound).count();
        if upright > 0 {
            self.diags.push(
                Diag::warning("W0650", format!("`{name}` is a {} hole, but {} of its {} copies stand upright as `{}` is printed ({} up): no side of the hole is its roof, so they are cut round", form.name(), upright, chosen.len(), pm.name, up.1), span)
                    .path(format!("{}.{name}", pm.name))
                    .fix("an upright hole prints round without help: drop `print:`, or write `print: auto` to shape only the holes that lie sideways"),
            );
        }
        let count = |c: Chosen| chosen.iter().filter(|x| **x == c).count();
        let mut parts: Vec<String> = Vec::new();
        for (c, w) in [(Chosen::Teardrop, "teardrop"), (Chosen::Diamond, "diamond"), (Chosen::Round, "round"), (Chosen::UprightRound, "round (upright)")] {
            let n = count(c);
            if n > 0 {
                parts.push(if chosen.len() > 1 { format!("{n} {w}") } else { w.to_string() });
            }
        }
        format!(" (printed with {} up: {}{})", up.1, parts.join(", "), if count(Chosen::Teardrop) + count(Chosen::Diamond) > 0 { ", point up" } else { "" })
    }

    /// `row(n, pitch, from: face + offset)` on a placement face.
    pub(super) fn row_from_points(&self, pm: &PartModel, n: usize, pitch: f64, face: &Value, offset: f64, across: &[f64], fr: &Frame, s: Span) -> R<Vec<Vec3>> {
        let fs = self.flat_faces(pm, face, s, "a row's `from:`", "measure from a flat face (a side, a top), or give the points with `at {…}`")?;
        crate::everyday::row_from(n, pitch, &fs[0], offset, across, fr, s)
    }
}

fn r(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}
