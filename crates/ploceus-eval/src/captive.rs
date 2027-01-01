//! Captive nuts on a screw line: `hardware M3x16 socket x4 at lid.screws nut: base.traps`.
//!
//! Each screw is matched with the nut trap on its axis; the build says where the nut sits
//! along the screw, whether the screw reaches through it (and the length that does), whether
//! the trap is for that size, and whether tightening pulls the nut out of an open pocket.

use crate::mech::MechSpec;
use crate::value::{PartRef, Value};
use crate::{Ev, Fail, Model};
use ploceus_geom::{Frame, Vec3};
use ploceus_geom::math::Math;
use ploceus_lang::Diag;
use ploceus_lang::ast::Clause;
use ploceus_lang::diag::Span;
use ploceus_lang::units::trim;

/// Standard screw lengths (ISO 4762 preferred), mm.
const LENGTHS: &[f64] = &[4.0, 5.0, 6.0, 8.0, 10.0, 12.0, 14.0, 16.0, 18.0, 20.0, 25.0, 30.0, 35.0, 40.0, 45.0, 50.0, 55.0, 60.0, 65.0, 70.0, 80.0, 90.0, 100.0, 110.0, 120.0, 130.0, 140.0, 150.0, 160.0, 180.0, 200.0];

fn r1(x: f64) -> String {
    // An exact half (a nut's middle 8.35 below) rounds away from zero whatever the last bit
    // of the integration behind it.
    trim((x * 10.0 + x.signum() * 1e-7).round() / 10.0)
}

/// What [`check`] found: how many screws have their nut, the traps' names, whether a screw stops
/// short of passing through its nut, and where the nuts lie.
pub(crate) struct Found {
    pub matched: usize,
    pub traps: String,
    pub short: bool,
    pub nuts: Vec<(String, Frame)>,
}

/// A nut place: its centre on the screw's axis, its height, the trap's size and whether its
/// pocket is open toward `open` (world) with nothing over it.
struct NutAt {
    path: String,
    centre: Vec3,
    axis: Vec3,
    x: Vec3,
    height: f64,
    size: Option<String>,
    open: Option<Vec3>,
}

fn nut_places(ev: &Ev, part: usize, feat: &str, screw_d: f64) -> Vec<NutAt> {
    let pm = &ev.parts[part];
    let path = format!("{}.{feat}", pm.name);
    let (base, copy) = crate::value::split_copy(feat);
    let mut out = Vec::new();
    let recs: Vec<&crate::mech::MechRec> = pm.mechs.iter().filter(|r| r.feature == base).collect();
    if !recs.is_empty() {
        for (k, r) in recs.iter().enumerate() {
            if copy.is_some_and(|c| c as usize != k + 1) {
                continue;
            }
            if let MechSpec::NutTrap(n) = r.spec.as_ref() {
                let h = n.nh + n.c;
                let centre = r.frame.origin - r.frame.z * (n.roof.max(0.0) + h / 2.0);
                out.push(NutAt { path: path.clone(), centre, axis: r.frame.z, x: r.frame.x, height: n.nh, size: Some(n.size.clone()), open: (n.roof <= 0.0).then_some(r.frame.z) });
            }
        }
        return out;
    }
    // A plain hex pocket (`cut hex(M3 nut) on …`): the nut of the screw's size, lying against the
    // pocket's closed end, where the screw draws it.
    let nh = crate::catalog::nut_for(screw_d).map_or(0.8 * screw_d, |x| x.1);
    if let Some(f) = pm.feats.iter().find(|f| f.name == base) {
        for i in f.copies(copy) {
            let fr: Frame = i.frame;
            let boxed = i.extent.or_else(|| (f.instances.len() == 1).then(|| pm.features.iter().find(|r| r.name == base)?.extent).flatten());
            let (off, open) = pocket_seat(pm, &fr, boxed, screw_d).map_or((-nh / 2.0, Some(fr.z)), |(end, out)| (end + out * nh / 2.0, Some(fr.z * out)));
            out.push(NutAt { path: path.clone(), centre: fr.origin + fr.z * off, axis: fr.z, x: fr.x, height: nh, size: None, open });
        }
    }
    out
}

/// The closed end of a pocket along its frame's z (mm from its origin), and the way it is open
/// (1 along z, -1 against it). A pocket cut on a face runs into the part against z, one placed
/// freely runs along it, and either may be cut from inside the part outward: the solid says.
/// `None` when it is not square to x, y and z, or open at both ends or neither.
fn pocket_seat(pm: &crate::PartModel, fr: &Frame, boxed: Option<(Vec3, Vec3)>, screw_d: f64) -> Option<(f64, f64)> {
    let body = pm.body.as_ref()?;
    let (lo, hi) = boxed?;
    let z = fr.z;
    if [z.x, z.y, z.z].iter().filter(|c| c.abs() > 1e-6).count() != 1 {
        return None;
    }
    let (a, b) = ((lo - fr.origin).dot(z), (hi - fr.origin).dot(z));
    let (a, b) = (a.min(b), a.max(b));
    // Material beyond an end, beside the screw's own hole and within the pocket's width.
    let shut = |at: f64| {
        let solid = (0..8).filter(|&k| {
            let t = std::f64::consts::FRAC_PI_4 * k as f64 + 0.3;
            let p = fr.origin + z * at + (fr.x * t.dcos() + fr.y * t.dsin()) * (0.7 * screw_d);
            ploceus_kernel::ray_hits(body, p, z).iter().filter(|(t, _)| *t > 0.0).count() % 2 == 1
        });
        solid.count() >= 5
    };
    match (shut(a - 0.05), shut(b + 0.05)) {
        (true, false) => Some((a, 1.0)),
        (false, true) => Some((b, -1.0)),
        _ => None,
    }
}

/// Where the nuts in these traps lie, to draw them: their part, and the frame of each one's
/// underside (z along its axis).
pub(crate) fn nut_frames(ev: &Ev, traps: &[(usize, String)], d: f64) -> Vec<(String, Frame)> {
    let one = |(i, f): &(usize, String)| nut_places(ev, *i, f, d).into_iter().map(|n| (ev.parts[*i].name.clone(), Frame { origin: n.centre - n.axis * (n.height / 2.0), x: n.x, y: n.axis.cross(n.x), z: n.axis })).collect::<Vec<_>>();
    traps.iter().flat_map(one).collect()
}

/// Check a screw line's `nut:` clause against its screws. `screws`: each placed screw's entry
/// frame (the screw runs along −z), `d` and `len` its size.
#[allow(clippy::too_many_arguments)]
pub(crate) fn check(ev: &mut Ev, model: &mut Model, what: &str, d: f64, len: f64, clauses: &[Clause], screws: &[(usize, String, Vec<Frame>)], span: Span, relined: &dyn Fn(&str, Option<&str>) -> String) -> Option<Found> {
    let c = clauses.iter().find(|c| c.kw.name == "nut")?;
    let Some(e) = c.value.as_ref() else {
        ev.diags.push(Diag::error("E0580", "`nut:` says which nut is on the screw", c.kw.span).fix("a loose one on the far side is `nut: hex` or `nut: lock` (`washer: both` with washers); one that sits in a pocket is named by its trap, `nut: base.traps`"));
        return None;
    };
    let targets: Vec<(usize, String)> = match ev.eval(e, None, false) {
        Ok(Value::Feature(PartRef::Other(i), f)) | Ok(Value::Faces(PartRef::Other(i), f, _)) => vec![(i, f)],
        Ok(Value::List(items)) => items
            .into_iter()
            .filter_map(|v| match v {
                Value::Feature(PartRef::Other(i), f) | Value::Faces(PartRef::Other(i), f, _) => Some((i, f)),
                _ => None,
            })
            .collect(),
        Ok(v) => {
            ev.diags.push(Diag::error("E0580", format!("`nut:` names the nut traps the screws go into, like `base.traps`; got {}", v.describe()), e.span).fix("a loose one on the far side is `nut: hex` or `nut: lock`"));
            return None;
        }
        Err(Fail::D(dg)) => {
            // (`nut: M3` was told of as no kind of nut.)
            if !ev.diags.iter().any(|x| x.code == "E0580" && x.span == e.span) {
                ev.diags.push(dg);
            }
            return None;
        }
        Err(_) => return None,
    };
    check_traps(ev, model, what, d, len, &targets, screws, span, false, relined)
}

/// The nut traps on the axis of the screws, ahead of their heads, when no `nut:` is written:
/// a hex pocket (`cut hex(M4 nut)`, `nut_trap(…)`) in any part. Its feature and its part.
/// `reach(entry, side, dir, near)`: whether the screw gets to a nut whose near face is `near`
/// along its way (nothing closes its path, no wide gap of air on the way), so an unrelated trap
/// further along the same line is not taken for its nut.
pub(crate) fn traps_on_axis(ev: &Ev, d: f64, screws: &[(usize, String, Vec<Frame>)], reach: &dyn Fn(Vec3, Vec3, Vec3, f64) -> bool) -> Vec<(usize, String)> {
    let mut out: Vec<(usize, String)> = Vec::new();
    for (qi, q) in ev.parts.iter().enumerate() {
        let mut names: Vec<&str> = q.mechs.iter().filter(|r| matches!(r.spec.as_ref(), MechSpec::NutTrap(_))).map(|r| r.feature.as_str()).collect();
        names.extend(q.features.iter().filter(|f| f.summary.starts_with("hex") && f.summary.contains("nut")).map(|f| f.name.as_str()));
        names.dedup();
        for f in names {
            let on = nut_places(ev, qi, f, d).iter().any(|n| {
                screws.iter().flat_map(|s| &s.2).any(|fr| {
                    let dir = -fr.z;
                    let off = n.centre - fr.origin;
                    let at = off.dot(dir);
                    // Not a recess for the head on the face it enters by.
                    let head_recess = n.open.is_some_and(|o| o.dot(-dir) > 0.99) && at < n.height + 0.5;
                    (off - dir * at).length() < 0.5 && n.axis.dot(dir).abs() > 0.99 && at > 0.0 && !head_recess && reach(fr.origin, fr.x, dir, at - n.height / 2.0)
                })
            });
            if on && !out.iter().any(|(i, g)| *i == qi && g == f) {
                out.push((qi, f.to_string()));
            }
        }
    }
    out
}

/// The `nut:` check against the traps given (`auto`: found on the screws' axis, no `nut:`
/// written): only the screws with a trap on their axis are judged then.
#[allow(clippy::too_many_arguments)]
pub(crate) fn check_traps(ev: &mut Ev, model: &mut Model, what: &str, d: f64, len: f64, targets: &[(usize, String)], screws: &[(usize, String, Vec<Frame>)], span: Span, auto: bool, relined: &dyn Fn(&str, Option<&str>) -> String) -> Option<Found> {
    let nuts: Vec<NutAt> = targets.iter().flat_map(|(i, f)| nut_places(ev, *i, f, d)).collect();
    let trap_list = targets.iter().map(|(i, f)| format!("{}.{f}", ev.parts[*i].name)).collect::<Vec<_>>().join("`, `");
    let size = format!("M{}", trim(d));
    // How `nut:` names them: one trap, or a list.
    let nut_expr = match targets {
        [(i, f)] => format!("{}.{f}", ev.parts[*i].name),
        _ => format!("[{}]", targets.iter().map(|(i, f)| format!("{}.{f}", ev.parts[*i].name)).collect::<Vec<_>>().join(", ")),
    };
    if nuts.is_empty() {
        ev.diags.push(Diag::warning("W0685", format!("`{trap_list}` did not build or is not a nut trap, so the {what} nuts were not checked"), span).fix(format!("cut the traps with `cut nut_trap({size}, …)` or `cut hex({size} nut)`")));
        return None;
    }
    let mut lines: Vec<String> = Vec::new();
    let mut short: Option<(f64, f64, String)> = None;
    let (mut unmatched, mut behind) = (0usize, None);
    // The trap nearest to a screw that has none on its axis, and how far to the side.
    let mut beside: Option<(String, f64)> = None;
    let mut total = 0usize;
    for (pi, feat, frames) in screws {
        for fr in frames {
            total += 1;
            let dir = -fr.z;
            let Some(n) = nuts.iter().find(|n| {
                let off = n.centre - fr.origin;
                (off - dir * off.dot(dir)).length() < 0.5 && n.axis.dot(dir).abs() > 0.99 && off.dot(dir) > 0.0
            }) else {
                unmatched += 1;
                if nuts.iter().any(|n| {
                    let off = n.centre - fr.origin;
                    (off - dir * off.dot(dir)).length() < 0.5 && n.axis.dot(dir).abs() > 0.99
                }) {
                    behind = Some((format!("{}.{feat}", ev.parts[*pi].name), dir));
                }
                for n in nuts.iter().filter(|n| n.axis.dot(dir).abs() > 0.99) {
                    let off = n.centre - fr.origin;
                    let side = (off - dir * off.dot(dir)).length();
                    if side >= 0.5 && beside.as_ref().is_none_or(|b| side < b.1) {
                        beside = Some((n.path.clone(), side));
                    }
                }
                continue;
            };
            // (From under the head, where it is sunk in.)
            let seat = crate::hardware::head_seat(&ev.parts[*pi], feat, fr, d);
            let at = (n.centre - fr.origin).dot(dir);
            let far = at + n.height / 2.0 - seat;
            if len < far + 0.25 * d - 1e-9 {
                let need = LENGTHS.iter().copied().find(|l| *l >= far + 0.25 * d).unwrap_or(((far + 0.25 * d) / 10.0).ceil() * 10.0);
                if short.as_ref().is_none_or(|s| s.0 > len - far) {
                    short = Some((len - far, need, format!("{}.{feat}", ev.parts[*pi].name)));
                }
            }
            if let Some(sz) = &n.size
                // (A lock nut takes the same screw.)
                && !sz.split_whitespace().next().unwrap_or(sz).eq_ignore_ascii_case(&size)
            {
                ev.diags.push(Diag::warning("W0685", format!("the {what} screws go into `{}`, a trap for an {sz} nut", n.path), span).path(n.path.clone()).fix(format!("make the trap `nut_trap({size}, …)`")));
            }
            // Tightening draws the nut toward the head: an open pocket facing the head lets it out.
            if let Some(o) = n.open
                && o.dot(-dir) > 0.99
            {
                ev.diags.push(
                    Diag::warning("W0584", format!("the nut in `{}` sits in a pocket open toward the {what} screw's head: tightening pulls it out", n.path), span)
                        .path(n.path.clone())
                        .fix(format!("open the pocket on the far face from the head, or load the nut from the side under a roof: `nut_trap({size}, side_load: +x, roof: 1.6)`")),
                );
            }
            if lines.len() < 1 {
                let spare = len - far;
                let end = if spare >= 0.0 {
                    format!("the screw passes {} mm beyond it", r1(spare))
                } else if len < far - n.height {
                    format!("the screw ends {} mm before it reaches the nut", r1(far - n.height - len))
                } else {
                    format!("the screw ends {} mm short of the nut's far face", r1(-spare))
                };
                let sunk = if seat > 0.0 { format!(", the head's seat {} mm below it", r1(seat)) } else { String::new() };
                lines.push(format!("the nut's middle is {} mm below the hole's face{sunk} and {end}", r1(at)));
            }
        }
    }
    if let Some((path, dir)) = behind.filter(|_| !auto) {
        ev.diags.push(
            Diag::warning("W0685", format!("{unmatched} of {total} {what} screws go in the wrong way for `{trap_list}`: they are driven toward {} from `{path}`, and the nuts are behind their heads", crate::plan::dir_word(dir)), span)
                .path(path.clone())
                .fix(format!("place `{path}` on the face the heads sit against (`cut hole({size}) on <that face> at …`): the screw goes in there")),
        );
    } else if unmatched > 0 && !auto {
        ev.diags.push(
            Diag::warning("W0685", format!("{unmatched} of {total} {what} screws have no nut trap on their axis in `{trap_list}`{}", beside.map_or(String::new(), |(path, off)| format!(": the middle of `{path}` is {} mm to the side of it (a slot a nut slides into is `cut nut_trap({size}, side_load: +x)`, placed where the nut ends up)", trim((off * 10.0).round() / 10.0)))), span)
                .fix("put a trap under each screw, at the same points (`at` the same point set), or, where the nut goes on from behind (through a bought part, say), name a loose one: `nut: lock washer: nut`"),
        );
    }
    if let Some((spare, need, path)) = &short {
        let (dd, ll) = (trim(d), trim(*need));
        // (Both to a hundredth: "1 mm past, and should be 1 mm past" says nothing.)
        let r1 = |x: f64| trim(crate::mate::r2(x));
        ev.diags.push(
            Diag::warning("W0685", format!("the {what} screws at `{path}` do not pass through their nuts in `{trap_list}`{}: they end {}, and should stand {} mm out of it so the thread takes the nut's whole height", if auto { " (the nut trap on their axis)" } else { "" }, if *spare < 0.0 { format!("{} mm short of the nut's far face", r1(-spare)) } else { format!("{} mm past the nut's far face", r1(*spare)) }, r1(0.25 * d)), span)
                .path(path.clone())
                .fix(format!("use M{dd}x{ll}{}: replace the line with `{}`", if auto { ", and say which nut it goes into" } else { "" }, relined(&format!("M{dd}x{ll}"), auto.then_some(nut_expr.as_str())))),
        );
    }
    let matched = total - unmatched;
    if matched == 0 {
        return None;
    }
    let found = if auto { format!(" (on their axis; no `nut:` written, `nut: {nut_expr}` says so)") } else { String::new() };
    model.notes.push(crate::Note::new("N0201", format!("hardware: {what} screws into captive nuts in `{trap_list}`{found}: {}", lines.join("; "))));
    Some(Found { matched, traps: trap_list, short: short.is_some(), nuts: nut_frames(ev, targets, d) })
}
