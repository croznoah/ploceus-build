//! Lettering, outlines and patterns that follow a curved face: drawn flat, then wrapped onto
//! the face by `ploceus_kernel::deform::Wrap` (cylinders and cones unroll exactly, so lengths
//! along them are kept; on a ball distances from the placement point are kept). The depth is
//! measured along the face's normal everywhere: an engraving's floor and an embossing's top
//! are exact copies of the face moved in or out.
//!
//! Text on a round face wraps by itself; any flat outline wraps with the `wrap` clause
//! (`cut polygon(…, depth: 0.6) on cup.side wrap`).

use ploceus_geom::math::Math;
use crate::Fail;
use crate::expr::R;
use crate::freeform::Spec;
use crate::value::{Shape, ShapeKind};
use ploceus_geom::{Frame, Surface, Vec2, Vec3};
use ploceus_kernel::deform::{FIT_TOL, Wrap, deform};
use ploceus_kernel::{Body, ExtrudeNames, Profile};
use ploceus_lang::Diag;
use ploceus_lang::diag::Span;
use ploceus_lang::units::trim;
use std::f64::consts::PI;

/// How far an engraving's cutter starts above the face.
const LIFT: f64 = 0.5;

/// The face a feature is placed on, as the wrapping and patterns need it.
#[derive(Clone, Debug)]
pub(crate) enum FaceGeom {
    Flat { frame: Frame, lo: Vec2, hi: Vec2, area: f64, outline: Option<Vec<Vec2>> },
    /// A cylinder (slope 0) or cone: its axis frame, the radius at the axis origin, dr/dh,
    /// the face's height range along the axis, which side the material is on, and whether
    /// the face goes all the way round.
    Round { axis: Frame, radius: f64, slope: f64, h0: f64, h1: f64, convex: bool, full: bool },
    /// A sphere (major 0) or torus: features stand out from its centre or tube.
    Ball { axis: Frame, major: f64, minor: f64, convex: bool, lat: (f64, f64), full: bool },
    /// A free-form face (a spline side, a fillet's face): the surface under the placement,
    /// whether the face's outward normal is the surface's own, and the tightest radius it
    /// bends with under the feature (infinite where it is flat), and the axis when the face is
    /// a surface of revolution (a revolved spline: features are rolled round it).
    Free { surface: Surface, sense: bool, bend: f64, axis: Option<Frame> },
}

impl FaceGeom {
    /// The surface's frame at angle `a` round the axis and `h` (height on a round face,
    /// latitude on a ball): z out of the face (away from the material), x round, y up.
    pub fn frame_at(&self, a: f64, h: f64) -> Frame {
        match *self {
            FaceGeom::Flat { frame, .. } => frame,
            FaceGeom::Round { axis: f, radius, slope, convex, .. } => {
                let radial = f.x * a.dcos() + f.y * a.dsin();
                let around = f.x * -a.dsin() + f.y * a.dcos();
                let origin = f.origin + f.z * h + radial * (radius + slope * h);
                let up = (f.z + radial * slope).normalized();
                let n = (radial - f.z * slope).normalized();
                if convex { Frame { origin, x: around, y: up, z: n } } else { Frame { origin, x: -around, y: up, z: -n } }
            }
            FaceGeom::Ball { axis: f, major, minor, convex, .. } => {
                let radial = f.x * a.dcos() + f.y * a.dsin();
                let east = f.x * -a.dsin() + f.y * a.dcos();
                let n = radial * h.dcos() + f.z * h.dsin();
                let north = f.z * h.dcos() - radial * h.dsin();
                let origin = f.origin + radial * major + n * minor;
                if convex { Frame { origin, x: east, y: north, z: n } } else { Frame { origin, x: -east, y: north, z: -n } }
            }
            // No angle and height on a free-form face: placements come from `onfree`.
            FaceGeom::Free { .. } => self.nearest(Vec3::ZERO),
        }
    }

    /// The nearest point of the face's surface to p (near the face), and the frame there.
    pub fn nearest(&self, p: Vec3) -> Frame {
        match *self {
            FaceGeom::Flat { frame, .. } => Frame { origin: p - frame.z * (p - frame.origin).dot(frame.z), ..frame },
            FaceGeom::Round { axis: f, radius, slope, .. } => {
                let l = f.to_local(p);
                let a = l.y.datan2(l.x);
                // On a cone, the nearest point along the generator through p.
                let rho = (l.x * l.x + l.y * l.y).sqrt();
                let h = (l.z + slope * (rho - radius)) / (1.0 + slope * slope);
                self.frame_at(a, h)
            }
            FaceGeom::Ball { axis: f, major, .. } => {
                let l = f.to_local(p);
                let a = l.y.datan2(l.x);
                let rho = (l.x * l.x + l.y * l.y).sqrt();
                self.frame_at(a, l.z.datan2(rho - major))
            }
            FaceGeom::Free { ref surface, sense, .. } => {
                let uv = surface.project(p);
                let n = surface.normal(uv.x, uv.y) * if sense { 1.0 } else { -1.0 };
                let x = if n.x.abs() < 0.9 { Vec3::X } else { Vec3::Y };
                let x = (x - n * x.dot(n)).normalized();
                Frame { origin: surface.eval(uv.x, uv.y), x, y: n.cross(x), z: n }
            }
        }
    }

    /// The wrap for a feature placed at `fr` on this face (None on a flat face).
    pub fn wrap(&self, fr: &Frame) -> Option<Wrap> {
        match *self {
            FaceGeom::Flat { .. } => None,
            FaceGeom::Round { axis, radius, slope, .. } if slope.abs() < 1e-9 => Some(Wrap::Cylinder { frame: *fr, axis, radius }),
            FaceGeom::Round { axis, radius, slope, .. } => Some(Wrap::Cone { frame: *fr, axis, radius, slope }),
            FaceGeom::Ball { axis, major, minor, .. } if major == 0.0 => Some(Wrap::Sphere { frame: *fr, centre: axis.origin, radius: minor }),
            FaceGeom::Ball { axis, major, minor, convex, .. } => Some(Wrap::Project { frame: *fr, surface: Surface::Torus { frame: axis, major, minor }, sense: convex }),
            FaceGeom::Free { ref surface, sense, axis, .. } => {
                let w = Wrap::chart(*fr, surface.clone(), sense);
                Some(match axis {
                    Some(a) => w.round_about(a),
                    None => w,
                })
            }
        }
    }

    /// The radius of curvature across the face at a frame (for how far a flat shape may reach
    /// round it before it laps over itself), and the distance round the face there.
    fn round_trip(&self, fr: &Frame) -> Option<(f64, f64)> {
        match *self {
            FaceGeom::Flat { .. } => None,
            FaceGeom::Round { axis, .. } => {
                let o = fr.origin - axis.origin;
                let r = (o - axis.z * o.dot(axis.z)).length();
                Some((r, 2.0 * PI * r))
            }
            FaceGeom::Ball { minor, .. } => Some((minor, PI * minor)),
            // Projected, not rolled round: it cannot lap over itself, only fold where the face
            // bends tighter than the feature is deep (checked after the wrap).
            // Round a surface of revolution it is rolled, as on a cylinder.
            FaceGeom::Free { bend, axis: Some(axis), .. } => {
                let o = fr.origin - axis.origin;
                Some((bend, 2.0 * PI * (o - axis.z * o.dot(axis.z)).length()))
            }
            FaceGeom::Free { bend, .. } => Some((bend, f64::INFINITY)),
        }
    }
}

/// The axis of a surface of revolution (a revolved spline side), when `s` is one: its lines
/// of one parameter are circles, centred on one line square to them all.
pub(crate) fn revolution_axis(s: &Surface) -> Option<Frame> {
    let Surface::Spline(sp) = s else { return None };
    let ((u0, u1), (v0, v1)) = (sp.domain_u(), sp.domain_v());
    'way: for swap in [false, true] {
        let ((a0, a1), (b0, b1)) = if swap { ((v0, v1), (u0, u1)) } else { ((u0, u1), (v0, v1)) };
        let at = |a: f64, b: f64| if swap { s.eval(b, a) } else { s.eval(a, b) };
        let mut found: Option<(Vec3, Vec3)> = None;
        for t in [0.2, 0.5, 0.8] {
            let b = b0 + (b1 - b0) * t;
            let p: Vec<Vec3> = (0..5).map(|i| at(a0 + (a1 - a0) * (0.1 + 0.2 * i as f64), b)).collect();
            let (ab, ac) = (p[2] - p[0], p[4] - p[0]);
            let n = ab.cross(ac);
            let size = ab.length().max(ac.length());
            if n.length() < 1e-6 * size * size {
                continue 'way;
            }
            let c = p[0] + (n.cross(ab) * ac.dot(ac) + ac.cross(n) * ab.dot(ab)) * (1.0 / (2.0 * n.dot(n)));
            let n = n.normalized();
            let r = c.distance(p[0]);
            let tol = 1e-6 * (1.0 + r);
            if [p[1], p[3]].iter().any(|q| (q.distance(c) - r).abs() > tol || (*q - c).dot(n).abs() > tol) {
                continue 'way;
            }
            match found {
                None => found = Some((c, n)),
                Some((c0, n0)) => {
                    if n.cross(n0).length() > 1e-6 || (c - c0).cross(n0).length() > tol {
                        continue 'way;
                    }
                }
            }
        }
        let (c, n) = found?;
        let x = if n.x.abs() < 0.9 { Vec3::X } else { Vec3::Y };
        return Some(Frame::new(c, n, x));
    }
    None
}

/// Should this shape be wrapped onto the face? Text on any curved face, and anything with a
/// flat outline when the feature says `wrap`.
pub(crate) fn wraps(sh: &Shape, curved: bool, clause: bool) -> bool {
    curved && (clause || crate::text::is_text(sh))
}

/// The wrapped tool for one placement: the shape drawn flat in `fr` (z out of the face), from
/// `z0` up `len`, carried onto the face.
pub(crate) fn tool(sh: &Shape, profile: &Profile, geom: &FaceGeom, fr: &Frame, cutting: bool, name: &str, span: Span) -> R<Body> {
    let h = sh.h.filter(|h| *h > 0.0).ok_or_else(|| {
        Fail::D(
            Diag::error("E0663", if cutting { "how deep? a wrapped cut needs `depth:` (measured in from the face)" } else { "how tall? a wrapped shape needs `h:` (measured out from the face)" }, span)
                .fix(if cutting { "e.g. depth: 0.6" } else { "e.g. h: 0.8" }),
        )
    })?;
    let (z0, len) = if cutting { (-h, h + LIFT) } else {
        let sink = (0.5 * h).clamp(0.1, 1.0);
        (-sink, h + sink)
    };
    let names = if cutting { ExtrudeNames { feature: name, top: "opening", bottom: "floor" } } else { ExtrudeNames::new(name) };
    let kernel = |e: ploceus_kernel::KernelError| {
        let d = crate::part::with_fault(Diag::error("E0663", e.message.clone(), span), &e);
        Fail::D(match e.hint {
            Some(h) => d.fix(h),
            None => d,
        })
    };
    let flat = match &sh.kind {
        ShapeKind::Freeform(spec) => match spec.as_ref() {
            Spec::Text(t) => ploceus_kernel::text::solid(&t.outline, fr, z0, len, &names).map_err(kernel)?,
            _ => return Err(unwrappable(span)),
        },
        ShapeKind::Prism(_) | ShapeKind::Sized { .. } => ploceus_kernel::extrude(&fr.offset(ploceus_geom::v3(0.0, 0.0, z0)), profile, len, &names).map_err(kernel)?,
        _ => return Err(unwrappable(span)),
    };
    let Some(w) = geom.wrap(fr) else { return Ok(flat) };
    // How far the flat shape reaches from its point, against how far round the face goes.
    if let (Some((lo, hi)), Some((r, round))) = (flat.bounds(), geom.round_trip(fr)) {
        let wide = {
            let l0 = lo - fr.origin;
            let l1 = hi - fr.origin;
            let xs = [l0.dot(fr.x), l1.dot(fr.x)];
            (xs[0] - xs[1]).abs()
        };
        let limit = match geom {
            FaceGeom::Ball { .. } => round / 2.0,
            _ => round * 0.98,
        };
        if wide > limit {
            return Err(Fail::D(
                Diag::error("E0663", format!("`{name}` is {} mm across, but the face goes only {} mm round there: wrapped, it would lap over itself", trim((wide * 10.0).round() / 10.0), trim((limit * 10.0).round() / 10.0)), span)
                    .fix(match &sh.kind {
                        // Text scales with its size: the largest that goes round, a little under.
                        ShapeKind::Freeform(spec) if let Spec::Text(t) = spec.as_ref() => {
                            format!("make it smaller: `size: {}` goes round with room to spare; or put it on a larger face", trim(((t.size * limit / wide * 0.95) * 10.0).floor() / 10.0))
                        }
                        _ => format!("make it {} mm across or less, or put it on a larger face", trim((limit * 0.95 * 10.0).floor() / 10.0)),
                    }),
            ));
        }
        let inward = if cutting { h } else { 0.0 };
        let outward = if cutting { 0.0 } else { h };
        let concave = matches!(geom, FaceGeom::Round { convex: false, .. } | FaceGeom::Ball { convex: false, .. });
        // (A free-form face may bend either way under the feature: both count.)
        let free = matches!(geom, FaceGeom::Free { .. });
        if (!concave && inward >= r * 0.9) || ((concave || free) && outward >= r * 0.9) {
            return Err(Fail::D(Diag::error("E0663", format!("`{name}` goes {} mm in or out of a face curved round {} mm: too deep to follow it", trim(h), trim((r * 10.0).round() / 10.0)), span).fix("make it shallower")));
        }
    }
    if !matches!(geom, FaceGeom::Free { .. }) {
        let (body, _) = deform(&flat, &w, FIT_TOL).map_err(kernel)?;
        return Ok(body);
    }
    // A free-form face. Lengths are kept out from the placement point by the face's bend
    // there (round a surface of revolution, along its meridian): past about 70 degrees round
    // it the chart no longer holds. Projected onto a face that bends hard under it, the shape
    // can also fold over itself.
    let corners = |f: &Body| {
        f.bounds().map(|(lo, hi)| {
            [lo, hi, ploceus_geom::v3(lo.x, hi.y, lo.z), ploceus_geom::v3(hi.x, lo.y, hi.z), ploceus_geom::v3(lo.x, lo.y, hi.z), ploceus_geom::v3(hi.x, hi.y, lo.z)]
        })
    };
    let k = w.max_curvature();
    let attempt = |w: &Wrap| -> Result<Body, String> {
        let reach = corners(&flat).map_or(0.0, |cs| cs.iter().map(|p| w.charted_reach(*p - fr.origin)).fold(0.0, f64::max));
        if reach * k > 1.2 {
            return Err(format!("`{name}` reaches {} mm from its point, but the face bends round {} mm there: projected, it would not follow the face", trim((reach * 10.0).round() / 10.0), trim((1.0 / k * 10.0).round() / 10.0)));
        }
        match deform(&flat, w, FIT_TOL) {
            Ok((body, report)) if report.min_stretch > 0.05 => Ok(body),
            Ok(_) => Err(format!("`{name}` folds over itself projected onto this face: the face bends too hard under it")),
            // (Its fix, for a bend or pinch of the whole part, is not this one's.)
            Err(e) => Err(e.message),
        }
    };
    let msg = match attempt(&w) {
        Ok(body) => return Ok(body),
        Err(e) => e,
    };
    // The fix: the size (or reach) at which it does follow the face, tried here.
    let text = match &sh.kind {
        ShapeKind::Freeform(spec) if let Spec::Text(t) = spec.as_ref() => Some(t.size),
        _ => None,
    };
    let fix = (|| {
        let reach = corners(&flat).map_or(0.0, |cs| cs.iter().map(|p| w.charted_reach(*p - fr.origin)).fold(0.0, f64::max)).max(1e-9);
        let mut f = if reach * k > 1.2 { 1.2 / k / reach * 0.95 } else { 0.8 };
        for _ in 0..5 {
            // As written: a size to a tenth, a reach to a tenth of a mm.
            let (f2, said) = match text {
                Some(size) => {
                    let sz = ((size * f) * 10.0).floor() / 10.0;
                    (sz / size, format!("make it smaller: `size: {}` fits (built here to check); or put it where the face is gentler", trim(sz)))
                }
                None => {
                    let r = ((reach * f) * 10.0).floor() / 10.0;
                    (r / reach, format!("make it reach {} mm or less from its point (built here to check), or put it where the face is gentler", trim(r)))
                }
            };
            if f2 <= 0.05 {
                break;
            }
            if attempt(&w.clone().scaled(f2)).is_ok() {
                return Some(said);
            }
            f = f2 * 0.8;
        }
        None
    })();
    Err(Fail::D(Diag::error("E0663", msg, span).fix(fix.unwrap_or_else(|| "put it where the face bends more gently".to_string()))))
}

/// The wrapped shape joined straight to a whole cylinder or ball face it lies inside, without
/// a general boolean (`ploceus_kernel::deform::imprint_wrapped`): the tool is made from the face
/// in (a cut) or out (added), so its layer on the face lands exactly on the face's surface.
/// None when that does not apply; the boolean then does it.
/// Several copies (`at around(8)`) side by side: each is numbered as its tool was.
pub(crate) fn imprint(body: &Body, sh: &Shape, places: &[(Profile, FaceGeom, Frame)], cutting: bool, name: &str) -> Option<Body> {
    let multi = places.len() > 1;
    let mut tools = Vec::with_capacity(places.len());
    for (k, (profile, geom, fr)) in places.iter().enumerate() {
        let mut t = contact_tool(sh, profile, geom, fr, cutting, name)?;
        if multi {
            for face in &mut t.faces {
                face.tag.instance = k as u32 + 1;
            }
        }
        tools.push(t);
    }
    ploceus_kernel::deform::imprint_wrapped_all(body, &tools, cutting)
}

/// The wrapped tool from the face in (a cut) or out (added), for `imprint`.
fn contact_tool(sh: &Shape, profile: &Profile, geom: &FaceGeom, fr: &Frame, cutting: bool, name: &str) -> Option<Body> {
    match geom {
        FaceGeom::Round { slope, .. } if slope.abs() < 1e-12 => {}
        FaceGeom::Ball { major, .. } if *major == 0.0 => {}
        FaceGeom::Free { surface: Surface::Spline(_), .. } => {}
        _ => return None,
    }
    let h = sh.h.filter(|h| *h > 0.0)?;
    let (z0, len) = if cutting { (-h, h) } else { (0.0, h) };
    let names = if cutting { ExtrudeNames { feature: name, top: "opening", bottom: "floor" } } else { ExtrudeNames::new(name) };
    let flat = match &sh.kind {
        ShapeKind::Freeform(spec) => match spec.as_ref() {
            Spec::Text(t) => ploceus_kernel::text::solid(&t.outline, fr, z0, len, &names).ok()?,
            _ => return None,
        },
        ShapeKind::Prism(_) | ShapeKind::Sized { .. } => ploceus_kernel::extrude(&fr.offset(ploceus_geom::v3(0.0, 0.0, z0)), profile, len, &names).ok()?,
        _ => return None,
    };
    deform(&flat, &geom.wrap(fr)?, FIT_TOL).ok().map(|(t, _)| t)
}

fn unwrappable(span: Span) -> Fail {
    Fail::D(
        Diag::error("E0663", "only text and flat outlines (box, slot, polygon, spline outlines, plates) wrap onto a curved face", span)
            .fix("use text(…), polygon(…), slot(…) or box(…) with `wrap`; leave out `wrap` to place the shape straight"),
    )
}

/// Describe the wrap for the digest line.
pub(crate) fn describe(geom: &FaceGeom) -> &'static str {
    match geom {
        FaceGeom::Flat { .. } => "",
        FaceGeom::Round { slope, .. } if slope.abs() < 1e-9 => ", wrapped round the cylinder",
        FaceGeom::Round { .. } => ", wrapped round the cone",
        FaceGeom::Ball { major, .. } if *major == 0.0 => ", wrapped over the ball",
        FaceGeom::Ball { .. } => ", projected onto the ring",
        FaceGeom::Free { axis: Some(_), .. } => ", wrapped round the revolved free-form face",
        FaceGeom::Free { .. } => ", projected onto the free-form face",
    }
}
