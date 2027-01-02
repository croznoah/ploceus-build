//! Parts: each feature line becomes a tool solid placed by its clauses, combined with the
//! part's body by an exact boolean.

use ploceus_geom::math::Math;
use crate::expr::{R, as_len};
use crate::value::{EdgeSel, FaceSel, Head, PartRef, ShapeKind, Value};
use crate::cache::{self, Made};
use crate::reads::{Dep, Fp, Key, part_key};
use crate::{Ev, FeatInfo, FeatureReport, Fail, Inst, PartModel, Status, Unblended};
use ploceus_geom::{Frame, Vec3, v2, v3};
use ploceus_kernel::FaultKind;
use ploceus_kernel::{BlendKind, BoolOp, Body, Size, blend_sized, EdgeId, ExtrudeNames, ProfileLoop, RevolveNames, RoundPlace, Seg, revolve, FaceId, FacePlace, Profile, Tag, blend, edge_is_smooth, extrude, face_place, mass_props, ray_hits, round_place};
use ploceus_lang::Diag;
use ploceus_lang::ast::{Clause, ExprKind, Feature, FeatureOp, Mode, Part};
use ploceus_lang::diag::{Span, suggest};
use ploceus_lang::units::trim;
use std::sync::Arc;
use std::time::Instant;

/// How far a cutter starts outside the face it cuts into, so its top never lies in the face.
const MARGIN: f64 = 0.25;

/// Hooks for everyday features (ribs between faces, print-safe holes, rows from a face).
#[path = "part_everyday.rs"]
mod hooks;

struct Placed {
    frame: Frame,
    lo: ploceus_geom::Vec2,
    hi: ploceus_geom::Vec2,
    /// The flat face's area (0 when there is no face).
    area: f64,
    /// Set for a round face: features stand on its surface, facing out from the axis.
    round: Option<RoundPlace>,
    /// Set for a sphere or torus: features stand on it, facing out from its centre or tube.
    ball: Option<BallPlace>,
    /// A straight-sided flat face's corners, in `frame`'s x and y.
    outline: Option<Vec<ploceus_geom::Vec2>>,
    /// The same of a face with rounded corners: each corner and its radius.
    rounded: Option<Vec<(ploceus_geom::Vec2, f64)>>,
    /// Set for a free-form face (a spline surface): see `onfree`.
    free: Option<crate::onfree::FreePlace>,
}

/// A face named by `on`: flat, round (a cylinder or cone), or a sphere or torus.
enum Target {
    Flat(FacePlace),
    Round(RoundPlace),
    Ball(BallPlace),
    Free(crate::onfree::FreePlace),
}

/// A component as built, in its own frame: its body, the gear it is, and which of its faces are
/// threads, lettering or textures.
pub type Built = (Body, Option<crate::mech::GearIn>, Vec<crate::making::Mark>);

/// A sphere or torus as a placement target: the points `axis.origin + radial(a) major +
/// n(a, lat) minor`, with radial(a) round the axis frame's z from its x and n the normal,
/// tilted `lat` from radial(a) towards z. A sphere has `major` 0 and its axis along the
/// part's z (angles are longitude and latitude); a torus keeps its own axis.
#[derive(Clone, Copy, Debug)]
struct BallPlace {
    axis: Frame,
    major: f64,
    minor: f64,
    convex: bool,
    /// The direction from the centre (sphere) or the tube's middle (torus) to the middle of
    /// a part-way face, as (angle, lat); None for a face all the way round.
    mid: Option<(f64, f64)>,
    /// How far the faces reach in lat (or round the tube): a spot outside is off them.
    lat_range: (f64, f64),
}

impl BallPlace {
    fn sphere(&self) -> bool {
        self.major == 0.0
    }
    /// The frame on the surface at angle `a` round the axis and `lat` up from the equator:
    /// z along the outward normal, x round the axis (east), y up the meridian (north).
    fn frame_at(&self, a: f64, lat: f64) -> Frame {
        let f = &self.axis;
        let radial = f.x * a.dcos() + f.y * a.dsin();
        let east = f.x * -a.dsin() + f.y * a.dcos();
        let n = radial * lat.dcos() + f.z * lat.dsin();
        let north = f.z * lat.dcos() - radial * lat.dsin();
        let origin = f.origin + radial * self.major + n * self.minor;
        if self.convex { Frame { origin, x: east, y: north, z: n } } else { Frame { origin, x: -east, y: north, z: -n } }
    }
    /// The spot a feature takes without `at`: the middle of a part-way face, the top of a
    /// whole sphere, the outside of a whole torus at angle 0.
    fn default_spot(&self) -> (f64, f64) {
        self.mid.unwrap_or(if self.sphere() { (0.0, std::f64::consts::FRAC_PI_2) } else { (0.0, 0.0) })
    }
    /// The smallest radius the surface bends with at `lat` (for how far a feature's foot
    /// falls away from its tangent plane); the saddle side of a torus counts its tube only.
    fn bend(&self, lat: f64) -> f64 {
        let around = (self.major + self.minor * lat.dcos()) / lat.dcos();
        if around > 0.0 && lat.dcos().abs() > 1e-9 { self.minor.min(around) } else { self.minor }
    }
}

impl Ev {
    /// How far to turn the thread `t` about `axis` so it meshes with `feature` of part `other`.
    fn in_step(&self, t: &crate::checks::ThreadRec, other: usize, feature: &str, axis: Vec3, span: Span) -> R<f64> {
        let part = &self.parts[other];
        let name = format!("{}.{feature}", part.name);
        let bad = |m: String, fix: String| Fail::D(Diag::error("E0576", m, span).fix(fix));
        let Some(o) = part.threads.iter().find(|o| o.feature == *feature && o.real) else {
            return Err(bad(format!("`mates: {name}`: that is not a modelled thread"), format!("name a `thread(…, real: true)` of `{}`", part.name)));
        };
        if o.internal == t.internal {
            let kind = if t.internal { "internal (cut)" } else { "external (added)" };
            return Err(bad(format!("`mates: {name}`: both threads are {kind}, so neither screws into the other"), "one is added (the screw), the other cut (the hole)".to_string()));
        }
        if (o.pitch - t.pitch).abs() > 1e-6 {
            return Err(bad(format!("`mates: {name}`: its pitch is {} mm and this one's {} mm, so they do not screw together", trim(o.pitch), trim(t.pitch)), format!("give both `pitch: {}`", trim(o.pitch))));
        }
        if !o.coaxial(t) {
            return Err(bad(format!("`mates: {name}`: the two threads are not on one axis"), "place both on the same line: `mates` only turns a thread, it does not move it".to_string()));
        }
        Ok(t.out_of_step(o, axis))
    }

    /// Build a part from its lines, whatever was built before.
    pub fn part(&mut self, p: &Part) -> PartModel {
        // `body = std.raspberry_pi_4b(…)`: a part from the standard library (see `stdparts`).
        if let Some(pm) = self.std_part(p) {
            return pm;
        }
        let mut pm = PartModel::empty(p);
        for i in 0..p.features.len() {
            self.line(&mut pm, p, i);
        }
        pm
    }

    /// Build line `i` of a part.
    fn line(&mut self, pm: &mut PartModel, p: &Part, i: usize) {
        let mark = self.diags.len();
        self.run_feature(pm, &p.name.name, &p.features[i]);
        self.merge_last(p, i, mark);
    }

    /// The fix of line `i`'s last problem, when an earlier line and it are better made as one.
    fn merge_last(&mut self, p: &Part, i: usize, mark: usize) {
        if self.diags.len() > mark
            && let Some(d) = self.diags.last_mut()
        {
            merge_blend_fix(d, p, i);
        }
    }

    /// Build a part, taking from the rebuild cache the lines nothing has changed for (`cache`).
    /// `text`: the file it is written in and where that file's spans start. Returns the part,
    /// its key, and whether any of it was built.
    pub(crate) fn part_kept(&mut self, p: &Part, text: (&str, u32)) -> (PartModel, Option<Key>, bool) {
        let Some(around) = self.around else { return (self.part(p), None, true) };
        let empty = PartModel::empty(p);
        let mut key = part_key(&empty);
        if crate::stdparts::is_std(p) {
            // Built whole: its first line's features come from the library's file.
            let k = Fp::new("library part").key(around).key(key).str(&cache::written(text.0, text.1, p.span, p)).end();
            if let Some(s) = cache::find(k, self)
                && let Some(pm) = s.part(p)
            {
                self.diags.extend(s.diags(p.span));
                return (pm, Some(s.after), false);
            }
            let mark = self.diags.len();
            self.reads.begin();
            let pm = self.part(p);
            if !pm.mechs.is_empty() {
                // (Placed in the library's text, or this one's.)
                self.reads.note(|| Dep::Text);
            }
            let read = self.reads.end();
            key = part_key(&pm);
            cache::keep(k, self, read, Made::Part(pm.clone(), Vec::new()), &self.diags[mark..], p.span, key);
            return (pm, Some(key), true);
        }
        // The part so far: as built here, or as the last line taken from the cache left it.
        let mut pm = Some(empty);
        let mut kept: Option<Arc<cache::Step>> = None;
        let mut any = false;
        // Where its mechanisms were written, counted from their lines.
        let mut lines = Fp::new("lines").end();
        for (i, f) in p.features.iter().enumerate() {
            let k = Fp::new("line").key(around).key(key).key(lines).str(&cache::written(text.0, text.1, f.span, f)).end();
            let mark = self.diags.len();
            if let Some(s) = cache::find(k, self)
                && let Made::Part(_, at) = &s.made
            {
                self.diags.extend(s.diags(f.span));
                self.merge_last(p, i, mark);
                key = s.after;
                lines = Fp::new("lines").debug(at).end();
                kept = Some(s);
                continue;
            }
            any = true;
            let mut now = match kept.take() {
                Some(s) => s.part(p).unwrap_or_else(|| PartModel::empty(p)),
                None => pm.take().unwrap_or_else(|| PartModel::empty(p)),
            };
            self.reads.begin();
            self.run_feature(&mut now, &p.name.name, f);
            let at = cache::mech_lines(&now, p);
            if at.is_none() {
                self.reads.note(|| Dep::Text);
            }
            let read = self.reads.end();
            key = part_key(&now);
            let at = at.unwrap_or_default();
            lines = Fp::new("lines").debug(&at).end();
            cache::keep(k, self, read, Made::Part(now.clone(), at), &self.diags[mark..], f.span, key);
            self.merge_last(p, i, mark);
            pm = Some(now);
        }
        let pm = match kept {
            Some(s) => s.part(p),
            None => pm,
        };
        (pm.unwrap_or_else(|| PartModel::empty(p)), Some(key), any)
    }

    /// Build one feature line into the part and record its report.
    pub(crate) fn run_feature(&mut self, pm: &mut PartModel, part_name: &str, f: &Feature) {
        {
            let t = Instant::now();
            let path = format!("{}.{}", part_name, f.name.name);
            // A later shape with no `add` or `cut` (an error, told already) is built as an `add`:
            // what the rest of the build then says is about the part that was meant.
            let meant;
            let f = match &f.op {
                FeatureOp::Shape { mode: Mode::Base, shape, clauses }
                    if !pm.features.is_empty() && !matches!(&shape.kind, ExprKind::Call { callee, .. } if matches!(&callee.kind, ExprKind::Name(n) if ploceus_lang::resolve::SCULPT_WORDS.contains(&n.as_str()))) =>
                {
                    meant = Feature { op: FeatureOp::Shape { mode: Mode::Add, shape: shape.clone(), clauses: clauses.clone() }, ..f.clone() };
                    &meant
                }
                _ => f,
            };
            pm.last_extent = None;
            pm.last_volume = None;
            // The part's body failed: what cuts, rounds or shells it is downstream of that
            // failure (skipped, not a second error); a shape added on its own still builds.
            // So too when the part's first line (its base) failed and only a shape added on its own
            // stands: the cuts were meant for the base, and "the cutter misses the body" would
            // send the agent after the wrong line.
            let base_failed = pm.features.first().is_some_and(|r| pm.failed.first() == Some(&r.name));
            let orphan = (pm.body.is_none() || base_failed) && !pm.failed.is_empty() && !matches!(&f.op, FeatureOp::Shape { mode: Mode::Base | Mode::Add, .. });
            let result = if orphan {
                let label = match &f.op {
                    FeatureOp::Dress { kind, .. } => kind.name.clone(),
                    FeatureOp::Shape { shape, .. } => match self.eval(shape, Some(pm), false) {
                        Ok(Value::Shape(sh)) => sh.desc.clone(),
                        _ => crate::expr::render(shape),
                    },
                };
                Err((label, Fail::Cascade(pm.failed[0].clone())))
            } else {
                // Hang protection: every line has a time budget; one that runs out is refused as a
                // whole (the part is left as it was before the line), saying where it stopped.
                let before = pm.clone();
                let (res, stop) = ploceus_kernel::budget::within(ploceus_kernel::budget::feature_limit(), || self.feature(pm, f));
                match stop {
                    None => res,
                    Some(stop) => {
                        *pm = before;
                        pm.last_extent = None;
                        pm.last_volume = None;
                        let summary = match res { Ok(s) | Err((s, _)) => s };
                        Err((summary, Fail::D(crate::validate::over_budget(&f.name.name, &stop, f.span))))
                    }
                }
            };
            let (summary, status) = match result {
                Ok(s) => (s + &self.swell.take().unwrap_or_default(), Status::Ok),
                Err((summary, Fail::Cascade(dep))) => {
                    pm.failed.push(f.name.name.clone());
                    (summary, Status::Skipped(dep))
                }
                Err((summary, Fail::D(d))) => {
                    let unsupported = d.code.starts_with("E09");
                    // (An edge left sharp leaves the part what it is. One whose pocket was not cut is another part: it passed as the solid block.)
                    if !unsupported || matches!(f.op, FeatureOp::Shape { .. }) {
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
    }

    /// Build one feature into the part. Returns the digest summary, or the summary and the failure.
    pub(crate) fn feature(&mut self, pm: &mut PartModel, f: &Feature) -> Result<String, (String, Fail)> {
        let part = pm.name.clone();
        ploceus_kernel::times::timed(|| format!("feature: {part}.{}", f.name.name), || self.feature_now(pm, f))
    }

    fn feature_now(&mut self, pm: &mut PartModel, f: &Feature) -> Result<String, (String, Fail)> {
        let name = f.name.name.as_str();
        match &f.op {
            FeatureOp::Dress { kind, edges, size, clauses } => {
                let label = kind.name.clone();
                let named: std::collections::HashSet<String> = pm.body.iter().flat_map(|b| &b.faces).map(|f| f.tag.feature.clone()).chain(pm.feats.iter().map(|f| f.name.clone())).collect();
                let done = self.dress(pm, name, &kind.name, edges, size, clauses, f.span).map_err(|e| (label, e));
                // (A face left by a shape the kernel worked with on the way belongs to this line: its
                // own name for it means nothing in the design.)
                if let Some(b) = &mut pm.body {
                    for f in b.faces.iter_mut().filter(|f| f.tag.feature != name && !named.contains(&f.tag.feature)) {
                        f.tag = Tag { feature: name.to_string(), role: "end".into(), instance: 0 };
                    }
                }
                done
            }
            FeatureOp::Shape { mode, shape, clauses } => {
                let shape_v = self.eval(shape, Some(pm), false).map_err(|e| (crate::expr::render(shape), e))?;
                let Value::Shape(sh) = shape_v else {
                    return Err((
                        "?".into(),
                        Fail::D(Diag::error("E0501", format!("expected a shape, got {}", shape_v.describe()), shape.span).fix("e.g. box(20, 10, h: 5)")),
                    ));
                };
                // Cores are kept as a field; mechanisms size themselves from the part.
                if let Some(r) = crate::mech::infill_feature(pm, name, &sh, matches!(mode, Mode::Cut), shape.span) {
                    return r;
                }
                let sh = match crate::mech::resolve(&sh, pm, shape.span) {
                    Ok(Some(x)) => Box::new(x),
                    Ok(None) => sh,
                    Err(e) => return Err((sh.desc.clone(), e)),
                };
                let summary = sh.desc.clone();
                if let Some(sc) = crate::sculpt::spec(&sh) {
                    if *mode != Mode::Base || !clauses.is_empty() {
                        return Err((summary, Fail::D(Diag::error("E0660", "a bend, twist, bulge or pinch changes the whole part: write it as its own line, with no `add`, `cut`, `on` or `at`", f.span).fix(format!("`{name} = {}` after the features it should change; `from:`/`to:` (or `at:` for a bend) say where along the part", crate::expr::render(shape))))));
                    }
                    return crate::sculpt::apply(pm, name, sc, f.span).map_err(|e| (summary, e));
                }
                let notes = crate::text::notes(&sh, &format!("{}.{name}", pm.name), shape.span, crate::material::is_printed(pm));
                self.diags.extend(notes);
                self.diags.extend(crate::import::notes(&sh, &format!("{}.{name}", pm.name), shape.span));
                if crate::material::is_printed(pm) {
                    self.diags.extend(crate::texture::notes(&sh, &format!("{}.{name}", pm.name), shape.span));
                }
                let (mark, body) = (self.diags.len(), pm.body.clone());
                let mut r = self.build_feature(pm, name, *mode, &sh, clauses, f.span);
                // A side of a sweep lying flat on another face is found only where it is a plane.
                if r.is_err() && matches!(&sh.kind, ShapeKind::Freeform(s) if matches!(**s, crate::freeform::Spec::Sweep { .. })) && body.is_some() {
                    let (said, now) = (self.diags.split_off(mark), pm.body.take());
                    pm.body = body;
                    self.in_pieces = true;
                    let again = self.build_feature(pm, name, *mode, &sh, clauses, f.span);
                    self.in_pieces = false;
                    if again.is_ok() {
                        r = again;
                    } else {
                        self.diags.truncate(mark);
                        self.diags.extend(said);
                        pm.body = now;
                    }
                }
                match r {
                    Ok(extra) => Ok(format!("{summary}{extra}")),
                    Err(e) => Err((summary, e)),
                }
            }
        }
    }

    /// `cut fit(board.usb)`: the room a plug and its cable need in front of a `port`, as wide and
    /// as long as `plugs_in` looks for.
    fn plug_opening(&self, part: usize, port: &str, clearance: f64, name: &str, clauses: &[Clause], span: Span) -> R<Body> {
        let e = |m: String, fix: String| Fail::D(Diag::error("E0328", m, span).fix(fix));
        if clauses.iter().any(|c| matches!(c.kw.name.as_str(), "on" | "at" | "along")) {
            return Err(e("`fit` is made where the other part is".into(), "leave out `on`, `at` and `along`".into()));
        }
        let (base, copy) = crate::value::split_copy(port);
        let found = self.parts.get(part).and_then(|p| p.port_size(base).zip(p.feats.iter().find(|f| f.name == base)).map(|s| (p, s)));
        let Some((_, ((w, h, reach), fi))) = found else {
            let p = self.parts.get(part).map_or("it", |p| &p.name);
            return Err(e(format!("`{p}.{base}` is not a `port` that was built"), format!("write the socket as one on `{p}`, above this part: `{base} = cut port(9, 3.2) on <its face>`; or give the whole part, `fit({p}, 0.3)`")));
        };
        let inst = match copy {
            Some(k) => fi.instances.iter().find(|i| i.number == k),
            None if fi.instances.len() == 1 => fi.instances.first(),
            None => None,
        };
        let Some(inst) = inst else {
            return Err(e(format!("there are {} of `{base}`: say which", fi.instances.len()), format!("one line for each: `fit(….{base}[1])`")));
        };
        let (w, h) = (w + 2.0 * clearance, h + 2.0 * clearance);
        let names = ExtrudeNames { feature: name, top: "opening", bottom: "floor" };
        extrude(&inst.frame, &Profile::rounded_rect(w, h, (w.min(h) / 2.0 - 0.01).min(1.0)), reach, &names).map_err(|x| kernel(x, span))
    }

    fn build_feature(&mut self, pm: &mut PartModel, name: &str, mode: Mode, sh: &crate::value::Shape, clauses: &[Clause], span: Span) -> R<String> {
        let fit = matches!(sh.kind, ShapeKind::Fit { .. });
        let mut comp_gear: Option<crate::mech::GearIn> = None;
        let comp: Option<Body> = match &sh.kind {
            ShapeKind::Component { name: cn, args } => {
                let (b, gear, marks) = self.component_body(cn, args, name, span)?;
                pm.marks.extend(marks);
                comp_gear = gear.filter(|_| mode != Mode::Cut);
                Some(b)
            }
            ShapeKind::Fit { part, clearance, port: Some(port) } => Some(self.plug_opening(*part, port, *clearance, name, clauses, span)?),
            ShapeKind::Fit { part, clearance, port: None } => {
                let other = self.parts.get(*part).and_then(|p| p.body.as_ref()).ok_or_else(|| Fail::D(Diag::error("E0328", "that part did not build (or is written below this one)", span).fix("write the part to fit around above this one")))?;
                if clauses.iter().any(|c| matches!(c.kw.name.as_str(), "on" | "at" | "along")) {
                    return Err(Fail::D(Diag::error("E0328", "`fit` is made where the other part is: leave out `on`, `at` and `along`", span)));
                }
                let mut g = if *clearance > 0.0 {
                    ploceus_kernel::offset_faces(other, |_| *clearance)
                        .or_else(|e| if mode == Mode::Cut { near_part(other, pm.body.as_ref(), *clearance).ok_or(e) } else { Err(e) })
                        .map_err(|e| kernel(e, span))?
                } else {
                    other.clone()
                };
                // Its faces are this feature's, named after the faces of the part they follow.
                for f in &mut g.faces {
                    f.tag.feature = name.to_string();
                    f.merged.clear();
                }
                g.made.clear();
                Some(g)
            }
            ShapeKind::Freeform(spec) if !matches!(spec.as_ref(), crate::freeform::Spec::Texture(_)) => {
                let pieces = if self.in_pieces { crate::freeform::swept_in_pieces(spec, name) } else { None };
                let b = match pieces {
                    Some(b) => b,
                    None => crate::freeform::build(spec, sh.h, name, matches!(mode, Mode::Cut | Mode::Intersect), span)?,
                };
                self.swell = crate::freeform::swells(spec, &b);
                Some(b)
            }
            _ => None,
        };
        // A component stands in for its footprint where the code below needs a profile.
        let comp_profile = comp.as_ref().and_then(|b| b.bounds()).map(|(lo, hi)| Profile::rounded_rect((hi.x - lo.x).max(1e-3), (hi.y - lo.y).max(1e-3), 0.0));
        let mut on: Option<(Value, Span)> = None;
        let mut at: Option<(Value, Span)> = None;
        #[derive(Clone, Copy)]
        enum Through { All, Wall, Depth(f64) }
        let mut through: Option<(Through, Span)> = None;
        let mut up_to: Option<(Value, Span)> = None;
        let mut tilt: Option<(Value, Span)> = None;
        let mut spin: Option<(Value, Span)> = None;
        let mut toward: Option<(Value, Span)> = None;
        let mut along: Option<(Value, Span)> = None;
        let mut mirror: Option<(Value, Span)> = None;
        let mut repeat: Option<(Value, Span)> = None;
        let mut draft: Option<(Value, Span)> = None;
        let mut wrap: Option<Span> = None;
        // `between a and b`: a rib or gusset in the corner of two faces (see `everyday`).
        let mut between: Option<(Value, Span)> = None;
        // `along outward` / `spin outward`: each copy faces away from the middle of them all.
        let mut radial_along: Option<(bool, Span)> = None;
        let mut radial_spin: Option<(bool, Span)> = None;
        for c in clauses {
            let kw = c.kw.name.as_str();
            let val = |ev: &Ev| -> R<(Value, Span)> {
                let e = c.value.as_ref().ok_or_else(|| Fail::D(Diag::error("E0502", format!("`{kw}` needs a value"), c.kw.span)))?;
                Ok((ev.eval(e, Some(pm), false)?, e.span))
            };
            match kw {
                "on" => {
                    on = Some(val(self)?);
                    // `x.facing(-z)` reads as "the face facing down"; when several do, a copy
                    // goes on each, which is rarely what was meant.
                    if let (Some(e), Some((Value::Faces(_, fname, roles), _))) = (&c.value, &on)
                        && roles.len() > 1
                        && let ExprKind::Call { callee, .. } = &e.kind
                        && let ExprKind::Field { field, .. } = &callee.kind
                        && field.name == "facing"
                    {
                        let list = roles.iter().map(|r| format!("`{fname}.{r}`")).collect::<Vec<_>>().join(", ");
                        self.diags.push(
                            Diag::warning("W0551", format!("`{name}` goes on {} faces of `{fname}` that face that way ({list}): one copy on each", roles.len()), e.span)
                                .fix(format!("if it belongs on one of them, say which by its number in that list: `on {}[1]`", crate::expr::render(e))),
                        );
                    }
                }
                "at" => at = Some(val(self)?),
                "up_to" => up_to = Some(val(self)?),
                "tilt" => tilt = Some(val(self)?),
                "spin" if let Some(out) = c.value.as_ref().and_then(crate::everyday::radial_word) => radial_spin = Some((out, c.kw.span)),
                "spin" => spin = Some(val(self)?),
                "toward" => toward = Some(val(self)?),
                "along" if let Some(out) = c.value.as_ref().and_then(crate::everyday::radial_word) => {
                    radial_along = Some((out, c.kw.span));
                    along = Some((Value::Words(vec![if out { "outward" } else { "inward" }.into()]), c.kw.span));
                }
                "along" => along = Some(val(self)?),
                "between" => between = Some(val(self)?),
                // (`mirror x mirror y` is `mirror [x, y]`.)
                "mirror" => {
                    let v = val(self)?;
                    mirror = Some(match mirror.take() {
                        None => v,
                        Some((first, s)) => {
                            let list = |v| if let Value::List(xs) = v { xs } else { vec![v] };
                            (Value::List(list(first).into_iter().chain(list(v.0)).collect()), s.to(v.1))
                        }
                    });
                }
                // `draft auto`: the usual moulding draft (`crate::roots`).
                "draft" if c.value.as_ref().is_some_and(|v| matches!(&v.kind, ploceus_lang::ast::ExprKind::Name(n) if n == "auto")) => draft = Some((Value::Words(vec!["auto".into()]), c.kw.span)),
                "draft" => draft = Some(val(self)?),
                "continuity" => return Err(crate::blendto::not_here(c.kw.span)),
                "wrap" => wrap = Some(c.kw.span),
                // `repeat 6 around z`; any other `repeat` is a point set's work.
                "repeat" => {
                    let v = val(self).ok().filter(|(v, _)| matches!(v, Value::List(l) if l.len() == 2 && matches!(l[1], Value::Dir(_) | Value::Faces(..) | Value::Feature(..) | Value::Record(_))));
                    let Some(v) = v else {
                        return Err(Fail::D(
                            Diag::error("E0541", "`repeat` turns copies about an axis: `repeat 6 around z`, around a round face, `repeat 6 around hub.side`, or upright through a point, `repeat 6 around {x: 40, y: 0}`", c.kw.span)
                                .fix("other copies are placed with `at`: `at row(4, 20)`, `at grid(3, 2, 20, 15)`, `at circle(6, d: 40)`, `at corners(50, 30)`, or on a round face `at around(8)`; `mirror x` adds a mirrored copy"),
                        ));
                    };
                    repeat = Some(v);
                }
                "through" => {
                    let kind = match &c.value {
                        None => Through::All,
                        Some(e) if matches!(&e.kind, ExprKind::Name(n) if n == "wall") => Through::Wall,
                        Some(e) => match self.eval(e, Some(pm), false)? {
                            Value::Num(d, unit) if unit.is_none() || unit == Some(ploceus_lang::units::Dim::LENGTH) => {
                                if d <= 0.0 {
                                    return Err(Fail::D(Diag::error("E0503", format!("`through` distance must be positive, got {}", trim(d)), e.span)));
                                }
                                Through::Depth(d)
                            }
                            _ => {
                                return Err(Fail::D(Diag::error("E0503", "`through` is written alone, as `through wall`, or with a positive length like `through 12`", e.span)));
                            }
                        },
                    };
                    through = Some((kind, c.kw.span));
                }
                other => {
                    return Err(Fail::D(
                        Diag::warning("E0903", format!("`{other}` is not built yet"), c.kw.span).fix("place each instance with `at` for now"),
                    ));
                }
            }
        }

        // A later feature with no placement at all stands at the origin: rarely meant.
        // A sweep carries its own 3D path, so it is already placed explicitly; what a STEP file holds
        // stands where the file puts it; a turned profile or a loft is drawn at the heights it is
        // meant to have; and so is an outline whose middle is not at its origin (the catalogue's own
        // shapes all have it there).
        let drawn = |p: &Profile| {
            let pts: Vec<_> = p.outer.segs.iter().flat_map(|s| s.sample(8)).collect();
            let mid = |of: &dyn Fn(&ploceus_geom::Vec2) -> f64| pts.iter().map(of).fold(f64::INFINITY, f64::min) + pts.iter().map(of).fold(f64::NEG_INFINITY, f64::max);
            mid(&|q| q.x).abs() > 0.02 || mid(&|q| q.y).abs() > 0.02
        };
        let path_placed = matches!(&sh.kind, ShapeKind::Prism(p) if drawn(p)) || matches!(&sh.kind, ShapeKind::Revolve { .. }) || matches!(&sh.kind, ShapeKind::Freeform(spec) if matches!(spec.as_ref(), crate::freeform::Spec::Sweep { .. } | crate::freeform::Spec::Loft { .. } | crate::freeform::Spec::Import(_)));
        if !matches!(mode, Mode::Base) && on.is_none() && at.is_none() && along.is_none() && between.is_none() && !fit && !path_placed {
            self.diags.push(
                Diag::warning("W0513", format!("`{name}` is not placed: it stands at the part's origin (0, 0, 0)"), span)
                    .path(format!("{}.{name}", pm.name))
                    .fix("place it on a face with `on …` (and `at …`), or give its point with `at {x: …, y: …, z: …}`; if it is meant to stand there, say so: `at {x: 0, y: 0, z: 0}`"),
            );
        }
        // A face split by a later feature, used with no point: refuse rather than stand in the gap.
        if at.is_none() && let Some((v, s)) = &on {
            self.split_refusal(pm, v, *s)?;
        }
        // Where: one placement per face instance named by `on` (or the part origin).
        let mut targets: Vec<Placed> = Vec::new();
        match &on {
            None => targets.push(Placed { frame: Frame::WORLD, lo: v2(0.0, 0.0), hi: v2(0.0, 0.0), area: 0.0, round: None, ball: None, outline: None, rounded: None, free: None }),
            Some((v, s)) => {
                for t in self.targets(pm, v, *s)? {
                    targets.push(match t {
                        Target::Flat(fp) => Placed { frame: fp.frame, lo: fp.lo, hi: fp.hi, area: fp.area, round: None, ball: None, outline: fp.outline.clone(), rounded: fp.rounded.clone(), free: None },
                        Target::Free(fp) => Placed { frame: fp.mid, lo: v2(0.0, 0.0), hi: v2(0.0, 0.0), area: 0.0, round: None, ball: None, outline: None, rounded: None, free: Some(fp) },
                        Target::Ball(bp) => {
                            let (a, lat) = bp.default_spot();
                            Placed { frame: bp.frame_at(a, lat), lo: v2(0.0, 0.0), hi: v2(0.0, 0.0), area: 0.0, round: None, ball: Some(bp), outline: None, rounded: None, free: None }
                        }
                        Target::Round(rp) => {
                            let rp = canonical(rp);
                            Placed { frame: rp.frame_at(rp.mid.dot(rp.axis.y).datan2(rp.mid.dot(rp.axis.x)), (rp.h0 + rp.h1) / 2.0), lo: v2(0.0, 0.0), hi: v2(0.0, 0.0), area: 0.0, round: Some(rp), ball: None, outline: None, rounded: None, free: None }
                        }
                    });
                }
            }
        }
        // `at`: points on each placement face. On several flat faces at once, each point goes
        // on the faces it lies within, when every point lies within one (`on tabs.top at tabs`,
        // one hole per tab); otherwise every point goes on every face.
        let inside = |t: &Placed, p: Vec3| {
            let l = t.frame.to_local(p);
            l.x >= t.lo.x - 1e-6 && l.x <= t.hi.x + 1e-6 && l.y >= t.lo.y - 1e-6 && l.y <= t.hi.y + 1e-6
        };
        // A set counted from a face's middle (`corners(58, 49)`) is counted from the middle of all
        // the copies when that puts every point on one of them, and counted from each it does
        // not: `posts … at pts`, then `holes … on posts.top at pts` is one hole in each post.
        let mut pair = false;
        let mut whole: Option<Frame> = None;
        if let Some((v, s)) = &at
            && on.is_some()
            && targets.len() > 1
            && targets.iter().all(|t| t.ball.is_none() && t.round.is_none() && t.free.is_none())
        {
            let mut per: Vec<Vec<bool>> = Vec::new();
            for t in &targets {
                let n = t.frame.z;
                let raw = self.points(pm, v, *s, &t.frame)?;
                per.push(raw.into_iter().map(|p| inside(t, p - n * n.dot(p - t.frame.origin))).collect());
            }
            let k = per.iter().map(|x| x.len()).min().unwrap_or(0);
            pair = k > 0 && per.iter().all(|x| x.len() == k) && (0..k).all(|i| per.iter().any(|x| x[i])) && per.iter().any(|x| x.iter().any(|b| !b));
            let first = &targets[0].frame;
            let level = |t: &Placed| t.frame.z.dot(first.z) > 1.0 - 1e-9 && first.z.dot(t.frame.origin - first.origin).abs() < 1e-6;
            if !pair && per.iter().any(|x| x.iter().any(|b| !b)) && targets.iter().all(level) {
                let mid = targets.iter().fold(Vec3::ZERO, |a, t| a + t.frame.origin) * (1.0 / targets.len() as f64);
                let all = Frame { origin: mid, ..*first };
                let raw = self.points(pm, v, *s, &all)?;
                if raw.iter().all(|p| targets.iter().any(|t| inside(t, *p - t.frame.z * t.frame.z.dot(*p - t.frame.origin)))) {
                    (pair, whole) = (true, Some(all));
                }
            }
        }
        let mut frames: Vec<(Frame, &Placed)> = Vec::new();
        for t in &targets {
            if let Some(fp) = &t.free {
                if matches!(sh.kind, ShapeKind::Pocket { .. }) {
                    return Err(Fail::D(Diag::error("E0534", "a pocket follows a flat face; this face is curved", on.as_ref().unwrap().1).fix("cut a box or slot of the size you want instead")));
                }
                let spots = match &at {
                    None => vec![t.frame],
                    Some((v, s)) => fp.frames(pm.body.as_ref().expect("a free-form face is on the body"), v, *s)?,
                };
                for fr in spots {
                    frames.push((fr, t));
                }
                continue;
            }
            if let Some(bp) = &t.ball {
                if matches!(sh.kind, ShapeKind::Pocket { .. }) {
                    return Err(Fail::D(Diag::error("E0534", "a pocket follows a flat face; this face is curved", on.as_ref().unwrap().1).fix("cut a box or slot of the size you want instead")));
                }
                let spots = match &at {
                    None => vec![t.frame],
                    Some((v, s)) => ball_frames(bp, v, *s)?,
                };
                for fr in spots {
                    frames.push((fr, t));
                }
                continue;
            }
            if let Some(rp) = &t.round {
                if matches!(sh.kind, ShapeKind::Pocket { .. }) {
                    return Err(Fail::D(Diag::error("E0534", "a pocket follows a flat face; this face is round", on.as_ref().unwrap().1).fix("cut a box or slot of the size you want instead")));
                }
                let spots = match &at {
                    // The middle of the face: half way up, and half way round a part-way face.
                    None => vec![rp.frame_at(rp.mid.dot(rp.axis.y).datan2(rp.mid.dot(rp.axis.x)), (rp.h0 + rp.h1) / 2.0)],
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
                None => vec![on.as_ref().and_then(|(v, _)| self.lined_up(pm, v, &sh, &t.frame)).unwrap_or(t.frame.origin)],
                Some((v, s)) => {
                    let mut raw = self.points(pm, v, *s, whole.as_ref().unwrap_or(&t.frame))?;
                    // On a leaning face a coordinate left out follows from the others: `{x: 20}`
                    // is on the slope, not at the height of its middle.
                    if !keep && n.x.abs().max(n.y.abs()).max(n.z.abs()) < 1.0 - 1e-9 {
                        let recs: Vec<&Value> = match v {
                            Value::List(xs) => xs.iter().collect(),
                            v => vec![v],
                        };
                        if recs.len() == raw.len() {
                            for (r, p) in recs.iter().zip(&mut raw) {
                                let Value::Record(keys) = r else { continue };
                                let off = n.dot(*p - t.frame.origin);
                                let left = [("x", n.x), ("y", n.y), ("z", n.z)].into_iter().filter(|(k, c)| c.abs() > 1e-6 && !keys.iter().any(|(g, _)| g == k)).max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()));
                                match left {
                                    Some(("x", c)) => p.x -= off / c,
                                    Some(("y", c)) => p.y -= off / c,
                                    Some((_, c)) => p.z -= off / c,
                                    None => {}
                                }
                            }
                        }
                    }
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
                if pair && !inside(t, p) {
                    continue;
                }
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
            // Any direction: an axis, a vector, a flat face's outward normal, or `outward` /
            // `inward` (each copy away from / toward the middle of them all).
            let law = match (dv, radial_along) {
                (_, Some((out, _))) => crate::everyday::Along::Radial { out },
                (Value::Faces(..), _) => {
                    let fs = self.flat_faces(pm, dv, *ds, "`along` a face", "a round face has no one direction: use `along outward` for copies round a centre, or give a vector (`along [1, 0, 1]`)")?;
                    let n = fs[0].frame.z;
                    if fs.iter().any(|f| f.frame.z.dot(n) < 1.0 - 1e-9) {
                        return Err(Fail::D(
                            Diag::error("E0654", format!("`along {}` names faces that point different ways, so it gives no one direction", dv.describe()), *ds)
                                .fix("name one face (`along posts[1].top`), or give the direction (`along [1, 0, 1]`)"),
                        ));
                    }
                    crate::everyday::Along::Fixed(n)
                }
                _ => match crate::everyday::vector(dv) {
                    Some((d, shown)) if d.length() > 1e-9 => {
                        let _ = shown;
                        crate::everyday::Along::Fixed(d.normalized())
                    }
                    Some(_) => return Err(Fail::D(Diag::error("E0654", "`along` needs a direction with some length; this vector is all zeros", *ds).fix("e.g. along [1, 1, 0]"))),
                    None => {
                        return Err(Fail::D(
                            Diag::error("E0540", format!("`along` takes a direction like +x or -y, a vector like [1, 0, 1], a flat face (out of it), or `outward`; got {}", dv.describe()), *ds),
                        ));
                    }
                },
            };
            if matches!(through, Some((Through::Wall, _))) {
                return Err(Fail::D(Diag::error("E0540", "`through wall` needs a face to measure the wall from", *ds).fix("give `depth:` or use plain `through`")));
            }
            if matches!(sh.kind, ShapeKind::Pocket { .. }) {
                return Err(Fail::D(Diag::error("E0540", "a pocket follows a face: place it `on` one", *ds)));
            }
            let cutting = matches!(mode, Mode::Cut | Mode::Intersect);
            let pts = match &at {
                None => vec![Vec3::ZERO],
                Some((v, s)) => self.points(pm, v, *s, &Frame::WORLD)?,
            };
            let dirs = law.dirs(&pts, *ds)?;
            if cutting && matches!(through, Some((Through::All, _))) {
                // Through everything on the line: start far back, run twice as far.
                // Far enough from every point to clear the whole body, wherever the point is.
                free_through = pm.body.as_ref().and_then(|b| b.bounds()).map_or(1000.0, |(lo, hi)| {
                    let far = pts.iter().map(|p| (p.x - lo.x).abs().max((p.x - hi.x).abs()).dhypot((p.y - lo.y).abs().max((p.y - hi.y).abs())).dhypot((p.z - lo.z).abs().max((p.z - hi.z).abs()))).fold(0.0, f64::max);
                    far + 2.0 * MARGIN
                });
            }
            // Radial copies cut `through` run from the middle out (or in to it), so opposite
            // copies do not cut the same line twice.
            let radial_from = match law {
                crate::everyday::Along::Radial { out } if free_through > 0.0 => Some((crate::everyday::middle(&pts), out)),
                _ => None,
            };
            // Cutters sink along -z of their frame: point z back against the direction.
            frames = pts
                .into_iter()
                .zip(dirs)
                .map(|(p, dir)| {
                    let start = match radial_from {
                        // A screw head sits at the point given, and the hole runs in from there.
                        _ if matches!(sh.kind, ShapeKind::Hole { .. }) => p,
                        Some((c, out)) => {
                            let c = p - dir * (p - c).dot(dir);
                            if out { c } else { c - dir * (2.0 * free_through) }
                        }
                        None => p - dir * free_through,
                    };
                    (crate::everyday::free_frame(start, if cutting { -dir } else { dir }, dir), &targets[0])
                })
                .collect();
        }
        // `rib between a and b`: copies along the corner of two faces (see `everyday`).
        let gusset_geo = self.gusset_frames(pm, sh, &between, &at, on.is_some() || along.is_some(), &targets[0], &mut frames, span)?;
        if gusset_geo.is_some() && !matches!(mode, Mode::Add) {
            return Err(Fail::D(Diag::error("E0651", "a rib or gusset is added to a corner of the part: write `add rib() between …`", span).fix("start the line with `add`; a part's first feature makes its body, so a rib comes after the faces it joins")));
        }
        if frames.is_empty() {
            return Err(Fail::D(Diag::error("E0504", "this feature has no placement: its list of places is empty with these params", span)
                .fix("where none is right for some sizes, make the copies in a loop of lines, which may go round no times: `for i in 1..n if … { slot[i] = cut … at {x: …} }`; else keep the param where at least one is left")));
        }
        if let Some((out, rs)) = radial_spin {
            let mut fs: Vec<Frame> = frames.iter().map(|(f, _)| *f).collect();
            crate::everyday::spin_radial(&mut fs, out, rs)?;
            for ((f, _), g) in frames.iter_mut().zip(fs) {
                *f = g;
            }
        }
        // Letters cut out of a part from inside it (`cut text(…) at {x, y, z}` reaches up out of
        // its point) are read from where they come out, not from the point they start at: the
        // same cut, made from its far end.
        let mut from_end = vec![false; frames.len()];
        if on.is_none()
            && matches!(mode, Mode::Cut)
            && crate::text::is_text(sh)
            && let (Some(body), Some(h)) = (&pm.body, sh.h)
        {
            for (k, (fr, _)) in frames.iter_mut().enumerate() {
                let way = if free { -fr.z } else { fr.z };
                let (from, to) = (fr.origin + way * (1e-3 * h), fr.origin + way * h);
                if !free || (crate::inside_body(body, from) && !crate::inside_body(body, to)) {
                    *fr = crate::everyday::free_frame(to, way, way);
                    from_end[k] = true;
                }
            }
        }
        // An outline placed `along` a level direction is drawn as seen from the side: its
        // second coordinate is up (+z) whichever way it runs; `along -z`, as seen from above.
        // Where the frame would point it the other way, the same slab is extruded from its far
        // end instead. Told from the direction alone, before `spin` and `tilt` turn it: a turned
        // outline is the unturned one, turned.
        let flips: Vec<bool> = frames
            .iter()
            .map(|(fr, _)| {
                free && matches!(sh.kind, ShapeKind::Prism(_) | ShapeKind::Sized { .. })
                    && if fr.z.z.abs() > 1.0 - 1e-9 { fr.y.y < -0.5 } else { fr.y.z < -1e-9 }
            })
            .collect();
        // `spin <angle>`: turn the feature about its own axis, counter-clockwise seen from
        // outside the face (or looking back down its `along` direction).
        if let Some((sv, ss)) = &spin {
            let a = match sv {
                Value::Num(a, None) => a.to_radians(),
                Value::Num(a, Some(d)) if *d == ploceus_lang::units::Dim::ANGLE => *a,
                other => return Err(Fail::D(Diag::error("E0539", format!("`spin` is an angle, got {}", other.describe()), *ss).fix("e.g. spin 45"))),
            };
            if matches!(sh.kind, ShapeKind::Pocket { .. }) {
                return Err(Fail::D(Diag::error("E0539", "a pocket follows its face and cannot be spun", *ss).fix("cut a box or rounded_box of the size you want, with `spin`")));
            }
            // (A cutter's own z points back against its `along` direction: turned the other way
            // about that, so a socket and the shaft in it turn alike.)
            let back = free && matches!(mode, Mode::Cut | Mode::Intersect);
            for (k, (fr, _)) in frames.iter_mut().enumerate() {
                let (s_, c_) = if back && !from_end[k] { -a } else { a }.dsin_cos();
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
                Value::Num(a, Some(d)) if *d == ploceus_lang::units::Dim::ANGLE => *a,
                other => return Err(Fail::D(Diag::error("E0538", format!("`tilt` is an angle, got {}", other.describe()), *ts).fix("e.g. tilt 30 toward +x"))),
            };
            if theta.abs() > 75f64.to_radians() {
                return Err(Fail::D(Diag::error("E0538", format!("`tilt` leans at most 75 degrees (got {})", trim(theta.to_degrees())), *ts).fix("to turn it on its side or over, say which way it goes: `along +x`, `along -z`")));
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
            let whole = matches!(sh.kind, ShapeKind::Cone { .. } | ShapeKind::Revolve { .. }) && on.is_none() && !cutting_mode;
            if theta != 0.0 && !whole && matches!(sh.kind, ShapeKind::Cone { .. } | ShapeKind::Hole { .. } | ShapeKind::Revolve { .. } | ShapeKind::Pocket { .. }) {
                return Err(Fail::D(
                    Diag::warning("E0906", "a cone, countersink, counterbore, revolve or pocket on a face cannot be tilted yet", *ts)
                        .fix("place it by coordinates and say which way it goes: `cone(…) at {x: …, y: …, z: …} along [0.5, 0, 1]`; or tilt a plain hole, cylinder, box or slot"),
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
                // A cutter on a face (or `along`) drills in, down its flipped axis, so its far end is
                // the bottom; one placed by coordinates stands at its point and reaches up like an
                // added shape, its far end the top.
                let ang = if cutting_mode && (on.is_some() || free) { -theta } else { theta };
                let rot = |v: Vec3| v * ang.dcos() + axis.cross(v) * ang.dsin() + axis * (axis.dot(v) * (1.0 - ang.dcos()));
                *fr = Frame { origin: fr.origin, x: rot(fr.x), y: rot(fr.y), z: rot(fr.z) };
            }
            lean = theta.abs().dtan();
        }
        let _ = cutting_mode;
        // A snap hook points its hook `toward` a direction along the face it stands on.
        let snap = matches!(&sh.kind, ShapeKind::Freeform(f) if matches!(f.as_ref(), crate::freeform::Spec::Snap(_)));
        // A side-loaded nut trap's slot, a flexure's bending: the same, from its arguments.
        let mech_dir = crate::mech::toward(&sh.kind);
        if let Some(dir) = mech_dir {
            for (fr, _) in frames.iter_mut() {
                let d = dir - fr.z * dir.dot(fr.z);
                if d.length() < 1e-6 {
                    return Err(Fail::D(
                        Diag::error("E0538", format!("`{name}` points {} along the face it is on, but that is straight out of the face", world_dir_name(dir)), span)
                            .fix(format!("pick a direction along the face (square to {})", world_dir_name(fr.z))),
                    ));
                }
                let x = d.normalized();
                *fr = Frame { origin: fr.origin, x, y: fr.z.cross(x), z: fr.z };
            }
        } else if snap {
            let Some((dv, ds)) = &toward else {
                return Err(Fail::D(
                    Diag::error("E0577", "which way does the hook point? a snap hook needs `toward`", span)
                        .fix("add `toward +y` (along the face it stands on: the side its catch is on, out through the wall's window or under the ledge it grips)"),
                ));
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
            for (fr, _) in frames.iter_mut() {
                let d = dir - fr.z * dir.dot(fr.z);
                if d.length() < 1e-6 {
                    return Err(Fail::D(
                        Diag::error("E0538", format!("`toward` points along the arm (straight out of the face it stands on, {}): the hook points sideways, along the face", world_dir_name(fr.z)), *ds)
                            .fix("pick a direction along the face: the side the catch is on"),
                    ));
                }
                let x = d.normalized();
                *fr = Frame { origin: fr.origin, x, y: fr.z.cross(x), z: fr.z };
            }
        } else if tilt.is_none()
            && let Some((_, ds)) = &toward
        {
            return Err(Fail::D(Diag::error("E0538", "`toward` goes with `tilt` (which way to lean) or a snap hook (which way it points)", *ds).fix("e.g. `tilt 20 toward +x`, or leave it out")));
        }

        // A fit hole (`hole(d: 8, fit: slide)`) is cut for the way it lies on the bed.
        let (fitted, fit_note) = crate::printing::fits::orient(sh, frames.first().map(|f| f.0.z), pm);
        let sh = fitted.as_ref().unwrap_or(sh);
        let flipped = |start: &Frame, len: f64| Frame { origin: start.origin + start.z * len, x: start.x, y: -start.y, z: -start.z };
        // Which way is up when this part is printed (for holes printed sideways).
        let print_up = crate::everyday::print_up(&pm.name);
        // Set when a pocket could not follow its face's curved sides and is the rectangle round them.
        let boxed = std::cell::Cell::new(false);
        // Profile in each frame.
        let profile_for = |t: &Placed, fr: &Frame| -> R<(Profile, Frame)> {
            match &sh.kind {
                ShapeKind::Prism(p) => Ok((p.clone(), *fr)),
                ShapeKind::Sized { x, y, z } => Ok((Profile::rect(axis_size(*x, *y, *z, fr.x, span)?, axis_size(*x, *y, *z, fr.y, span)?), *fr)),
                ShapeKind::Component { .. } | ShapeKind::Fit { .. } | ShapeKind::Freeform(_) => Ok((comp_profile.clone().unwrap_or_else(|| Profile::circle(1.0, "side")), *fr)),
                // Revolved shapes build their own profile; this one only fixes the frame.
                ShapeKind::Cone { r0, .. } => Ok((Profile::circle(*r0, "side"), *fr)),
                ShapeKind::Hole { r, .. } => Ok((Profile::circle(*r, "bore"), *fr)),
                ShapeKind::Revolve { profile, .. } => Ok((profile.clone(), *fr)),
                ShapeKind::Ball { r, .. } => Ok((Profile::circle(*r, "side"), *fr)),
                ShapeKind::Dome { a, .. } => Ok((Profile::circle(*a, "side"), *fr)),
                // Holes shaped for the way the part prints; ribs sized to their corner.
                ShapeKind::Everyday(spec) => match spec.as_ref() {
                    crate::everyday::Spec::PrintHole { r, form } => Ok((crate::everyday::print_hole(*r, *form, fr, print_up.0).0, *fr)),
                    crate::everyday::Spec::Gusset(_) => Ok((gusset_geo.as_ref().map(|g| g.profile.clone()).unwrap_or_else(|| Profile::circle(1.0, "side")), *fr)),
                    crate::everyday::Spec::Boss { d, .. } => Ok((Profile::circle(d / 2.0, "side"), *fr)),
                },
                ShapeKind::Pocket { inset, r } => {
                    if on.is_none() {
                        return Err(Fail::D(Diag::error("E0505", "a pocket is cut into a face: add `on <face>`", span)));
                    }
                    let (w, d) = (t.hi.x - t.lo.x - 2.0 * inset, t.hi.y - t.lo.y - 2.0 * inset);
                    if w <= 0.0 || d <= 0.0 {
                        return Err(Fail::D(Diag::error("E0506", format!("inset {} leaves nothing of a {} x {} face", trim(*inset), trim(t.hi.x - t.lo.x), trim(t.hi.y - t.lo.y)), span)));
                    }
                    // A face that is not an upright rectangle (a hexagon, an L, a triangle), its
                    // corners sharp or rounded: its outline moved in by `inset`, a sharp corner
                    // mitred, a rounded one with what the inset leaves of its radius.
                    let corners = t.outline.as_ref().map(|o| o.iter().map(|&p| (p, 0.0)).collect::<Vec<_>>()).or_else(|| t.rounded.clone());
                    let upright = |pts: &[(ploceus_geom::Vec2, f64)]| {
                        pts.len() == 4 && pts.iter().all(|(p, _)| ((p.x - t.lo.x).abs() < 1e-6 || (p.x - t.hi.x).abs() < 1e-6) && ((p.y - t.lo.y).abs() < 1e-6 || (p.y - t.hi.y).abs() < 1e-6))
                    };
                    if let Some(at) = corners.as_ref().filter(|c| !upright(c)) {
                        let pts: Vec<ploceus_geom::Vec2> = at.iter().map(|c| c.0).collect();
                        let inner = inset_outline(&pts, *inset).ok_or_else(|| {
                            Fail::D(Diag::error("E0506", format!("inset {} leaves nothing of this face's outline (its narrowest part is under {} across)", trim(*inset), trim(2.0 * inset)), span))
                        })?;
                        let n = pts.len();
                        let corners: Vec<(ploceus_geom::Vec2, f64)> = (0..n)
                            .map(|i| {
                                let rc = at[i].1;
                                let out = (pts[i] - pts[(i + n - 1) % n]).cross(pts[(i + 1) % n] - pts[i]) > 0.0;
                                let kept = if rc <= 0.0 { 0.0 } else if out { (rc - inset).max(0.0) } else { rc + inset };
                                (inner[i], r.max(kept))
                            })
                            .collect();
                        let prof = ploceus_kernel::polygon(&corners).map_err(|e| Fail::D(Diag::error("E0506", format!("the pocket's outline: {e}"), span).fix("use a smaller `r` or `inset`")))?;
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
                    // (Not straight sides and rounds, nor a slot's two half circles.)
                    if corners.is_none() && t.area > 0.0 && !rel(rc, fw.min(fd) / 2.0) {
                        boxed.set(true);
                    }
                    Ok((Profile::rounded_rect(w, d, r.max(corner).min(w / 2.0).min(d / 2.0)), Frame { origin: c, ..*fr }))
                }
            }
        };

        let cutting = matches!(mode, Mode::Cut | Mode::Intersect);
        // `draft <angle>`: the sides lean in going away from the face (out of an added shape,
        // into a cut), the outline as written at the face.
        let taper = match &draft {
            None => None,
            Some((v, ds)) => Some(crate::freeform::draft_taper(v, *ds, &sh.kind)?),
        };
        // A rib's draft leans its two flat sides in going up from the floor (`t` is its
        // thickness there): it thins toward its tip, which must stay printable.
        let mut rib_note = String::new();
        let taper = match (taper, &gusset_geo, &draft) {
            (Some(tp), Some(g), Some((v, ds))) => {
                let (tp, note) = crate::everyday::rib_draft(g, tp, matches!(v, Value::Words(w) if w.len() == 1 && w[0] == "auto"), crate::printer::current().min_wall(), name, &pm.name, *ds)?;
                rib_note = note.0;
                if let Some(w) = note.1 {
                    self.diags.push(w);
                }
                tp
            }
            (t, _, _) => t,
        };
        let mut tools: Vec<Body> = Vec::new();
        let mut insts: Vec<Inst> = Vec::new();
        // Where lettering stands, for joining it to its face without a general boolean.
        let mut text_at: Vec<Frame> = Vec::new();
        let mut text_off = false;
        // Shapes wrapped onto a curved face: what the direct join needs (`crate::wrap::imprint`).
        let mut wrap_at: Vec<(Profile, crate::wrap::FaceGeom, Frame)> = Vec::new();
        let multi = frames.len() > 1;
        let mut extra = String::new();
        // Textures and wrapped shapes, for the digest line.
        let mut follows = String::new();
        for (k, (fr, t)) in frames.iter().enumerate() {
            // A texture covers its whole face: one tool per face, however many copies.
            if let Some(tx) = crate::texture::spec(sh) {
                if on.is_none() {
                    return Err(Fail::D(Diag::error("E0664", "a texture covers a face: put it `on` one", span).fix(format!("e.g. `{name} = cut knurl(pitch: 1.2, depth: 0.4) on knob.side`"))));
                }
                if let Some((_, s)) = &at {
                    return Err(Fail::D(Diag::error("E0664", "a texture covers the whole face it is on: leave out `at`", *s)));
                }
                // Copies only where the whole of one lies on the face (clear of holes, grooves
                // and edges).
                let empty = ploceus_kernel::Body::default();
                let keep = crate::texture::on_face_of(pm.body.as_ref().unwrap_or(&empty));
                let (tool, what) = crate::texture::build(tx, &face_geom(t), cutting, name, &keep, pm.body.as_ref().unwrap_or(&empty), span)?;
                follows = what;
                // (Its middle from its box: integrating hundreds of copies only to place a
                // point is too slow, and the copies spread evenly over the face.)
                let mid = tool.bounds().map(|(lo, hi)| (lo + hi) * 0.5);
                insts.push(Inst { frame: *fr, faces: instance_faces(&tool, matches!(mode, Mode::Cut)), centroid: mid.unwrap_or(fr.origin), number: if multi { k as u32 + 1 } else { 0 }, entry: (fr.origin, fr.z), extent: None });
                tools.push(tool);
                continue;
            }
            let (profile, fr) = profile_for(t, fr)?;
            // On a round face the surface falls away from the tangent plane at the feature's
            // sides: added shapes start that much lower so they meet it, cutters stick out
            // that much further (the inside of a bore curves the other way).
            let ext = profile_extent(&profile);
            let sag = match &t.round {
                None if let Some(fp) = &t.free => {
                    // Curved every way: the foot falls away by as much as the tightest bend
                    // there over the feature's reach (on its tangent plane).
                    let r = fp.bend(pm.body.as_ref().expect("a free-form face is on the body"), &fr);
                    let w = ext.length();
                    if !r.is_finite() { 1e-3 } else if w >= r - 1e-6 { r } else { r - (r * r - w * w).max(0.0).sqrt() + 1e-3 }
                }
                None if let Some(bp) = &t.ball => {
                    // Curved both ways: the foot falls away all round, by as much as the
                    // tightest bend there over the feature's reach.
                    let lat = (fr.origin - bp.axis.origin).dot(bp.axis.z).clamp(-bp.minor, bp.minor) / bp.minor;
                    let r = bp.bend(lat.dasin());
                    let w = ext.length();
                    if w >= r - 1e-6 { r } else { r - (r * r - w * w).max(0.0).sqrt() + 1e-3 }
                }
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
            // (Placed freely there is no face to meet, and a plate is as thick as it says.)
            let sag = sag + if lean > 0.0 && (on.is_some() || cutting_mode) { reach * lean + 1e-3 } else { 0.0 };
            // Text on a curved face, or a flat outline told to `wrap`: drawn flat and wrapped
            // onto the face, its depth along the face's normal everywhere.
            if crate::wrap::wraps(sh, t.round.is_some() || t.ball.is_some() || t.free.is_some(), wrap.is_some()) {
                let geom = match (&t.free, pm.body.as_ref()) {
                    // A free-form face: the surface under the placement, projected onto.
                    (Some(fp), Some(b)) if t.round.is_none() && t.ball.is_none() => {
                        let f = fp.nearest_face(b, fr.origin);
                        crate::wrap::FaceGeom::Free { surface: b.surface_of(f).clone(), sense: b.faces[f.ix()].sense, bend: fp.bend(b, &fr), axis: crate::wrap::revolution_axis(b.surface_of(f)) }
                    }
                    _ => face_geom(t),
                };
                let mut tool = crate::wrap::tool(sh, &profile, &geom, &fr, cutting, name, span)?;
                if multi {
                    tool.rename(|t| t.instance = k as u32 + 1);
                }
                follows = crate::wrap::describe(&geom).to_string();
                // (Its middle from its box: integrating fitted walls per copy is slow.)
                let mid = tool.bounds().map_or(fr.origin, |(lo, hi)| (lo + hi) * 0.5);
                insts.push(Inst { frame: fr, faces: instance_faces(&tool, matches!(mode, Mode::Cut)), centroid: mid, number: if multi { k as u32 + 1 } else { 0 }, entry: (fr.origin, fr.z), extent: None });
                wrap_at.push((profile.clone(), geom, fr));
                tools.push(tool);
                continue;
            }
            if crate::text::is_text(sh) {
                text_at.push(fr);
                // (Said for the first copy that runs off.)
                if on.is_some() && !matches!(mode, Mode::Intersect) && through.is_none() && !pm.given && !text_off
                    && let Some(body) = &pm.body
                    && let Some(d) = crate::text::off_the_face(sh, &fr, &on.as_ref().map_or("its face".to_string(), |(v, _)| v.describe()), &|p| crate::inside_body(body, p))
                {
                    text_off = true;
                    let mut d = d.path(format!("{}.{name}", pm.name));
                    d.span = span;
                    self.diags.push(d);
                }
            }
            let tool = if let Some(cb) = &comp {
                // Added: stands on the face, its +z out of it. Cut: sunk into the face, its +z
                // going in (turned over about its x axis).
                // A sweep or loft on a round face starts that much lower, so it meets it.
                let sunk = if matches!(sh.kind, ShapeKind::Freeform(_)) && (t.round.is_some() || t.ball.is_some() || t.free.is_some()) && !cutting { Frame { origin: fr.origin - fr.z * sag, ..fr } } else { fr };
                // Not on a face and not `along`: like an added shape and like a plain cutter,
                // it stands at its point and reaches up +z.
                let mut stands = if cutting && !fit && (on.is_some() || free || from_end[k]) { fr.flipped() } else { sunk };
                if let ShapeKind::Freeform(spec) = &sh.kind
                    && let crate::freeform::Spec::Thread { d, pitch, len, real, size, mates } = spec.as_ref()
                {
                    // (Its ridge starts half a pitch up its axis, over the axis's x.)
                    let rec = |f: &Frame| crate::checks::ThreadRec::new(name, size, *d, *pitch, *real, cutting, &fr, sh.h.unwrap_or(*len), f.to_world(v3(d / 2.0, 0.0, pitch / 2.0)));
                    if let Some((other, feature)) = mates {
                        let turn = self.in_step(&rec(&stands), *other, feature, stands.z, span)?;
                        let (s, c) = turn.to_radians().dsin_cos();
                        stands = Frame { x: stands.x * c + stands.y * s, y: stands.y * c - stands.x * s, ..stands };
                    }
                    pm.threads.push(rec(&stands));
                }
                if let Some(spec) = crate::mech::spec_of(&sh.kind) {
                    pm.mechs.push(crate::mech::MechRec { feature: name.to_string(), spec: spec.clone(), cutting, frame: fr, span });
                }
                if let Some((spec, inner)) = &comp_gear {
                    pm.mechs.push(crate::mech::MechRec { feature: name.to_string(), spec: spec.clone(), cutting, frame: stands.compose(inner), span });
                }
                // Sized where it lands: a nut trap's slot out to the edge, a hinge's groove.
                let refit = crate::mech::refit(&sh.kind, pm.body.as_ref(), &fr, name, span)?;
                let cb = refit.as_ref().unwrap_or(cb);
                cb.placed(&stands)
            } else if cutting {
                let revolved = matches!(sh.kind, ShapeKind::Revolve { .. } | ShapeKind::Ball { .. } | ShapeKind::Dome { .. });
                // Both a depth and `through`: the depth is dropped. Say so, the two ask for
                // different cuts.
                // Only where it matters: plain `through` (`through wall` stops at the wall anyway)
                // and a depth short of the part's own size that way.
                let across = pm.body.as_ref().and_then(|b| b.bounds()).map_or(0.0, |(lo, hi)| {
                    let d = hi - lo;
                    (d.x * fr.z.x).abs() + (d.y * fr.z.y).abs() + (d.z * fr.z.z).abs()
                });
                // Material past the depth, straight in from the placement point: the depth would
                // have stopped short of it, `through` cuts it.
                let beyond = |h: f64| {
                    pm.body.as_ref().is_some_and(|b| (0..12).any(|k| crate::inside_body(b, fr.origin - fr.z * (h + 0.5 + (across - h) * k as f64 / 11.0))))
                };
                if let (Some((Through::All, ts)), Some(h), false) = (through, sh.h, revolved)
                    && h < across - 0.5
                    && beyond(h)
                {
                    self.diags.push(
                        Diag::warning("W0550", format!("`{name}` gives a depth ({} mm) and `through`: it is cut through everything in its way and the depth is not used", trim(h)), ts)
                            .fix("keep one: the depth (its `depth:` or `h:`) for a blind cut that stops there, or `through` (`through wall` for one wall only) and no depth"),
                    );
                }
                let depth = match through {
                    _ if revolved => 0.0,
                    Some((Through::All, _)) if free => 2.0 * free_through,
                    Some((Through::All, _)) => {
                        let b = pm.body.as_ref().and_then(|b| b.bounds());
                        b.map_or(1000.0, |(lo, hi)| (hi - lo).length() + 2.0 * MARGIN)
                    }
                    Some((Through::Wall, ts)) => self.wall(pm, &fr, profile_extent(&profile), sag, ts)?,
                    Some((Through::Depth(d), _)) => d + MARGIN,
                    None if let ShapeKind::Sized { x, y, z } = sh.kind => axis_size(x, y, z, fr.z, span)?,
                    None => sh.h.ok_or_else(|| {
                        Fail::D(Diag::error("E0507", "how deep? this cut has no depth", span).fix("add `depth: <length>` to the shape, or `through`"))
                    })?,
                };
                match turned(&sh.kind, true, on.is_some() || free, depth, span)? {
                    Some((p, angle)) => {
                        // Cut `along` a direction, the turn runs the way an added one does there:
                        // the other way round about the cutter's axis, which points back.
                        let (kind, names) = match &sh.kind {
                            ShapeKind::Revolve { profile, angle, start } if free => {
                                (ShapeKind::Revolve { profile: profile.clone(), angle: *angle, start: -(start + angle) }, RevolveNames { feature: name, start: "end", end: "start" })
                            }
                            k => (k.clone(), RevolveNames::new(name)),
                        };
                        stretched(revolve(&turn_start(&fr, &kind), &p, angle, &names).map_err(|e| kernel(e, span))?, &kind, &fr).map_err(|e| kernel(e, span))?
                    }
                    None => {
                        let names = ExtrudeNames { feature: name, top: "opening", bottom: "floor" };
                        let (start, len) = if on.is_none() && !free {
                            // Not on a face: like an added shape, the cutter stands at its point
                            // and reaches up +z; `through` runs through everything up and down.
                            match through {
                                Some((Through::All, _)) => (Frame { origin: fr.origin - fr.z * depth, ..fr }, 2.0 * depth),
                                _ => (fr, depth),
                            }
                        } else {
                            let margin = if free { 0.0 } else { MARGIN };
                            (Frame { origin: fr.origin - fr.z * depth, ..fr }, depth + margin + sag)
                        };
                        if flips.get(k).copied().unwrap_or(false) {
                            // Built from its far end: the outline as written lies at the face,
                            // `len - depth` up from that end, and the draft runs the other way.
                            let names = ExtrudeNames { feature: name, top: "floor", bottom: "opening" };
                            match taper {
                                Some(t) => ploceus_kernel::extrude_drafted(&flipped(&start, len), &profile, len, t, len - (fr.origin - start.origin).dot(fr.z), &names),
                                None => extrude(&flipped(&start, len), &profile, len, &names),
                            }
                            .map_err(|e| kernel(e, span))?
                        } else {
                            match taper {
                                Some(t) => ploceus_kernel::extrude_drafted(&start, &profile, len, -t, (fr.origin - start.origin).dot(fr.z), &names),
                                None => extrude(&start, &profile, len, &names),
                            }
                            .map_err(|e| kernel(e, span))?
                        }
                    }
                }
            } else {
                let h = match (&up_to, sh.h) {
                    _ if let Some(g) = &gusset_geo => g.t,
                    _ if matches!(sh.kind, ShapeKind::Revolve { .. } | ShapeKind::Dome { .. }) => 0.0,
                    // A first-feature ball with no point given stands on z = 0 (or on the face it is
                    // put on); a ball given a point (`at {x, y, z}`) is centred there, first or not.
                    _ if let ShapeKind::Ball { r, .. } = sh.kind => if (matches!(mode, Mode::Base) || pm.body.is_none()) && !(on.is_none() && at.is_some()) { r } else { 0.0 },
                    (Some((v, s)), _) => {
                        // `up_to lid.bottom - 0.5`: that face's plane moved out of it (into it).
                        let (v, off) = match v {
                            Value::Extra(x) if let crate::everyday::Extra::FaceOffset { face, offset } = x.as_ref() => (face, *offset),
                            v => (v, 0.0),
                        };
                        let target = self.faces(pm, v, *s)?;
                        let tp = target[0].frame;
                        let h = (tp.origin + tp.z * off - fr.origin).dot(fr.z);
                        if h <= 0.0 {
                            return Err(Fail::D(Diag::error("E0508", format!("`up_to` face is {} mm below the start", trim(-h)), *s).fix("pick a face above the one this feature is on")));
                        }
                        h
                    }
                    (None, Some(h)) => h,
                    (None, None) if let ShapeKind::Sized { x, y, z } = sh.kind => axis_size(x, y, z, fr.z, span)?,
                    (None, None) => {
                        return Err(Fail::D(Diag::error("E0509", "how tall? this shape has no height", span).fix("add `h: <length>` to the shape, or `up_to <face>`")));
                    }
                };
                // A cone on a curved face starts that much lower, carried on along its own
                // slope, so its foot meets the face all round.
                let (kind_now, h_now, fr_now) = match sh.kind {
                    ShapeKind::Cone { r0, r1 } if sag > 0.0 && h > 0.0 && (t.round.is_some() || t.ball.is_some() || t.free.is_some()) => {
                        (ShapeKind::Cone { r0: r0 + (r0 - r1) / h * sag, r1 }, h + sag, Frame { origin: fr.origin - fr.z * sag, ..fr })
                    }
                    _ => (sh.kind.clone(), h, fr),
                };
                match turned(&kind_now, false, false, h_now, span)? {
                    Some((p, angle)) => stretched(revolve(&pole_in(&turn_start(&fr_now, &sh.kind), &sh.kind, h_now, pm.body.as_ref().filter(|_| on.is_none())), &p, angle, &RevolveNames::new(name)).map_err(|e| kernel(e, span))?, &sh.kind, &fr_now).map_err(|e| kernel(e, span))?,
                    None => {
                        let start = Frame { origin: fr.origin - fr.z * sag, ..fr };
                        if flips.get(k).copied().unwrap_or(false) {
                            let names = ExtrudeNames { feature: name, top: "bottom", bottom: "top" };
                            match taper {
                                Some(t) => ploceus_kernel::extrude_drafted(&flipped(&start, h + sag), &profile, h + sag, -t, h, &names),
                                None => extrude(&flipped(&start, h + sag), &profile, h + sag, &names),
                            }
                            .map_err(|e| kernel(e, span))?
                        } else {
                            match taper {
                                Some(t) if gusset_geo.is_some() => ploceus_kernel::extrude_tilted_caps(&start, &profile, h + sag, t, &ExtrudeNames::new(name)),
                                Some(t) => ploceus_kernel::extrude_drafted(&start, &profile, h + sag, t, sag, &ExtrudeNames::new(name)),
                                None => extrude(&start, &profile, h + sag, &ExtrudeNames::new(name)),
                            }
                            .map_err(|e| kernel(e, span))?
                        }
                    }
                }
            };
            let mut tool = tool;
            crate::everyday::split_named_roles(&mut tool);
            crate::everyday::number_hex_flats(&mut tool);
            if cutting && matches!(sh.kind, ShapeKind::Freeform(_)) && let Some(b) = &pm.body {
                crate::everyday::name_closed_end(&mut tool, b);
            }
            if gusset_geo.is_some() {
                crate::everyday::name_gusset_sides_along(&mut tool, fr.z);
            }
            world_sides(&mut tool, cutting);
            // What an `intersect` leaves is the shape itself: its faces look out, and its two ends
            // are a top and a bottom.
            if matches!(mode, Mode::Intersect) {
                for f in &mut tool.faces {
                    for role in std::iter::once(&mut f.tag.role).chain(f.merged.iter_mut().map(|m| &mut m.role)) {
                        let end = match role.as_str() {
                            "opening" => !free,
                            "floor" => free,
                            _ => continue,
                        };
                        *role = if end { "top" } else { "bottom" }.to_string();
                    }
                }
            }
            if multi {
                tool.rename(|t| t.instance = k as u32 + 1);
            }
            let mut inst = instance(&tool, fr, matches!(mode, Mode::Cut), if multi { k as u32 + 1 } else { 0 });
            if t.round.is_none() && t.ball.is_none() && t.free.is_none() && on.is_some() {
                inst.entry = (fr.origin, t.frame.z * if fr.z.dot(t.frame.z) < 0.0 { -1.0 } else { 1.0 });
            }
            insts.push(inst);
            tools.push(tool);
        }
        if multi {
            extra = format!(" x{}", frames.len());
        }
        extra.push_str(&self.everyday_note(pm, name, sh, &frames, print_up.clone(), gusset_geo.as_ref(), span));

        // `mirror x` (or `[x, y]`, or a flat face): each plane adds the mirror image of every
        // copy so far. Axis planes go through the middle of the part's first shape.
        if let Some((mv, ms)) = &mirror {
            let mid = pm.features.first().and_then(|f| f.extent).map_or(Vec3::ZERO, |(lo, hi)| (lo + hi) * 0.5);
            let mut planes: Vec<ploceus_geom::frame::Mirror> = Vec::new();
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
                        planes.push(ploceus_geom::frame::Mirror::new(if pm.features.is_empty() { Vec3::ZERO } else { mid }, n));
                    }
                    Value::Faces(..) => {
                        let fs = self.faces(pm, it, *ms)?;
                        planes.push(ploceus_geom::frame::Mirror::new(fs[0].frame.origin, fs[0].frame.z));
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
                    let mut inst = instance(&mt, mf, matches!(mode, Mode::Cut), 0);
                    inst.entry = (m.point(insts[k].entry.0), m.dir(insts[k].entry.1));
                    insts.push(inst);
                    frames.push((mf, frames[k].1));
                    tools.push(mt);
                }
            }
            for (k, (t, i)) in tools.iter_mut().zip(insts.iter_mut()).enumerate() {
                t.rename(|t| t.instance = k as u32 + 1);
                i.number = k as u32 + 1;
            }
            extra = format!(" x{}{}", tools.len(), if planes.len() == 1 { ", mirrored" } else { "" });
        }
        // `repeat 6 around z`: every copy so far turned about the axis, six in all.
        if let Some((Value::List(rv), rs)) = &repeat {
            let n = match &rv[0] {
                Value::Num(n, _) if *n >= 2.0 && *n <= 720.0 && (n - n.round()).abs() < 1e-9 => n.round() as usize,
                other => return Err(Fail::D(Diag::error("E0541", format!("`repeat` takes a whole number of copies, 2 to 720, got {}", other.describe()), *rs).fix("e.g. `repeat 6 around z`: 6 in all"))),
            };
            let axis = match &rv[1] {
                Value::Dir(d) => {
                    let z = match d.trim_start_matches(['+', '-']) {
                        "x" => Vec3::X,
                        "y" => Vec3::Y,
                        _ => Vec3::Z,
                    };
                    Frame::from_normal(Vec3::ZERO, if d.starts_with('-') { -z } else { z })
                }
                // Through a point, along the coordinate it leaves out: `{x: 40, y: 0}` is upright.
                Value::Record(fields) => {
                    let mut at = [None; 3];
                    for (k, v) in fields {
                        if let (Some(i), Value::Num(x, _)) = (["x", "y", "z"].iter().position(|n| n == k), v) {
                            at[i] = Some(*x);
                        }
                    }
                    let [x, y, z] = at;
                    let dir = match (x, y, z) {
                        (Some(_), Some(_), None) => Vec3::Z,
                        (Some(_), None, Some(_)) => Vec3::Y,
                        (None, Some(_), Some(_)) => Vec3::X,
                        _ => return Err(Fail::D(Diag::error("E0541", "`repeat … around` a point takes two of x, y, z: the axis runs along the third", *rs).fix("e.g. `repeat 6 around {x: 40, y: 0}`: the upright axis through there"))),
                    };
                    Frame::from_normal(v3(x.unwrap_or(0.0), y.unwrap_or(0.0), z.unwrap_or(0.0)), dir)
                }
                // `around body`, or `around body.side` of one turned from a profile: whatever is round of it has one axis.
                v if let Some(axis) = self.own_axis(pm, v, *rs) => axis,
                Value::Feature(_, n) => return Err(Fail::D(Diag::error("E0541", format!("`{n}` has no one axis to turn copies about: it is not round, or round about several"), *rs).fix("name one round face of it (`repeat 6 around hub.side`), an axis through 0, 0, 0 (`repeat 6 around z`) or one through a point (`repeat 6 around {x: 40, y: 0}`)"))),
                v => match self.targets(pm, v, *rs)?.first() {
                    Some(Target::Round(rp)) => rp.axis,
                    Some(Target::Ball(bp)) => bp.axis,
                    _ => return Err(Fail::D(Diag::error("E0541", format!("{} has no axis to turn copies about", v.describe()), *rs).fix("name a round face (`repeat 6 around hub.side`) or an axis through 0, 0, 0 (`repeat 6 around z`) or through a point (`repeat 6 around {x: 40, y: 0}`)"))),
                },
            };
            let home = Frame { origin: axis.to_local(Vec3::ZERO), x: axis.dir_to_local(Vec3::X), y: axis.dir_to_local(Vec3::Y), z: axis.dir_to_local(Vec3::Z) };
            let first = tools.len();
            for i in 1..n {
                let (s, c) = (std::f64::consts::TAU * i as f64 / n as f64).dsin_cos();
                let turned = Frame { origin: axis.origin, x: axis.x * c + axis.y * s, y: axis.y * c - axis.x * s, z: axis.z };
                let turn = turned.compose(&home);
                for k in 0..first {
                    let mt = tools[k].placed(&turn);
                    let mf = turn.compose(&frames[k].0);
                    let mut inst = instance(&mt, mf, matches!(mode, Mode::Cut), 0);
                    inst.entry = (turn.to_world(insts[k].entry.0), turn.dir_to_world(insts[k].entry.1));
                    insts.push(inst);
                    frames.push((mf, frames[k].1));
                    tools.push(mt);
                }
            }
            for (k, (t, i)) in tools.iter_mut().zip(insts.iter_mut()).enumerate() {
                t.rename(|t| t.instance = k as u32 + 1);
                i.number = k as u32 + 1;
            }
            let about = match &rv[1] {
                Value::Dir(d) => d.trim_start_matches('+').to_string(),
                Value::Record(f) => format!("the axis through {}", f.iter().filter_map(|(k, v)| if let Value::Num(x, _) = v { Some(format!("{k} {}", trim(*x))) } else { None }).collect::<Vec<_>>().join(", ")),
                v => v.describe(),
            };
            extra = format!(" x{}, turned about {about}", tools.len());
        }
        // Copies on the very same spot: usually points given once for a placement on several faces.
        if frames.len() > 1 {
            // (Copies turned about an axis through their own origin differ in the way they face.)
            let same = |a: &Frame, b: &Frame| (a.origin - b.origin).length() < 1e-6 && a.z.dot(b.z) > 1.0 - 1e-9 && (repeat.is_none() || a.x.dot(b.x) > 1.0 - 1e-9);
            // (A mirror turns a shape drawn off its own origin over to the other side of it.)
            let here = |i: usize, j: usize| insts.get(i).zip(insts.get(j)).is_none_or(|(a, b)| (a.centroid - b.centroid).length() < 1e-6);
            let dup: Vec<usize> = (1..frames.len()).filter(|&i| (0..i).any(|j| same(&frames[i].0, &frames[j].0) && here(i, j))).map(|i| i + 1).collect();
            if !dup.is_empty() {
                let list = dup.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(", ");
                self.diags.push(
                    Diag::warning("W0515", format!("copies {list} of `{name}` sit exactly on earlier copies: {} of the x{} are real", frames.len() - dup.len(), frames.len()), span)
                        .path(format!("{}.{name}", pm.name))
                        .fix(if mirror.is_some() && targets.len() < 2 {
                            "the mirror puts them back where they were: what is written lies across its plane (the middle of the part's first shape, square to that axis), or both sides are written already. Leave out `mirror`, or write one side only"
                        } else {
                            "points you write are used on every face the feature is placed on; to put one at the middle of each face leave out `at`, or write a feature per face"
                        }),
                );
            }
        }
        // Where each copy lands (clipped to the part for cuts), for measuring one copy.
        let stock = pm.body.as_ref().and_then(|b| b.bounds());
        let clip = |(lo, hi): (Vec3, Vec3)| match (cutting, stock) {
            (true, Some((blo, bhi))) => (lo.max(blo), hi.min(bhi)),
            _ => (lo, hi),
        };
        if insts.len() == tools.len() {
            for (i, t) in insts.iter_mut().zip(&tools) {
                i.extent = t.bounds().map(clip);
            }
        }
        // Combine tools, then apply to the body.
        let tools_n = tools.len();
        // One tool for the whole pattern: copies apart side by side, overlapping ones joined.
        let tool = ploceus_kernel::compound::combine(tools).map_err(|e| kernel(e, span))?;
        let tool_box = tool.bounds();
        // Where it lands: the tool's box, clipped to the part for cuts.
        pm.last_extent = tool.bounds().map(|(lo, hi)| match (cutting, pm.body.as_ref().and_then(|b| b.bounds())) {
            (true, Some((blo, bhi))) => (lo.max(blo), hi.min(bhi)),
            _ => (lo, hi),
        });
        let known = pm.features.iter().rev().find(|f| matches!(f.status, Status::Ok)).and_then(|f| f.volume);
        let before = pm.body.as_ref().map(|b| (known.unwrap_or_else(|| ploceus_kernel::body_volume(b)), b.shells.len()));
        // The cuts made before that an added shape reaches into, and what their faces come to.
        let walls = |b: &Body, f: &str| -> f64 { b.faces.iter().enumerate().filter(|x| *x.1.tag.feature == *f).map(|x| ploceus_kernel::mass::face_area(b, FaceId(x.0 as u32))).sum() };
        let earlier: Vec<(usize, f64)> = match (&pm.body, tool_box) {
            (Some(b), Some((lo, hi))) if matches!(mode, Mode::Add) && !pm.given => pm
                .features
                .iter()
                .enumerate()
                .filter(|(_, r)| matches!(r.status, Status::Ok) && pm.cuts.contains(&r.name) && r.extent.is_some_and(|(c0, c1)| (0..3).all(|k| lo[k] < c1[k] - 1e-6 && hi[k] > c0[k] + 1e-6)))
                .map(|(k, r)| (k, walls(b, &r.name)))
                .collect(),
            // (And what a cut takes of a shape added before it: a doorway through half of a ramp.)
            (Some(b), Some((lo, hi))) if matches!(mode, Mode::Cut) && !pm.given => pm
                .features
                .iter()
                .enumerate()
                .skip(1)
                .filter(|(_, r)| matches!(r.status, Status::Ok) && pm.added.contains(&r.name) && r.extent.is_some_and(|(c0, c1)| (0..3).all(|k| lo[k] < c1[k] - 1e-6 && hi[k] > c0[k] + 1e-6)))
                .map(|(k, r)| (k, walls(b, &r.name)))
                .collect(),
            _ => Vec::new(),
        };
        let whole = (matches!(mode, Mode::Cut) && frames.len() > 1).then(|| pm.body.clone()).flatten();
        // The added shape's size, to judge how well it joins (W0516).
        // (Not for a texture: each bump stands on the face by construction.)
        // (Nor for a shape wrapped onto a face: it lies on the face along all of its outline.)
        let tool_mp = (matches!(mode, Mode::Add) && !pm.given && text_at.is_empty() && wrap_at.is_empty() && pm.body.is_some() && crate::texture::spec(sh).is_none()).then(|| mass_props(&tool));
        let mut joint = None;
        // Solids left touching only along a line or at a point (W0536).
        let mut contact = None;
        let new_body = match (mode, pm.body.take()) {
            (Mode::Base, _) | (_, None) => tool,
            (m, Some(body)) => {
                let op = match m {
                    Mode::Add => BoolOp::Union,
                    Mode::Cut => BoolOp::Subtract,
                    _ => BoolOp::Intersect,
                };
                let fast = if tools_n == 1 && text_at.len() == 1 {
                    crate::text::imprint(&body, sh, &text_at[0], name, op)
                } else if tools_n == wrap_at.len() && tools_n > 0 && mirror.is_none() && matches!(op, BoolOp::Union | BoolOp::Subtract) {
                    crate::wrap::imprint(&body, sh, &wrap_at, cutting, name)
                } else {
                    None
                };
                match fast.map_or_else(|| ploceus_kernel::feature_boolean(&body, &tool, op), Ok) {
                    Ok(b) => {
                        if let Some(mp) = &tool_mp {
                            joint = crate::joint::barely_joined(mp, &body, &b, name);
                        }
                        // (A part already in pieces is judged only where this feature adds one.)
                        if !pm.given && (b.shells.len() == 1 || b.shells.len() > body.shells.len()) {
                            contact = crate::joint::zero_thickness(&body, &tool, &b, name, &pm.name, op);
                        }
                        b
                    }
                    Err(e) => {
                        pm.body = Some(body);
                        return Err(kernel(e, span));
                    }
                }
            }
        };
        // A rib's `root:` rounds where its sides meet the two faces.
        let (new_body, root_note) = self.gusset_root(pm, name, sh, &between, &on, &insts, gusset_geo.as_ref().map(|g| g.t), new_body, span)?;
        extra.push_str(&root_note);
        if let Some((v0, shells0)) = before {
            let v1 = ploceus_kernel::body_volume(&new_body);
            pm.last_volume = Some(v1);
            if (v1 - v0).abs() < 1e-9 * v0.abs().max(1.0) {
                let span3 = |b: (Vec3, Vec3)| format!("x {}..{}, y {}..{}, z {}..{}", trim(b.0.x), trim(b.1.x), trim(b.0.y), trim(b.1.y), trim(b.0.z), trim(b.1.z));
                // (Within the part's own box, most often in a hollow cut before.)
                let apart = |t: (Vec3, Vec3), b: (Vec3, Vec3)| t.0.x >= b.1.x || t.1.x <= b.0.x || t.0.y >= b.1.y || t.1.y <= b.0.y || t.0.z >= b.1.z || t.1.z <= b.0.z;
                let missed = tool_box.zip(new_body.bounds()).map(|(t, b)| if apart(t, b) {
                    format!("the cutter misses the body: it cuts {}, and the part is at {}. Check `on`/`at` and the depth", span3(t), span3(b))
                } else {
                    format!("where it cuts ({}) the part is empty already: leave it out if an earlier cut took all of that, else check `on`/`at` and the depth", span3(t))
                });
                self.diags.push(
                    Diag::warning("W0510", format!("`{name}` does not change the part"), span)
                        .path(format!("{}.{name}", pm.name))
                        .fix(if cutting && on.is_none() && !free && frames.iter().any(|(f, _)| crate::inside_body(&new_body, f.origin - f.z * 0.5)) {
                            "a cut placed by `at` alone stands at its point and reaches up (+z), away from the body here: add `along -z`, or put it `on` the face it goes into"
                        } else if cutting { missed.as_deref().unwrap_or("the cutter misses the body: check `on`/`at` and the depth") } else { "the added shape lies inside the body" }),
                );
            } else if let Some((message, fix)) = contact {
                self.diags.push(Diag::warning("W0536", message, span).path(format!("{}.{name}", pm.name)).fix(fix));
            } else if new_body.shells.len() > shells0 && !cutting && !pm.given {
                // (`on dish.top` of a turned dish is its rim: the floor is below it.)
                let below = frames.first().filter(|_| on.is_some()).and_then(|(f, _)| {
                    let (hit, face) = ploceus_kernel::ray_hits(&new_body, f.origin - f.z * 1e-3, -f.z).into_iter().find(|(_, g)| new_body.faces[g.ix()].tag.feature != name)?;
                    let q = f.origin - f.z * (1e-3 + hit);
                    Some(format!("the face it is put on is not under it there: below it, {} mm away, is `{}`, at ({}, {}, {}). Put it `on` that, or make it reach that far", trim((hit * 100.0).round() / 100.0), new_body.faces[face.ix()].tag, trim((q.x * 100.0).round() / 100.0), trim((q.y * 100.0).round() / 100.0), trim((q.z * 100.0).round() / 100.0)))
                });
                self.diags.push(
                    Diag::warning("W0511", format!("`{name}` is not connected to the rest of the part"), span)
                        .path(format!("{}.{name}", pm.name))
                        .fix(below.unwrap_or_else(|| "place it on a face of the part (`on …`), or check its position".into())),
                );
            } else if new_body.shells.len() > shells0
                && cutting
                && !pm.given
                && let n = ploceus_kernel::topology(&new_body).solids
                && n > 1
            {
                // (Dropped again when a later line joins them: `joined_later`.)
                self.diags.push(
                    Diag::warning("W0511", format!("`{name}` cuts `{}` into {n} pieces that nothing joins", pm.name), span)
                        .path(format!("{}.{name}", pm.name))
                        .fix(format!("{}make the cut shorter or shallower so that material is left beside it, or move it; two pieces that are meant to be apart are two parts", smallest_piece(&new_body).map_or(String::new(), |at| format!("the smallest piece is {at}: if that is waste, let the cut reach on past it; if not, ")))),
                );
            } else if let Some(j) = joint {
                self.diags.push(
                    Diag::warning("W0516", format!("`{name}` joins the rest of `{}` only {}: about {} mm wide where it is {} mm thick, it snaps off there when printed", pm.name, j.how, trim(j.width), trim(j.thick)), span)
                        .path(format!("{}.{name}", pm.name))
                        .fix("sink it into what it should join (overlap by its thickness or more), or put it `on` that face so it sits flat against it; a tilted plate meets a wall along an edge unless it reaches into the wall"),
                );
            }
        }
        // A cut that this fills in again (feather lines under the feathers laid over them): told
        // where the digest says what the cut took away.
        for (k, was) in earlier {
            let left = walls(&new_body, &pm.features[k].name);
            if cutting {
                // (Not a cut meant for it: the line right after it, or one placed on it.)
                let on = clauses.iter().find(|c| c.kw.name == "on").and_then(|c| c.value.as_ref()).map(crate::expr::render);
                let meant = k + 1 == pm.features.len() || on.is_some_and(|o| o.split(|c: char| !c.is_alphanumeric() && c != '_').any(|w| w == pm.features[k].name));
                if was > 1e-6 && left < 0.7 * was && !meant {
                    // (Its faces may be one with those round it all the same: a bridge in a flat plate.)
                    let put = pm.features[k].volume.map(|v| v - pm.features[..k].iter().rev().find_map(|r| r.volume).unwrap_or(0.0));
                    let gone = before.zip(pm.last_volume).map(|((v0, _), v1)| v0 - v1);
                    let stays = put.zip(gone).is_some_and(|(put, gone)| gone < 0.5 * put);
                    pm.features[k].summary.push_str(&format!(" ({} by `{name}`, below it)", if left < 0.005 * was && stays { "it is there, level with what is round it: the faces that were its own are cut away".to_string() } else if left < 0.005 * was { "none of its faces left: cut away".to_string() } else { format!("{}% of its faces cut away", trim((100.0 * (1.0 - left / was)).round())) }));
                }
                continue;
            }
            // (As much material as that hollow held: a tab that only grows from its wall fills none.)
            let of = |k: usize| pm.features[k].volume;
            let took = of(k).map(|after| pm.features[..k].iter().rev().find_map(|r| r.volume).unwrap_or(0.0) - after);
            let put = before.zip(pm.last_volume).map(|((v0, _), v1)| v1 - v0);
            let enough = took.zip(put).is_none_or(|(took, put)| put >= 0.8 * (1.0 - left / was) * took);
            if was > 1e-6 && left < 0.7 * was && enough {
                // (Of its room: what was put in, of what was taken out.)
                let share = took.zip(put).map_or(1.0 - left / was, |(took, put)| (put / took.max(1e-9)).min(1.0));
                let much = if left < 0.005 * was || share > 0.995 { "all".to_string() } else { format!("{}%", trim((100.0 * share).round())) };
                pm.features[k].summary.push_str(&format!(" ({much} filled by `{name}`, added later)"));
            }
        }
        // Material added across the mouth of an opening cut earlier (a tab over the lower half
        // of a cable hole): a flat face of the new feature that borders the cut's faces and
        // lies square to the cut's axis caps part of it.
        if matches!(mode, Mode::Add) && !pm.given {
            let b = &new_body;
            let by_edge = faces_by_edge(b);
            let mut capped: Vec<String> = Vec::new();
            for (fi, f) in b.faces.iter().enumerate() {
                if f.tag.feature != name {
                    continue;
                }
                let ploceus_geom::Surface::Plane { frame: pf } = b.surface_of(FaceId(fi as u32)) else { continue };
                // Merged with a face that was there (the face it stands on): not a cap.
                if f.merged.iter().any(|m| m.feature != name) {
                    continue;
                }
                for l in &f.loops {
                    for c in &b.loops[l.ix()].coedges {
                        for &g in &by_edge[b.coedges[c.ix()].edge.ix()] {
                            let t = &b.faces[g.ix()].tag;
                            if t.feature == name || capped.contains(&t.feature) {
                                continue;
                            }
                            let Some(fi2) = pm.feats.iter().find(|x| x.name == t.feature) else { continue };
                            let opening = fi2.instances.first().is_some_and(|i| i.faces.iter().any(|(r, _)| r == "opening" || r == "bore")) && !pm.trims.contains(&t.feature);
                            // Added inside the cut's own room (a divider in a pocket, a flat in a
                            // bore) fills it on purpose; outside it, in front of its mouth, it caps it.
                            let inside = match (pm.last_extent, pm.features.iter().find(|r| r.name == t.feature).and_then(|r| r.extent)) {
                                (Some((a0, a1)), Some((c0, c1))) => {
                                    let m = (a0 + a1) * 0.5;
                                    // (Or it reaches down into it: a hook whose root sits in its pocket.)
                                    let ax = [pf.z.x.abs(), pf.z.y.abs(), pf.z.z.abs()];
                                    let k = (0..3).max_by(|&i, &j| ax[i].total_cmp(&ax[j])).unwrap_or(2);
                                    let sunk = a1[k].min(c1[k]) - a0[k].max(c0[k]);
                                    (0..3).all(|k| m[k] >= c0[k] - 1e-6 && m[k] <= c1[k] + 1e-6) || sunk > 0.5 * (c1[k] - c0[k])
                                }
                                _ => false,
                            };
                            // A sliver over the edge of a wide mouth (an ear on a planter's rim)
                            // blocks nothing: only a cap over a real share of the opening counts.
                            let share = match tag_box(b, &t.feature, t.instance) {
                                Some((c0, c1)) => {
                                    let d = c1 - c0;
                                    let ax = [pf.z.x.abs(), pf.z.y.abs(), pf.z.z.abs()];
                                    let k = (0..3).max_by(|&i, &j| ax[i].total_cmp(&ax[j])).unwrap_or(2);
                                    let dims = [d.x, d.y, d.z];
                                    let mouth: f64 = (0..3).filter(|&i| i != k).map(|i| dims[i]).product();
                                    ploceus_kernel::mass::face_area(b, FaceId(fi as u32)) / mouth.max(1e-9)
                                }
                                None => 1.0,
                            };
                            if opening && !inside && share >= 0.04 && !pm.added.contains(&t.feature) && fi2.instances.iter().any(|i| i.frame.z.dot(pf.z).abs() > 1.0 - 1e-6) && caps(b, FaceId(fi as u32), g, b.coedges[c.ix()].edge) {
                                capped.push(t.feature.clone());
                            }
                        }
                    }
                }
            }
            if !capped.is_empty() {
                let names: Vec<String> = capped.iter().map(|c| format!("`{c}`")).collect();
                self.diags.push(
                    Diag::warning("W0518", format!("`{name}` covers part of the opening of {}", names.join(", ")), span)
                        .path(format!("{}.{name}", pm.name))
                        .fix(format!("what goes through that opening (a cable, a plug, a screw) is blocked where this sits: move one of them clear (compare their [x … y … z …] ranges), or cut the opening again after this feature if it should go through it too; where only an edge of it is covered and nothing goes through there, say so: `accept W0518 {}.{name} \"…\"`", pm.name)),
                );
            }
        }
        // A blind cut that also opens through some other face (a hole running out of the
        // end of a block, a slot breaking into a cavity) is often a mistake: say which.
        let mut breaks: Vec<String> = Vec::new();
        // Walls of earlier cuts that only its floor meets: a hole the cut goes over, not a way out.
        let mut crossed: Vec<(String, bool)> = Vec::new();
        // Features added on their own (a boss, a post, a rib) that a blind cut broke into,
        // other than the ones it was placed on: (feature, copy labels).
        let mut into: Vec<(String, Vec<String>)> = Vec::new();
        let mut entered: Vec<String> = Vec::new();
        if matches!(mode, Mode::Cut) && on.is_some() {
            let starts: Vec<Vec3> = frames.iter().map(|(f, _)| f.origin).collect();
            let b = &new_body;
            let by_edge = faces_by_edge(b);
            for (fi, f) in b.faces.iter().enumerate() {
                if f.tag.feature != name {
                    continue;
                }
                for l in &f.loops {
                    for c in &b.loops[l.ix()].coedges {
                        let e = b.coedges[c.ix()].edge;
                        for &g in &by_edge[e.ix()] {
                            if g.ix() == fi {
                                continue;
                            }
                            let gf = &b.faces[g.ix()];
                            if gf.tag.feature == name {
                                continue;
                            }
                            // The face it was cut into holds the start point of some instance.
                            // (A free-form surface has no implicit form: the point's distance to it.)
                            let entry = starts.iter().any(|p| match b.surface_of(g).implicit(*p) {
                                Some((v, gr)) => v.abs() <= 1e-6 * gr.length().max(1.0),
                                None => {
                                    let s = b.surface_of(g);
                                    let uv = s.project(*p);
                                    s.eval(uv.x, uv.y).distance(*p) <= 1e-6
                                }
                            });
                            let label = gf.tag.to_string();
                            if pm.cuts.contains(&gf.tag.feature) {
                                let floor = f.tag.role == "floor";
                                match crossed.iter_mut().find(|(l, _)| *l == label) {
                                    Some((_, only)) => *only &= floor,
                                    None => crossed.push((label.clone(), floor)),
                                }
                            }
                            if entry {
                                if !entered.contains(&gf.tag.feature) {
                                    entered.push(gf.tag.feature.clone());
                                }
                            } else if !breaks.contains(&label) {
                                breaks.push(label.clone());
                                // Coming out through a flat end square to the cut, with no floor
                                // left (a bore as deep as the body and its hub): not a nick.
                                let out_end = matches!(b.surface_of(g), ploceus_geom::Surface::Plane { frame } if frames.iter().any(|(f, _)| frame.z.dot(f.z).abs() > 1.0 - 1e-6))
                                    && !b.faces.iter().any(|h| h.tag.feature == name && h.tag.role == "floor");
                                if through.is_none() && !pm.given && !out_end && pm.added.iter().skip(1).any(|a| *a == gf.tag.feature) {
                                    match into.iter_mut().find(|(f, _)| *f == gf.tag.feature) {
                                        Some((_, ls)) => ls.push(label),
                                        None => into.push((gf.tag.feature.clone(), vec![label])),
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        // Only where the cut reaches into the feature's room (not one that stops at its face,
        // only uncovering it).
        let reach = pm.last_extent;
        into.retain(|(f, _)| {
            let theirs = pm.features.iter().find(|r| r.name == *f).and_then(|r| r.extent);
            let deep = match (reach, theirs) {
                (Some((a0, a1)), Some((b0, b1))) => (0..3).all(|k| a1[k].min(b1[k]) - a0[k].max(b0[k]) > 0.05),
                _ => true,
            };
            deep && !entered.contains(f)
        });
        // (A nut slid in from the side comes in through that side.)
        if !into.is_empty() && !sh.desc.starts_with("nut trap") {
            let what: Vec<String> = into.iter().map(|(f, ls)| format!("`{f}` ({})", ls.join(", "))).collect();
            self.diags.push(
                Diag::warning("W0517", format!("`{name}` cuts into {}, which {} added on {} own", what.join(", "), if into.len() == 1 { "was" } else { "were" }, if into.len() == 1 { "its" } else { "their" }), span)
                    .path(format!("{}.{name}", pm.name))
                    .fix("a cut that breaks into a boss, post or rib usually weakens it or leaves a sliver: move or shrink the cut to clear it (the digest's [x … y … z …] ranges of both say by how much); if it is meant to, cut it on purpose with a feature placed on that face"),
            );
        }
        // A cut `through` comes out somewhere by design. Say so only when one copy of it went
        // through separate pieces of material (both walls of a box, a plate and a rib under
        // it): its faces fall in more than one connected group.
        let mut pieces = 0usize;
        if through.is_some() && matches!(mode, Mode::Cut) {
            breaks.clear();
            let b = &new_body;
            let mut by_copy: std::collections::BTreeMap<u32, Vec<usize>> = Default::default();
            for (fi, f) in b.faces.iter().enumerate() {
                if f.tag.feature == name {
                    by_copy.entry(f.tag.instance).or_default().push(fi);
                }
            }
            for faces in by_copy.values() {
                // Union-find over the copy's faces, joined where they share an edge.
                let mut root: Vec<usize> = (0..faces.len()).collect();
                fn find(r: &mut [usize], i: usize) -> usize {
                    let mut i = i;
                    while r[i] != i {
                        r[i] = r[r[i]];
                        i = r[i];
                    }
                    i
                }
                let at = |fi: usize| faces.iter().position(|&g| g == fi);
                let mut exits: Vec<String> = Vec::new();
                for (k, &fi) in faces.iter().enumerate() {
                    for l in &b.faces[fi].loops {
                        for c in &b.loops[l.ix()].coedges {
                            let e = b.coedges[c.ix()].edge;
                            for g in b.edge_faces(e) {
                                match at(g.ix()) {
                                    Some(j) => {
                                        let (x, y) = (find(&mut root, k), find(&mut root, j));
                                        root[x] = y;
                                    }
                                    None => {
                                        let label = b.faces[g.ix()].tag.to_string();
                                        if !exits.contains(&label) {
                                            exits.push(label);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                let n = (0..faces.len()).filter(|&i| find(&mut root, i) == i).count();
                if n > 1 && n > pieces {
                    pieces = n;
                    breaks = exits;
                }
            }
        }
        // A pocket is its face's outline taken straight down: on a body whose sides lean in
        // (a cone, a dome, a chamfered or filleted rim) it runs out through them.
        let out: Vec<&str> = breaks.iter().filter(|b| !crossed.iter().any(|(l, only)| l == *b && *only)).map(String::as_str).collect();
        if matches!(sh.kind, ShapeKind::Pocket { .. }) && !out.is_empty() {
            let (why, fix) = if boxed.get() {
                (
                    "this face has curved sides that a pocket does not follow, so it is the rectangle round them",
                    "cut the outline you want instead (`cut <the body's own shape, smaller>(…, depth: …) on <face>`), or `shell <open face> <wall>`, which follows every side",
                )
            } else {
                (
                    "a pocket goes straight down from its face's outline, so it comes out where the body is no deeper than it is and where the sides lean in",
                    "to go right through on purpose, `cut` the shape itself (`cut box(w, d, h: …)`) or `hole(…) through`; to hollow a body following its sides (a tapered cup, a dome), `shell <open face> <wall>`; or use a larger `inset`, or a shallower `depth`",
                )
            };
            self.diags.push(Diag::warning("W0523", format!("pocket `{name}` breaks out through {}: {why}", out.join(", ")), span).path(format!("{}.{name}", pm.name)).fix(fix));
        }
        // Copies of a cut that removed nothing left no faces in the part (copies sitting on
        // other copies are reported on their own, W0515).
        if matches!(mode, Mode::Cut) && frames.len() > 1 && before.is_some() {
            // Copies on one line (radial copies cut through from the middle, opposite each
            // other) share their bore's surface, which keeps one copy's tag.
            let same = |a: &Frame, b: &Frame| a.z.dot(b.z).abs() > 1.0 - 1e-9 && (a.origin - b.origin).cross(a.z).length() < 1e-6;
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
                // Material was there, but the copies beside it had already cut it: the copies
                // run into each other.
                let there = whole.as_ref().is_some_and(|b| {
                    let into = |k: usize| frames[k - 1].0.origin - frames[k - 1].0.z * 0.01;
                    missed.iter().all(|&k| ploceus_kernel::query::ray_hits(b, into(k), v3(0.5773, 0.5774, 0.5775).normalized()).len() % 2 == 1)
                });
                let (why, fix) = if there {
                    ("what was there, the copies next to them had already cut: the copies run into each other", {
                        let step = frames[1].0.origin - frames[0].0.origin;
                        let line = step.length() > 1e-6 && frames.windows(2).all(|w| (w[1].0.origin - w[0].0.origin).cross(step).length() < 1e-6);
                        let way = if line { format!("the copies stand in a row along {}, {} mm apart: ", crate::checks::heading(step).trim_start_matches("toward ").trim_start_matches(['+', '-']), trim(step.length())) } else { String::new() };
                        let other = if line && step.x.abs() > 0.999 * step.length() { " (`row(n, pitch)` runs along x; along y it is `grid(1, n, 0, pitch)`)" } else { "" };
                        format!("{way}put them further apart than they are long that way, set them out the other way{other}, or turn each with `spin 90`")
                    })
                } else {
                    ("they are in the air", format!("check the face and the points: copy {list} starts off the body or goes in the wrong way. Name a face by the way it faces if unsure (`block.facing(+z)`), or move or drop those points"))
                };
                self.diags.push(
                    Diag::warning("W0514", format!("{} of the {} copies of `{name}` cut nothing ({}): {why}", missed.len(), frames.len(), at.join("; ")), span)
                        .path(format!("{}.{name}", pm.name))
                        .fix(&fix),
                );
            }
        }
        // Where it landed: the faces it left in the part (exact for flat, cylindrical and
        // conical faces), else the cutter's box clipped to the part.
        // (One face with a neighbour's now, under its name: as far as the tool went in it.)
        let rooms: Vec<(u32, (Vec3, Vec3))> = if matches!(mode, Mode::Add) {
            if insts.len() > 1 { insts.iter().filter_map(|i| Some((i.number, i.extent?))).collect() } else { pm.last_extent.map(|e| (insts.first().map_or(0, |i| i.number), e)).into_iter().collect() }
        } else {
            Vec::new()
        };
        let (whole, each) = feature_extents(&new_body, name, &rooms);
        if let Some((mut lo, mut hi)) = whole {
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
            // Each copy likewise, from the faces it left (a copy that left none keeps its
            // cutter's box).
            if insts.len() > 1 {
                for inst in insts.iter_mut() {
                    let Some(&(_, (mut lo, mut hi))) = each.iter().find(|(k, _)| *k == inst.number) else { continue };
                    if let Some((tlo, thi)) = inst.extent {
                        for i in 0..3 {
                            if hi[i] - lo[i] < 1e-6 {
                                lo = v3(if i == 0 { tlo.x } else { lo.x }, if i == 1 { tlo.y } else { lo.y }, if i == 2 { tlo.z } else { lo.z });
                                hi = v3(if i == 0 { thi.x } else { hi.x }, if i == 1 { thi.y } else { hi.y }, if i == 2 { thi.z } else { hi.z });
                            }
                        }
                    }
                    inst.extent = Some((lo, hi));
                }
            }
        }
        // An added shape placed by coordinates (not on a face) that stops just short of
        // another feature: usually an off-by-half in a hand-worked coordinate (a brace 1.5 mm
        // off the plate it should hold). Said with what it does touch.
        let mut joins = String::new();
        if matches!(mode, Mode::Add) && on.is_none() && before.is_some() && !pm.given {
            const NEAR: f64 = 3.0;
            let g = crate::feature_gaps(&new_body, name, &pm.added, NEAR);
            let touches: Vec<&str> = g.iter().filter(|(_, d, _, _)| *d < 0.03).map(|(n, _, _, _)| n.as_str()).collect();
            // Only gaps of air: across a wall the nearest face of another feature is its far
            // side, and that is not a miss. The gap's midpoint is outside the material then.
            let dir = v3(0.31, 0.52, 0.795).normalized();
            let solid = |p: Vec3| ray_hits(&new_body, p, dir).len() % 2 == 1;
            // A gap something modelled sits in (a vent slat between a clip's jaws, a card in its
            // slot) is there on purpose.
            let held = |p: Vec3| {
                self.parts.iter().filter(|q| q.given).filter_map(|q| q.body.as_ref()).any(|b| ray_hits(b, p, dir).len() % 2 == 1)
            };
            // Only faces that face each other across air (not a ridge's underside beside a
            // skirt's rim, both facing down).
            let near: Vec<(String, f64, Vec3)> = g.iter().filter(|(_, d, p, facing)| *d >= 0.03 && *facing && !solid(*p) && !held(*p)).map(|(n, d, p, _)| (n.clone(), *d, *p)).collect();
            if !near.is_empty() {
                let list: Vec<String> = near.iter().map(|(n, d, p)| format!("{} mm short of `{n}` near ({}, {}, {})", trim((d * 100.0).round() / 100.0), trim((p.x * 10.0).round() / 10.0), trim((p.y * 10.0).round() / 10.0), trim((p.z * 10.0).round() / 10.0))).collect();
                let t = if touches.is_empty() { String::new() } else { format!("touches `{}`; ", touches.join("`, `")) };
                joins = format!(", {t}{}", list.join(", "));
                // Joined elsewhere, a gap wide enough to print open is nearly always meant (arms
                // that pass each other, a pin beside a wall): the feature's line says it.
                let slit = near.iter().any(|(_, d, _)| *d < 0.2);
                if touches.is_empty() || slit {
                    self.diags.push(
                    Diag::warning("W0526", format!("`{name}` stops {} without touching it", list.join(", ")), span)
                        .path(format!("{}.{name}", pm.name))
                        .fix("if it should join there, close the gap: check the coordinates against the digest's [x … y … z …] ranges (a part's first feature is centred on 0), or place it `on` that feature's face. If the gap is on purpose (a slot for a slat, a card, a panel), model what goes in it as a `reference` part written above this part: a gap with it inside is not warned about"),
                    );
                }
            }
        }
        if matches!(mode, Mode::Base | Mode::Add) {
            pm.added.push(name.to_string());
        } else if matches!(mode, Mode::Intersect) {
            pm.trims.push(name.to_string());
        } else {
            pm.cuts.push(name.to_string());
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
        // A hole that comes out along its side: a pin or screw in it is held by half a wall.
        if matches!(mode, Mode::Cut) && sh.desc.starts_with("hole") && !pm.given
            && let Some(out) = open_side(&new_body, name, &frames.iter().map(|f| f.0.z).collect::<Vec<_>>(), &pm.added)
        {
            self.diags.push(
                Diag::warning("W0537", format!("hole `{name}` breaks out along its side, through `{out}`: only part of its wall is left to hold a pin or a screw"), span)
                    .path(format!("{}.{name}", pm.name))
                    .fix(format!("move it at least its radius plus 2 mm inside the edge, or make the part reach further round it; for an open notch on purpose, `cut cylinder(…)` or `cut slot(…)`, or keep the hole and write why: `accept W0537 {}.{name} \"nothing is held by that side\"`", pm.name)),
            );
        }
        // `through` that runs on past the plate the hole is for and bites the edge of another.
        if through.is_some() && pieces > 1 && matches!(mode, Mode::Cut) && sh.desc.starts_with("hole") && !pm.given
            && let Some((whole, out)) = notched(&new_body, name, &frames.iter().map(|f| f.0.z).collect::<Vec<_>>(), &pm.added)
        {
            self.diags.push(
                Diag::warning("W0537", format!("hole `{name}` runs on `through` past {whole} and cuts a notch out of the part further along, open through `{out}`"), span)
                    .path(format!("{}.{name}", pm.name))
                    .fix("to stop at the first wall, write `through wall` (or a `depth:`); if a tool or bolt needs the notch, `cut` it as a shape of its own"),
            );
        }
        // A hole too near an edge or another hole: the web left would crack.
        if matches!(mode, Mode::Cut) && sh.desc.starts_with("hole") && sh.desc.contains("(M") && !pm.given
            && let Some((d, p)) = crate::web_around(&new_body, name, frames[0].0.z, 1.0, &pm.features.iter().filter(|f| f.summary.starts_with("fillet") || f.summary.starts_with("chamfer")).map(|f| f.name.as_str()).collect::<Vec<_>>())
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
        if matches!(mode, Mode::Cut) && matches!(through, Some((Through::Wall, _))) && !free {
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
            && let Some(i) = sh.desc.find('(')
        {
            let spec = &sh.desc[i + 1..];
            let size: String = spec.chars().take_while(|c| !c.is_whitespace() && *c != ')' && *c != ',').collect();
            let passes = ["clearance", "countersunk", "counterbore"].iter().any(|w| spec.split(')').next().unwrap_or("").contains(w));
            if passes && let Some(d) = crate::catalog::thread(&size).map(|t| t.d) {
                // (A hole through that stands on no face starts well outside the part: the screw's
                // head is where it first meets material.)
                let enters = |f: &Frame| {
                    let Some(b) = &pm.body else { return *f };
                    // (Half the way round at least: something taller beside the hole is not it.)
                    let ring = |r: f64| {
                        let mut at: Vec<f64> = (0..8).map(|k| {
                            let a = std::f64::consts::TAU * k as f64 / 8.0 + 0.3;
                            let mut hits: Vec<f64> = ray_hits(b, f.origin + f.z * 0.01 + f.x * (r * a.dcos()) + f.y * (r * a.dsin()), -f.z).into_iter().map(|h| h.0 - 0.01).collect();
                            hits.sort_by(f64::total_cmp);
                            hits.dedup_by(|a, b| (*a - *b).abs() < 1e-7);
                            // (An odd one out: it starts in the material already.)
                            if hits.len() % 2 == 1 { 0.0 } else { hits.first().copied().unwrap_or(f64::INFINITY) }
                        }).collect();
                        at.sort_by(f64::total_cmp);
                        at[3]
                    };
                    let gap = [0.65, 1.0, 1.4].into_iter().map(|r| ring(r * d)).fold(f64::INFINITY, f64::min);
                    match gap {
                        g if g > 0.5 && g.is_finite() => Frame { origin: f.origin - f.z * g, ..*f },
                        _ => *f,
                    }
                };
                let at = frames.iter().map(|(f, _)| if clauses.iter().any(|c| c.kw.name == "on") { *f } else { enters(f) }).collect();
                pm.screws.push((name.to_string(), size, d, at));
            }
        }
        pm.feats.push(FeatInfo { name: name.to_string(), instances: insts, drawn: if let ShapeKind::Prism(p) = &sh.kind { Some(crate::value::outline_box(p)) } else { None } });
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
        // Which way lettering reads, seen from outside: it is what a face's own directions hide.
        let mut placed = placed;
        if let Some(f) = text_at.first().filter(|_| wrap_at.is_empty()) {
            let near = |v: Vec3| lean_name(v).split(' ').next().unwrap_or("").to_string();
            placed.push(format!("(reads toward {}, its top toward {})", near(f.x), near(f.y)));
        }
        let placed = if placed.is_empty() { String::new() } else { format!(" {}", placed.join(" ")) };
        let breaks = if breaks.is_empty() || crate::texture::spec(sh).is_some() {
            // A texture runs out through the face's edges by design (knurl grooves).
            String::new()
        } else if through.is_some() {
            format!(", cuts {pieces} separate pieces of material (its faces meet {})", breaks.join(", "))
        } else {
            format!(", also opens through {}", breaks.join(", "))
        };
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
        let drafted = draft.as_ref().and(taper).filter(|_| rib_note.is_empty()).map(|t| format!(", draft {}°", trim(t.datan().to_degrees()))).unwrap_or_default();
        // (The rib's draft after `extra`, which a mirror writes afresh.)
        Ok(format!("{placed}{fit_note}{extra}{rib_note}{follows}{drafted}{breaks}{heads}{behind}{joins}"))
    }

    /// `fillet <edges> <size>` / `chamfer <edges> <size>`.
    #[allow(clippy::too_many_arguments)]
    fn dress(&mut self, pm: &mut PartModel, name: &str, kind: &str, edges: &ploceus_lang::ast::Expr, size: &ploceus_lang::ast::Expr, clauses: &[Clause], span: Span) -> R<String> {
        // `continuity: G1 | G2` (fillets and blends) and `blend a to b` (see `crate::blendto`).
        let (g2, rest) = crate::blendto::continuity(kind, name, clauses)?;
        if kind == "blend" {
            return crate::blendto::blend(self, pm, name, edges, size, &rest, g2, span);
        }
        if g2 {
            return crate::blendto::fillet_g2(self, pm, name, kind, edges, size, &rest, span);
        }
        self.dress_inner(pm, name, kind, edges, size, &rest, span)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn dress_inner(&mut self, pm: &mut PartModel, name: &str, kind: &str, edges: &ploceus_lang::ast::Expr, size: &ploceus_lang::ast::Expr, clauses: &[Clause], span: Span) -> R<String> {
        // `fillet rib.top full`: the whole face, side to side.
        if matches!(&size.kind, ploceus_lang::ast::ExprKind::Name(n) if n == "full") && kind != "shell" {
            if kind != "fillet" {
                return Err(Fail::D(Diag::error("E0544", format!("a {kind} has no `full` form: `full` rounds a whole face from side to side"), size.span).fix(format!(
                    "`fillet rib.top full` rounds a face fully; for a {kind}, give its size (`{kind} rib.top.edges 1`)"
                ))));
            }
            if let Some(c) = clauses.first() {
                return Err(Fail::D(Diag::error("E0544", format!("a full round takes no `{}`: its size is set by the face's width", c.kw.name), c.kw.span).fix(format!("write `{name} = fillet <face> full`"))));
            }
            return self.full_round(pm, name, edges, span);
        }
        // `shell … with body.bottom: 4`: those faces' walls their own thickness.
        let mut walls: Vec<(FaceSel, f64, Span)> = Vec::new();
        let mut clauses = clauses;
        if kind == "shell"
            && let Some(c) = clauses.first().filter(|c| c.kw.name == "with")
        {
            let Some(ploceus_lang::ast::Expr { kind: ExprKind::List(pairs), .. }) = &c.value else { unreachable!("parsed as pairs") };
            for pair in pairs {
                let ExprKind::List(fv) = &pair.kind else { unreachable!("parsed as pairs") };
                let t = as_len(&self.eval(&fv[1], Some(pm), false)?, fv[1].span)?;
                if !(t > 0.0) {
                    return Err(Fail::D(Diag::error("E0550", format!("a wall's thickness must be more than 0, got {}", trim(t)), fv[1].span)));
                }
                let mut sels = Vec::new();
                face_sels(self.eval(&fv[0], Some(pm), false)?, fv[0].span, &mut sels)?;
                for fs in sels {
                    self.check_roles(pm, &fs, fv[0].span)?;
                    walls.push((fs, t, fv[0].span));
                }
            }
            clauses = &clauses[1..];
        }
        // `lo..hi along x`: the size follows position (see `Size`).
        let mut along: Option<(Vec3, String, Span)> = None;
        for c in clauses {
            if c.kw.name != "along" || along.is_some() || (kind == "shell" && !matches!(size.kind, ploceus_lang::ast::ExprKind::Range { .. })) {
                return Err(Fail::D(Diag::error("E0530", format!("`{kind}` takes no `{}`", c.kw.name), c.kw.span).fix(if kind == "shell" {
                    format!("write `{name} = {kind} <faces> <thickness>`")
                } else {
                    format!("write `{name} = {kind} <edges> <size>`, or `{name} = {kind} <edges> 1..4 along x` for a size that grows from 1 at the lowest x to 4 at the highest")
                })));
            }
            let e = c.value.as_ref().ok_or_else(|| Fail::D(Diag::error("E0502", "`along` needs a direction: `along x`, `along -y`", c.kw.span)))?;
            let dir = match self.eval(e, Some(pm), false)? {
                Value::Dir(d) => {
                    let sign = if d.starts_with('-') { -1.0 } else { 1.0 };
                    let axis = match d.trim_start_matches(['+', '-']) {
                        "x" => Vec3::X,
                        "y" => Vec3::Y,
                        _ => Vec3::Z,
                    };
                    (axis * sign, d.trim_start_matches('+').to_string())
                }
                Value::Point(p) if p.length() > 1e-9 => (p.normalized(), format!("[{}, {}, {}]", trim(p.x), trim(p.y), trim(p.z))),
                Value::List(xs)
                    if xs.len() == 3
                        && let [Some(x), Some(y), Some(z)] = [0, 1, 2].map(|i| match &xs[i] {
                            Value::Num(v, _) => Some(*v),
                            _ => None,
                        })
                        && Vec3 { x, y, z }.length() > 1e-9 =>
                {
                    (Vec3 { x, y, z }.normalized(), format!("[{}, {}, {}]", trim(x), trim(y), trim(z)))
                }
                other => {
                    return Err(Fail::D(Diag::error("E0540", format!("`along` takes a direction like x, -y or [1, 1, 0], got {}", other.describe()), e.span)));
                }
            };
            along = Some((dir.0, dir.1, c.kw.span));
        }
        let mut law: Option<crate::everyday::Law> = None;
        // `lo..hi`: from lo to hi along the edges.
        let (size_lo, size_hi) = match &size.kind {
            ploceus_lang::ast::ExprKind::Range { lo, hi } => {
                let a = as_len(&self.eval(lo, Some(pm), false)?, lo.span)?;
                let z = as_len(&self.eval(hi, Some(pm), false)?, hi.span)?;
                if matches!(&edges.kind, ploceus_lang::ast::ExprKind::Name(n) if n == "outside") {
                    return Err(Fail::D(
                        Diag::error("E0543", format!("`{kind} outside` takes one size, not a range"), size.span)
                            .fix(format!("give one size (`{kind} outside {}`), or pick the edges to vary along (`{kind} body.top.edges {}..{} along x`)", trim(a.max(z)), trim(a), trim(z))),
                    ));
                }
                (a, z)
            }
            _ => match self.eval(size, Some(pm), false)? {
                // `law(1, 4, along: x)`: one law shared by several features.
                Value::Extra(ref x) if let crate::everyday::Extra::Law(l) = x.as_ref() => {
                    if let Some((_, _, sp)) = &along {
                        return Err(Fail::D(Diag::error("E0655", format!("a size law has its own direction (along {}): leave out `along`", l.dir_name), *sp)));
                    }
                    law = Some(l.clone());
                    (l.lo, l.hi)
                }
                v => {
                    let v = as_len(&v, size.span)?;
                    (v, v)
                }
            },
        };
        if let Some((_, _, sp)) = &along
            && size_lo == size_hi
            && law.is_none()
        {
            return Err(Fail::D(
                Diag::error("E0530", format!("`along` sets which way a size range grows, but this {kind} has one size"), *sp)
                    .fix(format!("give a range, `{kind} <edges> {}..{} along x` (from the lowest x to the highest), or leave out `along`", trim(size_lo), trim(size_lo))),
            ));
        }
        let size_mm = size_lo.max(size_hi);
        if kind == "shell" {
            if size_lo != size_hi {
                return crate::shell_law::shell(self, pm, name, edges, (size_lo, size_hi), along.map(|a| (a.0, a.1)), &walls, size.span, span);
            }
            return self.shell(pm, name, edges, size_mm, &walls, span);
        }
        if matches!(&edges.kind, ploceus_lang::ast::ExprKind::Name(n) if n == "outside") {
            if law.is_some() {
                return Err(Fail::D(Diag::error("E0655", format!("`{kind} outside` takes one size, not a size law"), size.span).fix(format!("pick the edges the law runs over (`{kind} body.top.edges taper`), or give one size"))));
            }
            return self.round_outside(pm, name, kind, size_mm, span);
        }
        let ev = self.eval(edges, Some(pm), false)?;
        let mut sels: Vec<EdgeSel> = Vec::new();
        let sels_ref = &mut sels;
        flatten_edges(ev, edges.span, sels_ref)?;
        let shown: Vec<String> = sels.iter().map(show_sel).collect();
        let body = pm.body.as_ref().ok_or_else(|| Fail::D(Diag::error("E0531", format!("there is no body to {kind} yet"), span)))?;
        for sel in &mut sels {
            // `edges(well.opening, well)`: the rim of the well, which is `well.opening.edges`.
            let rim = |v: &[FaceSel]| v.iter().all(|f| f.roles.as_ref().is_some_and(|r| r.iter().all(|r| r == "opening")) && !body.faces.iter().any(|x| f.has(&x.tag)));
            if let Some(b) = &sel.b {
                let same = sel.a.iter().chain(b).all(|f| f.feature == sel.a[0].feature);
                if same && rim(&sel.a) {
                    sel.b = None;
                } else if same && rim(b) {
                    sel.a = sel.b.take().expect("checked");
                }
            }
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
                    planes.extend(fi.copies(fs.copy).map(|i| i.entry));
                    fs.roles = None;
                }
            }
            sel.planes = planes;
        }
        // An earlier blend's end caps go with the blend running on from them.
        let mut ids = ploceus_kernel::without_end_caps(body, &select_edges(body, &sels));
        // `edges(lug, hoop.side)` where the lug's side is level with the hoop's end and one face
        // with it: the hoop's own rim, away from the lug, is not where the two meet.
        if let [sel] = &sels[..] {
            let met: Vec<EdgeId> = ids.iter().copied().filter(|&id| !own_rim(pm, body, sel, id)).collect();
            if !met.is_empty() {
                ids = met;
            }
        }
        if ids.is_empty() {
            return Err(Fail::D(
                Diag::error("E0532", format!("`{}` matches no sharp edges of the part", shown.join(", ")), edges.span)
                    .fix(if let Some(f) = leaning(body, &sels).or_else(|| one_face(body, &sels)) { f } else { match edges_there(body, &sels) {
                        s if s.is_empty() => "the faces may not meet, may meet smoothly, or a later feature removed them; `body.top.edges` selects a face's edges, `edges(a, b)` where two meet".to_string(),
                        s => {
                            // (An earlier round or chamfer whose face lies between the two.)
                            let named = |t: &Tag, v: &[FaceSel]| v.iter().any(|x| x.has(t));
                            let taken = sels.iter().filter_map(|x| Some((&x.a, x.b.as_ref()?))).find_map(|(a, c)| pm.features.iter().filter(|f| f.name != name && (f.summary.starts_with("fillet") || f.summary.starts_with("chamfer"))).map(|f| &f.name).find(|n| {
                                let by = faces_by_edge(body);
                                let beside = |v: &[FaceSel]| by.iter().any(|fs| fs.iter().any(|f| body.faces[f.ix()].tag.feature == **n) && fs.iter().any(|f| named(&body.faces[f.ix()].tag, v)));
                                beside(a) && beside(c)
                            }));
                            match taken {
                                Some(n) => format!("`{n}`, above it, already took the edge between them: put this line before `{n}`, or leave that edge out of it; the sharp edges there are: {s}"),
                                // (A cut that starts out in the air, above the part.)
                                None => match shown.iter().find_map(|x| x.split(|c: char| "(), `[]".contains(c)).find_map(|w| w.strip_suffix(".opening"))) {
                                    Some(f) => format!("`{f}.opening` is where the cut starts, out past the part here, so no edge of the part lies on it; its rim is where `{f}` meets the face it goes in by. The sharp edges there are: {s}"),
                                    None => format!("those faces do not meet, or meet smoothly; the sharp edges there are: {s}"),
                                },
                            }
                        }
                    } }),
            ));
        }
        // Which features the chosen edges run along: a face's edges include the rims of holes
        // and slots later cut into it, which is easy to miss.
        let mine: Vec<&str> = sels.iter().flat_map(|s| s.a.iter().chain(s.b.iter().flatten())).map(|f| f.feature.as_str()).collect();
        let mut groups: Vec<(String, usize)> = Vec::new();
        let mut one_with: Vec<String> = Vec::new();
        // (One pass over the body for the faces of all its edges: each edge asked on its own
        // looks through the whole body.)
        let mut sides: Vec<Vec<FaceId>> = vec![Vec::new(); body.edges.len()];
        for (c, co) in body.coedges.iter().enumerate() {
            sides[co.edge.ix()].push(body.face_of_coedge(ploceus_kernel::topo::CoedgeId(c as u32)));
        }
        for &id in &ids {
            let fs = &sides[id.ix()];
            let feats: Vec<&str> = fs.iter().map(|f| body.faces[f.ix()].tag.feature.as_str()).collect();
            // (A face that became one with a neighbour's goes by the neighbour's name: not that one.)
            let picked = |f: &FaceId| {
                let face = &body.faces[f.ix()];
                std::iter::once(&face.tag).chain(face.merged.iter()).any(|t| sels.iter().any(|s| s.a.iter().chain(s.b.iter().flatten()).any(|x| x.has(t))))
            };
            for f in fs.iter().filter(|f| picked(f)) {
                let face = &body.faces[f.ix()];
                for t in std::iter::once(&face.tag).chain(face.merged.iter()).map(|t| t.feature.as_str()) {
                    if !mine.contains(&t) && !one_with.iter().any(|o| o == t) {
                        one_with.push(t.to_string());
                    }
                }
            }
            let beside = fs.iter().zip(&feats).filter(|(f, _)| !picked(f)).map(|(_, n)| n).collect::<Vec<_>>();
            let other = beside.iter().find(|f| !mine.contains(f)).copied().or(beside.last().copied()).or(feats.last()).copied().unwrap_or("?").to_string();
            match groups.iter_mut().find(|(g, _)| *g == other) {
                Some(g) => g.1 += 1,
                None => groups.push((other, 1)),
            }
        }
        let breakdown = if groups.len() > 1 {
            groups.iter().map(|(g, n)| format!("{n} along `{g}`")).collect::<Vec<_>>().join(", ")
        } else {
            String::new()
        };
        // The face named is one face with another shape's by now, and its edges are taken too.
        one_with.retain(|o| groups.iter().any(|(g, _)| g == o));
        let breakdown = match (&sels[..], shown.as_slice()) {
            ([s], [one]) if s.b.is_none() && !one_with.is_empty() && !breakdown.is_empty() => {
                format!("{breakdown}: `{}` is one face with `{}`'s there, whose edges it takes too; for its own alone, put this line before the two join", one.trim_end_matches(".edges"), one_with.join("`, `"))
            }
            _ => breakdown,
        };
        // Features whose faces the chosen edges lie between: a blend meeting one of these is a
        // thin wall, not something in its way.
        let mut adjacent: Vec<&str> = mine.clone();
        for &id in &ids {
            for f in &sides[id.ix()] {
                let feat = body.faces[f.ix()].tag.feature.as_str();
                if !adjacent.contains(&feat) {
                    adjacent.push(feat);
                }
            }
        }
        let k = if kind == "fillet" { BlendKind::Fillet } else { BlendKind::Chamfer };
        // Rounds and chamfers already on the part, for saying which to reorder.
        let blends_before: Vec<String> = pm.features.iter().filter(|f| f.summary.starts_with("fillet") || f.summary.starts_with("chamfer")).map(|f| f.name.clone()).collect();
        // A law over the part runs over its first shape's extent: the same span for every
        // feature that uses it, whatever was added in between (and shown in the digest).
        let law_size = match &mut law {
            Some(l) => Some(l.size(pm.features.first().and_then(|f| f.extent).or_else(|| body.bounds()), size.span)?),
            None => None,
        };
        let varied = law_size.is_some() || size_lo != size_hi;
        let sized = match (&along, law_size) {
            (_, Some(ls)) => ls,
            (Some((d, _, _)), None) => Size::along(size_lo, size_hi, *d),
            (None, None) => Size::range(size_lo, size_hi),
        };
        // A crease that is all but flat (where a slope leaves a flat top), taken along with the rims
        // it runs into, may be all that is in the way: left as it is, no one sees or feels it.
        let mut all_but_flat: Vec<String> = Vec::new();
        let mut built = blend_sized(body, &ids, k, sized, name);
        if built.is_err() {
            const FLAT_DEG: f64 = 5.0;
            let turn = |e: ploceus_kernel::EdgeId| ploceus_kernel::outside_turn(body, e).map(f64::to_degrees).filter(|t| *t <= FLAT_DEG);
            let rest: Vec<ploceus_kernel::EdgeId> = ids.iter().copied().filter(|&e| turn(e).is_none()).collect();
            if !rest.is_empty() && rest.len() < ids.len() && let Ok(b) = blend_sized(body, &rest, k, sized, name) {
                for &e in ids.iter().filter(|e| !rest.contains(e)) {
                    let [f, g] = sides[e.ix()][..] else { continue };
                    let said = format!("`{}` to `{}` ({:.1} degrees)", body.faces[f.ix()].tag, body.faces[g.ix()].tag, turn(e).unwrap_or(0.0));
                    if !all_but_flat.contains(&said) {
                        all_but_flat.push(said);
                    }
                }
                built = Ok(b);
                ids = rest;
            }
        }
        let new_body = built.map_err(|e| {
            if !varied && let Some(d) = stub_beside(body, &pm.cuts, &ids, &e, kind, size_mm, span) {
                return Fail::D(with_fault(d, &e));
            }
            // Where it failed is by something cut into the face, not at its outline: `body.top.edges`
            // takes the rims of its holes too, and the outline alone is most often meant.
            let rims: Vec<&str> = groups.iter().map(|g| g.0.as_str()).filter(|g| !mine.contains(g)).collect();
            let at_rim = e.fault.entities.iter().filter_map(|x| x.tag.as_ref()).any(|t| rims.contains(&t.feature.as_str()));
            let outline = match shown.as_slice() {
                [one] if at_rim && rims.len() < groups.len() && one.ends_with(".edges") => {
                    let face = one.trim_end_matches(".edges");
                    let own = face.split('.').next().unwrap_or(face);
                    Some(format!("`{one}` takes the edges of what is cut into that face too ({breakdown}). For its outline alone: `{kind} edges({face}, {own}) {}`{}", trim(size_mm), FOR_ALL.trim_end_matches(": ")))
                }
                _ => None,
            };
            let alone = (e.fault.kind != FaultKind::NotBuilt && along.is_none() && !varied)
                .then(|| without_it(body, &ids, &e, &|some| blend_sized(body, some, k, Size::range(size_lo, size_hi), name).is_ok()))
                .flatten();
            // The face too narrow for it is what is left of another shape that stands there: made
            // before the two join, it has its whole size.
            let joined = e.fault.entities.iter().filter(|x| x.role == "narrow").filter_map(|x| x.tag.as_ref()).map(|t| t.feature.as_str())
                .find(|f| !mine.contains(f) && !pm.cuts.iter().any(|c| c == f) && !blends_before.iter().any(|b| b == f))
                .and_then(|f| mine.first().map(|m| format!("at its full size, {kind} `{m}` before it joins `{f}`: `{m}` first in the part, its {kind} on the next line, then the other with `add`")));
            let told = |f: Fail| match (f, outline) {
                (Fail::D(mut d), Some(o)) if d.code == "E0520" => {
                    d.fix = Some(d.fix.take().map_or(o.trim_end_matches(FOR_ALL.trim_end_matches(": ")).to_string(), |f| format!("{o}: {f}")));
                    Fail::D(d)
                }
                (Fail::D(mut d), None) if d.code == "E0520" => {
                    if let Some(o) = joined {
                        d.fix = Some(d.fix.take().map_or(o.clone(), |f| format!("{f}. Or, {o}")));
                    }
                    if let Some(o) = alone {
                        let o = format!("to leave that edge out, `{kind} {o} {}` takes the inside corners along one face alone, and builds", trim(size_mm));
                        d.fix = Some(d.fix.take().map_or(o.clone(), |f| format!("{f}. Or: {o}")));
                    }
                    Fail::D(d)
                }
                (f, _) => f,
            };
            told(if e.fault.kind.is_not_built() {
                // Not built: the part lacks something asked for, so it counts as an error.
                // One of the rounded edges at the corner is an earlier round: say how to reorder.
                // The features of the faces the kernel's record names at that place.
                let feats: Vec<&str> = {
                    let mut v: Vec<&str> = Vec::new();
                    for x in e.fault.entities.iter().filter(|x| matches!(x.role.as_str(), "side" | "corner" | "crease" | "rolls on" | "across" | "other")) {
                        if let Some(t) = &x.tag
                            && !v.contains(&t.feature.as_str())
                        {
                            v.push(t.feature.as_str());
                        }
                    }
                    v
                };
                let earlier = feats.iter().find(|f| blends_before.iter().any(|b| b == *f));
                let other = feats.iter().find(|f| Some(*f) != earlier && **f != name);
                let hint = match (earlier, other) {
                    (Some(b), Some(o)) => Some(format!(
                        "`{b}` already rounded an edge that runs into this corner: make `{o}` before `{b}` and round these edges together with `{b}`'s (one {kind} with both selections, or `{kind} outside <size>` for every outside edge), or {kind} these edges before `{b}`"
                    )),
                    (Some(b), None) => Some(format!("`{b}` already rounded an edge that runs into this corner: {kind} these edges before `{b}`, or together with it in one {kind}")),
                    _ => outline_corner_hint(body, &e, &mine, kind).or_else(|| e.hint.clone()),
                };
                // Rounds round a helical gear's leaning teeth are not built (a spur gear's are);
                // its own `chamfer:` is the first-layer fix.
                let gear = pm.features.iter().find(|r| (feats.contains(&r.name.as_str()) || e.fault.tags().any(|t| t.feature == r.name)) && (r.summary.starts_with("gear ") || r.summary.starts_with("helical gear ")) && !r.summary.contains("bottom chamfered"));
                // Part of a spur gear's top or bottom outline (the tips alone): the whole outline
                // rounds, tips, flanks and roots together.
                let whole = gear.filter(|g| kind == "fillet" && g.summary.starts_with("gear ")).and_then(|g| {
                    let face = ["top", "bottom"].into_iter().find(|f| shown.iter().any(|s| s.contains(&format!("{}.{f}", g.name))))?;
                    Some(format!("round the gear's whole {face} outline in one fillet, tips, flanks and roots together: `{name} = fillet {}.{face}.edges {}`; or", g.name, trim(size_mm)))
                });
                let hint = match gear {
                    Some(g) if let Some(w) = &whole => Some(format!("{w} for the first layer give the gear a 45 degree chamfer: add `chamfer: {}` to `{} = gear(…)` and leave out this line", trim(crate::gear_chamfer::fitting(g, 0.4)), g.name)),
                    Some(g) if kind == "fillet" => Some(format!(
                        "{}; for the first layer give the gear a 45 degree chamfer instead: add `chamfer: {}` to `{} = gear(…)` and leave out this line",
                        if g.summary.starts_with("helical gear ") { "rounds along a helical gear's leaning teeth are not built" } else { "this round along the gear's teeth is not built" },
                        trim(crate::gear_chamfer::fitting(g, 0.4)),
                        g.name
                    )),
                    // A chamfer round the teeth that the outline bevel cannot take (a bore cut
                    // first): the gear's own chamfer takes its bottom outline, bore and all.
                    Some(g) => Some(format!("chamfer the gear's bottom outline with the gear itself: add `chamfer: {}` to `{} = gear(…)` and leave out this line (or chamfer before cutting into the gear's bottom face)", trim(crate::gear_chamfer::fitting(g, size_mm.min(0.4).max(0.1))), g.name)),
                    _ => hint,
                };
                // Without a reorder to offer, still say what builds instead (the corpus
                // counts a refusal with no fix as a failure).
                let hint = hint.unwrap_or_else(|| {
                    format!("leave out the edges that meet at that corner (`edges(face, feature)` picks the edges between two named faces or features), round them all in one {kind} with the round they run into, or use `{kind} outside {}`, which rounds what it can and lists what it left sharp", trim(size_mm))
                });
                // Something else that begins inside the round's own width there (a screw's sink): most
                // often that is what it cannot end on.
                let beside = e.fault.at.and_then(|q| feature_near(body, q, 1.2 * size_mm, &mine)).filter(|o| !blends_before.contains(o) && *o != name && gear.is_none());
                let hint = match beside {
                    Some(o) => format!("the round runs into `{o}` there: leave {} mm or more between them, or make the round smaller. Else {hint}", trim(size_mm)),
                    None => hint,
                };
                Fail::D(with_fault(Diag::error("E0904", e.message.clone(), edges.span).fix(hint), &e))
            } else if e.is(FaultKind::ZeroThickness)
                && let Some(other) = e.fault.at.and_then(|q| feature_near(body, q, 2.0 * size_mm, &mine))
            {
                // Two blends (or a blend and another feature) meet in a gap narrower than the
                // blend needs: a thin wall, or a boss close to a wall.
                Fail::D(with_fault(Diag::error("E0520", readable_points(&e.message), span), &e).fix(format!(
                    "there, `{}` and `{other}` are less than {} mm apart (twice the {kind}), so the {kind} has no room: use a {kind} under half that gap{}, leave out the edges along `{other}` (`edges(face, feature)` picks edges between two features), or {kind} before `{other}` is made",
                    mine.first().copied().unwrap_or("the part"),
                    trim(2.0 * size_mm),
                    largest_there(&e)
                )))
            } else if e.is(FaultKind::ZeroThickness) {
                // Blends on both sides of a thin wall (or rib) meet in the middle.
                let mut fix = format!(
                    "a wall or rib there is no more than twice the {kind} ({} mm) thick, so the {kind}s on its two sides meet: use a {kind} under half the wall's thickness{}, or {kind} only the outer edges",
                    trim(size_mm),
                    largest_there(&e)
                );
                // The face they eat, rounded whole instead (tried: it builds).
                if kind == "fillet"
                    && let Some(sp) = e.spots.first()
                    && let Ok((_, done)) = ploceus_kernel::full_round(body, &[sp.face], name)
                    && let Some(r) = done.first()
                {
                    fix.push_str(&format!("; or round `{}` fully, side to side (radius {} mm): `{name} = fillet {} full`", sp.tag, trim(r.radius), sp.tag));
                }
                Fail::D(with_fault(Diag::error("E0520", e.message.clone(), span).fix(fix), &e))
            } else if e.message.contains("touches the axis at a single point") {
                // (The kernel turns a tool to blend a round edge; its outline is nobody's.)
                Fail::D(with_fault(Diag::error("E0520", format!("a {kind} of {} mm does not fit on this round edge: it is as large as the round itself, whose middle it would reach", trim(size_mm)), span).fix(format!("a smaller {kind}, or name only the edges that have room for it")), &e))
            } else if let Some(other) = rebuilt_face(&e).map(|t| t.feature.as_str()).filter(|f| !adjacent.contains(f) && *f != name) {
                // The blend runs into another feature's face: say so, rather than "smaller".
                let other = other.to_string();
                let mut d = with_fault(Diag::error("E0520", readable_points(&e.message), span), &e);
                d = d.fix(format!(
                    "the {kind} runs into `{other}` there: {kind} before adding `{other}`, leave out the edges next to it (`edges(face, feature)` picks them), or move `{other}` clear of the edge"
                ));
                Fail::D(d)
            } else if let Some((narrow, width)) = narrow_face(&e)
                && let Some((earlier, corner)) = narrowed_by(body, &narrow.to_string(), &e.fault.entity("edge").and_then(|x| x.edge).map_or(ids.clone(), |x| vec![x]), &blends_before, name, size_mm)
            {
                // The refusal's own words up to where it says why, from its record.
                let other = e.fault.entity("other").and_then(|x| x.tag.as_ref()).map_or(String::new(), |t| t.to_string());
                let head = format!("a {kind} of {} mm does not fit on the edge between {narrow} and {other}", ploceus_kernel::blend::short(e.fault.number("size").unwrap_or(size_mm)));
                let (face, wide) = (narrow.to_string(), ploceus_kernel::blend::short(width));
                if corner {
                    // An earlier blend at the same corner left the face narrow: one at a time,
                    // the second has no room; together they turn the corner as one.
                    Fail::D(with_fault(Diag::error("E0520", format!("{head}: `{earlier}` already cut into {face} at this corner, leaving it only {wide} mm wide there"), span), &e).fix(format!(
                        "`{earlier}` and this {kind} {MEET_AT_CORNER}: {kind} both sets of edges in one {kind}, at one size"
                    )))
                } else {
                    // Along the same face from its other side: together they need more than
                    // the face is wide, however they are made.
                    Fail::D(with_fault(Diag::error("E0520", format!("{head}: `{earlier}` already cut into {face} along this edge, leaving it only {wide} mm wide there"), span), &e).fix(format!(
                        "`{earlier}` and this {kind} both cut into {face} and together need more than it is wide: make one of them smaller, or make {face} wider"
                    )))
                }
            } else {
                kernel(e, span)
            })
        })?;
        // A round that is closed and valid but leaves a fin or slit (its end running out on a
        // curved face beside a notch): refused here, not left for the wall check to find.
        if let Some(f) = crate::blend_walls::fin(body, &new_body, name) {
            return Err(Fail::D(Diag::error("E0700", crate::blend_walls::fin_message(size_mm, &f), span).fix(format!(
                "use a smaller {kind}, or leave out the edges there (`edges(face, feature)` picks the edges between two named faces or features); `{kind} outside` rounds what it can and lists what it left sharp"
            ))));
        }
        // The new faces, as targets for later features.
        let mut faces: Vec<(String, Option<FacePlace>)> = Vec::new();
        for (i, f) in new_body.faces.iter().enumerate() {
            if f.tag.feature == name && !faces.iter().any(|(r, _)| *r == f.tag.role) {
                faces.push((f.tag.role.clone(), face_place(&new_body, FaceId(i as u32))));
            }
        }
        // Part of an outline whose rest could not be rounded after it: say so now, rather
        // than leave a cap that blocks the rest.
        if ploceus_kernel::rest_of_outline(body, &ids, &new_body, k, size_lo.min(size_hi), name).is_some() {
            let what = outline_part(body, &ids).and_then(|p| p.split_once("part of ").map(|x| x.1.split(':').next().unwrap_or("").to_string())).unwrap_or_else(|| "an outline".to_string());
            let (does, done) = if kind == "fillet" { ("rounds", "rounded") } else { ("bevels", "bevelled") };
            return Err(Fail::D(
                Diag::error("E0904", format!("this {kind} {does} only part of {what}; the rest of the outline could not be {done} after it"), edges.span).fix(if kind == "fillet" {
                    "round the whole outline in one fillet (`a..b along x` varies its size with position, smooth all the way round), or write this line higher up, before the feature that crosses this outline was added or cut, or leave this part sharp".to_string()
                } else {
                    "write this line higher up, before the feature that crosses this outline was added or cut; or use a fillet, which runs round the whole outline in one feature; or leave this part sharp".to_string()
                }),
            ));
        }
        let mp = mass_props(&new_body);
        let centroid = mp.centroid;
        pm.last_volume = Some(mp.volume);
        let mut notes: Vec<String> = Vec::new();
        notes.extend(breakdown_note(&breakdown));
        notes.extend(outline_part(body, &ids));
        if !all_but_flat.is_empty() {
            notes.push(format!("not the crease from {}, all but flat already", all_but_flat.join(", ")));
        }
        let steps = steps_at_caps(&new_body, name);
        notes.extend(steps_note(&steps));
        notes.extend(size_lost(body, &new_body));
        // (A lead-in put on the end that stands on the part, not on the free one.)
        if kind == "chamfer" && !ids.is_empty() && ids.iter().all(|&e| !ploceus_kernel::edge_is_sharp_outside(body, e)) {
            notes.push("in inside corners: it adds material there".to_string());
        } else if kind == "chamfer" {
            // (`tongue.top.edges` where the tongue stands against a wall: the foot of that wall too.)
            let inner = ids.iter().filter(|&&e| !ploceus_kernel::edge_is_sharp_outside(body, e) && !ploceus_kernel::edge_is_smooth(body, e)).count();
            if inner > 0 {
                notes.push(format!("{inner} of them in {}: material is added there, not cut away", if inner == 1 { "an inside corner" } else { "inside corners" }));
            }
        }
        if let Some(w) = step_warning(&steps, name, kind, span).or_else(|| notch_warning(body, &ids, &new_body, name, kind, span)).or_else(|| gap_warning(pm, body, &ids, &new_body, name, kind, span, &|all| blend_sized(body, all, k, Size::range(size_lo, size_hi), name).is_ok())).or_else(|| stands_on_round(pm, body, &sels, &ids, name, kind, span, &|all| blend_sized(body, all, k, Size::range(size_lo, size_hi), name).is_ok())) {
            self.diags.push(w);
        }
        let inner: Vec<ploceus_kernel::EdgeId> = ids.iter().copied().filter(|&e| !ploceus_kernel::edge_is_sharp_outside(body, e)).collect();
        // (Of one size only: which of two an inside edge has is not kept.)
        let kept = inner.len() < ids.len() && (inner.is_empty() || size_lo == size_hi);
        let was = pm.body.replace(new_body);
        // (A bevel cuts nearer to the inside's corner than a round of its size.)
        let hidden_by = size_lo.max(size_hi) * if kind == "fillet" { 1.0 } else { 1.0 / (2.0 - std::f64::consts::SQRT_2) };
        let before = pm.unblended.take().filter(|u| pm.feats.last().is_some_and(|f| f.name == u.last));
        pm.unblended = match (before.filter(|_| inner.is_empty()), was) {
            _ if !kept => None,
            (Some(u), _) => Some(std::sync::Arc::new(Unblended { body: u.body.clone(), inner: u.inner.clone(), last: name.to_string(), hidden_by: hidden_by.max(u.hidden_by) })),
            (None, Some(body)) => Some(std::sync::Arc::new(Unblended { body, inner: (!inner.is_empty()).then_some((inner, k, size_lo)), last: name.to_string(), hidden_by })),
            (None, None) => None,
        };
        pm.feats.push(FeatInfo { name: name.to_string(), instances: vec![Inst { frame: Frame::WORLD, faces, centroid, number: 0, entry: (Vec3::ZERO, Vec3::Z), extent: None }], drawn: None });
        let n = ids.len();
        let shown_size = match &along {
            _ if let Some(l) = &law => l.show(),
            _ if size_lo == size_hi => trim(size_mm),
            Some((_, d, _)) => format!("{}..{} along {d}", trim(size_lo), trim(size_hi)),
            None => format!("{}..{}", trim(size_lo), trim(size_hi)),
        };
        let notes = if notes.is_empty() { String::new() } else { format!(" ({})", notes.join("; ")) };
        Ok(format!("{kind} {shown_size} on {n} edge{}{notes}", if n == 1 { "" } else { "s" }))
    }

    /// `fillet <faces> full`: each face replaced by the round touching it and both its sides
    /// (see `ploceus_kernel::fullround`).
    fn full_round(&mut self, pm: &mut PartModel, name: &str, faces: &ploceus_lang::ast::Expr, span: Span) -> R<String> {
        let fv = self.eval(faces, Some(pm), false)?;
        let mut sels: Vec<FaceSel> = Vec::new();
        fn flat(v: Value, s: Span, out: &mut Vec<FaceSel>) -> R<()> {
            match v {
                Value::List(xs) => {
                    for x in xs {
                        flat(x, s, out)?;
                    }
                }
                Value::Faces(PartRef::Current, n, r) => out.push(FaceSel::of(&n, Some(r))),
                other => {
                    return Err(Fail::D(
                        Diag::error("E0544", format!("a full round takes the faces to round away, got {}", other.describe()), s)
                            .fix("name the face between the two sides, `fillet rib.top full` (not its edges)"),
                    ));
                }
            }
            Ok(())
        }
        flat(fv, faces.span, &mut sels)?;
        for fs in &sels {
            self.check_roles(pm, fs, faces.span)?;
        }
        let body = pm.body.as_ref().ok_or_else(|| Fail::D(Diag::error("E0531", "there is no body to round yet", span)))?;
        let ids: Vec<FaceId> = (0..body.faces.len() as u32)
            .map(FaceId)
            .filter(|&f| {
                let face = &body.faces[f.ix()];
                std::iter::once(&face.tag)
                    .chain(face.merged.iter())
                    .any(|tg| sels.iter().any(|s| s.has(tg)))
            })
            .collect();
        if ids.is_empty() {
            return Err(Fail::D(Diag::error("E0544", "the faces to round are not on the part any more", faces.span)));
        }
        let (new_body, done) = ploceus_kernel::full_round(body, &ids, name).map_err(|e| {
            let mut d = with_fault(Diag::error("E0544", readable_points(&e.message), faces.span), &e);
            if let Some(h) = e.hint {
                d = d.fix(h);
            }
            Fail::D(d)
        })?;
        let mut fs: Vec<(String, Option<FacePlace>)> = Vec::new();
        for (i, f) in new_body.faces.iter().enumerate() {
            if f.tag.feature == name && !fs.iter().any(|(r, _)| *r == f.tag.role) {
                fs.push((f.tag.role.clone(), face_place(&new_body, FaceId(i as u32))));
            }
        }
        let mp = mass_props(&new_body);
        let centroid = mp.centroid;
        pm.last_volume = Some(mp.volume);
        pm.body = Some(new_body);
        pm.feats.push(FeatInfo { name: name.to_string(), instances: vec![Inst { frame: Frame::WORLD, faces: fs, centroid, number: 0, entry: (Vec3::ZERO, Vec3::Z), extent: None }], drawn: None });
        let mut radii: Vec<String> = done.iter().map(|d| trim(d.radius)).collect();
        radii.dedup();
        let n = done.len();
        Ok(format!("fillet full, radius {}, on {n} face{}", radii.join(", "), if n == 1 { "" } else { "s" }))
    }

    /// Build a component for these arguments (once; later uses reuse the body), in its own
    /// frame. Its faces are renamed for the feature using it: the faces of the component's first
    /// feature keep their names (`posts.top`), the others are prefixed by the inner feature
    /// (`posts.bore.bore`; `posts.bore` names them all).
    fn component_body(&mut self, cn: &str, args: &[(String, Value)], feature: &str, span: Span) -> R<Built> {
        let key = format!("{cn}{args:?}");
        let built = match self.comp_cache.get(&key) {
            Some((r, read)) => {
                // What it was made from, this feature is made from too.
                read.iter().for_each(|d| self.reads.note(|| d.clone()));
                r.clone()
            }
            None => {
                if self.building.iter().any(|b| b == cn) {
                    return Err(Fail::D(Diag::error("E0561", format!("component `{cn}` uses itself"), span)));
                }
                let saved = self.vars.clone();
                let n0 = self.diags.len();
                self.reads.begin();
                let r = self.component_built(cn, args);
                self.vars = saved;
                if self.diags.len() > n0 {
                    // Its problems are told once, where it is used first: which use that is
                    // depends on the lines above.
                    self.reads.note(|| crate::reads::Dep::Text);
                }
                let read = self.reads.end();
                let r = r?;
                self.comp_cache.insert(key, (r.clone(), read));
                r
            }
        };
        built
            .map(|(mut b, gear, mut marks)| {
                b.rename(|t| t.feature = feature.to_string());
                for m in &mut marks {
                    m.feature = feature.to_string();
                }
                (b, gear, marks)
            })
            .map_err(|m| Fail::D(Diag::error("E0562", m, span)))
    }

    /// A catalogue entry's columns, as values for the lines that draw it.
    pub(crate) fn size_values(&mut self, c: &ploceus_lang::ast::Component, size: Option<&str>) {
        let Some(cat) = &c.catalog else { return };
        let Some(row) = size.and_then(|s| crate::catalog::row_of(cat, s)) else { return };
        for (k, v) in cat.columns.iter().zip(&cat.rows[row].values) {
            if let Some(v) = crate::catalog::number(v, &[]) {
                self.vars.insert(k.name.clone(), Value::Num(v, None));
            }
        }
    }

    /// The body a component makes for these arguments, or why there is none; its params are left
    /// among the values (the caller puts them back).
    fn component_built(&mut self, cn: &str, args: &[(String, Value)]) -> R<Result<Built, String>> {
        self.vars.enter();
        let c = self.components.get(cn).cloned().expect("dispatched only for components");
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
        self.size_values(&c, args.iter().find(|(k, _)| k == crate::catalog::SIZE).and_then(|(_, v)| if let Value::Str(s) = v { Some(s.as_str()) } else { None }));
        self.building.push(cn.to_string());
        let n0 = self.diags.len();
        let errs0 = self.diags.iter().filter(|d| d.severity == ploceus_lang::diag::Severity::Error).count();
        let part = Part { name: c.name.clone(), modifiers: Vec::new(), specs: Vec::new(), features: c.features.clone(), span: c.span };
        let pm = self.part(&part);
        self.building.pop();
        let errs = self.diags.iter().filter(|d| d.severity == ploceus_lang::diag::Severity::Error).count() - errs0;
        // One of Ploceus's own: what is wrong is the sizes it was given.
        if self.components.built_in(cn) {
            let new = self.diags.split_off(n0);
            if errs > 0 || pm.body.is_none() || !pm.failed.is_empty() {
                let why = new.iter().find(|d| d.severity == ploceus_lang::diag::Severity::Error).map_or("its sizes do not go together".to_string(), |d| d.message.clone());
                return Ok(Err(format!("`{cn}` cannot be made with these sizes: {why}")));
            }
        }
        // From another file: its spans are in that file. Say it once, at the `use` line.
        if let Some((file, _, at)) = self.comp_origin.get(cn).cloned() {
            let new = self.diags.split_off(n0);
            if let Some(d) = new.iter().find(|d| d.severity == ploceus_lang::diag::Severity::Error) {
                let line = self.sources.line_of(d.span, "", &file);
                let mut e = Diag::error("E0563", format!("component `{cn}` from `{file}` failed at {line}: {}", d.message), at);
                if let Some(f) = &d.fix {
                    e = e.fix(f.clone());
                }
                self.diags.push(e);
            }
        }
        let gear = c.features.first().and_then(|f| crate::mech::gear_in(&pm, &f.name.name)).map(|(g, fr, _)| (std::sync::Arc::new(crate::mech::MechSpec::Gear(g)), fr));
        let first = c.features.first().map(|f| f.name.name.clone()).unwrap_or_default();
        let marks = crate::making::inside(&pm, &first);
        Ok(match pm.body {
            Some(mut b) if errs == 0 && pm.failed.is_empty() => {
                let rename = |t: &mut Tag| {
                    if t.feature != first {
                        t.role = format!("{}.{}", t.feature, t.role);
                    }
                    t.instance = 0;
                };
                b.rename(rename);
                Ok((b, gear, marks))
            }
            _ if self.comp_origin.contains_key(cn) => Err(format!("component `{cn}` did not build: the error is shown at the `use` line")),
            _ => Err(format!("component `{cn}` did not build: its errors are shown on its own lines")),
        })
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
        // Modelled threads keep their edges as modelled: the helix's flanks, crest and run-out
        // are the thread's shape, and rounding along them is slow and mostly not buildable.
        let threads: Vec<String> = pm.threads.iter().filter(|t| t.real).map(|t| t.feature.clone()).collect();
        let on_thread = |b: &Body, e: EdgeId| b.edge_faces(e).iter().any(|f| threads.contains(&b.faces[f.ix()].tag.feature));
        let thread_edges = (0..body0.edges.len() as u32).map(EdgeId).filter(|&e| on_thread(&body0, e) && ploceus_kernel::edge_is_sharp_outside(&body0, e)).count();
        // The whole line keeps to a time budget (`round_outside_budget`): each blend gets what is
        // left of it (the first, all edges at once, half of that), and once it is spent the
        // edges not yet rounded are listed as not tried, not left to run on.
        let budget = crate::round_budget::round_outside_budget();
        let started = Instant::now();
        let out_of_time = std::cell::Cell::new(false);
        let share = std::cell::Cell::new(1.0f64);
        let blend = |b: &Body, edges: &[EdgeId], k: BlendKind, s: f64, name: &str| -> Result<Body, ploceus_kernel::KernelError> {
            let rest = budget.saturating_sub(started.elapsed());
            let left = rest.mul_f64(share.get());
            if out_of_time.get() || left.is_zero() {
                out_of_time.set(out_of_time.get() || rest.is_zero());
                return Err(ploceus_kernel::KernelError::new(crate::round_budget::NOT_TRIED).kind(FaultKind::NotTried));
            }
            let (r, stop) = ploceus_kernel::budget::within(left, || blend(b, edges, k, s, name));
            if stop.is_some() {
                // Only the share given to this try is spent, not the line's budget, unless
                // nothing is left after it.
                out_of_time.set(budget.saturating_sub(started.elapsed()).is_zero());
                return Err(ploceus_kernel::KernelError::new(crate::round_budget::NOT_TRIED).kind(FaultKind::NotTried));
            }
            // A round that leaves a fin or slit (its end running out on a curved face beside a
            // notch) is not kept: refused as the kernel refuses a round with no room.
            match r {
                Ok(after) => match crate::blend_walls::fin(b, &after, name) {
                    Some(f) => Err(crate::blend_walls::fin_error(s, k, &after, &f)),
                    None => crate::blend_walls::spoils(b, &after, edges, s, k, name).map_or(Ok(after), Err),
                },
                e => e,
            }
        };
        let mid = |b: &Body, e: EdgeId| {
            let ed = &b.edges[e.ix()];
            ed.curve.eval((ed.t0 + ed.t1) / 2.0)
        };
        // Why an edge was left sharp, as data (the text is for the warning; the fix is chosen
        // from this).
        #[derive(Clone, Copy, PartialEq)]
        enum Sharp {
            /// Thinner than two rounds; the narrow face's width when the kernel gave it.
            NoRoom(Option<f64>),
            /// Along a loft's or sweep's sides (leans away, sharp corner between curved sides).
            Sides,
            NotBuilt,
            NotTried,
            Seam,
            Other,
        }
        // Edges that could not be rounded, by a point on them: ids change with every blend.
        let mut skipped: Vec<(Vec3, String, Sharp)> = Vec::new();
        // The length of each edge in `skipped`, in the same order.
        let mut skipped_len: Vec<f64> = Vec::new();
        let edge_len = |b: &Body, e: EdgeId| {
            let ed = &b.edges[e.ix()];
            ed.curve.length(ed.t0.min(ed.t1), ed.t0.max(ed.t1))
        };
        let cands = |b: &Body, skipped: &[(Vec3, String, Sharp)]| -> Vec<EdgeId> {
            (0..b.edges.len() as u32)
                .map(EdgeId)
                .filter(|&e| ploceus_kernel::edge_is_sharp_outside(b, e))
                .filter(|&e| !b.edge_faces(e).iter().any(|f| holes.contains(&b.faces[f.ix()].tag.feature)))
                .filter(|&e| !on_thread(b, e))
                .filter(|&e| {
                    if skipped.is_empty() {
                        return true;
                    }
                    let ed = &b.edges[e.ix()];
                    let (a, z) = if ed.t0 < ed.t1 { (ed.t0, ed.t1) } else { (ed.t1, ed.t0) };
                    let (elo, ehi) = match &ed.curve {
                        ploceus_geom::Curve::Line { .. } => {
                            let (p0, p1) = (ed.curve.eval(a), ed.curve.eval(z));
                            (p0.min(p1), p0.max(p1))
                        }
                        ploceus_geom::Curve::Spline(sp) if !sp.weights.iter().any(|&w| w <= 0.0) => {
                            sp.hull_box_over(a, z).unwrap_or_else(|| sp.hull_box())
                        }
                        _ => ed.curve.bounds(a, z),
                    };
                    !skipped.iter().any(|(p, _, _)| {
                        if p.x < elo.x - 1e-3
                            || p.x > ehi.x + 1e-3
                            || p.y < elo.y - 1e-3
                            || p.y > ehi.y + 1e-3
                            || p.z < elo.z - 1e-3
                            || p.z > ehi.z + 1e-3
                        {
                            return false;
                        }
                        let t = ed.curve.project(*p);
                        t >= a - 1e-6 && t <= z + 1e-6 && ed.curve.eval(t).distance(*p) < 1e-4
                    })
                })
                .collect()
        };
        let all = cands(&body0, &skipped);
        if all.is_empty() {
            return Err(Fail::D(Diag::error("E0532", "the part has no sharp outside edges to round", span)));
        }
        let total = all.len();
        let dbg = std::env::var_os("PLOCEUS_DEBUG_ROUND").is_some();
        let upright = |b: &Body, e: EdgeId| matches!(b.edges[e.ix()].curve, ploceus_geom::Curve::Line { dir, .. } if dir.normalized().z.abs() > 1.0 - 1e-6);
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
        // Which candidate edges a kernel error is about: by the faces its record names, or its place.
        let locate = |b: &Body, pool: &[EdgeId], said: &[String], at: Option<Vec3>| -> Vec<EdgeId> {
            let tags: Vec<String> = pool.iter().flat_map(|&e| b.edge_faces(e).into_iter().map(|f| b.faces[f.ix()].tag.to_string())).collect();
            let named: Vec<&String> = {
                let mut v: Vec<&String> = tags.iter().filter(|t| said.contains(t)).collect();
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
            if let Some(q) = at {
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
        // Is `p` on edge `x` itself (not on its curve further along)?
        let on_edge = |b: &Body, x: EdgeId, p: Vec3| {
            let ed = &b.edges[x.ix()];
            let (a, z) = if ed.t0 < ed.t1 { (ed.t0, ed.t1) } else { (ed.t1, ed.t0) };
            let (elo, ehi) = match &ed.curve {
                ploceus_geom::Curve::Line { .. } => {
                    let (p0, p1) = (ed.curve.eval(a), ed.curve.eval(z));
                    (p0.min(p1), p0.max(p1))
                }
                ploceus_geom::Curve::Spline(sp) if !sp.weights.iter().any(|&w| w <= 0.0) => {
                    sp.hull_box_over(a, z).unwrap_or_else(|| sp.hull_box())
                }
                _ => ed.curve.bounds(a, z),
            };
            if p.x < elo.x - 1e-3
                || p.x > ehi.x + 1e-3
                || p.y < elo.y - 1e-3
                || p.y > ehi.y + 1e-3
                || p.z < elo.z - 1e-3
                || p.z > ehi.z + 1e-3
            {
                return false;
            }
            ed.curve.eval(ed.curve.project(p).clamp(a, z)).distance(p) < 1e-4
        };
        // The outlines of the part, as points on their edges: face loops of at least 3 edges,
        // every one a sharp outside edge, longest first, none sharing an edge with a longer one
        // (the caps of an extruded profile, not the side faces between them).
        let whole_outlines = |b: &Body, c: &[EdgeId], all: &[EdgeId]| -> Vec<Vec<Vec3>> {
            let mut loops: Vec<Vec<EdgeId>> = Vec::new();
            for f in &b.faces {
                for &l in &f.loops {
                    let es: Vec<EdgeId> = b.loops[l.ix()].coedges.iter().map(|ce| b.coedges[ce.ix()].edge).collect();
                    if es.len() >= 3 && es.iter().all(|x| all.contains(x)) && es.iter().any(|x| c.contains(x)) {
                        loops.push(es);
                    }
                }
            }
            // Most edges first (a cap's outline, not a side face between the caps), then the
            // longest (the caps the part is seen by before a slot's rim).
            let long = |l: &Vec<EdgeId>| l.iter().map(|&x| edge_len(b, x)).sum::<f64>();
            loops.sort_by(|p, q| q.len().cmp(&p.len()).then(long(q).partial_cmp(&long(p)).unwrap_or(std::cmp::Ordering::Equal)));
            let mut used: Vec<EdgeId> = Vec::new();
            let mut out = Vec::new();
            for l in loops {
                if l.iter().any(|x| used.contains(x)) {
                    continue;
                }
                used.extend(&l);
                out.push(l.iter().map(|&x| mid(b, x)).collect());
            }
            // Only where the outlines are most of what there is to round: else this is not an
            // extruded profile and rounding outline by outline is no better than the rest.
            if used.len() * 2 < all.len() { Vec::new() } else { out }
        };
        // Set aside, by points on them, the outlines that would not round with the rest.
        let mut aside: Vec<Vec<Vec3>> = Vec::new();
        let mut aside_no_full: Vec<bool> = Vec::new();
        let flat_aside = |aside: &Vec<Vec<Vec3>>| -> Vec<(Vec3, String, Sharp)> { aside.iter().flatten().map(|p| (*p, String::new(), Sharp::Other)).collect() };
        // Pre-scan all candidate edges that lack room for `size` in one fast pass, so we do
        // not re-run a full kernel blend once per narrow edge (e.g. four shallow foot rims).
        {
            let initial = cands(&body0, &[]);
            let narrow = ploceus_kernel::blend::edges_without_room(&body0, &initial, k, size);
            for x in narrow {
                aside.push(vec![mid(&body0, x)]);
                aside_no_full.push(true);
            }
            if dbg && !aside.is_empty() {
                eprintln!("pre-scan: set aside {} edge(s) lacking room at {size}", aside.len());
            }
        }
        let mut body: Option<Body> = None;
        // Where the groups of the time-budget fallback start in `aside`, when it was used.
        let mut fallback_from: Option<usize> = None;
        for round in 0..40 {
            let c = cands(&body0, &flat_aside(&aside));
            if c.is_empty() {
                body = Some(body0.clone());
                break;
            }
            share.set(if round == 0 { crate::round_budget::first_share() } else { 1.0 });
            let tried = blend(&body0, &c, k, size, name);
            share.set(1.0);
            if matches!(&tried, Err(e) if e.is(FaultKind::NotTried)) {
                // All at once takes too long. The slow edges are the curved crossings: set them
                // aside, each connected group to round on its own after, and round the plain
                // edges (straight or round, between flat and round faces) as before, all at once
                // in what is left of the budget. If even that runs out: the upright plain edges,
                // then the other plain ones. What is not reached is listed.
                aside_no_full.resize(aside.len(), false);
                if fallback_from.is_none() {
                    fallback_from = Some(aside.len());
                }
                let (easy, hard): (Vec<EdgeId>, Vec<EdgeId>) = c.iter().partition(|&&x| crate::round_budget::plain(&body0, x));
                let mut groups = crate::round_budget::connected_groups(&body0, &hard);
                let plain_only = !groups.is_empty() && !easy.is_empty();
                if !plain_only {
                    let halves = crate::round_budget::split_plain(&body0, &easy);
                    groups = if halves.is_empty() && !easy.is_empty() { vec![easy] } else { halves };
                }
                for g in groups {
                    aside.push(g.iter().map(|&x| mid(&body0, x)).collect());
                    aside_no_full.push(false);
                }
                if plain_only {
                    continue;
                }
                body = Some(body0.clone());
                break;
            }
            match tried {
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
                    // A part made of outlines (an extruded profile: two caps, each one loop of
                    // sharp edges) whose edges do not round all at once where the outline turns
                    // between its side faces: round each outline whole first, as `<cap>.edges`
                    // would, then the rest. Point by point the outline would be left sharp
                    // piece by piece, the part's silhouette with it.
                    if round == 0 && !e.is(FaultKind::FaceTooNarrow) {
                        let loops = whole_outlines(&body0, &c, &all);
                        if loops.len() >= 2 {
                            let mut b = body0.clone();
                            // An outline's edges in `b`: those on its points, and the rest of the
                            // face loop two or more of them share (the arcs a crease's round added).
                            let outline_in = |b: &Body, l: &Vec<Vec3>| -> Vec<EdgeId> {
                                let cs = cands(b, &[]);
                                let found: Vec<EdgeId> = cs.iter().copied().filter(|&x| l.iter().any(|p| on_edge(b, x, *p))).collect();
                                let mut out = found.clone();
                                for f in &b.faces {
                                    for &lp in &f.loops {
                                        let es: Vec<EdgeId> = b.loops[lp.ix()].coedges.iter().map(|ce| b.coedges[ce.ix()].edge).collect();
                                        if es.iter().filter(|x| found.contains(x)).count() >= 2 {
                                            out.extend(es.into_iter().filter(|x| cs.contains(x) && !out.contains(x)).collect::<Vec<_>>());
                                        }
                                    }
                                }
                                out
                            };
                            // The outlines that rounded whole; one that does not (a well's rim
                            // the round would reach past) goes with the rest, not all of them.
                            let mut rounded: Vec<&Vec<Vec3>> = Vec::new();
                            // How long each outline is, and the longest that did not round.
                            let long = |l: &Vec<Vec3>| cands(&body0, &[]).into_iter().filter(|&x| l.iter().any(|p| on_edge(&body0, x, *p))).map(|x| edge_len(&body0, x)).sum::<f64>();
                            let mut failed_len = 0.0f64;
                            for (li, l) in loops.iter().enumerate() {
                                let here = outline_in(&b, l);
                                match blend(&b, &here, k, size, name) {
                                    Ok(nb) => {
                                        b = nb;
                                        rounded.push(l);
                                    }
                                    Err(e2) => {
                                        if dbg {
                                            eprintln!("outline {} of {}: {}", li + 1, loops.len(), e2.message);
                                        }
                                        failed_len = failed_len.max(long(l));
                                        if out_of_time.get() {
                                            break;
                                        }
                                    }
                                }
                            }
                            let done = rounded.len();
                            if dbg {
                                eprintln!("outlines first: {done} of {} rounded whole", loops.len());
                            }
                            // Kept when every outline that rounded is longer than any that did
                            // not (the caps rounded, a well's rim did not): else the outline the
                            // part is seen by was among those that failed, and rounding the
                            // rest as before does better than half the caps.
                            let kept = done > 0 && rounded.iter().all(|l| long(l) > failed_len);
                            if kept {
                                // The part's other edges (shortened by the rounds), on their own after;
                                // not the creases the rounds made where an outline turns.
                                let left: Vec<Vec3> = c.iter().map(|&x| mid(&body0, x)).filter(|p| !rounded.iter().copied().flatten().any(|q| q.distance(*p) < 1e-9)).collect();
                                let rest: Vec<Vec3> = cands(&b, &flat_aside(&aside)).into_iter().filter(|&x| left.iter().any(|p| on_edge(&b, x, *p))).map(|x| mid(&b, x)).collect();
                                if !rest.is_empty() {
                                    aside.push(rest);
                                }
                                body = Some(b);
                                break;
                            }
                        }
                    }
                    let hit = locate(&body0, &c, &said(&e), e.fault.at);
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
                    let outline = |pool: &[EdgeId], hit: &[EdgeId], narrow: Option<String>, fin: bool| -> Vec<EdgeId> {
                        // A round refused for the fin it leaves is about the edges there, not
                        // their whole outline: the rest of the outline still rounds at full size.
                        if fin {
                            return hit.to_vec();
                        }
                        let mut g: Vec<EdgeId> = Vec::new();
                        for &h in hit {
                            let mut best: Vec<EdgeId> = vec![h];
                            // A face too narrow for the size: that face's loop is the one with no room.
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
                                    let inter: Vec<EdgeId> = es.into_iter().filter(|x| pool.contains(x)).collect();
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
                        g
                    };
                    let g = outline(&c, &hit, narrow_face(&e).map(|(t, _)| t.to_string()), e.is(FaultKind::LeavesFin));
                    aside.push(g.iter().map(|&x| mid(&body0, x)).collect());
                    // The same pass found the same failure at other places too (two rounds eating
                    // the face between them at the end of each of several thin ribs): set each
                    // aside as the next blend would, without blending again to find it. Only
                    // while each is untouched by what is already set aside, so the next blend
                    // would have met it first in the same way.
                    let face_edges = |f: FaceId| -> Vec<EdgeId> {
                        body0.faces[f.ix()].loops.iter().flat_map(|l| body0.loops[l.ix()].coedges.iter().map(|ce| body0.coedges[ce.ix()].edge)).collect()
                    };
                    let ends = |x: EdgeId| [body0.edges[x.ix()].start, body0.edges[x.ix()].end];
                    let mut pool: Vec<EdgeId> = c.iter().copied().filter(|x| !g.contains(x)).collect();
                    let mut done: Vec<FaceId> = e.spots.first().map(|s| vec![s.face]).unwrap_or_default();
                    let mut removed: Vec<EdgeId> = g;
                    for sp in e.spots.iter().skip(1) {
                        // The places already set aside cannot fail again: no two edges still to
                        // round lie across one of their faces (apart, not meeting at a corner).
                        let again = |f: FaceId| {
                            let es: Vec<EdgeId> = face_edges(f).into_iter().filter(|x| pool.contains(x)).collect();
                            es.iter().any(|&a| es.iter().any(|&o| a != o && !ends(a).iter().any(|v| ends(o).contains(v))))
                        };
                        // This place is untouched by what is set aside: its two edges are still
                        // to round, and nothing set aside meets its face even at a corner.
                        let touched = |f: FaceId| {
                            let near: Vec<_> = face_edges(f).into_iter().flat_map(ends).collect();
                            removed.iter().any(|&x| ends(x).iter().any(|v| near.contains(v)))
                        };
                        // A place no two edges still to round lie across is not met again.
                        if !again(sp.face) {
                            continue;
                        }
                        let hit = locate(&body0, &pool, &[], Some(sp.at));
                        let stop = if done.iter().any(|&f| again(f)) {
                            "a place set aside could fail again"
                        } else if !sp.edges.iter().all(|x| pool.contains(x)) {
                            "its edges are set aside"
                        } else if touched(sp.face) {
                            "what is set aside meets its face"
                        } else if hit.is_empty() || hit.len() == pool.len() {
                            "not placeable"
                        } else if e.split_spots.as_ref().is_some_and(|p| !p.iter().any(|p| p.edges.iter().all(|x| pool.contains(x)) && !touched(p.face))) {
                            // That blend is tried only once a split one fails, which it then may not.
                            "the split blend may round the rest"
                        } else {
                            ""
                        };
                        if !stop.is_empty() {
                            if dbg {
                                eprintln!("  (the same blend also failed near {:?}; not set aside with these: {stop})", sp.at);
                            }
                            break;
                        }
                        let g = outline(&pool, &hit, None, false);
                        if dbg {
                            eprintln!("round {}: {} (found by the same blend)", pool.len(), sp.message);
                        }
                        aside.push(g.iter().map(|&x| mid(&body0, x)).collect());
                        pool.retain(|x| !g.contains(x));
                        removed.extend(g);
                        done.push(sp.face);
                    }
                }
            }
        }
        let mut body = body.unwrap_or_else(|| body0.clone());
        // The outlines set aside: the biggest size that fits there, else left sharp.
        let mut smaller: Vec<(usize, f64)> = Vec::new();
        let mut gi = 0;
        let mut splits = 0;
        while gi < aside.len() {
            let pts = aside[gi].clone();
            gi += 1;
            let find = |b: &Body| -> Vec<EdgeId> {
                cands(b, &skipped)
                    .into_iter()
                    .filter(|&x| pts.iter().any(|p| on_edge(b, x, *p)))
                    .collect()
            };
            let mut edges_here = find(&body);
            // A group of the fallback rounds what an earlier group's rounds left of its outline
            // too: the new edges where those rounds end on its faces (an outline's corners,
            // rounded upright first, leave short new edges between the outline's arcs).
            if fallback_from.is_some_and(|f| gi - 1 >= f) && !edges_here.is_empty() {
                edges_here.extend(crate::round_budget::continuations(&body, &cands(&body, &skipped), &edges_here, name));
            }
            if dbg {
                eprintln!("aside group {} of {}: {} points, {} edges", gi, aside.len(), pts.len(), edges_here.len());
            }
            if edges_here.is_empty() {
                continue;
            }
            let mut ok = false;
            let mut split = false;
            let mut why = String::new();
            let mut cause = Sharp::Other;
            let skip_full = aside_no_full.get(gi - 1).copied().unwrap_or(false);
            for f in [1.0, 0.5, 0.25] {
                if f == 1.0 && skip_full {
                    continue;
                }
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
                    Err(e) if e.is(FaultKind::NotTried) => {
                        why = crate::round_budget::why_not_tried(kind, budget);
                        cause = Sharp::NotTried;
                        break;
                    }
                    Err(e) => {
                        if dbg {
                            eprintln!("aside {} at {s2}: {}", edges_here.len(), e.message);
                        }
                        // Only some of these edges are what the kernel cannot build: set those
                        // aside on their own, and try the rest again. (Where there is no room,
                        // the outline takes a smaller size together.)
                        let narrow = narrow_face(&e).map(|(t, _)| t);
                        let room = e.is(FaultKind::FaceTooNarrow) || e.is(FaultKind::ZeroThickness);
                        let self_sliver = narrow.is_some_and(|t| t.feature == name);
                        let hit = if room && !self_sliver { Vec::new() } else { locate(&body, &edges_here, &said(&e), e.fault.at) };
                        if f == 1.0 && !hit.is_empty() && hit.len() < edges_here.len() && splits < total.min(8) {
                            splits += 1;
                            aside.push(hit.iter().map(|&x| mid(&body, x)).collect());
                            aside.push(edges_here.iter().filter(|x| !hit.contains(x)).map(|&x| mid(&body, x)).collect());
                            split = true;
                            break;
                        }
                        let reach_past = e.is(FaultKind::ReachesPast).then(|| e.fault.entity("narrow").and_then(|x| x.tag.as_ref())).flatten();
                        (why, cause) = if e.is(FaultKind::LeavesFin) && let Some(w) = &e.fault.consequence {
                            (format!("no room: even a round of {} leaves {w}", trim(s2)), Sharp::NoRoom(None))
                        } else if let Some((t, w)) = narrow_face(&e) {
                            (format!("no room: {t} is only {} mm wide", ploceus_kernel::blend::short(w)), Sharp::NoRoom(Some(w)))
                        } else if e.is(FaultKind::FaceTooNarrow) && let Some(c) = &e.fault.consequence {
                            (format!("no room: {c}"), Sharp::NoRoom(None))
                        } else if e.is(FaultKind::ZeroThickness) {
                            // Where: a group fails as one, so the place may be a corner far
                            // along the outline from most of its edges, not each edge itself.
                            let at = e.fault.at.or_else(|| e.spots.first().map(|sp| sp.at));
                            let text = match at {
                                Some(q) => format!(
                                    "no room near ({}, {}, {}): the rounds on either side would meet there",
                                    trim((q.x * 10.0).round() / 10.0),
                                    trim((q.y * 10.0).round() / 10.0),
                                    trim((q.z * 10.0).round() / 10.0)
                                ),
                                None => "no room: the rounds on either side would meet".to_string(),
                            };
                            (text, Sharp::NoRoom(None))
                        } else if let Some(face) = reach_past {
                            (format!("no room: {face} is narrower than the {kind} there"), Sharp::NoRoom(None))
                        } else if e.is(FaultKind::LeansAway) {
                            ("not built yet: the line between the faces beside it leans away from it".to_string(), Sharp::Sides)
                        } else if e.is(FaultKind::SharpCurvedCorner) {
                            ("not built yet: the outline turns a sharp corner between curved side faces there".to_string(), Sharp::Sides)
                        } else if e.fault.kind.is_not_built() {
                            ("a corner the kernel cannot round yet".to_string(), Sharp::NotBuilt)
                        } else {
                            ("the kernel could not round it".to_string(), Sharp::Other)
                        };
                    }
                }
            }
            if !ok && !split {
                // Each edge by its own two faces: a group set aside together can span an outline.
                for &x in &edges_here {
                    let faces: Vec<String> = body.edge_faces(x).iter().map(|f| body.faces[f.ix()].tag.to_string()).collect();
                    skipped.push((mid(&body, x), format!("between {} ({why})", faces.join(" and ")), cause));
                    skipped_len.push(edge_len(&body, x));
                }
            }
        }
        // The fallback rounded group by group: whatever new edge between this line's rounds and
        // the part's faces is still sharp was reached by no group. Listed, never left silently.
        if fallback_from.is_some() {
            let (why, cause) = if budget.saturating_sub(started.elapsed()).is_zero() {
                (crate::round_budget::why_not_tried(kind, budget), Sharp::NotTried)
            } else {
                (crate::round_budget::WHY_SEAM.to_string(), Sharp::Seam)
            };
            for x in crate::round_budget::seams(&body, &cands(&body, &skipped), name) {
                let faces: Vec<String> = body.edge_faces(x).iter().map(|f| body.faces[f.ix()].tag.to_string()).collect();
                skipped.push((mid(&body, x), format!("between {} ({why})", faces.join(" and ")), cause));
                skipped_len.push(edge_len(&body, x));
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
            // The longest first: a part's silhouette left sharp must not hide behind slivers.
            let mut by: Vec<(String, usize, Vec3, f64, f64)> = Vec::new();
            for ((p, why, _), l) in skipped.iter().zip(&skipped_len) {
                match by.iter_mut().find(|g| g.0 == *why) {
                    Some(g) => {
                        g.1 += 1;
                        g.4 += l;
                        if *l > g.3 {
                            g.2 = *p;
                            g.3 = *l;
                        }
                    }
                    None => by.push((why.clone(), 1, *p, *l, *l)),
                }
            }
            by.sort_by(|a, b| b.4.partial_cmp(&a.4).unwrap_or(std::cmp::Ordering::Equal));
            let line = |(why, n, p, _, tot): &(String, usize, Vec3, f64, f64)| {
                format!("{n} {why}, {} mm long{}, near ({}, {}, {})", trim(if *tot < 10.0 { (tot * 10.0).round() / 10.0 } else { tot.round() }), if *n == 1 { "" } else { " in all" }, trim((p.x * 10.0).round() / 10.0), trim((p.y * 10.0).round() / 10.0), trim((p.z * 10.0).round() / 10.0))
            };
            let show: Vec<String> = by.iter().take(4).map(line).collect();
            let longest = skipped_len.iter().copied().fold(0.0, f64::max);
            let more = if by.len() > 4 {
                format!("; and {} more group{} (`--detail W0524` lists every one)", by.len() - 4, if by.len() == 5 { "" } else { "s" })
            } else {
                String::new()
            };
            let mut w = Diag::warning(
                "W0524",
                format!("{left} outside edge{} left sharp (the longest {} mm): {}{more}", if left == 1 { "" } else { "s" }, trim((longest * 10.0).round() / 10.0), show.join("; ")),
                span,
            );
            if by.len() > 4 {
                w = w.detail(by.iter().map(line).collect::<Vec<_>>().join("\n"));
            }
            self.diags.push(
                w
                    .path(format!("{}.{name}", pm.name))
                    .fix(&{
                        let mut fixes: Vec<String> = Vec::new();
                        if skipped.iter().any(|(_, _, c)| matches!(c, Sharp::NoRoom(Some(w)) if *w < 0.5)) {
                            fixes.push("a face under 0.5 mm wide is a sliver, left where a feature overhangs or almost lines up with another face (it sticks past a rounded corner, or sits a hair off flush): move that feature to line up exactly or to sit well inside, and the round fits".to_string());
                        }
                        if skipped.iter().any(|(_, _, c)| *c == Sharp::NotTried) {
                            fixes.push(crate::round_budget::fix_not_tried(kind));
                        }
                        if skipped.iter().any(|(_, _, c)| *c == Sharp::Seam) {
                            fixes.push(crate::round_budget::fix_seam(kind));
                        }
                        if skipped.iter().any(|(_, _, c)| matches!(c, Sharp::NoRoom(_))) {
                            let cut = pm.cuts.iter().find(|c| by.iter().any(|g| g.0.contains(&format!("{c}."))));
                            let first = cut.map_or(String::new(), |c| format!("write `{name}` on a line before `{c}`: the outside is rounded whole then, and the edges `{c}` cuts stay sharp. Or, "));
                            fixes.push(format!("{first}where there is no room the part is thinner than two {kind}s: leave them sharp, use a smaller {kind} for the whole part, or make the wall thicker"));
                        }
                        let sharp_curved = by.iter().any(|g| g.0.contains("turns a sharp corner between curved side faces"));
                        if sharp_curved {
                            fixes.push(format!("where a `spline(…)` side of the outline ends at a corner no {kind} gets round it yet: put that corner's point inside the run, so that the outline goes through it smoothly, or draw the sides beside it straight and give the corner an `r:`; else leave the {kind} out, and say that the edges are broken by hand"));
                        }
                        if !sharp_curved && skipped.iter().any(|(_, _, c)| *c == Sharp::Sides) {
                            fixes.push(format!(
                                "edges along the sides of a loft or sweep (ploceus-edges, Not built yet, says which and the way round each): round each outline whole in one {kind}, not part of it; give sharp outline corners a radius (`rect(40, 40, r: 4)`); a smooth loft with a `circle` among three or more outlines needs `ruled: true`; a tapered box rounds fully as `rounded_box(…) draft 5`; an outline with sharp corners or splines, rounded on top only: draw the body taller than it is below, fillet all its edges, then `cut box` the extra off flat, which leaves the bottom edges sharp"
                            ));
                        }
                        if fixes.is_empty() {
                            // (Corners a cut made: rounded before it, the rest of the outline comes out whole.)
                            let cut = pm.cuts.iter().find(|c| by.iter().any(|g| g.0.contains(&format!("{c}."))));
                            let first = cut.map_or(String::new(), |c| format!("write `{name}` on a line before `{c}`, whose cut makes these corners (its own edges then stay sharp); or "));
                            fixes.push(format!("{first}leave them sharp, or round them in a separate {kind} (the error there names the edge)"));
                        }
                        fixes.join("; ")
                    }),
            );
            d_extra = format!(", {left} left sharp");
        }
        let d_extra = format!("{note_smaller}{d_extra}");
        if dbg {
            let mut sk: Vec<String> = skipped.iter().map(|(p, w, _)| format!("({:.2}, {:.2}, {:.2}) {w}", p.x, p.y, p.z)).collect();
            sk.sort();
            eprintln!("round result: {name} {total} candidates{d_extra}; faces {}, volume {:.4}", body.faces.len(), mass_props(&body).volume);
            for s in sk {
                eprintln!("round result sharp: {s}");
            }
        }
        // The new faces, as targets for later features.
        let mut faces: Vec<(String, Option<FacePlace>)> = Vec::new();
        for (i, f) in body.faces.iter().enumerate() {
            if f.tag.feature == name && !faces.iter().any(|(r, _)| *r == f.tag.role) {
                faces.push((f.tag.role.clone(), face_place(&body, FaceId(i as u32))));
            }
        }
        if !body.faces.iter().any(|f| f.tag.feature == name) {
            let fix = if !skipped.is_empty() && skipped.iter().all(|(_, _, c)| *c == Sharp::NotTried) {
                crate::round_budget::fix_not_tried(kind)
            } else if !skipped.is_empty() && skipped.iter().all(|(_, _, c)| !matches!(c, Sharp::NoRoom(_))) {
                format!("the kernel cannot round these edges yet (see the warning): leave the {kind} out, or pick other edges")
            } else {
                format!("try a smaller {kind}")
            };
            return Err(Fail::D(Diag::error("E0520", format!("no outside edge could be rounded with a {kind} of {}", trim(size)), span).fix(&fix)));
        }
        let mp = mass_props(&body);
        let centroid = mp.centroid;
        pm.last_volume = Some(mp.volume);
        let found = steps_at_caps(&body, name);
        if let Some(w) = step_warning(&found, name, kind, span) {
            self.diags.push(w);
        }
        let steps = steps_note(&found).map(|s| format!(", {s}")).unwrap_or_default();
        pm.body = Some(body);
        pm.feats.push(FeatInfo { name: name.to_string(), instances: vec![Inst { frame: Frame::WORLD, faces, centroid, number: 0, entry: (Vec3::ZERO, Vec3::Z), extent: None }], drawn: None });
        let mut holes_note = if holes.is_empty() { String::new() } else { ", hole rims left sharp".to_string() };
        if thread_edges > 0 {
            holes_note += &format!(", {thread_edges} thread edge{} left as modelled", if thread_edges == 1 { "" } else { "s" });
        }
        let holes_note = format!("{holes_note}{steps}");
        Ok(format!("{kind} {} on outside: {} edges{d_extra}{holes_note}", trim(size), total))
    }

    /// `shell <open faces> <thickness>`: hollow the part, removing the open faces.
    fn shell(&mut self, pm: &mut PartModel, name: &str, faces: &ploceus_lang::ast::Expr, t: f64, walls: &[(FaceSel, f64, Span)], span: Span) -> R<String> {
        let fv = self.eval(faces, Some(pm), false)?;
        let mut sels: Vec<FaceSel> = Vec::new();
        face_sels(fv, faces.span, &mut sels)?;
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
                    .any(|tg| sels.iter().any(|s| s.has(tg)))
            })
            .collect();
        if !sels.is_empty() && open.is_empty() {
            return Err(Fail::D(Diag::error("E0541", "the faces to open are not on the part any more", faces.span)));
        }
        // Faces with a wall of their own: by the names on the body now.
        let mut thick: Vec<(Tag, f64)> = Vec::new();
        for (fs, tw, ws) in walls {
            let tags: Vec<Tag> = body.faces.iter().flat_map(|f| std::iter::once(&f.tag).chain(f.merged.iter())).filter(|tg| fs.has(tg)).cloned().collect();
            if tags.is_empty() {
                return Err(Fail::D(Diag::error("E0550", format!("`{}` is not on the part any more, so it has no wall to thicken", fs.show()), *ws).fix("name a face the part still has")));
            }
            if open.iter().any(|&f| { let face = &body.faces[f.ix()]; tags.contains(&face.tag) }) {
                return Err(Fail::D(Diag::error("E0550", format!("`{}` is opened by this shell, so it has no wall", fs.show()), *ws).fix("leave it out of `with`, or out of the faces opened")));
            }
            for tg in tags {
                if !thick.iter().any(|(x, _)| *x == tg) {
                    thick.push((tg, *tw));
                }
            }
        }
        // Faces that run on smoothly into each other (a rounded corner into the sides) offset
        // by different amounts no longer meet: the inside would step. Said here, naming both.
        if !thick.is_empty() {
            let wall_of = |f: ploceus_kernel::FaceId| {
                let face = &body.faces[f.ix()];
                thick.iter().find(|(tg, _)| *tg == face.tag || face.merged.contains(tg)).map(|x| x.1)
            };
            for e in 0..body.edges.len() as u32 {
                let e = ploceus_kernel::EdgeId(e);
                let fs = body.edge_faces(e);
                if fs.len() != 2 || fs.iter().any(|f| open.contains(f)) || !ploceus_kernel::edge_is_smooth(body, e) {
                    continue;
                }
                let (wa, wb) = (wall_of(fs[0]), wall_of(fs[1]));
                if (wa.unwrap_or(t) - wb.unwrap_or(t)).abs() > 1e-9 {
                    let (own, other, w_own, w_other) = if wa.is_some() { (fs[0], fs[1], wa.unwrap_or(t), wb.unwrap_or(t)) } else { (fs[1], fs[0], wb.unwrap_or(t), wa.unwrap_or(t)) };
                    let (own_tag, other_tag) = (&body.faces[own.ix()].tag, &body.faces[other.ix()].tag);
                    let ws = walls.iter().find(|(fs, _, _)| fs.has(own_tag) || body.faces[own.ix()].merged.iter().any(|m| fs.has(m))).map_or(span, |w| w.2);
                    // The whole smooth run from `own`: every face of it not yet that thick.
                    let mut run = vec![own];
                    let mut k = 0;
                    while k < run.len() {
                        for e2 in 0..body.edges.len() as u32 {
                            let e2 = ploceus_kernel::EdgeId(e2);
                            let f2 = body.edge_faces(e2);
                            if f2.len() == 2 && f2.contains(&run[k]) && !f2.iter().any(|f| open.contains(f)) && ploceus_kernel::edge_is_smooth(body, e2) {
                                let o = if f2[0] == run[k] { f2[1] } else { f2[0] };
                                if !run.contains(&o) {
                                    run.push(o);
                                }
                            }
                        }
                        k += 1;
                    }
                    let mut add: Vec<String> = Vec::new();
                    for f in run {
                        let tg = body.faces[f.ix()].tag.to_string();
                        if (wall_of(f).unwrap_or(t) - w_own).abs() > 1e-9 && !add.contains(&tg) {
                            add.push(tg);
                        }
                    }
                    let add: Vec<String> = add.iter().map(|tg| format!("{tg}: {}", trim(w_own))).collect();
                    return Err(Fail::D(
                        Diag::error("E0550", format!("`{own_tag}` ({} thick) runs on smoothly into `{other_tag}` ({} thick): walls of different thickness there would not meet inside", trim(w_own), trim(w_other)), ws)
                            .fix(format!("give the whole smooth run one thickness: add `{}` to `with`; or thicken only faces that meet the rest at sharp edges", add.join(", "))),
                    ));
                }
            }
        }
        // Behind blends smaller than the walls, the inside is that of the part before them.
        let thinnest = thick.iter().map(|x| x.1).fold(t, f64::min);
        let unblended = pm.unblended.as_ref().filter(|u| pm.feats.last().is_some_and(|f| f.name == u.last) && u.hidden_by <= thinnest + 1e-9);
        let from_unblended = || {
            let u = unblended?;
            let rounded = match &u.inner {
                Some((edges, k, size)) => Some(ploceus_kernel::blend(&u.body, edges, *k, *size, &u.last).ok()?),
                None => None,
            };
            let plain = rounded.as_ref().unwrap_or(&u.body);
            let mut there = Vec::new();
            for &f in &open {
                there.push(FaceId(plain.faces.iter().position(|g| g.tag == body.faces[f.ix()].tag)? as u32));
            }
            let out = ploceus_kernel::shell_from(body, plain, t, &there, &thick, name).ok()?;
            (!crate::shell_law::hollowed_nothing(body, &out) && ploceus_kernel::check(&out).is_valid()).then_some(out)
        };
        let new_body = match ploceus_kernel::shell_varied(body, t, &open, &thick, name).or_else(|e| from_unblended().ok_or(e)) {
            Ok(b) if !crate::shell_law::hollowed_nothing(body, &b) => b,
            // Walls as thick as the part (failing, or filling it all): say between which
            // faces, with a thickness that builds.
            r => {
                if thick.is_empty()
                    && let Some(d) = crate::shell_law::too_thick(body, &open, t, name, |c| ploceus_kernel::shell_varied(body, c, &open, &[], name).is_ok_and(|nb| !crate::shell_law::hollowed_nothing(body, &nb)), |c| trim(c), faces, span)
                {
                    return Err(Fail::D(d));
                }
                return Err(match r {
                    Err(e) => kernel(e, span),
                    Ok(_) => Fail::D(crate::shell_law::nothing_hollow(span)),
                });
            }
        };
        let mut fs: Vec<(String, Option<FacePlace>)> = Vec::new();
        for (i, f) in new_body.faces.iter().enumerate() {
            if f.tag.feature == name && !fs.iter().any(|(r, _)| *r == f.tag.role) {
                fs.push((f.tag.role.clone(), face_place(&new_body, FaceId(i as u32))));
            }
        }
        let mp = mass_props(&new_body);
        let centroid = mp.centroid;
        pm.last_volume = Some(mp.volume);
        pm.body = Some(new_body);
        pm.feats.push(FeatInfo { name: name.to_string(), instances: vec![Inst { frame: Frame::WORLD, faces: fs, centroid, number: 0, entry: (Vec3::ZERO, Vec3::Z), extent: None }], drawn: None });
        let what: Vec<String> = sels.iter().map(FaceSel::show).collect();
        let with = if walls.is_empty() { String::new() } else { format!(" ({} thick)", walls.iter().map(|(fs, tw, _)| format!("{} {}", fs.show(), trim(*tw))).collect::<Vec<_>>().join(", ")) };
        Ok(if what.is_empty() { format!("shell {} closed{with}", trim(t)) } else { format!("shell {} open {}{with}", trim(t), what.join(", ")) })
    }

    /// `well = cut shape(grow: -3, …) on body.top`, where `body = shape(…)`: the point that puts the grown
    /// outline round (or inside) the one it was made from. An outline that is not even about its own
    /// origin would stand to one side of it, counted from the middle of the face.
    fn lined_up(&self, pm: &PartModel, on: &Value, sh: &crate::value::Shape, face: &Frame) -> Option<Vec3> {
        let Value::Faces(PartRef::Current, feat, roles) = on else { return None };
        let (lo, hi) = sh.was?;
        let role = roles.first().filter(|r| roles.len() == 1 && *r == "top")?;
        let made = pm.feats.iter().find(|f| f.name == *feat).filter(|f| f.instances.len() == 1)?;
        // (The outline that feature was drawn with, however much of its end is left, or has joined it since.)
        let f = &made.instances[0].frame;
        if made.drawn.is_some_and(|(l, h)| (l - lo).length() < 0.02 && (h - hi).length() < 0.02) && f.x.dot(face.x) > 1.0 - 1e-9 && f.z.dot(face.z) > 1.0 - 1e-9 {
            return Some(f.origin - face.z * face.z.dot(f.origin - face.origin));
        }
        let top = made.instances[0].faces.iter().find(|(r, _)| r == role)?.1.as_ref()?;
        if top.frame.x.dot(face.x) < 1.0 - 1e-9 || top.frame.z.dot(face.z) < 1.0 - 1e-9 {
            return None;
        }
        // (The same outline: as large as that face.)
        let (was, is) = (top.hi - top.lo, hi - lo);
        if (was.x - is.x).abs() > 0.02 || (was.y - is.y).abs() > 0.02 {
            return None;
        }
        // (The outline's own origin, which a feature's frame stands at.)
        let o = made.instances[0].frame.origin;
        let at = o - face.z * face.z.dot(o - face.origin);
        let l = top.frame.to_local(at);
        let off = v2(l.x + lo.x - top.lo.x, l.y + lo.y - top.lo.y);
        (off.x.abs() < 0.02 && off.y.abs() < 0.02).then_some(at)
    }

    /// Roles named in a selector must exist on their feature.
    pub(crate) fn check_roles(&self, pm: &PartModel, fs: &FaceSel, s: Span) -> R<()> {
        let Some(roles) = &fs.roles else { return Ok(()) };
        let fi = pm.feats.iter().find(|f| f.name == fs.feature).expect("resolved feature");
        let known: Vec<&str> = fi.instances[0].faces.iter().map(|(r, _)| r.as_str()).collect();
        for role in roles.iter().map(|r| crate::refs::split_role(r).0) {
            if !known.contains(&role) {
                if let Some(d) = gone_side(pm.body.as_ref(), &fs.feature, role, &known, s) {
                    return Err(Fail::D(d));
                }
                if let Some(d) = several_that_way(&fs.feature, role, &left(pm.body.as_ref(), &fs.feature, &fi.instances), s) {
                    return Err(Fail::D(d));
                }
                let d = Diag::error("E0514", format!("`{}` has no face `{role}`", fs.feature), s);
                let there = |x: &str| pm.body.as_ref().is_none_or(|b| b.faces.iter().any(|f| std::iter::once(&f.tag).chain(&f.merged).any(|t| t.feature == fi.name && t.role == x)));
                return Err(Fail::D(match axis_role_hint(role, &fi.instances[0].faces.iter().filter(|f| there(&f.0)).cloned().collect::<Vec<_>>()).map(|(x, dir)| { let more = others_that_way(role, &x, &fi.instances[0].faces, &there); (x, dir + &more) }) {
                    Some((x, dir)) => d.fix(format!("did you mean `{}.{x}`? (it faces {dir})", fs.feature)),
                    None => match role_hint(role, &known.iter().copied().filter(|x| there(x)).collect::<Vec<_>>()) {
                        Some(x) => d.fix(format!("did you mean `{}.{x}`? Its faces: {}", fs.feature, faces_and_places(pm.body.as_ref(), &fs.feature, &fi.instances))),
                        None => d.fix(round_side(&fs.feature, role, &known, &|| faces_and_places(pm.body.as_ref(), &fs.feature, &fi.instances)).unwrap_or_else(|| format!("its faces are: {}", faces_and_places(pm.body.as_ref(), &fs.feature, &fi.instances)))),
                    },
                }));
            }
        }
        Ok(())
    }

    /// Flat faces named by an `up_to` value, one per instance.
    fn faces(&self, pm: &PartModel, v: &Value, s: Span) -> R<Vec<FacePlace>> {
        self.flat_faces(pm, v, s, "`up_to`", "")
    }

    /// Flat faces named for `what` (`along`, `between`, a row's `from:`); a round one is refused
    /// with `fix`.
    pub(crate) fn flat_faces(&self, pm: &PartModel, v: &Value, s: Span, what: &str, fix: &str) -> R<Vec<FacePlace>> {
        self.targets(pm, v, s)?
            .into_iter()
            .map(|t| match t {
                Target::Flat(fp) => Ok(fp),
                Target::Round(_) | Target::Ball(_) | Target::Free(_) => {
                    let d = Diag::error("E0516", format!("{what} needs a flat face; this one is round"), s);
                    Err(Fail::D(if fix.is_empty() { d } else { d.fix(fix) }))
                }
            })
            .collect()
    }

    /// The axis all the round faces of a feature share: `hub`, or `hub.side` where it has several
    /// by other names. None for a face named by its own name, or where they have no one axis.
    fn own_axis(&self, pm: &PartModel, v: &Value, s: Span) -> Option<Frame> {
        let (pr, name, side) = match v {
            Value::Feature(pr, name) => (*pr, name, false),
            Value::Faces(pr, name, roles) if roles.len() == 1 && roles[0] == "side" => (*pr, name, true),
            _ => return None,
        };
        let from = match pr {
            PartRef::Current => pm,
            PartRef::Other(i) => self.parts.get(i)?,
        };
        let base = crate::value::split_copy(name).0;
        let roles: Vec<&String> = from.feats.iter().find(|f| f.name == base)?.instances.first()?.faces.iter().map(|x| &x.0).collect();
        if side && roles.iter().any(|r| *r == "side") {
            return None;
        }
        let mut axis: Option<Frame> = None;
        for r in roles {
            let Ok(found) = self.targets(pm, &Value::Faces(pr, name.clone(), vec![r.clone()]), s) else { continue };
            for a in found.iter().filter_map(|t| match t {
                Target::Round(p) => Some(p.axis),
                _ => None,
            }) {
                match axis {
                    None => axis = Some(a),
                    Some(b) if a.z.cross(b.z).length() < 1e-6 && (a.origin - b.origin).cross(b.z).length() < 1e-4 => {}
                    Some(_) => return None,
                }
            }
        }
        axis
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
            let d = Diag::error("E0512", format!("expected a face like `body.top`, got {}", v.describe()), s);
            return Err(Fail::D(match v {
                Value::Feature(..) => d.fix("name one of its faces: `.top`, `.bottom`, `.side(+x)`; `.outside` for a round side"),
                _ => d,
            }));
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
        let (base, copy) = crate::value::split_copy(feat);
        let fi = pm.feats.iter().find(|f| f.name == base).expect("resolved feature");
        let body = pm.body.as_ref();
        let mut out = Vec::new();
        for written_role in roles {
            // `body.top.piece(+x)`: one piece of a face a later feature split (see `refs`).
            let (role, piece) = crate::refs::split_role(written_role);
            let role = &role.to_string();
            let known: Vec<&str> = fi.instances[0].faces.iter().map(|(r, _)| r.as_str()).collect();
            if !known.contains(&role.as_str()) {
                if let Some(d) = gone_side(body, base, role, &known, s) {
                    return Err(Fail::D(d));
                }
                if let Some(d) = several_that_way(feat, role, &left(body, base, &fi.instances), s) {
                    return Err(Fail::D(d));
                }
                let d = Diag::error("E0514", format!("`{feat}` has no face `{role}`"), s);
                let there = |x: &str| pm.body.as_ref().is_none_or(|b| b.faces.iter().any(|f| std::iter::once(&f.tag).chain(&f.merged).any(|t| t.feature == fi.name && t.role == x)));
                return Err(Fail::D(match axis_role_hint(role, &fi.instances[0].faces.iter().filter(|f| there(&f.0)).cloned().collect::<Vec<_>>()).map(|(x, dir)| { let more = others_that_way(role, &x, &fi.instances[0].faces, &there); (x, dir + &more) }) {
                    Some((x, dir)) => d.fix(format!("did you mean `{feat}.{x}`? (it faces {dir})")),
                    None => match role_hint(role, &known.iter().copied().filter(|x| there(x)).collect::<Vec<_>>()) {
                        Some(x) => d.fix(format!("did you mean `{feat}.{x}`? Its faces: {}", faces_and_places(body, base, &fi.instances))),
                        None => d.fix(round_side(feat, role, &known, &|| faces_and_places(body, base, &fi.instances)).unwrap_or_else(|| format!("its faces are: {}", faces_and_places(body, base, &fi.instances)))),
                    },
                }));
            }
            for inst in fi.copies(copy) {
                let tag = Tag { feature: base.to_string(), role: role.clone(), instance: inst.number };
                if !body.is_some_and(|b| b.has_tag(&tag)) {
                    let first = pm.feats.first().is_some_and(|f| f.name == base);
                    if role == "bottom" && !first {
                        return Err(Fail::D(
                            Diag::error("E0515", format!("`{feat}.bottom` is the face `{feat}` stands on, so it is inside the part"), s)
                                .fix(format!("`{feat}.top` is its far end; to work on the face below it, use the face `{feat}` was placed on")),
                        ));
                    }
                    let fp = inst.faces.iter().find(|(r, _)| r == role).and_then(|(_, p)| p.as_ref());
                    // A cut written from its low end up (`at {…, z: 0}` with no `on`) opens at its
                    // floor: the ceiling is the other end.
                    if let Some(other) = [("floor", "opening"), ("opening", "floor")].iter().find(|x| x.0 == role).map(|x| x.1)
                        && body.is_some_and(|b| b.has_tag(&Tag { feature: base.to_string(), role: other.into(), instance: inst.number }))
                    {
                        return Err(Fail::D(
                            Diag::error("E0515", format!("`{feat}.{role}` is where the cut comes out of the part, so there is no face there"), s)
                                .fix(format!("did you mean `{feat}.{other}`? (the cut's closed end)")),
                        ));
                    }
                    // The wall of a cut that came out of the part there: the wall opposite may be
                    // the one meant (walls are named by the side of the cut they are on).
                    let opposite = role.strip_prefix("side(").and_then(|r| match r.split_at_checked(1)? {
                        ("+", a) => Some(format!("side(-{a}")),
                        ("-", a) => Some(format!("side(+{a}")),
                        _ => None,
                    }).filter(|o| pm.cuts.iter().any(|c| c == base) && body.is_some_and(|b| b.has_tag(&Tag { feature: base.to_string(), role: o.clone(), instance: inst.number })));
                    let gone = crate::refs::gone_fix(body, fp);
                    return Err(Fail::D(Diag::error("E0515", format!("face `{tag}` no longer exists"), s).fix(match opposite {
                        Some(o) => format!("a cut's walls are named by the side of the cut they are on, and look into it: the wall it still has opposite is `{feat}.{o}`. Else: {gone}"),
                        None => gone,
                    })));
                }
                let (_, fp) = inst.faces.iter().find(|(r, _)| r == role).unwrap();
                if let Some(label) = piece {
                    let Some(fp) = fp else {
                        return Err(Fail::D(Diag::error("E0545", format!("`{feat}.{role}` is curved: pieces are picked on flat faces"), s).fix(format!("write `on {feat}.{role}` with `at` a point on the part you mean"))));
                    };
                    out.push(Target::Flat(self.piece_target(body.expect("checked above"), &tag, fp, label, feat, s)?));
                    continue;
                }
                match fp {
                    Some(fp) => out.push(Target::Flat(fp.clone())),
                    None => {
                        let b = body.expect("checked above");
                        let ids: Vec<FaceId> = (0..b.faces.len())
                            .map(|i| FaceId(i as u32))
                            .filter(|&f| { let face = &b.faces[f.ix()]; face.tag == tag || face.merged.contains(&tag) })
                            .collect();
                        match round_place(b, &ids) {
                            Some(rp) => out.push(Target::Round(rp)),
                            None => match ball_place(b, &ids) {
                                Some(bp) => out.push(Target::Ball(bp)),
                                // Free-form (a revolved spline, a smooth loft's side): spots
                                // found on the surface from the coordinates given.
                                None => out.push(Target::Free(crate::onfree::free_place(b, &ids, inst.frame).ok_or_else(|| {
                                    Fail::D(Diag::error("E0516", format!("`{feat}.{role}` has no area left to stand a feature on"), s).fix("place it on another face"))
                                })?)),
                            },
                        }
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
                    if k == "lat" || k == "tube" {
                        return Err(Fail::D(Diag::error("E0535", format!("`{k}` places features on a {}; this face is flat", if k == "lat" { "sphere" } else { "torus" }), s).fix("give x, y or z on a flat face")));
                    }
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
            Value::Extra(x) if let crate::everyday::Extra::RowAlong { n, pitch, dir } = x.as_ref() => {
                let d = *dir - fr.z * dir.dot(fr.z);
                if d.length() < 0.1 {
                    return Err(Fail::D(
                        Diag::error("E0656", "this row runs `along` the direction its face looks, so it has no way to go across it", s)
                            .fix("run it along one of the two directions the face spans (on a top those are x and y, on a +y side x and z)"),
                    ));
                }
                let d = d.normalized();
                (0..*n).map(|i| fr.origin + d * ((i as f64 - (*n as f64 - 1.0) / 2.0) * pitch)).collect()
            }
            // `row(4, 20, from: posts.top + 3.5)`: measured from a face, across this one.
            Value::Extra(x) if let crate::everyday::Extra::RowFrom { n, pitch, face, offset, across } = x.as_ref() => self.row_from_points(pm, *n, *pitch, face, *offset, across, fr, s)?,
            // `grid(…) + {x: 5}`, `grid(…, center: {x: 10})`: the points moved.
            Value::Extra(x) if let crate::everyday::Extra::Moved { points, by, centre } = x.as_ref() => {
                let mut mid = fr.origin;
                for (k, v) in centre {
                    match k.as_str() {
                        "x" => mid.x = *v,
                        "y" => mid.y = *v,
                        _ => mid.z = *v,
                    }
                }
                let d = *by + (mid - fr.origin);
                self.points(pm, points, s, fr)?.into_iter().map(|p| p + d).collect()
            }
            // `[10, 5]`: across the face as an outline's points are read, x and y seen from above,
            // y and z from the side, x and z from the front. `[10, 5, 3]`: x, y, z.
            Value::List(xs) if matches!(xs.len(), 2 | 3) && xs.iter().all(|x| matches!(x, Value::Num(..))) => {
                let n = xs.iter().map(|x| as_len(x, s)).collect::<R<Vec<f64>>>()?;
                let mut p = fr.origin;
                let looks = |d: f64| d.abs() > 1.0 - 1e-6;
                match n[..] {
                    [x, y, z] => p = v3(x, y, z),
                    [a, b] if looks(fr.z.z) => (p.x, p.y) = (a, b),
                    [a, b] if looks(fr.z.x) => (p.y, p.z) = (a, b),
                    [a, b] if looks(fr.z.y) => (p.x, p.z) = (a, b),
                    _ => {
                        return Err(Fail::D(
                            Diag::error("E0517", "two plain numbers do not say which way they run on a slanted face", s).fix("name them: `at {x: 10, y: -5}`, or `{x: 10, z: 20}`"),
                        ));
                    }
                }
                vec![p]
            }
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
                let (base, copy) = crate::value::split_copy(name);
                let fi = part.feats.iter().find(|f| f.name == base).expect("resolved feature");
                // Square to this face (holes through a board, under a lid): its axis point.
                // Otherwise its centre (a connector seen from the side wall it comes out of),
                // so the opening is centred on it rather than on its base.
                fi.copies(copy)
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
    /// deepest of those that agree; a round face or a curved far wall makes them differ. `sag` is how far the face
    /// falls below the placement plane at those edges.
    fn wall(&self, pm: &PartModel, fr: &Frame, ext: ploceus_geom::Vec2, sag: f64, s: Span) -> R<f64> {
        let body = pm.body.as_ref().ok_or_else(|| Fail::D(Diag::error("E0518", "`through wall` needs a body to cut", s)))?;
        let lift = 1.0 + sag;
        let mut depths: Vec<f64> = Vec::new();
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
            depths.push(out - lift);
        }
        // A sample far deeper than the others runs along other material (the floor under a
        // low hole, a rib in line with it), not through the wall: leave it out, so the cut
        // stops where the wall does.
        let mut sorted = depths.clone();
        sorted.sort_by(f64::total_cmp);
        let median = sorted[sorted.len() / 2];
        let deepest = depths.iter().copied().filter(|&d| d <= (4.0 * median).max(median + 5.0)).fold(median, f64::max);
        Ok(deepest + MARGIN)
    }
}

/// The box around the faces one copy of a feature left in the body.
pub(crate) fn tag_box(b: &Body, feature: &str, instance: u32) -> Option<(Vec3, Vec3)> {
    let mut acc: Option<(Vec3, Vec3)> = None;
    for (i, f) in b.faces.iter().enumerate().filter(|(_, f)| f.tag.feature == feature && f.tag.instance == instance) {
        if let Some((lo, hi)) = b.bulge_bounds(FaceId(i as u32)) {
            acc = Some(acc.map_or((lo, hi), |(a, z)| (a.min(lo), z.max(hi))));
        }
        for l in &f.loops {
            for c in &b.loops[l.ix()].coedges {
                let e = &b.edges[b.coedges[c.ix()].edge.ix()];
                let (lo, hi) = e.curve.bounds(e.t0, e.t1);
                acc = Some(match acc {
                    None => (lo, hi),
                    Some((a, z)) => (a.min(lo), z.max(hi)),
                });
            }
        }
    }
    acc
}

/// `other` grown by `c` all round, near `body` only: for a part that cannot be grown whole for
/// a corner far from the one it is cut out of. It is first cut to a box round `body`, wide
/// enough that the faces the cut leaves stay clear of it. None where that does not grow either.
fn near_part(other: &Body, body: Option<&Body>, c: f64) -> Option<Body> {
    let (lo, hi) = body?.bounds()?;
    // (No round number, so that no face of either part lies in the box's.)
    let m = 2.0 * c + 1.137;
    let (lo, hi) = (lo - v3(m, m, m), hi + v3(m, m, m));
    let (olo, ohi) = other.bounds()?;
    if olo.x > lo.x && olo.y > lo.y && olo.z > lo.z && ohi.x < hi.x && ohi.y < hi.y && ohi.z < hi.z {
        return None;
    }
    let frame = Frame::WORLD.offset(v3(0.5 * (lo.x + hi.x), 0.5 * (lo.y + hi.y), lo.z));
    let near = extrude(&frame, &Profile::rect(hi.x - lo.x, hi.y - lo.y), hi.z - lo.z, &ExtrudeNames::new("near")).ok()?;
    let part = ploceus_kernel::boolean(other, &near, BoolOp::Intersect).ok()?;
    ploceus_kernel::offset_faces(&part, |_| c).ok()
}

/// Whether flat face `f` runs across the opening that cut face `g` bounds, at their shared
/// edge `e`: a step off the edge into the opening (along `g`'s outward normal, out of the
/// material) lands on `f`. A cap over a hole does; a rim around it (a lip's end ring) does not.
fn caps(b: &Body, f: FaceId, g: FaceId, e: EdgeId) -> bool {
    let edge = &b.edges[e.ix()];
    let tm = 0.5 * (edge.t0 + edge.t1);
    let p = edge.curve.eval(tm);
    let Some(ci) = (0..b.coedges.len()).find(|&i| b.coedges[i].edge == e && b.face_of_coedge(ploceus_kernel::topo::CoedgeId(i as u32)) == g) else { return true };
    let uv = b.coedges[ci].pcurve.eval(tm);
    let n = b.face_normal(g, uv.x, uv.y);
    let s = b.surface_of(f);
    let fp = ploceus_kernel::uvpoly::FacePoly::new(&ploceus_kernel::uvpoly::face_loops(b, f), s);
    ploceus_kernel::uvpoly::point_on_face(s, &fp, p + n * 0.05, 1e-4)
}

/// Half the profile's extent along its x and y.
pub(crate) fn profile_extent(p: &Profile) -> ploceus_geom::Vec2 {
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


/// `side(+x)` of something round: its side is one face all the way round, and where on it is an
/// angle. `side` of something with several.
fn round_side(feat: &str, role: &str, known: &[&str], places: &dyn Fn() -> String) -> Option<String> {
    // (A name put on the point where the side ends.)
    if let Some(n) = role.strip_prefix("side(").and_then(|r| r.strip_suffix(')')).filter(|n| known.contains(&format!("round({n})").as_str())) {
        return Some(format!("a point's name is that of the side that starts at it: for the side that ends there, name the point before it. `{feat}.round({n})` is the round at that point. Its faces: {}", places()));
    }
    if matches!(role, "side" | "sides") && known.iter().filter(|k| k.starts_with("side(")).count() > 1 {
        let places = places();
        if places.contains("(round, ") {
            return Some(format!("each stretch of its outline, from point k to point k + 1, is a side of its own (`outer: [x, y]` names that point, and its side `{feat}.side(outer)`): {places}. {}All its edges: `{feat}.edges`", if known.contains(&"top") { format!("Round its top face: `{feat}.top.edges`. ") } else { String::new() }));
        }
        return Some(format!("it has several, each by its own name: {places}. The edges that run up between them are `{feat}.edges(along: z)`, the outline of its top `{feat}.top.edges`, all its edges `{feat}.edges`"));
    }
    let angle = match role {
        "side(+x)" => 0,
        "side(+y)" => 90,
        "side(-x)" => 180,
        "side(-y)" => 270,
        _ => return None,
    };
    (known.contains(&"side") && !known.iter().any(|k| k.starts_with("side(")))
        .then(|| format!("it is round, so its side is one face, `{feat}.side`, and the place on it is an angle: `on {feat}.side at {{angle: {angle}, z: 10}}` (0 is +x, 90 is +y)"))
}

/// A face role close to `role` among `known`: by spelling, or by meaning for the words models
/// reach for (a tube's round outer face is `outside`, a hole's wall is `bore`).
/// When `side(±x/±y/±z)` is missing (e.g. a feature extruded `along +y`), suggest `top`/`bottom`
/// or another face whose outward normal actually points that way.
fn axis_role_hint(role: &str, faces: &[(String, Option<FacePlace>)]) -> Option<(String, String)> {
    let dir_str = role.strip_prefix("side(")?.strip_suffix(')')?;
    if dir_str.len() != 2 || !matches!(dir_str, "+x" | "-x" | "+y" | "-y" | "+z" | "-z") {
        return None;
    }
    // (A cut's side is named by the way the cutter's faced, against the way the wall it leaves looks.)
    let want = dir_of(dir_str) * if faces.iter().any(|(n, _)| n == "opening" || n == "floor") { -1.0 } else { 1.0 };
    let mut near: Vec<(f64, &str, Vec3)> = faces.iter().filter_map(|(name, fp)| fp.as_ref().map(|p| (p.frame.z.dot(want), name.as_str(), p.frame.z))).collect();
    near.sort_by(|a, b| b.0.total_cmp(&a.0));
    // A leaning side is the one meant when no other comes near facing that way.
    match near.as_slice() {
        [(d, name, z), rest @ ..] if *d > 0.99 || (*d > 0.7 && rest.first().is_none_or(|r| r.0 < 0.6)) => Some((name.to_string(), lean_name(*z))),
        _ => None,
    }
}

/// The other faces that look near enough that way to be meant too (a ramp beside a level stretch).
fn others_that_way(role: &str, but: &str, faces: &[(String, Option<FacePlace>)], there: &dyn Fn(&str) -> bool) -> String {
    let Some(way) = role.strip_prefix("side(").and_then(|r| r.strip_suffix(')')) else { return String::new() };
    let want = dir_of(way);
    let more: Vec<String> = faces.iter().filter(|(n, p)| n != but && there(n) && p.as_ref().is_some_and(|p| p.frame.z.dot(want) > 0.7)).map(|(n, _)| format!("`{n}`")).collect();
    if more.is_empty() { String::new() } else { format!("; {} look{} much that way too, so for the whole of that outline name the two features, `edges(this, that)`", more.join(", "), if more.len() == 1 { "s" } else { "" }) }
}

/// `side(+x)` of a feature whose faces have other names, when more than one of them faces that way
/// (both legs of a bracket drawn as a `stroke`): each, and where it is.
fn several_that_way(feat: &str, role: &str, faces: &[(String, Option<FacePlace>)], s: Span) -> Option<Diag> {
    let way = role.strip_prefix("side(")?.strip_suffix(')').filter(|d| matches!(*d, "+x" | "-x" | "+y" | "-y" | "+z" | "-z"))?;
    let want = dir_of(way);
    let mut found: Vec<(&String, &FacePlace)> = faces.iter().filter_map(|(n, p)| Some((n, p.as_ref()?))).filter(|(_, p)| p.frame.z.dot(want) > 0.99).collect();
    // (A stroke's end has a number too, and is one face.)
    let all = found.clone();
    found.retain(|(n, p)| !all.iter().any(|(m, q)| m != n && (p.frame.origin - q.frame.origin).length() < 1e-6 && !m.bytes().any(|c| c.is_ascii_digit()) && n.bytes().any(|c| c.is_ascii_digit())));
    let at: Vec<String> = found
        .iter()
        .map(|(n, p)| format!("`{feat}.{n}` (at {} {})", &way[1..], trim((p.frame.origin.dot(v3(want.x.abs(), want.y.abs(), want.z.abs())) * 100.0).round() / 100.0)))
        .collect();
    // (Two feet on one wall: what is put `on` one of them may stand on the other.)
    let level = match found.as_slice() {
        [(_, a), rest @ ..] if rest.iter().all(|(_, p)| ((p.frame.origin - a.frame.origin).dot(want)).abs() < 1e-6) => ". They lie in one plane: `on` any one of them, `at` points put a feature on the others too",
        _ => "",
    };
    (at.len() > 1).then(|| Diag::error("E0514", format!("`{feat}` has no face `{role}`, and {} of its faces point toward {way}", at.len()), s).fix(format!("name the one you mean: {}{level}", at.join(", "))))
}

/// The faces a feature was made with that the part still has (all of them, if it has none).
fn left(body: Option<&Body>, feature: &str, made: &[Inst]) -> Vec<(String, Option<FacePlace>)> {
    let there = |r: &str| body.is_some_and(|b| made.iter().any(|i| b.has_tag(&Tag { feature: feature.to_string(), role: r.to_string(), instance: i.number })));
    let left: Vec<_> = made[0].faces.iter().filter(|(r, _)| there(r)).cloned().collect();
    if left.is_empty() { made[0].faces.clone() } else { left }
}

/// The faces a feature has, each with the way it looks when its name does not say, and the
/// numbered ones (`side(3)`, `round(2)`) with where they are: a number alone leaves counting points.
pub(crate) fn faces_and_places(body: Option<&Body>, feature: &str, made: &[Inst]) -> String {
    const MOST: usize = 24;
    let faces = left(body, feature, made);
    let r = |v: f64| ploceus_lang::units::trim((v * 10.0).round() / 10.0);
    let boxes: Vec<Option<(FaceId, (Vec3, Vec3))>> = faces
        .iter()
        .map(|(role, _)| {
            let b = body?;
            let f = made.iter().find_map(|i| b.faces.iter().position(|f| f.tag.feature == feature && f.tag.role == *role && f.tag.instance == i.number))?;
            let edges = b.faces[f].loops.iter().flat_map(|l| &b.loops[l.ix()].coedges).map(|c| &b.edges[b.coedges[c.ix()].edge.ix()]);
            Some((FaceId(f as u32), edges.map(|e| e.curve.bounds(e.t0, e.t1)).reduce(|(a, z), (c, d)| (a.min(c), z.max(d)))?))
        })
        .collect();
    // What every one of them spans tells none apart.
    let whole = boxes.iter().flatten().map(|x| x.1).reduce(|(a, z), (c, d)| (a.min(c), z.max(d)));
    let mut said: Vec<String> = faces
        .iter()
        .zip(&boxes)
        .take(MOST)
        .map(|((role, fp), at)| {
            let way = fp.as_ref().filter(|p| !role.contains(&format!("({})", lean_name(p.frame.z)))).map(|p| format!("faces {}", lean_name(p.frame.z)));
            let numbered = role.split_once('(').is_some_and(|(_, k)| k.trim_end_matches(')').parse::<usize>().is_ok());
            let (Some((f, (lo, hi))), true, Some((wlo, whi)), Some(b)) = (at, numbered, whole, body) else {
                return way.map_or(role.clone(), |w| format!("{role} ({w})"));
            };
            let turned = |radius: Option<f64>| format!("round, {}{}", radius.map_or(String::new(), |x| format!("r {}, ", r(x))), if b.faces[f.ix()].sense { "faces out" } else { "faces in" });
            let mut words = vec![match b.surface_of(*f) {
                ploceus_geom::Surface::Cylinder { radius, .. } => turned(Some(*radius)),
                ploceus_geom::Surface::Cone { .. } => turned(None),
                _ => way.unwrap_or_else(|| "curved".into()),
            }];
            for (k, n) in ["x", "y", "z"].iter().enumerate() {
                // (Nor does the width of a round one tell more than its radius.)
                let across = matches!(b.surface_of(*f), ploceus_geom::Surface::Cylinder { radius, .. } if (hi[k] - lo[k] - 2.0 * radius).abs() < 0.05);
                if across || (lo[k] - wlo[k]).abs() < 0.05 && (hi[k] - whi[k]).abs() < 0.05 {
                    continue;
                }
                words.push(if hi[k] - lo[k] < 0.05 { format!("{n} {}", r(lo[k])) } else { format!("{n} {}..{}", r(lo[k]), r(hi[k])) });
            }
            format!("{role} ({})", words.join(", "))
        })
        .collect();
    if faces.len() > MOST {
        said.push(format!("and {} more", faces.len() - MOST));
    }
    said.join(", ")
}

/// Faces named by a value (a face, or a list of them) as selectors.
pub(crate) fn face_sels(v: Value, s: Span, out: &mut Vec<FaceSel>) -> R<()> {
    match v {
        Value::List(xs) => {
            for x in xs {
                face_sels(x, s, out)?;
            }
        }
        Value::Faces(PartRef::Current, n, r) => out.push(FaceSel::of(&n, Some(r))),
        other => {
            return Err(Fail::D(
                Diag::error("E0541", format!("`shell` takes faces of the part, got {}", other.describe()), s)
                    .fix("e.g. `box = shell body.top 2` (open at the top), or `shell 2` for a closed hollow"),
            ));
        }
    }
    Ok(())
}

/// `side(k)` of an outline that its corner rounds used up (the round at point k and the one
/// at point k + 1 together take its whole length, so no flat is left between them): said as
/// such, with the radii and the length, and the rounds that took its place offered instead.
fn gone_side(body: Option<&Body>, feat: &str, role: &str, known: &[&str], s: Span) -> Option<Diag> {
    let index = |r: &str, w: &str| r.strip_prefix(w).and_then(|x| x.strip_prefix('(')).and_then(|x| x.strip_suffix(')')).and_then(|x| x.parse::<usize>().ok());
    let k = index(role, "side")?;
    let n = known.iter().filter_map(|r| index(r, "side").or_else(|| index(r, "round"))).max()?;
    if k > n || k == 0 {
        return None;
    }
    let next = if k == n { 1 } else { k + 1 };
    let body = body?;
    // A round's radius and how far it sets back along each side: r tan(turn / 2).
    let round = |at: usize| -> Option<(f64, f64)> {
        let want = format!("round({at})");
        if !known.contains(&want.as_str()) {
            return None;
        }
        body.edges.iter().enumerate().find_map(|(i, e)| {
            let ploceus_geom::Curve::Circle { radius, .. } = e.curve else { return None };
            let on = body.edge_faces(EdgeId(i as u32)).iter().any(|f| body.faces[f.ix()].tag.feature == feat && body.faces[f.ix()].tag.role == want);
            (on && e.t1 - e.t0 < std::f64::consts::PI - 1e-6).then(|| (radius, radius * ((e.t1 - e.t0) / 2.0).dtan()))
        })
    };
    let (a, b) = (round(k), round(next));
    if a.is_none() && b.is_none() {
        return None;
    }
    let len = a.map_or(0.0, |x| x.1) + b.map_or(0.0, |x| x.1);
    let r2 = |x: f64| trim((x * 100.0).round() / 100.0);
    let (what, took) = match (a, b) {
        (Some((ra, _)), Some((rb, _))) if (ra - rb).abs() < 1e-9 => (format!("the {} mm rounds at points {k} and {next} use all of it", r2(ra)), vec![k, next]),
        (Some((ra, _)), Some((rb, _))) => (format!("the rounds at points {k} ({} mm) and {next} ({} mm) use all of it", r2(ra), r2(rb)), vec![k, next]),
        (Some((ra, _)), None) => (format!("the {} mm round at point {k} uses all of it", r2(ra)), vec![k]),
        (None, Some((rb, _))) => (format!("the {} mm round at point {next} uses all of it", r2(rb)), vec![next]),
        (None, None) => unreachable!(),
    };
    let rounds: Vec<String> = took.iter().map(|i| format!("{feat}.round({i})")).collect();
    let instead = if rounds.len() == 1 { rounds[0].clone() } else { format!("[{}]", rounds.join(", ")) };
    Some(Diag::error("E0514", format!("`{feat}` has no face `{role}`: that side is gone: it is {} mm long and {what}, leaving no flat", r2(len)), s).fix(format!(
        "make a radius at point {k} or {next} smaller so a flat stays (their set-backs must add up to less than {} mm), or move the points apart; or name the rounds that took its place: did you mean `{instead}`?",
        r2(len)
    )))
}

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
        ("floor", &["bottom"]),
        ("opening", &["top"]),
        ("base", &["floor", "bottom"]),
    ];
    if let Some((_, alts)) = SAME.iter().find(|(w, _)| *w == role)
        && let Some(a) = alts.iter().find(|a| known.contains(a))
    {
        return Some(a.to_string());
    }
    // Another number is another place, not a misspelling: where each one is tells which was meant.
    if role.split_once('(').is_some_and(|(_, k)| k.trim_end_matches(')').parse::<usize>().is_ok()) {
        return None;
    }
    suggest(role, known.iter().copied()).map(|x| x.to_string())
}

/// The same round face with its axis turned to point along +x, +y or +z (whichever it is
/// closest to) and its frame's x on the first part axis across it, so angles read the same
/// way whichever way the feature was built.
/// The face a feature is placed on, for wrapping and textures (`crate::wrap`).
fn face_geom(t: &Placed) -> crate::wrap::FaceGeom {
    if let Some(rp) = &t.round {
        return crate::wrap::FaceGeom::Round { axis: rp.axis, radius: rp.radius, slope: rp.slope, h0: rp.h0, h1: rp.h1, convex: rp.convex, full: rp.mid.length() < 1e-12 };
    }
    if let Some(bp) = &t.ball {
        let full = bp.mid.is_none();
        return crate::wrap::FaceGeom::Ball { axis: bp.axis, major: bp.major, minor: bp.minor, convex: bp.convex, lat: bp.lat_range, full };
    }
    crate::wrap::FaceGeom::Flat { frame: t.frame, lo: t.lo, hi: t.hi, area: t.area, outline: t.outline.clone() }
}

pub(crate) fn canonical(rp: RoundPlace) -> RoundPlace {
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

/// Placement data for faces on one sphere or torus (all faces of a round feature, which a
/// boolean may have split); `None` for other surfaces.
fn ball_place(b: &Body, faces: &[FaceId]) -> Option<BallPlace> {
    let f0 = *faces.first()?;
    let surf = b.surface_of(f0).clone();
    let (axis, major, minor) = match surf {
        // A sphere's own frame is arbitrary (a revolve sets it up to keep its poles off the
        // face): angles go round the part's z instead.
        ploceus_geom::Surface::Sphere { frame, radius } => (Frame { origin: frame.origin, ..Frame::WORLD }, 0.0, radius),
        ploceus_geom::Surface::Torus { frame, major, minor } => {
            let rp = canonical(RoundPlace { axis: frame, radius: major, slope: 0.0, h0: 0.0, h1: 0.0, convex: true, mid: Vec3::ZERO });
            (rp.axis, major, minor)
        }
        _ => return None,
    };
    if faces.iter().any(|&f| !b.surface_of(f).same_domain(&surf, ploceus_geom::tol::LINEAR)) {
        return None;
    }
    // The middle of the faces, from their mesh: a part-way face (a dome, a rounded corner)
    // faces that way. Its centre in 3D says how far round the axis; its centre in the
    // half-plane through the axis (distance from it, height) how far round the tube.
    let mesh = ploceus_kernel::tessellate(b, &ploceus_kernel::MeshParams { chord_tol: 0.02 * minor, max_angle: 0.3 });
    let (mut area, mut c, mut rz) = (0.0, Vec3::ZERO, v2(0.0, 0.0));
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    let lat_of = |p: Vec3| {
        let l = axis.to_local(p);
        let rho = (l.x * l.x + l.y * l.y).sqrt();
        (l.z).datan2(rho - major)
    };
    for (t, f) in mesh.triangles.iter().zip(&mesh.tri_face) {
        if faces.contains(f) {
            let [p, q, r] = t.map(|i| mesh.positions[i as usize]);
            let a = (q - p).cross(r - p).length() / 2.0;
            area += a;
            let m = (p + q + r) * (1.0 / 3.0);
            c = c + m * a;
            let l = axis.to_local(m);
            rz = rz + v2((l.x * l.x + l.y * l.y).sqrt(), l.z) * a;
            for x in [p, q, r] {
                let la = lat_of(x);
                lo = lo.min(la);
                hi = hi.max(la);
            }
        }
    }
    let mut mid = None;
    if area > 0.0 {
        let c = axis.to_local(c * (1.0 / area));
        let rz = rz * (1.0 / area);
        let a = c.y.datan2(c.x);
        if major == 0.0 {
            // From the centre: a whole sphere's mesh centre is its own.
            if c.length() > 0.2 * minor {
                mid = Some((a, (c.z / c.length()).clamp(-1.0, 1.0).dasin()));
            }
        } else {
            let rho = (c.x * c.x + c.y * c.y).sqrt();
            // Off the axis (part way round), or off the tube's middle circle (part of the tube).
            let around = rho > 0.2 * major;
            let q = v2(rz.x - major, rz.y);
            if around || q.length() > 0.2 * minor {
                mid = Some((if around { a } else { 0.0 }, if q.length() > 0.2 * minor { q.y.datan2(q.x) } else { 0.0 }));
            }
        }
    }
    // A whole tube (or sphere) reaches all the way: no limit.
    let lat_range = if hi - lo > (if major == 0.0 { 3.1 } else { 6.2 }) { (f64::NEG_INFINITY, f64::INFINITY) } else { (lo - 1e-3, hi + 1e-3) };
    Some(BallPlace { axis, major, minor, convex: b.faces[f0.ix()].sense, mid, lat_range })
}

/// Spots on a sphere or torus for `at`: records with `angle` (degrees round the axis, as on
/// a cylinder), `lat` (degrees up from the equator, towards the axis's + end) or `tube` (a
/// torus: degrees round its tube, 0 on the outside, 90 on the + side), and/or part
/// coordinates: the one along the axis sets the height (the spot on the + half of a
/// sphere's or outside of a torus's ring at that height), the ones across it the angle; all
/// three on a sphere give the direction from its centre.
fn ball_frames(bp: &BallPlace, v: &Value, s: Span) -> R<Vec<Frame>> {
    let one = |fs: &[(String, Value)]| -> R<Frame> {
        let f = &bp.axis;
        let deg = |x: &Value, what: &str| -> R<f64> {
            match x {
                Value::Num(a, None) => Ok(a.to_radians()),
                Value::Num(a, Some(d)) if *d == ploceus_lang::units::Dim::ANGLE => Ok(*a),
                other => Err(Fail::D(Diag::error("E0535", format!("`{what}` is an angle, got {}", other.describe()), s))),
            }
        };
        let (mut angle, mut lat): (Option<f64>, Option<f64>) = (None, None);
        let mut height: Option<f64> = None;
        let mut across: Vec<(Vec3, f64)> = Vec::new();
        for (k, x) in fs {
            match k.as_str() {
                "angle" => angle = Some(deg(x, "angle")?),
                "lat" if bp.sphere() => lat = Some(deg(x, "lat")?),
                "tube" if !bp.sphere() => lat = Some(deg(x, "tube")?),
                "lat" | "tube" => {
                    let (want, other) = if bp.sphere() { ("lat", "a sphere") } else { ("tube", "a torus") };
                    return Err(Fail::D(Diag::error("E0535", format!("`{k}` is not used on {other}"), s).fix(format!("give `angle` and `{want}`"))));
                }
                "x" | "y" | "z" => {
                    let e = match k.as_str() {
                        "x" => Vec3::X,
                        "y" => Vec3::Y,
                        _ => Vec3::Z,
                    };
                    let c = as_len(x, s)?;
                    if e.dot(f.z).abs() > 0.999 {
                        height = Some((c - f.origin.dot(e)) / f.z.dot(e));
                    } else {
                        across.push((e, c));
                    }
                }
                other => return Err(Fail::D(Diag::error("E0535", format!("`{other}` is not a coordinate"), s).fix(if bp.sphere() { "use angle and lat, or x, y, z" } else { "use angle and tube, or x, y, z" }))),
            }
        }
        let (a0, l0) = bp.default_spot();
        // All three coordinates on a sphere: the direction from its centre.
        if bp.sphere() && across.len() == 2 && height.is_some() && angle.is_none() && lat.is_none() {
            let mut p = f.origin;
            for (e, x) in &across {
                p = p + *e * (x - p.dot(*e));
            }
            let d = p + f.z * height.unwrap() - f.origin;
            let d = f.to_local(f.origin + d) - f.to_local(f.origin);
            if d.length() < 1e-6 {
                return Err(Fail::D(Diag::error("E0537", "that point is the sphere's centre, so it gives no side to face", s)));
            }
            return Ok(bp.frame_at(d.y.datan2(d.x), (d.z / d.length()).dasin()));
        }
        let a = match (angle, across.is_empty()) {
            (Some(a), true) => a,
            (None, true) => a0,
            (None, false) => {
                let c = f.origin;
                let mut p = c;
                for (e, x) in &across {
                    p = p + *e * (x - p.dot(*e));
                }
                let d = p - c;
                let d = d - f.z * d.dot(f.z);
                if d.length() < 1e-6 {
                    return Err(Fail::D(Diag::error("E0537", "that point is on the axis, so it gives no side to face", s).fix("give a coordinate off the axis, or `angle`")));
                }
                d.dot(f.y).datan2(d.dot(f.x))
            }
            (Some(_), false) => return Err(Fail::D(Diag::error("E0537", "give `angle` or coordinates across the axis, not both", s))),
        };
        let lat = match (lat, height) {
            (Some(_), Some(_)) => {
                let what = if bp.sphere() { "lat" } else { "tube" };
                return Err(Fail::D(Diag::error("E0537", format!("give `{what}` or the height along the axis, not both"), s)));
            }
            (Some(l), None) => l,
            (None, Some(h)) => {
                if h.abs() > bp.minor + 1e-9 {
                    return Err(Fail::D(
                        Diag::error("E0536", "that height is beyond the top or bottom of the surface", s)
                            .fix(format!("it runs {} to {} mm along its axis", trim(f.origin.dot(f.z) - bp.minor), trim(f.origin.dot(f.z) + bp.minor))),
                    ));
                }
                (h / bp.minor).clamp(-1.0, 1.0).dasin()
            }
            (None, None) => l0,
        };
        if !(lat.abs() <= std::f64::consts::FRAC_PI_2 + 1e-9) && bp.sphere() {
            return Err(Fail::D(Diag::error("E0536", "`lat` runs from -90 (the bottom) to 90 (the top)", s)));
        }
        let (lo, hi) = bp.lat_range;
        let wrapped = if bp.sphere() { lat } else { lat - ((lat - 0.5 * (lo + hi)) / std::f64::consts::TAU).round() * std::f64::consts::TAU };
        if lo.is_finite() && !(wrapped >= lo && wrapped <= hi) {
            let what = if bp.sphere() { "lat" } else { "tube" };
            return Err(Fail::D(
                Diag::error("E0536", "that spot is off the face", s).fix(format!("the face runs from {what} {} to {}", trim((lo.to_degrees()).round()), trim((hi.to_degrees()).round()))),
            ));
        }
        Ok(bp.frame_at(a, lat))
    };
    match v {
        Value::Record(fs) => Ok(vec![one(fs)?]),
        Value::List(xs) => {
            let mut out = Vec::new();
            for x in xs {
                out.extend(ball_frames(bp, x, s)?);
            }
            Ok(out)
        }
        other => Err(Fail::D(
            Diag::error("E0517", format!("on a sphere or torus, `at` takes angles or coordinates, got {}", other.describe()), s)
                .fix(if bp.sphere() { "e.g. at {angle: 90, lat: 30}, or at around(4, lat: 20)" } else { "e.g. at {angle: 90, tube: 45}, or at around(6)" }),
        )),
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
                    Value::Num(a, Some(d)) if *d == ploceus_lang::units::Dim::ANGLE => *a,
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
                d.dot(f.y).datan2(d.dot(f.x))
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
    let faces = instance_faces(tool, cutting);
    Inst { frame, faces, centroid: mass_props(tool).centroid, number, entry: (frame.origin, frame.z), extent: None }
}

/// The named faces of a tool, where each is (one per role).
fn instance_faces(tool: &Body, cutting: bool) -> Vec<(String, Option<FacePlace>)> {
    let mut faces: Vec<(String, Option<FacePlace>)> = Vec::new();
    for (i, f) in tool.faces.iter().enumerate() {
        if faces.iter().any(|(r, _)| *r == f.tag.role) {
            continue;
        }
        let mut fp = face_place(tool, ploceus_kernel::FaceId(i as u32));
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
                FacePlace { frame: fr, lo, hi, area: p.area, outline: None, rounded: None }
            });
        }
        // Other names the face goes by (a revolve's flat end is `top` and `side(i)`).
        for m in f.merged.iter().filter(|m| m.feature == f.tag.feature) {
            faces.push((m.role.clone(), fp.clone()));
        }
        faces.push((f.tag.role.clone(), fp));
    }
    faces
}

pub(crate) fn kernel(e: ploceus_kernel::KernelError, span: Span) -> Fail {
    let mut d = with_fault(Diag::error("E0520", readable_points(&e.message), span), &e);
    let lost_track = e.is(FaultKind::CrossingEdges) || (e.is(FaultKind::RebuildFace) && e.fault.stage == ploceus_kernel::Stage::BuildSubfaces);
    match e.hint {
        Some(h) => d = d.fix(h),
        // Rebuild failures come from near-tangent geometry: a size a little different
        // almost always builds.
        None if lost_track => {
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

fn breakdown_note(b: &str) -> Option<String> {
    (!b.is_empty()).then(|| b.to_string())
}

/// A round along an outline refused at a sharp corner between curved side faces (the
/// kernel's record names the two side faces meeting there, e.g. `shell.side(6)` and
/// `shell.side(7)`): which outline's point that corner is, and how to make it smooth there. A
/// corner next to a `spline(…)` run cannot take a radius (E0341): the point goes into the run
/// instead. When the corner is another feature's (an added slab's cap runs on along the
/// base's faces to it), that feature is named, not the edges' own.
fn outline_corner_hint(body: &Body, e: &ploceus_kernel::KernelError, mine: &[&str], kind: &str) -> Option<String> {
    if !e.is(FaultKind::SharpCurvedCorner) {
        return None;
    }
    let corner: Vec<&ploceus_kernel::Tag> = e.fault.entities.iter().filter(|x| x.role == "corner").filter_map(|x| x.tag.as_ref()).collect();
    let [ta, tb] = corner.as_slice() else { return None };
    let (fa, ra) = (ta.feature.as_str(), ta.role.as_str());
    let (fb, rb) = (tb.feature.as_str(), tb.role.as_str());
    if fa != fb {
        // Where one feature's outline runs into another's face: a seam where the two meet,
        // not a point of either outline, so no radius written on a point rounds it.
        let first = mine.iter().copied().find(|m| *m == fa || *m == fb).unwrap_or(fb);
        return Some(format!(
            "that corner is where `{fa}` and `{fb}` meet, not a point of either outline, so no radius on a point rounds it: {kind} only the edges that stop short of it (`edges(face, feature)` picks the edges between two named faces or features), or leave these edges sharp; or {kind} `{first}` before the two join: `{first}` first in the part, its {kind} on the next line, then the other with `add`"
        ));
    }
    if ta.instance != tb.instance {
        return Some(format!(
            "two copies of `{fa}` meet there at an angle, {} and {}: let its outline end in the direction it starts in, so that one copy runs on into the next (a wave cut from halfway up one slope to halfway up the next, not from crest to crest), then round it whole; or leave a flat stretch between the copies",
            ta, tb
        ));
    }
    // A side and the flat end it runs to: that end stands out of what the feature was sunk in.
    let end = [ra, rb].into_iter().find(|r| matches!(*r, "top" | "bottom" | "floor"));
    if let Some(end) = end.filter(|_| [ra, rb].iter().any(|r| r.starts_with("side")) && body.faces.iter().any(|f| f.tag.feature != fa)) {
        return Some(format!(
            "the flat {end} end of `{fa}` stands out there, so its edge is in the way of this {kind}: where that end is meant to be buried, start `{fa}` further inside what it joins, so that only its side comes out all the way round; or {kind} only the edges that stop short of that end"
        ));
    }
    let side = |r: &str| r.strip_prefix("side(")?.strip_suffix(')')?.parse::<usize>().ok();
    let (i, j) = (side(ra)?, side(rb)?);
    // side(i) runs from point i: the corner between side(i) and side(i + 1) is point i + 1, and
    // between the last side and side(1), point 1.
    let point = if j == i + 1 { j } else if i == j + 1 { i } else if i.min(j) == 1 { 1 } else { return None };
    let spline = |r: &str| body.faces.iter().enumerate().any(|(k, f)| f.tag.feature == fa && f.tag.role == r && matches!(body.surface_of(FaceId(k as u32)), ploceus_geom::Surface::Spline(_)));
    let smooth = if spline(ra) || spline(rb) {
        "it is next to a smooth run, so it takes no radius: list the point inside that `spline(…)` (without a radius) so the outline runs through it smoothly".to_string()
    } else {
        "give it a radius (`[x, y, 4]` for that point) so the outline runs on smoothly".to_string()
    };
    let whose = if mine.contains(&fa) {
        format!("that corner is point {point} of `{fa}`'s outline")
    } else {
        format!(
            "that corner is point {point} of `{fa}`'s outline, not of `{}`'s: these edges run on along `{fa}`'s faces to it",
            mine.first().copied().unwrap_or("these edges")
        )
    };
    Some(format!("{whose}; {smooth}, then round the outline whole; or {kind} only the edges that stop short of it (`edges(face, feature)` picks the edges between two named faces or features), or leave these edges sharp"))
}

/// Where the picked edges are part of a longer smooth outline (edges running on into each
/// other with one tangent, a face's rim): how much of it they cover, say
/// "33 mm each, part of the `body.top` outline: 280 mm round". A blend along part of an
/// outline stops on a small flat cap, where the rest of the outline may round on.
fn outline_part(b: &Body, ids: &[EdgeId]) -> Option<String> {
    let sharp: Vec<EdgeId> = (0..b.edges.len() as u32).map(EdgeId).filter(|&e| !ploceus_kernel::edge_is_smooth(b, e)).collect();
    let sharp = ploceus_kernel::without_end_caps(b, &sharp);
    let outlines = ploceus_kernel::rollball::chains(b, &sharp);
    let picked = ploceus_kernel::rollball::chains(b, ids);
    let len = |e: EdgeId| {
        let ed = &b.edges[e.ix()];
        ed.curve.length(ed.t0.min(ed.t1), ed.t0.max(ed.t1))
    };
    let mut parts: Vec<f64> = Vec::new();
    // Picked edges on outlines they cover only part of.
    let mut on_part = 0;
    // The outlines touched: (index, name, length, closed).
    let mut whole: Vec<(usize, String, f64, bool)> = Vec::new();
    for ch in &picked {
        let mine: Vec<EdgeId> = ch.segs.iter().map(|s| s.edge).collect();
        let Some(oi) = outlines.iter().position(|o| o.segs.iter().any(|s| s.edge == mine[0])) else { continue };
        let o = &outlines[oi];
        let all: Vec<EdgeId> = o.segs.iter().map(|s| s.edge).collect();
        if all.iter().all(|e| ids.contains(e)) {
            continue;
        }
        parts.push(mine.iter().map(|&e| len(e)).sum());
        on_part += mine.len();
        if whole.iter().any(|w| w.0 == oi) {
            continue;
        }
        // The face all along the outline, to name it.
        let mut common: Vec<FaceId> = b.edge_faces(all[0]);
        for &e in &all[1..] {
            let fs = b.edge_faces(e);
            common.retain(|f| fs.contains(f));
        }
        let name = common.first().map(|&f| format!("`{}`", b.faces[f.ix()].tag)).unwrap_or_default();
        whole.push((oi, name, all.iter().map(|&e| len(e)).sum(), o.closed));
    }
    if whole.is_empty() {
        return None;
    }
    let same = |xs: &[f64]| xs.iter().all(|&p| (p - xs[0]).abs() < 0.5);
    // Only some of the picked edges: say which (the others are whole outlines or lines).
    let some = if on_part < ids.len() { format!("{on_part} of them: ") } else { String::new() };
    let each = if same(&parts) {
        format!("{some}{} mm{}", trim(o_round(parts[0])), if parts.len() > 1 { " each" } else { "" })
    } else {
        format!("{some}{} mm", parts.iter().map(|&p| trim(o_round(p))).collect::<Vec<_>>().join(", "))
    };
    let round = if whole.iter().all(|w| w.3) { "round" } else { "long" };
    let lens: Vec<f64> = whole.iter().map(|w| w.2).collect();
    let names: Vec<&str> = whole.iter().map(|w| w.1.as_str()).collect();
    // (One that runs from face to face has no one face to name it by.)
    if names.contains(&"") {
        return Some(format!("{each}, part of {}: {} mm {round}", if names.len() == 1 { "a longer outline" } else { "longer outlines" }, lens.iter().map(|&l| trim(o_round(l))).collect::<Vec<_>>().join(" and ")));
    }
    Some(if whole.len() == 1 {
        format!("{each}, part of the {} outline: {} mm {round}", names[0], trim(o_round(lens[0])))
    } else if same(&lens) {
        format!("{each}, part of the {} outlines: {} mm {round} each", names.join(" and "), trim(o_round(lens[0])))
    } else {
        format!("{each}, part of the {} outlines: {} mm {round}", names.join(" and "), lens.iter().map(|&l| trim(o_round(l))).collect::<Vec<_>>().join(" and "))
    })
}

fn o_round(x: f64) -> f64 {
    if x >= 10.0 { x.round() } else { (x * 10.0).round() / 10.0 }
}

/// Where this blend (`feature`) ends on an earlier blend's end cap that is still there (the
/// two differ in size there, so a step stays): "a step down from `taper` (4 mm) at 2 ends".
/// Where blend `feature` ends on an earlier blend's end cap at another size: the earlier
/// blend, its size there and this one's, one entry per cap.
fn steps_at_caps(b: &Body, feature: &str) -> Vec<(String, f64, f64)> {
    let mut found: Vec<(String, f64, f64)> = Vec::new();
    for (i, f) in b.faces.iter().enumerate() {
        let fid = FaceId(i as u32);
        if f.tag.feature == feature || !matches!(f.tag.role.as_str(), "start" | "end") {
            continue;
        }
        // The cap's arcs on the earlier blend and on this one: their radii.
        let mut theirs = None;
        let mut ours = None;
        for e in 0..b.edges.len() as u32 {
            let fs = b.edge_faces(EdgeId(e));
            if !fs.contains(&fid) {
                continue;
            }
            let Some(&o) = fs.iter().find(|&&o| o != fid) else { continue };
            let t = &b.faces[o.ix()].tag;
            if t.role != "face" {
                continue;
            }
            let ed = &b.edges[e as usize];
            let r = circumradius(ed.curve.eval(ed.t0), ed.curve.eval(0.5 * (ed.t0 + ed.t1)), ed.curve.eval(ed.t1));
            if t.feature == feature {
                ours = r;
            } else if t.feature == f.tag.feature {
                theirs = r;
            }
        }
        if let (Some(a), Some(o)) = (theirs, ours) {
            found.push((f.tag.feature.clone(), a, o));
        }
    }
    found
}

/// The digest's note on `steps_at_caps`.
fn steps_note(steps: &[(String, f64, f64)]) -> Option<String> {
    let first = steps.first()?;
    let n = steps.len();
    let mut sizes: Vec<String> = steps.iter().map(|x| trim((x.1 * 100.0).round() / 100.0)).collect();
    sizes.dedup();
    Some(format!("meets `{}` ({} mm) in a step at {n} end{}", first.0, sizes.join(", "), if n == 1 { "" } else { "s" }))
}

/// W0533: a blend ending in a step on an earlier one of another size.
fn step_warning(steps: &[(String, f64, f64)], name: &str, kind: &str, span: Span) -> Option<Diag> {
    let first = steps.first()?;
    let n = steps.len();
    let mm = |x: f64| trim((x * 100.0).round() / 100.0);
    let mut theirs: Vec<String> = steps.iter().map(|x| mm(x.1)).collect();
    theirs.dedup();
    let mut ours: Vec<String> = steps.iter().map(|x| mm(x.2)).collect();
    ours.dedup();
    Some(
        Diag::warning(
            "W0533",
            format!(
                "`{name}` meets `{}` in a visible step at {n} end{}: `{}` is {} mm there and `{name}` {} mm, and the end of `{}` stays as a flat notch between them",
                first.0,
                if n == 1 { "" } else { "s" },
                first.0,
                theirs.join(", "),
                ours.join(", "),
                first.0
            ),
            span,
        )
        .fix(format!(
            "for a round that changes size with no step, replace both with one {kind} round the whole outline whose size follows position (such as `{kind} body.top.edges 1..4 along x`: 1 mm at the outline's lowest x, 4 mm at its highest, smooth all the way round); or give `{name}` the size it meets ({} mm)",
            theirs.join(", ")
        )),
    )
}

/// The smallest of the pieces a body is in: how large it is and where.
fn smallest_piece(b: &Body) -> Option<String> {
    let volumes = ploceus_kernel::shell_volumes(b);
    // (A hollow inside is a shell too, of less than nothing.)
    let boxes = b.shells.iter().zip(&volumes).filter(|s| *s.1 > 0.0).filter_map(|(s, _)| {
        let edges = s.faces.iter().flat_map(|f| &b.faces[f.ix()].loops).flat_map(|l| &b.loops[l.ix()].coedges).map(|c| &b.edges[b.coedges[c.ix()].edge.ix()]);
        edges.map(|e| e.curve.bounds(e.t0, e.t1)).reduce(|(a, z), (c, d)| (a.min(c), z.max(d)))
    });
    let (lo, hi) = boxes.min_by(|a, b| (a.1 - a.0).length().total_cmp(&(b.1 - b.0).length()))?;
    let r = |v: f64| trim((v * 10.0).round() / 10.0);
    let d = hi - lo;
    Some(format!("{} x {} x {} mm at x {}..{}, y {}..{}, z {}..{}", r(d.x), r(d.y), r(d.z), r(lo.x), r(hi.x), r(lo.y), r(hi.y), r(lo.z), r(hi.z)))
}

/// What a round or chamfer takes off the part's overall size, where its widest edge is one of those
/// it takes (the rim of a leaning wall): a size a param sets is then no longer the part's.
fn size_lost(was: &Body, now: &Body) -> Option<String> {
    let ((alo, ahi), (blo, bhi)) = (was.bounds()?, now.bounds()?);
    let (a, b) = (ahi - alo, bhi - blo);
    let less: Vec<String> = [("x", a.x, b.x), ("y", a.y, b.y), ("z", a.z, b.z)]
        .into_iter()
        .filter(|(_, a, b)| a - b > 0.05)
        .map(|(n, a, b)| format!("{} to {} mm in {n}", trim((a * 100.0).round() / 100.0), trim((b * 100.0).round() / 100.0)))
        .collect();
    (!less.is_empty()).then(|| format!("takes the part's overall size from {}", less.join(", ")))
}

/// Where a round was refused at one edge of several that `edges(web, plate)` took: those along one
/// face without it, when they do round (`edges(web.top, plate)`: the corner most often meant).
fn without_it(b: &Body, picked: &[EdgeId], e: &ploceus_kernel::KernelError, builds: &dyn Fn(&[EdgeId]) -> bool) -> Option<String> {
    let named: Vec<String> = e.fault.entities.iter().filter_map(|x| x.tag.as_ref()).map(|t| t.to_string()).collect();
    let pair = |x: EdgeId| -> Option<[String; 2]> { b.edge_faces(x).iter().map(|f| b.faces[f.ix()].tag.to_string()).collect::<Vec<_>>().try_into().ok() };
    let feature = |t: &str| t.split('.').next().unwrap_or(t).to_string();
    let pairs: Vec<(EdgeId, [String; 2])> = picked.iter().filter_map(|x| Some((*x, pair(*x)?))).collect();
    if !pairs.iter().any(|(_, p)| p.iter().all(|t| named.contains(t))) {
        return None;
    }
    // Each face with the edges along it, the most first.
    let mut faces: Vec<(String, Vec<EdgeId>)> = Vec::new();
    for (x, p) in &pairs {
        for t in p {
            match faces.iter_mut().find(|f| f.0 == *t) {
                Some(f) => f.1.push(*x),
                None => faces.push((t.clone(), vec![*x])),
            }
        }
    }
    let inside = |x: &EdgeId| !ploceus_kernel::edge_is_sharp_outside(b, *x);
    faces.retain(|(t, xs)| !named.contains(t) && xs.len() > 1 && xs.len() < pairs.len() && xs.iter().all(inside));
    faces.sort_by_key(|f| std::cmp::Reverse(f.1.len()));
    let (t, xs) = faces.first()?;
    let far = |p: &[String; 2]| p.iter().find(|x| *x != t).map(|x| feature(x));
    let other = far(&pairs.iter().find(|x| x.0 == xs[0])?.1)?;
    // What `edges(face, feature)` would take is just those.
    let takes: Vec<EdgeId> = (0..b.edges.len() as u32).map(EdgeId).filter(|x| pair(*x).is_some_and(|p| p.contains(t) && far(&p).as_ref() == Some(&other))).collect();
    (other != feature(t) && takes.len() == xs.len() && takes.iter().all(|x| xs.contains(x)) && builds(xs)).then(|| format!("edges({t}, {other})"))
}

/// W0533 within one blend: where a picked inside edge meets a picked outside one, what fills the
/// inside edge can stop short of the corner, and its flat end shows beside the blend of the
/// outside one. (An end with only its own blend beside it is where a selection stops.)
fn notch_warning(was: &Body, picked: &[EdgeId], b: &Body, name: &str, kind: &str, span: Span) -> Option<Diag> {
    let mut at: Vec<Vec3> = Vec::new();
    for (i, f) in b.faces.iter().enumerate() {
        if f.tag.feature != name || !matches!(f.tag.role.as_str(), "start" | "end") {
            continue;
        }
        let fid = FaceId(i as u32);
        let mut beside: Vec<FaceId> = (0..b.edges.len() as u32).map(|e| b.edge_faces(EdgeId(e))).filter(|fs| fs.contains(&fid)).flatten().filter(|g| *g != fid && b.faces[g.ix()].tag.feature == name && b.faces[g.ix()].tag.role == "face").collect();
        beside.sort_by_key(|g| g.0);
        beside.dedup();
        if beside.len() > 1 {
            at.push(ploceus_kernel::mass::face_area_centroid(b, fid).1);
        }
    }
    let p = at.first()?;
    let r = |x: f64| trim((x * 10.0).round() / 10.0);
    // The inside edges that end beside a notch, each by its own two faces: `edges(wall, base.top)`
    // would take the edges round the wall's foot too, where the wall is flush with the base.
    let mut inside: Vec<String> = Vec::new();
    for q in &at {
        let far = |e: &EdgeId| {
            let e = &was.edges[e.ix()];
            was.vertices[e.start.ix()].point.distance(*q).min(was.vertices[e.end.ix()].point.distance(*q))
        };
        let near = picked.iter().filter(|e| !ploceus_kernel::edge_is_sharp_outside(was, **e)).min_by(|a, b| far(a).total_cmp(&far(b)));
        if let Some(&e) = near {
            if let [f, g] = was.edge_faces(e)[..] {
                let s = format!("edges({}, {})", was.faces[f.ix()].tag, was.faces[g.ix()].tag);
                if !inside.contains(&s) {
                    inside.push(s);
                }
            }
        }
    }
    // The outlines the outside edges lie on, each without what stands against it:
    // `edges(handle.top, handle)` for `handle.top.edges`.
    let mut rims: Vec<String> = Vec::new();
    for &e in picked.iter().filter(|e| ploceus_kernel::edge_is_sharp_outside(was, **e)) {
        let &[f, g] = &was.edge_faces(e)[..] else { continue };
        let (f, g) = (&was.faces[f.ix()].tag, &was.faces[g.ix()].tag);
        let flat = |t: &Tag| matches!(t.role.as_str(), "top" | "bottom");
        let Some((face, of)) = [(f, g), (g, f)].into_iter().find(|(a, b)| flat(a) && !flat(b)) else {
            rims.clear();
            break;
        };
        let s = format!("edges({face}, {})", crate::value::split_copy(&of.feature).0);
        if !rims.contains(&s) {
            rims.push(s);
        }
    }
    let rims = match &rims[..] {
        [] => String::new(),
        more if more.len() > 4 => String::new(),
        [one] => format!("`{kind} {one}` takes the outline alone, and not where it stands on something; or "),
        more => format!("`{kind} [{}]` takes the outlines alone, and not where they stand on something; or ", more.join(", ")),
    };
    let (n, s) = (at.len(), if at.len() == 1 { "" } else { "s" });
    let (pick, edge) = match &inside[..] {
        [] => return None,
        [one] => (one.clone(), "edge"),
        more => (format!("[{}]", more.join(", ")), "edges"),
    };
    Some(
        Diag::warning("W0533", format!("`{name}` leaves a small flat notch at {n} corner{s} where an inside edge it takes meets an outside one, the first near ({}, {}, {})", r(p.x), r(p.y), r(p.z)), span)
            .fix(format!("{rims}`{kind} {pick}` takes the inside {edge} alone, and leaves the outside ones that end there sharp")),
    )
}

/// W0533: `edges(plate.top, wall)` where a round or bevel made earlier took the wall's own foot
/// edges: there it is that blend that meets the plate, not a face of `wall`, and the selection
/// leaves those edges out without a word.
#[allow(clippy::too_many_arguments)]
fn stands_on_round(pm: &PartModel, was: &Body, sels: &[EdgeSel], picked: &[EdgeId], name: &str, kind: &str, span: Span, builds: &dyn Fn(&[EdgeId]) -> bool) -> Option<Diag> {
    let blend = |f: &str| pm.features.iter().any(|x| x.name == f && (x.summary.starts_with("fillet") || x.summary.starts_with("chamfer")));
    let tag = |f: FaceId| &was.faces[f.ix()].tag;
    let named = |f: &str| sels.iter().flat_map(|s| s.a.iter().chain(s.b.iter().flatten())).any(|x| x.feature == f);
    let mut left: Vec<EdgeId> = Vec::new();
    let mut found: Option<(String, Vec<String>, FaceId)> = None;
    for sel in sels.iter().filter(|s| s.planes.is_empty() && s.along.is_none()) {
        let Some(b) = &sel.b else { continue };
        for (x, y) in [(&sel.a, b), (b, &sel.a)] {
            for e in (0..was.edges.len() as u32).map(EdgeId) {
                if picked.contains(&e) || left.contains(&e) || ploceus_kernel::edge_is_smooth(was, e) || ploceus_kernel::edge_is_sharp_outside(was, e) {
                    continue;
                }
                let &[f, g] = &was.edge_faces(e)[..] else { continue };
                let Some((on, by)) = [(f, g), (g, f)].into_iter().find(|(p, q)| x.iter().any(|s| s.has(tag(*p))) && blend(&tag(*q).feature) && !named(&tag(*q).feature)) else { continue };
                // The blend runs smoothly into a face of the other thing named.
                let of = was.edges_of_face(by).into_iter().filter(|&o| o != e).flat_map(|o| was.edge_faces(o)).find(|&h| h != by && h != on && y.iter().any(|s| s.roles.is_none() && s.has(tag(h))));
                let Some(h) = of else { continue };
                let of = &mut found.get_or_insert((tag(by).feature.clone(), Vec::new(), on)).1;
                if !of.contains(&tag(h).feature) {
                    of.push(tag(h).feature.clone());
                }
                left.push(e);
            }
        }
    }
    let (by, of, on) = found?;
    let long: f64 = left.iter().map(|&e| was.edges[e.ix()].curve.length(was.edges[e.ix()].t0, was.edges[e.ix()].t1).abs()).sum();
    let on = tag(on).to_string();
    let (ofs, them) = (of.iter().map(|f| format!("`{f}`")).collect::<Vec<_>>().join(" and "), if of.len() == 1 { "itself meets" } else { "themselves meet" });
    let all: Vec<EdgeId> = picked.iter().chain(&left).copied().collect();
    // (Said as a line, which is then tried with the whole design: a round that goes further may
    // leave a wall too thin elsewhere.)
    let pick = match sels {
        // (By the features of the one pair named, those it left out among them.)
        [EdgeSel { a, b: Some(b), .. }] if let Some(y) = [a, b].into_iter().find(|y| y.iter().all(|s| s.roles.is_none()) && of.iter().all(|f| y.iter().any(|s| s.feature == *f))) => {
            let all: Vec<&str> = y.iter().map(|s| s.feature.as_str()).chain([by.as_str()]).collect();
            format!("edges({on}, [{}])", all.join(", "))
        }
        _ => format!("[<those>, edges({on}, {by})]"),
    };
    let with = if builds(&all) { format!("take that corner too: `{kind} {pick}`; or ") } else { String::new() };
    Some(Diag::warning("W0533", format!("`{name}` leaves out {} mm of the corner between {on} and {ofs}: `{by}` took the edges of {ofs} there first, so it is `{by}` that meets {on}", trim((long * 10.0).round() / 10.0)), span).fix(format!(
        "{with}leave the edges of {ofs} that end up inside or against {on} out of `{by}`: then {ofs} {them} {on}, and this {kind} takes the whole corner"
    )))
}

/// The words of `gap_warning` that `lib::joined_later` knows it by.
pub(crate) const STOPS_AND_STARTS: &str = "stops and starts again at";

/// W0533: the picked edges leave out a curved one that runs on smoothly between two of them (the
/// foot of a rounded upright, between the feet of the two walls it rounds): the blend ends flat on
/// each side of it.
#[allow(clippy::too_many_arguments)]
fn gap_warning(pm: &PartModel, was: &Body, picked: &[EdgeId], b: &Body, name: &str, kind: &str, span: Span, builds: &dyn Fn(&[EdgeId]) -> bool) -> Option<Diag> {
    if !b.faces.iter().any(|f| f.tag.feature == name && matches!(f.tag.role.as_str(), "start" | "end")) {
        return None;
    }
    let outside = |e: EdgeId| ploceus_kernel::edge_is_sharp_outside(was, e);
    // The way out of an edge at its vertex `v`.
    let out = |e: EdgeId, v: ploceus_kernel::topo::VertexId| {
        let c = &was.edges[e.ix()];
        let (t, s) = if c.start == v { (c.t0, -1.0) } else { (c.t1, 1.0) };
        c.curve.deriv(t).normalized() * s * if c.t0 < c.t1 { 1.0 } else { -1.0 }
    };
    // The face it shares with picked edges on both sides, and the one it does not.
    let between = |x: EdgeId| -> Option<(FaceId, FaceId)> {
        let ed = &was.edges[x.ix()];
        let &[f, g] = &was.edge_faces(x)[..] else { return None };
        if picked.contains(&x) || ed.start == ed.end || ploceus_kernel::edge_is_smooth(was, x) || matches!(ed.curve, ploceus_geom::Curve::Line { .. }) {
            return None;
        }
        let goes_on = |v, f: &FaceId| was.edges_at(v).iter().any(|&o| o != x && picked.contains(&o) && was.edge_faces(o).contains(f) && outside(o) == outside(x) && out(o, v).dot(out(x, v)) < -0.99);
        [(f, g), (g, f)].into_iter().find(|(f, _)| goes_on(ed.start, f) && goes_on(ed.end, f))
    };
    let mut gaps: Vec<(EdgeId, FaceId, FaceId)> = (0..was.edges.len() as u32).map(EdgeId).filter_map(|x| between(x).map(|(f, g)| (x, f, g))).collect();
    // Else several in a row left out (the edge of a rounded floor, where a rim cut across a hollow
    // comes down to it): from a picked edge's end on, till another picked one takes over.
    let many = gaps.is_empty();
    if many {
        let creased = |x: EdgeId| was.edges[x.ix()].start != was.edges[x.ix()].end && !ploceus_kernel::edge_is_smooth(was, x);
        let next = |e: EdgeId, v| was.edges_at(v).iter().copied().find(|&o| o != e && creased(o) && outside(o) == outside(e) && out(o, v).dot(out(e, v)) < -0.99);
        let far_end = |e: EdgeId, v| if was.edges[e.ix()].start == v { was.edges[e.ix()].end } else { was.edges[e.ix()].start };
        let mut seen: Vec<EdgeId> = Vec::new();
        for &e in picked.iter().filter(|&&e| creased(e)) {
            for mut v in [was.edges[e.ix()].start, was.edges[e.ix()].end] {
                let (mut at, mut run) = (e, Vec::new());
                while let Some(o) = next(at, v).filter(|o| !picked.contains(o) && !run.contains(o) && run.len() < 24) {
                    run.push(o);
                    v = far_end(o, v);
                    at = o;
                }
                let back = next(at, v).is_some_and(|o| picked.contains(&o) && o != e);
                if back && run.iter().any(|x| !matches!(was.edges[x.ix()].curve, ploceus_geom::Curve::Line { .. })) && !run.iter().any(|x| seen.contains(x)) {
                    // (The face it shares with those picked first.)
                    gaps.extend(run.iter().filter_map(|&x| {
                        let &[f, g] = &was.edge_faces(x)[..] else { return None };
                        let with = |f: FaceId| picked.iter().any(|&o| was.edge_faces(o).contains(&f) || was.edge_faces(o).iter().any(|&h| was.faces[h.ix()].tag.feature == was.faces[f.ix()].tag.feature));
                        Some(if with(f) || !with(g) { (x, f, g) } else { (x, g, f) })
                    }));
                    seen.extend(run);
                }
            }
        }
    }
    let &(x, f, g) = gaps.first()?;
    let ed = &was.edges[x.ix()];
    let p = ed.curve.eval(0.5 * (ed.t0 + ed.t1));
    let r = |x: f64| trim((x * 10.0).round() / 10.0);
    let of = |f: FaceId| &was.faces[f.ix()].tag;
    // With them, by the features the edges along that face are of, where that takes these and no
    // others.
    let mut whole: Vec<EdgeId> = picked.iter().copied().chain(gaps.iter().map(|x| x.0)).collect();
    whole.sort_by_key(|e| e.0);
    let far = |e: EdgeId| was.edge_faces(e).into_iter().find(|o| *o != f).filter(|_| was.edge_faces(e).contains(&f)).map(|o| of(o).feature.clone());
    let mut feats: Vec<String> = Vec::new();
    for t in picked.iter().chain([&x]).filter_map(|&e| far(e)) {
        if !feats.contains(&t) {
            feats.push(t);
        }
    }
    let takes: Vec<EdgeId> = (0..was.edges.len() as u32).map(EdgeId).filter(|&e| !ploceus_kernel::edge_is_smooth(was, e) && far(e).is_some_and(|t| feats.contains(&t))).collect();
    let face = of(f).to_string();
    let list = if feats.len() == 1 { feats[0].clone() } else { format!("[{}]", feats.join(", ")) };
    // Else by the faces they lie along, each its own (`b.corner(+x-y)`); a round's four are all one
    // name, and with those the outline is meant whole.
    let named: Vec<&ploceus_kernel::Tag> = gaps.iter().map(|x| of(x.2)).fold(Vec::new(), |mut v, t| {
        if !v.contains(&t) {
            v.push(t);
        }
        v
    });
    let along = |t: &ploceus_kernel::Tag| takes.iter().filter(|&&e| was.edge_faces(e).iter().any(|&o| of(o) == t)).count();
    let (line, all): (String, &Vec<EdgeId>) = if many {
        // (By the features: the faces of a run are many.)
        let mut pairs: Vec<String> = Vec::new();
        for x in &gaps {
            // (Two faces of one feature by their own names: `edges(base, base)` says nothing.)
            let t = if of(x.1).feature == of(x.2).feature { format!("edges({}, {})", of(x.1), of(x.2)) } else { format!("edges({}, {})", of(x.1).feature, of(x.2).feature) };
            if !pairs.contains(&t) {
                pairs.push(t);
            }
        }
        (format!("take it too, and it runs on round: `{kind} [<those>, {}]`, at the same size", pairs.join(", ")), &whole)
    } else if takes == whole || named.iter().map(|t| along(t)).sum::<usize>() != gaps.len() {
        let how = if takes == whole { "take it too, and it runs on round" } else { "take the outline whole, and it runs on round" };
        (format!("{how}: `{kind} edges({face}, {list})`, at the same size"), &takes)
    } else {
        let more: Vec<String> = named.iter().map(|t| format!("edges({face}, {t})")).collect();
        (format!("take it too, and it runs on round: `{kind} [<those>, {}]`, at the same size", more.join(", ")), &whole)
    };
    // (Taken so, it may stop further round: then by the two features, all their edges together.)
    let stops = |ids: &[EdgeId]| gap_warning(pm, was, ids, b, name, kind, span, &|_| false).is_some();
    let (one, other) = (of(f).feature.clone(), of(g).feature.clone());
    let (mut line, mut all) = (line, all.clone());
    if !feats.is_empty() && feats.iter().all(|t| *t == other) && one != other && stops(&all) {
        let both: Vec<EdgeId> = (0..was.edges.len() as u32)
            .map(EdgeId)
            .filter(|&e| !ploceus_kernel::edge_is_smooth(was, e) && matches!(&was.edge_faces(e)[..], &[x, y] if [(x, y), (y, x)].iter().any(|(x, y)| of(*x).feature == one && of(*y).feature == other)))
            .collect();
        if both.len() > all.len() && !stops(&both) && builds(&both) {
            line = format!("take all their edges together, and it runs on round: `{kind} edges({one}, {other})`, at the same size");
            all = both;
        }
    }
    // What is in the way there: a round or bevel made before, or a cut.
    let made = |f: FaceId| pm.features.iter().find(|x| x.name == of(f).feature).map_or("", |x| x.summary.as_str());
    let round = |f: FaceId| made(f).starts_with("fillet") || made(f).starts_with("chamfer");
    let why = if round(g) && !round(f) { format!(", which `{}` made there before this line", of(g).feature) } else { String::new() };
    let mut ways: Vec<String> = Vec::new();
    if builds(&all) {
        ways.push(line);
    }
    // (A cut: the part is less after it.)
    let cut = pm.features.iter().position(|x| x.name == of(g).feature).is_some_and(|k| !round(g) && pm.features[k].volume.zip(pm.features[..k].iter().rev().find_map(|r| r.volume)).is_some_and(|(v1, v0)| v1 < v0));
    if cut {
        ways.push(format!("if `{}` was meant to take that face away there, let it reach past it", of(g).feature));
    }
    let n = if many { gaps.iter().filter(|x| picked.iter().any(|&o| was.edges_at(was.edges[x.0.ix()].start).contains(&o))).count().max(1) } else { gaps.len() };
    let places = if n == 1 { "place" } else { "places" };
    let mut d = Diag::warning("W0533", format!("`{name}` {STOPS_AND_STARTS} {n} {places} along {face}, the first near ({}, {}, {}): the corner there, along {}{why}, is not one of those it takes, and a flat end stands on each side of it", r(p.x), r(p.y), r(p.z), of(g)), span);
    if !ways.is_empty() {
        d = d.fix(ways.join("; or "));
    }
    Some(d)
}

fn circumradius(a: Vec3, b: Vec3, c: Vec3) -> Option<f64> {
    let (ab, ac) = (b - a, c - a);
    let n = ab.cross(ac);
    let d = 2.0 * n.length() * n.length();
    if d < 1e-18 {
        return None;
    }
    let o = (n.cross(ab) * ac.dot(ac) + ac.cross(n) * ab.dot(ab)) * (1.0 / d);
    Some(o.length())
}

fn flatten_edges(v: Value, s: Span, out: &mut Vec<EdgeSel>) -> R<()> {
    match v {
        Value::Edges(e) => out.extend(e),
        Value::List(xs) => {
            for x in xs {
                flatten_edges(x, s, out)?;
            }
        }
        Value::Feature(PartRef::Current, n) => out.push(EdgeSel { a: vec![FaceSel::of(&n, None)], b: None, along: None, planes: vec![] }),
        Value::Faces(PartRef::Current, n, r) => out.push(EdgeSel { a: vec![FaceSel::of(&n, Some(r))], b: None, along: None, planes: vec![] }),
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

/// Whether an edge picked by `edges(a, b)` is one feature's own, met only because a face of the
/// other is one with a face of the first: it runs outside that other feature altogether.
fn own_rim(pm: &PartModel, body: &Body, sel: &EdgeSel, id: EdgeId) -> bool {
    let fs = body.edge_faces(id);
    let (Some(b), &[f, g]) = (&sel.b, &fs[..]) else { return false };
    if !sel.planes.is_empty() {
        return false;
    }
    let tags = |f: FaceId| std::iter::once(&body.faces[f.ix()].tag).chain(&body.faces[f.ix()].merged);
    let e = &body.edges[id.ix()];
    let outside = ploceus_kernel::edge_is_sharp_outside(body, id);
    let mids: Vec<Vec3> = (1..4).map(|k| e.curve.eval(e.t0 + (e.t1 - e.t0) * k as f64 / 4.0)).collect();
    // `m` is named and `f` is one of its faces, but so far from it that it is only `o`'s there.
    // (`body.top` named is all of the face it is part of; a whole feature is what it is itself.)
    let away = |f: FaceId, m: &FaceSel, o: &FaceSel| {
        if m.roles.is_some() || m.feature == o.feature || !tags(f).any(|t| t.feature == o.feature) {
            return false;
        }
        // An outside edge between two faces of `o` is `o`'s own, however near `m` comes: what is
        // added meets it in an inside edge. (A cut's mouth is an outside edge.)
        if outside && [m, o].iter().all(|x| pm.added.contains(&x.feature)) {
            return true;
        }
        let boxes: Vec<_> = pm.features.iter().filter(|x| x.name == m.feature).flat_map(|x| crate::copy_boxes(pm, x)).map(|x| x.1).collect();
        !boxes.is_empty() && !mids.iter().any(|p| boxes.iter().any(|(lo, hi)| (0..3).all(|k| p[k] > lo[k] - 0.01 && p[k] < hi[k] + 0.01)))
    };
    // The pairs of named features that the edge can lie between: it is a rim if none meets there.
    let of = |f: FaceId, sels: &'_ [FaceSel]| -> Vec<FaceSel> { sels.iter().filter(|s| tags(f).any(|t| s.has(t))).cloned().collect() };
    let mut any = false;
    for (f, g) in [(f, g), (g, f)] {
        for m in of(f, &sel.a) {
            for o in of(g, b) {
                if !away(f, &m, &o) && !away(g, &o, &m) {
                    return false;
                }
                any = true;
            }
        }
    }
    any
}

/// Sharp edges of the body matching any selector.
/// The sharp edges the features named in `sels` do have, each as it is written and where it is, for
/// a selection that found none: "`edges(body.top, well.side)` near (37, 0, 100)".
/// Two faces asked for the edge between them that lie level and are one face: what to write for its
/// outline.
fn one_face(body: &Body, sels: &[EdgeSel]) -> Option<String> {
    let [EdgeSel { a, b: Some(b), .. }] = sels else { return None };
    let ([a], [b]) = (&a[..], &b[..]) else { return None };
    if a.feature == b.feature || a.roles.is_none() || b.roles.is_none() {
        return None;
    }
    body.faces.iter().find(|f| [a, b].iter().all(|s| std::iter::once(&f.tag).chain(f.merged.iter()).any(|t| s.has(t))))?;
    let (x, y) = (a.show(), b.show());
    Some(format!("`{x}` and `{y}` lie level and are one face, with no edge between them. The outline round both is `edges({x}, [{}, {}])`; `{x}.edges` takes the rims of its holes too", a.feature, b.feature))
}

fn edges_there(body: &Body, sels: &[EdgeSel]) -> String {
    const SHOWN: usize = 5;
    let named: Vec<&str> = sels.iter().flat_map(|s| s.a.iter().chain(s.b.iter().flatten())).map(|f| f.feature.as_str()).collect();
    // (Those with the face or the feature named first, then the longest.)
    let mut by: Vec<(String, f64, Vec3, usize)> = Vec::new();
    for (i, e) in body.edges.iter().enumerate() {
        let id = EdgeId(i as u32);
        let [f, g] = body.edge_faces(id)[..] else { continue };
        let (f, g) = (&body.faces[f.ix()].tag, &body.faces[g.ix()].tag);
        let hit = |t: &Tag| named.contains(&t.feature.as_str());
        if !hit(f) && !hit(g) || edge_is_smooth(body, id) {
            continue;
        }
        let exact = |t: &Tag| sels.iter().flat_map(|s| s.a.iter().chain(s.b.iter().flatten())).any(|s| s.roles.is_some() && s.has(t));
        let score = (hit(f) && hit(g) && f.feature != g.feature) as usize * 2 + (exact(f) || exact(g)) as usize;
        let mut two = [format!("{}.{}", f.feature, f.role), format!("{}.{}", g.feature, g.role)];
        two.sort();
        let what = if two[0] == two[1] { format!("`{}.edges`", two[0]) } else { format!("`edges({}, {})`", two[0], two[1]) };
        let at = |k: usize| e.curve.eval(e.t0 + (e.t1 - e.t0) * k as f64 / 16.0);
        let len: f64 = (0..16).map(|k| at(k).distance(at(k + 1))).sum();
        match by.iter_mut().find(|x| x.0 == what) {
            Some(x) => x.1 += len,
            None => by.push((what, len, e.curve.eval(0.5 * (e.t0 + e.t1)), score)),
        }
    }
    by.sort_by(|a, b| b.3.cmp(&a.3).then(b.1.total_cmp(&a.1)));
    let r = |x: f64| trim((x * 10.0).round() / 10.0);
    let mut out: Vec<String> = by.iter().take(SHOWN).map(|(w, _, p, _)| format!("{w} near ({}, {}, {})", r(p.x), r(p.y), r(p.z))).collect();
    if by.len() > SHOWN {
        out.push(format!("and {} more", by.len() - SHOWN));
    }
    out.join(", ")
}

/// `body.edges(along: z)` of a shape whose edges lean from z (a tapered pot with flat sides, a
/// twisted one): the line that names those that lean up to 45 degrees.
fn leaning(body: &Body, sels: &[EdgeSel]) -> Option<String> {
    let [sel] = sels else { return None };
    let along = sel.along.as_ref()?;
    let axis = match along.as_str() {
        "x" => v3(1.0, 0.0, 0.0),
        "y" => v3(0.0, 1.0, 0.0),
        _ => v3(0.0, 0.0, 1.0),
    };
    let every = EdgeSel { along: None, ..sel.clone() };
    let leans = |id: EdgeId| {
        let e = &body.edges[id.ix()];
        (0..=4).all(|k| e.curve.deriv(e.t0 + (e.t1 - e.t0) * k as f64 / 4.0).normalized().dot(axis).abs() > 0.7)
    };
    let found: Vec<EdgeId> = select_edges(body, &[every]).into_iter().filter(|&id| leans(id)).collect();
    let mut faces: Vec<String> = found.iter().flat_map(|&id| body.edge_faces(id)).map(|f| &body.faces[f.ix()].tag).filter(|t| t.instance == 0).map(|t| format!("{}.{}", t.feature, t.role)).collect();
    faces.sort();
    faces.dedup();
    if faces.len() < 2 || faces.len() > 16 {
        return None;
    }
    let list = faces.join(", ");
    let line = if let [a, b] = &faces[..] { format!("edges({a}, {b})") } else { format!("edges([{list}], [{list}])") };
    Some(format!("no edge here runs exactly along {along}. {} lean{} from it: `{line}`, the edges between those faces", found.len(), if found.len() == 1 { "s" } else { "" }))
}

fn select_edges(body: &Body, sels: &[EdgeSel]) -> Vec<EdgeId> {
    let is = |f: FaceId, sels: &[FaceSel]| {
        let face = &body.faces[f.ix()];
        std::iter::once(&face.tag)
            .chain(face.merged.iter())
            .any(|t| sels.iter().any(|s| s.has(t)))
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
                matches!(e.curve, ploceus_geom::Curve::Line { dir, .. } if dir.dot(axis).abs() > 1.0 - 1e-9)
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
/// (negative into the part for cutters, which also stick out MARGIN above the face). A cutter
/// that is not `sunk` into a face stands at its point and reaches up, like an added shape.
fn turned(kind: &ShapeKind, cutting: bool, sunk: bool, len: f64, span: Span) -> R<Option<(Profile, f64)>> {
    let poly = |pts: &[(f64, f64, &str)]| {
        let n = pts.len();
        let segs = (0..n)
            .map(|i| Seg::Line { a: v2(pts[i].0, pts[i].1), b: v2(pts[(i + 1) % n].0, pts[(i + 1) % n].1), role: pts[i].2.to_string() })
            // A pointed cone's tip has no flat: drop the zero-length side there.
            .filter(|s| matches!(s, Seg::Line { a, b, .. } if a.distance(*b) > 1e-9))
            .collect();
        Profile { outer: ProfileLoop { segs }, holes: vec![] }
    };
    if let ShapeKind::Revolve { profile, angle, .. } = kind {
        let p = if cutting && sunk { flip_y(profile) } else { profile.clone() };
        return Ok(Some((p, *angle)));
    }
    let arc = |c: ploceus_geom::Vec2, r: f64, a0: f64, a1: f64, role: &str| Seg::Arc { c, r, a0, sweep: a1 - a0, role: role.into() };
    let line = |a: (f64, f64), b: (f64, f64), role: &str| Seg::Line { a: v2(a.0, a.1), b: v2(b.0, b.1), role: role.into() };
    let loop_of = |segs: Vec<Seg>| Profile { outer: ProfileLoop { segs }, holes: vec![] };
    use std::f64::consts::FRAC_PI_2;
    match *kind {
        // Centred `len` above the face (a first feature) or on it.
        ShapeKind::Ball { r, .. } => {
            let segs = vec![arc(v2(0.0, len), r, -FRAC_PI_2, FRAC_PI_2, "side"), line((0.0, len + r), (0.0, len - r), "axis")];
            return Ok(Some((loop_of(segs), std::f64::consts::TAU)));
        }
        ShapeKind::Dome { a, h } => {
            let big = (a * a + h * h) / (2.0 * h); // the sphere's radius
            let segs = if cutting && sunk {
                let c = v2(0.0, big - h);
                vec![
                    arc(c, big, -FRAC_PI_2, (h - big).datan2(a), "side"),
                    line((a, 0.0), (a, MARGIN), "opening"),
                    line((a, MARGIN), (0.0, MARGIN), "top"),
                    line((0.0, MARGIN), (0.0, -h), "axis"),
                ]
            } else {
                let c = v2(0.0, h - big);
                vec![line((0.0, 0.0), (a, 0.0), "bottom"), arc(c, big, (big - h).datan2(a), FRAC_PI_2, "side"), line((0.0, h), (0.0, 0.0), "axis")]
            };
            return Ok(Some((loop_of(segs), std::f64::consts::TAU)));
        }
        _ => {}
    }
    Ok(Some((match *kind {
        ShapeKind::Cone { r0, r1 } if cutting && !sunk => poly(&[(0.0, 0.0, "floor"), (r0, 0.0, "side"), (r1, len, "opening"), (0.0, len, "axis")]),
        ShapeKind::Cone { r0, .. } if cutting && r0 <= 0.0 => {
            return Err(Fail::D(Diag::error("E0905", "a cone cut into a face needs an opening there: d1 (at the face) is 0", span).fix("give d1 the opening's diameter; d2 (the far end) may be 0 for a pointed pit")));
        }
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
    let f = |v: ploceus_geom::Vec2| v2(v.x, -v.y);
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
    let _ = cutting;
    let axes = [(v3(1.0, 0.0, 0.0), "x"), (v3(0.0, 1.0, 0.0), "y"), (v3(0.0, 0.0, 1.0), "z")];
    let way = |tool: &Body, i: usize| {
        let ploceus_geom::Surface::Plane { frame } = *tool.surface_of(FaceId(i as u32)) else { return None };
        let n = if tool.faces[i].sense { frame.z } else { -frame.z };
        axes.iter().find(|(a, _)| n.dot(*a).abs() > 1.0 - 1e-9).map(|(a, name)| format!("side({}{name})", if n.dot(*a) > 0.0 { "+" } else { "-" }))
    };
    // (And what it was before another became one with it goes by the same name.)
    let mut was: Vec<Option<String>> = vec![None; tool.made.len()];
    for i in 0..tool.faces.len() {
        let local = |t: &Tag| LOCAL.contains(&t.role.as_str());
        if !std::iter::once(&tool.faces[i].tag).chain(&tool.faces[i].merged).any(local) {
            continue;
        }
        let Some(role) = way(tool, i) else { continue };
        let s = tool.surface_of(FaceId(i as u32)).clone();
        let f = &tool.faces[i];
        for (_, was) in tool.made.iter().zip(&mut was).filter(|(m, _)| local(&m.tag) && (f.tag == m.tag || f.merged.contains(&m.tag)) && m.lies_on(&s)) {
            *was = Some(role.clone());
        }
        let f = &mut tool.faces[i];
        std::iter::once(&mut f.tag).chain(&mut f.merged).filter(|t| local(t)).for_each(|t| t.role = role.clone());
    }
    for (m, was) in tool.made.iter_mut().zip(was) {
        if let Some(role) = was {
            m.tag.role = role;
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
        named.extend(way(tool, i).map(|role| (i, role)));
    }
    for (i, role) in &named {
        let taken = tool.faces.iter().any(|f| f.tag.role == *role);
        if !taken && named.iter().filter(|(_, r)| r == role).count() == 1 {
            let own = tool.faces[*i].tag.clone();
            let t = Tag { role: role.clone(), ..own.clone() };
            let s = tool.surface_of(FaceId(*i as u32)).clone();
            let same: Vec<_> = tool.made.iter().filter(|m| m.tag == own && m.lies_on(&s)).map(|m| ploceus_kernel::topo::Made { tag: t.clone(), ..m.clone() }).collect();
            tool.made.extend(same);
            tool.faces[*i].merged.push(t);
        }
    }
}

/// A ball added to a body has its pole where it goes in, so the smooth edges between the pieces
/// of its surface leave the join squarely: a fillet there rolls straight across them.
fn pole_in(fr: &Frame, kind: &ShapeKind, up: f64, body: Option<&Body>) -> Frame {
    let (ShapeKind::Ball { r, stretch }, Some(body)) = (kind, body) else { return *fr };
    let (sx, sy) = stretch.unwrap_or((1.0, 1.0));
    let c = fr.origin + fr.z * up;
    // Where the point is with the ellipsoid drawn back into its ball.
    let round = |p: Vec3| {
        let d = p - c;
        fr.x * (d.dot(fr.x) / sx) + fr.y * (d.dot(fr.y) / sy) + fr.z * d.dot(fr.z)
    };
    let m = ploceus_kernel::tessellate(body, &ploceus_kernel::MeshParams { chord_tol: 0.05 * r, max_angle: 0.2 });
    // The body's surface inside the ball, summed as area times direction: square to the join.
    let mut way = Vec3::ZERO;
    for t in &m.triangles {
        let [a, b, c] = t.map(|k| round(m.positions[k as usize]));
        // (Cut finer than the ball, so a large flat face counts where it is inside.)
        let long = (b - a).length().max((c - b).length()).max((a - c).length());
        let n = ((long / (0.25 * r)).ceil() as usize).clamp(1, 24);
        let area = (b - a).cross(c - a) / (n * n) as f64;
        for i in 0..n {
            for j in 0..n - i {
                let at = |u: f64, v: f64| a + (b - a) * (u / n as f64) + (c - a) * (v / n as f64);
                let (u, v) = (i as f64, j as f64);
                if at(u + 1.0 / 3.0, v + 1.0 / 3.0).length() < *r {
                    way += area;
                }
                if i + j + 1 < n && at(u + 2.0 / 3.0, v + 2.0 / 3.0).length() < *r {
                    way += area;
                }
            }
        }
    }
    let Some(z) = way.try_normalized().filter(|_| way.length() > 1e-3 * r * r) else { return *fr };
    // (An axis it is all but along is that axis.)
    let z = [fr.x, -fr.x, fr.y, -fr.y, fr.z, -fr.z].into_iter().find(|k| k.dot(z) > 1.0 - 1e-6).unwrap_or(z);
    if z.dot(fr.z).abs() > 1.0 - 1e-9 {
        return *fr;
    }
    let turned = Frame::new(c, z, if z.dot(fr.x).abs() < 0.9 { fr.x } else { fr.y });
    Frame { origin: c - turned.z * up, ..turned }
}

/// A part-way revolve starts `start` round from the frame's x axis.
fn turn_start(fr: &Frame, kind: &ShapeKind) -> Frame {
    let ShapeKind::Revolve { start, .. } = *kind else { return *fr };
    if start == 0.0 {
        return *fr;
    }
    let (s, c) = start.dsin_cos();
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

/// A direction as it can be written in a design, after `toward`, `around` or `along`: an axis, or `[-0.2679, 0, -1]`.
/// ([`lean_name`] is for reading: `-z tilted 15° toward -x` typed in as it stood was an error of its own.)
pub(crate) fn written_dir(v: Vec3) -> String {
    let most = v.x.abs().max(v.y.abs()).max(v.z.abs());
    let [x, y, z] = [v.x, v.y, v.z].map(|c| (c / most * 1e4).round() / 1e4);
    if [x, y, z].iter().filter(|c| **c != 0.0).count() == 1 { nearest_axis(v) } else { format!("[{}, {}, {}]", trim(x), trim(y), trim(z)) }
}

/// The axis a direction is nearest to: `-z`.
pub(crate) fn nearest_axis(v: Vec3) -> String {
    let (d, n) = [(v.x, "x"), (v.y, "y"), (v.z, "z")].into_iter().fold((0.0f64, "z"), |b, c| if c.0.abs() > b.0.abs() { c } else { b });
    format!("{}{n}", if d > 0.0 { "+" } else { "-" })
}

/// A direction as an axis, or the nearest axis tilted toward another: "+z tilted 15° toward +y".
pub(crate) fn lean_name(v: Vec3) -> String {
    let axes = [(Vec3::X, "x"), (Vec3::Y, "y"), (Vec3::Z, "z")];
    let (i, _) = axes.iter().enumerate().map(|(i, (a, _))| (i, v.dot(*a).abs())).fold((0, -1.0), |b, c| if c.1 > b.1 { c } else { b });
    let main = v.dot(axes[i].0);
    let sign = |d: f64| if d > 0.0 { "+" } else { "-" };
    let ang = main.abs().clamp(-1.0, 1.0).dacos().to_degrees();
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

/// `+x`, `-z`, … for a unit vector along an axis; otherwise its components.
fn world_dir_name(v: Vec3) -> String {
    for (a, n) in [(Vec3::X, "x"), (Vec3::Y, "y"), (Vec3::Z, "z")] {
        let d = v.dot(a);
        if d.abs() > 1.0 - 1e-6 {
            return format!("{}{n}", if d > 0.0 { "+" } else { "-" });
        }
    }
    format!("({}, {}, {})", trim((v.x * 1000.0).round() / 1000.0), trim((v.y * 1000.0).round() / 1000.0), trim((v.z * 1000.0).round() / 1000.0))
}

/// Bounds of the faces a feature left in a body: of all its copies, and of each copy (its
/// faces' instance number), in one pass over the faces.
fn feature_extents(b: &Body, name: &str, rooms: &[(u32, (Vec3, Vec3))]) -> (Option<(Vec3, Vec3)>, Vec<(u32, (Vec3, Vec3))>) {
    let grow = |acc: &mut Option<(Vec3, Vec3)>, (lo, hi): (Vec3, Vec3)| *acc = Some(acc.map_or((lo, hi), |(a, bb)| (a.min(lo), bb.max(hi))));
    let mut all: Option<(Vec3, Vec3)> = None;
    let mut each: Vec<(u32, (Vec3, Vec3))> = Vec::new();
    for (i, f) in b.faces.iter().enumerate() {
        if f.tag.feature != name && (rooms.is_empty() || !f.merged.iter().any(|t| t.feature == name)) {
            continue;
        }
        let mut acc: Option<(Vec3, Vec3)> = b.bulge_bounds(ploceus_kernel::FaceId(i as u32));
        for l in &f.loops {
            for c in &b.loops[l.ix()].coedges {
                let e = &b.edges[b.coedges[c.ix()].edge.ix()];
                grow(&mut acc, e.curve.bounds(e.t0, e.t1));
            }
        }
        let Some(bx) = acc else { continue };
        if f.tag.feature != name {
            for (k, (lo, hi)) in rooms.iter().filter(|r| f.merged.iter().any(|t| t.feature == name && t.instance == r.0)) {
                let part = (bx.0.max(*lo), bx.1.min(*hi));
                if (0..3).any(|k| part.1[k] < part.0[k] - 1e-9) {
                    continue;
                }
                grow(&mut all, part);
                match each.iter_mut().find(|e| e.0 == *k) {
                    Some((_, e)) => *e = (e.0.min(part.0), e.1.max(part.1)),
                    None => each.push((*k, part)),
                }
            }
            continue;
        }
        grow(&mut all, bx);
        match each.iter_mut().find(|(k, _)| *k == f.tag.instance) {
            Some((_, e)) => *e = (e.0.min(bx.0), e.1.max(bx.1)),
            None => each.push((f.tag.instance, bx)),
        }
    }
    (all, each)
}


/// The earlier round or chamfer (one of `blends`, not `name`) whose faces border the face
/// tagged `face` near the ends of the edges being blended: the one that narrowed it there.
/// With whether it meets them only at a corner (`true`), or runs along beside them too (a
/// chamfer on the opposite edge of a thin face, `false`: then together they need more than
/// the face has, and making both in one line does not help).
fn narrowed_by(b: &Body, face: &str, ids: &[ploceus_kernel::EdgeId], blends: &[String], name: &str, size: f64) -> Option<(String, bool)> {
    let found = narrowed_by_feature(b, face, ids, blends, name, size)?;
    let reach = 2.0 * size + 0.5;
    let seg = |p: Vec3, a: Vec3, q: Vec3| {
        let ab = q - a;
        let l2 = ab.dot(ab);
        let t = if l2 > 1e-18 { ((p - a).dot(ab) / l2).clamp(0.0, 1.0) } else { 0.0 };
        p.distance(a + ab * t)
    };
    // The blended edges' middles, away from their ends.
    let mids: Vec<Vec3> = ids
        .iter()
        .filter(|e| {
            let e = &b.edges[e.ix()];
            b.vertices[e.start.ix()].point.distance(b.vertices[e.end.ix()].point) > 2.0 * reach
        })
        .map(|e| {
            let e = &b.edges[e.ix()];
            (b.vertices[e.start.ix()].point + b.vertices[e.end.ix()].point) * 0.5
        })
        .collect();
    let beside = b.edges.iter().enumerate().any(|(i, e)| {
        let fs = b.edge_faces(ploceus_kernel::EdgeId(i as u32));
        fs.iter().any(|f| b.faces[f.ix()].tag.to_string() == face)
            && fs.iter().any(|f| b.faces[f.ix()].tag.feature == found)
            && mids.iter().any(|m| seg(*m, b.vertices[e.start.ix()].point, b.vertices[e.end.ix()].point) <= reach)
    });
    Some((found, !beside))
}

fn narrowed_by_feature(b: &Body, face: &str, ids: &[ploceus_kernel::EdgeId], blends: &[String], name: &str, size: f64) -> Option<String> {
    let ends: Vec<Vec3> = ids.iter().flat_map(|e| [b.edges[e.ix()].start, b.edges[e.ix()].end]).map(|v| b.vertices[v.ix()].point).collect();
    let reach = 2.0 * size + 0.5;
    let mut best: Option<(f64, String)> = None;
    for (i, e) in b.edges.iter().enumerate() {
        let fs = b.edge_faces(ploceus_kernel::EdgeId(i as u32));
        if !fs.iter().any(|f| b.faces[f.ix()].tag.to_string() == face) {
            continue;
        }
        let d = [e.start, e.end].iter().flat_map(|v| ends.iter().map(move |p| b.vertices[v.ix()].point.distance(*p))).fold(f64::INFINITY, f64::min);
        if d > reach {
            continue;
        }
        for f in fs {
            let feat = &b.faces[f.ix()].tag.feature;
            if feat != name && blends.contains(feat) && best.as_ref().is_none_or(|(bd, _)| d < *bd) {
                best = Some((d, feat.clone()));
            }
        }
    }
    best.map(|(_, f)| f)
}

/// What an E0520 that `narrowed_by` blamed on an earlier blend at the same corner says.
/// The faces a kernel failure's record names, as their tags read.
fn said(e: &ploceus_kernel::KernelError) -> Vec<String> {
    e.fault.tags().map(|t| t.to_string()).collect()
}

/// From a blend's refusal, "(just under N mm)": the largest size whose blends leave some of
/// the face they eat (the kernel works it out from the face's width and the angles, and keeps
/// it in its record). Empty where it does not say. A fix tries the size just below
/// (`fixes::smaller`).
fn largest_there(e: &ploceus_kernel::KernelError) -> String {
    e.fault.number("largest").map_or(String::new(), |n| format!(" (just under {} mm)", ploceus_kernel::blend::short(n)))
}

/// The face a boolean could not rebuild, from a kernel failure's record.
fn rebuilt_face(e: &ploceus_kernel::KernelError) -> Option<&ploceus_kernel::Tag> {
    if !matches!(e.fault.kind, FaultKind::RebuildFace | FaultKind::CrossingEdges) || e.fault.stage != ploceus_kernel::Stage::BuildSubfaces {
        return None;
    }
    e.fault.entity("face")?.tag.as_ref()
}

/// The face too narrow for a blend and how wide it is there, from a kernel failure's record.
fn narrow_face(e: &ploceus_kernel::KernelError) -> Option<(&ploceus_kernel::Tag, f64)> {
    if !e.is(FaultKind::FaceTooNarrow) {
        return None;
    }
    Some((e.fault.entity("narrow")?.tag.as_ref()?, e.fault.number("width")?))
}

/// A blend that failed, where a picked straight edge runs along a strip of a face too narrow for
/// it (two outlines crossing just beside a corner of one): the refusal the kernel gives is often
/// of what came of that further on.
fn stub_beside(b: &Body, cuts: &[String], picked: &[EdgeId], e: &ploceus_kernel::KernelError, kind: &str, size: f64, span: Span) -> Option<Diag> {
    if e.is(FaultKind::FaceTooNarrow) || e.fault.number("largest").is_some() {
        return None;
    }
    let normal = |f: FaceId, p: Vec3| {
        let s = b.surface_of(f);
        let uv = s.project(p);
        s.normal(uv.x, uv.y)
    };
    let mut worst: Option<(f64, f64, FaceId, FaceId, Vec3)> = None;
    for &id in picked {
        let ed = &b.edges[id.ix()];
        let (ploceus_geom::Curve::Line { .. }, &[f, g]) = (&ed.curve, &b.edge_faces(id)[..]) else { continue };
        // (Only of flat sides of two shapes put together: of a hole, a tooth or a round the kernel says more.)
        let (tf, tg) = (&b.faces[f.ix()].tag.feature, &b.faces[g.ix()].tag.feature);
        let flat = |x: FaceId| matches!(b.surface_of(x), ploceus_geom::Surface::Plane { .. });
        if tf == tg || cuts.contains(tf) || cuts.contains(tg) {
            continue;
        }
        let at = |k: f64| ed.curve.eval(ed.t0 + (ed.t1 - ed.t0) * k);
        let cos = normal(f, at(0.5)).dot(normal(g, at(0.5))) * if b.faces[f.ix()].sense == b.faces[g.ix()].sense { 1.0 } else { -1.0 };
        let half = 0.5 * cos.clamp(-1.0, 1.0).dacos();
        let need = if kind == "fillet" { size * half.dtan() } else { size };
        for (face, other) in [(f, g), (g, f)] {
            if !flat(face) || need > 20.0 * size {
                continue;
            }
            // How far off the next edge along it is, the whole way.
            let across = b
                .edges_of_face(face)
                .into_iter()
                .filter(|&o| o != id && !ploceus_kernel::edge_is_smooth(b, o))
                .map(|o| {
                    let oe = &b.edges[o.ix()];
                    let (lo, hi) = (oe.t0.min(oe.t1), oe.t0.max(oe.t1));
                    [0.05, 0.5, 0.95].into_iter().map(|k| oe.curve.eval(oe.curve.project(at(k)).clamp(lo, hi)).distance(at(k))).fold(0.0, f64::max)
                })
                .fold(f64::INFINITY, f64::min);
            if across < need - 1e-6 && worst.is_none_or(|w| across / need < w.0 / w.1) {
                worst = Some((across, need, face, other, at(0.5)));
            }
        }
    }
    let (wide, need, face, other, p) = worst?;
    let (t, o) = (&b.faces[face.ix()].tag, &b.faces[other.ix()].tag);
    let r = |x: f64| trim((x * 100.0).round() / 100.0);
    let most = (size * wide / need * 20.0).floor() / 20.0;
    let smaller = if most >= 0.1 { format!("; or a {kind} of {} mm or less there", r(most)) } else { String::new() };
    Some(Diag::error("E0520", format!("a {kind} of {} mm does not fit on the edge between {t} and {o}: {t} is only {} mm wide there, and it takes {} mm of it, near ({}, {}, {})", trim(size), r(wide.max(0.01)), r(need), r(p.x), r(p.y), r(p.z)), span).fix(format!(
        "make {t} wider there: where two shapes cross just beside a corner of one, move that corner (a point of its outline) well inside the other shape, so that the longer side next to it is what meets it{smaller}"
    )))
}

/// A refusal from the kernel with the kernel's record of it: the stage that found it and the
/// faces involved (`= kernel:` in the digest).
pub(crate) fn with_fault(d: Diag, e: &ploceus_kernel::KernelError) -> Diag {
    let f = &e.fault;
    if f.stage == ploceus_kernel::Stage::Unknown && f.entities.is_empty() {
        return d;
    }
    d.kernel(f.summary(), f.signature())
}

/// After the outline alone, offered where the edges of a face take in its holes'.
pub(crate) const FOR_ALL: &str = ". For all of them: ";

const MEET_AT_CORNER: &str = "meet at the corner, and made one after the other the second has no room";

/// For an E0520 that `narrowed_by` blamed on an earlier blend at the same corner: the one line
/// that makes both, put after the fix ([`crate::fixes::BOTH_LINES`]), when both are the same
/// kind with no clauses (`foot = chamfer edges(seat.side(-x), [seat, lip]) 0.4`), at the
/// earlier one's size. Otherwise the fix stays as it is, in words.
fn merge_blend_fix(d: &mut Diag, p: &Part, i: usize) {
    use ploceus_lang::ast::Expr;
    let Some(fix) = d.fix.as_mut() else { return };
    if d.code != "E0520" || !fix.contains(MEET_AT_CORNER) || !fix.ends_with("at one size") || d.path.as_deref() != Some(&format!("{}.{}", p.name.name, p.features[i].name.name)) {
        return;
    }
    let Some(earlier) = fix.strip_prefix('`').and_then(|r| r.split_once('`')).map(|(n, _)| n.to_string()) else { return };
    let FeatureOp::Dress { kind: k2, edges: e2, size: s2, clauses: c2 } = &p.features[i].op else { return };
    let Some(FeatureOp::Dress { kind: k1, edges: e1, size: s1, clauses: c1 }) = p.features[..i].iter().find(|f| f.name.name == earlier).map(|f| &f.op) else { return };
    if k1.name != k2.name || !c1.is_empty() || !c2.is_empty() {
        return;
    }
    let same = crate::expr::render(s1) == crate::expr::render(s2);
    let items = |e: &Expr| -> Vec<String> {
        match &e.kind {
            ExprKind::List(v) => v.iter().map(crate::expr::render).collect(),
            _ => vec![crate::expr::render(e)],
        }
    };
    // `edges(F, a)` and `edges(F, b)`: `edges(F, [a, b])`; otherwise a list of both selections.
    let edges_of = |e: &Expr| match &e.kind {
        ExprKind::Call { callee, args } if matches!(&callee.kind, ExprKind::Name(n) if n == "edges") && args.len() == 2 && args.iter().all(|a| a.name.is_none()) => Some((crate::expr::render(&args[0].value), items(&args[1].value))),
        _ => None,
    };
    let both = match (edges_of(e1), edges_of(e2)) {
        (Some((f1, mut a)), Some((f2, b))) if f1 == f2 => {
            a.extend(b.into_iter().filter(|x| !a.contains(x)).collect::<Vec<_>>());
            format!("edges({f1}, [{}])", a.join(", "))
        }
        _ => {
            let mut a = items(e1);
            a.extend(items(e2));
            format!("[{}]", a.join(", "))
        }
    };
    let whose = if same { String::new() } else { format!(" (`{earlier}`'s)") };
    fix.push_str(&format!("{whose}, {}: `{earlier} = {} {both} {}`", crate::fixes::BOTH_LINES, k1.name, crate::expr::render(s1)));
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
        for f in b.edge_faces(ploceus_kernel::EdgeId(i as u32)) {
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
fn inset_outline(pts: &[ploceus_geom::Vec2], d: f64) -> Option<Vec<ploceus_geom::Vec2>> {
    let n = pts.len();
    let lines: Vec<(ploceus_geom::Vec2, ploceus_geom::Vec2)> = (0..n)
        .map(|i| {
            let (p, q) = (pts[i], pts[(i + 1) % n]);
            let dir = (q - p).normalized();
            let inward = ploceus_geom::v2(-dir.y, dir.x);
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

/// A box sized by world axis: its size along a frame axis, which must be square to the world.
fn axis_size(x: f64, y: f64, z: f64, v: Vec3, span: Span) -> R<f64> {
    let a = Vec3 { x: v.x.abs(), y: v.y.abs(), z: v.z.abs() };
    let size = |k: &str, s: f64| {
        if s.is_nan() {
            return Err(Fail::D(
                Diag::error("E0329", format!("a box by axis needs all three sizes, `x:`, `y:` and `z:`; `{k}:` is missing"), span)
                    .fix(format!("add its size along {k}; only a cut with `through` may leave one out, the way it goes (`cut box(x: 12, z: 8) on body.side(+y) through wall`)")),
            ));
        }
        Ok(s)
    };
    if a.x > 0.9999 {
        size("x", x)
    } else if a.y > 0.9999 {
        size("y", y)
    } else if a.z > 0.9999 {
        size("z", z)
    } else {
        Err(Fail::D(
            Diag::error("E0329", format!("a box sized by axis (`x:`, `y:`, `z:`) must sit square to the axes; here it would point {}", world_dir_name(v)), span)
                .fix("give it `w`, `d` and `h` instead (along the face, up the face, out of it), or leave out `tilt` and `spin`"),
        ))
    }
}

/// The faces on each edge (as `Body::edge_faces` gives them), made once for a whole body:
/// asked edge by edge on a body of thousands of faces (a knurl), the scan over every coedge
/// each time adds up.
/// An ellipsoid: a ball scaled along its face's x and y.
fn stretched(b: Body, kind: &ShapeKind, fr: &Frame) -> Result<Body, ploceus_kernel::KernelError> {
    let ShapeKind::Ball { stretch: Some((x, y)), .. } = *kind else { return Ok(b) };
    let w = ploceus_kernel::deform::Stretch { frame: *fr, x, y };
    ploceus_kernel::deform::deform(&b, &w, 1e-9).map(|r| r.0)
}

/// The face of an added shape a hole opens through along most of its length: its bore and that
/// face share an edge that runs the way the hole goes.
fn open_side(b: &Body, hole: &str, axes: &[Vec3], added: &[String]) -> Option<String> {
    let by_edge = faces_by_edge(b);
    // How far each bore goes, along its axis.
    let mut long = 0.0f64;
    let mut open: Vec<(f64, String)> = Vec::new();
    for (e, fs) in by_edge.iter().enumerate() {
        let Some(bore) = fs.iter().find(|f| b.faces[f.ix()].tag.feature == hole && matches!(b.faces[f.ix()].tag.role.as_str(), "bore" | "side")) else { continue };
        let n = b.faces[bore.ix()].tag.instance as usize;
        let axis = axes.get(n.saturating_sub(1)).copied().unwrap_or(Vec3::Z);
        if let Some((lo, hi)) = tag_box(b, hole, b.faces[bore.ix()].tag.instance) {
            long = long.max((hi - lo).dot(v3(axis.x.abs(), axis.y.abs(), axis.z.abs())));
        }
        let Some(other) = fs.iter().map(|f| &b.faces[f.ix()].tag).find(|t| t.feature != hole && added.contains(&t.feature)) else { continue };
        let e = &b.edges[e];
        if let ploceus_geom::Curve::Line { dir, .. } = e.curve
            && dir.normalized().dot(axis).abs() > 1.0 - 1e-6
        {
            open.push(((e.t1 - e.t0) * dir.length(), other.to_string()));
        }
    }
    open.into_iter().max_by(|a, b| a.0.total_cmp(&b.0)).filter(|o| o.0 > 0.6 * long).map(|o| o.1)
}

/// A hole that is whole in one piece of material and only a notch in the side of another along its
/// way: the faces round the whole one's mouth, and the face the notch opens through.
fn notched(b: &Body, hole: &str, axes: &[Vec3], added: &[String]) -> Option<(String, String)> {
    let by_edge = faces_by_edge(b);
    let bore = |f: FaceId| b.faces[f.ix()].tag.feature == hole && matches!(b.faces[f.ix()].tag.role.as_str(), "bore" | "side");
    // Each piece of its wall: the longest edge along it onto a side face, and what it ends at.
    let mut walls: std::collections::BTreeMap<FaceId, (Option<String>, Vec<String>)> = Default::default();
    for (e, fs) in by_edge.iter().enumerate() {
        let Some(&w) = fs.iter().find(|f| bore(**f)) else { continue };
        let at = walls.entry(w).or_default();
        let Some(other) = fs.iter().map(|f| &b.faces[f.ix()].tag).find(|t| t.feature != hole && added.contains(&t.feature)) else { continue };
        let axis = axes.get((b.faces[w.ix()].tag.instance as usize).saturating_sub(1)).copied().unwrap_or(Vec3::Z);
        match b.edges[e].curve {
            ploceus_geom::Curve::Line { dir, .. } if dir.normalized().dot(axis).abs() > 1.0 - 1e-6 => at.0 = Some(other.to_string()),
            _ => at.1.push(format!("`{other}`")),
        }
    }
    let of = |f: &FaceId| b.faces[f.ix()].tag.instance;
    walls.iter().find_map(|(f, (out, _))| {
        let out = out.clone()?;
        let mut ends = walls.iter().find(|(g, (o, _))| of(g) == of(f) && o.is_none())?.1.1.clone();
        ends.dedup();
        ends.truncate(2);
        Some((ends.join(" and "), out))
    })
}

fn faces_by_edge(b: &Body) -> Vec<Vec<FaceId>> {
    let mut out = vec![Vec::new(); b.edges.len()];
    for (i, c) in b.coedges.iter().enumerate() {
        out[c.edge.ix()].push(b.face_of_coedge(ploceus_kernel::topo::CoedgeId(i as u32)));
    }
    out
}
