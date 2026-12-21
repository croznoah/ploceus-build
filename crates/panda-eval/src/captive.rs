//! Captive nuts on a screw line: `hardware M3x16 socket x4 at lid.screws nut: base.traps`.
//!
//! Each screw is matched with the nut trap on its axis; the build says where the nut sits
//! along the screw, whether the screw reaches through it (and the length that does), whether
//! the trap is for that size, and whether tightening pulls the nut out of an open pocket.

use crate::mech::{MechSpec, NUTS};
use crate::value::{PartRef, Value};
use crate::{Ev, Fail, Model};
use panda_geom::{Frame, Vec3};
use panda_lang::Diag;
use panda_lang::ast::Clause;
use panda_lang::diag::Span;
use panda_lang::units::trim;

/// Standard screw lengths (ISO 4762 preferred), mm.
const LENGTHS: &[f64] = &[4.0, 5.0, 6.0, 8.0, 10.0, 12.0, 14.0, 16.0, 18.0, 20.0, 25.0, 30.0, 35.0, 40.0, 45.0, 50.0, 55.0, 60.0];

fn r1(x: f64) -> String {
    // An exact half (a nut's middle 8.35 below) rounds away from zero whatever the last bit
    // of the integration behind it.
    trim((x * 10.0 + x.signum() * 1e-7).round() / 10.0)
}

/// A nut place: its centre on the screw's axis, its height, the trap's size and whether its
/// pocket is open toward `open` (world) with nothing over it.
struct NutAt {
    path: String,
    centre: Vec3,
    axis: Vec3,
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
                out.push(NutAt { path: path.clone(), centre, axis: r.frame.z, height: n.nh, size: Some(n.size.clone()), open: (n.roof <= 0.0).then_some(r.frame.z) });
            }
        }
        return out;
    }
    // A plain hex pocket cut on a face (`cut hex(M3 nut) on …`): the nut of the screw's size.
    let nh = NUTS.iter().find(|(n, ..)| n.trim_start_matches('M').parse::<f64>().ok() == Some(screw_d)).map_or(0.8 * screw_d, |x| x.2);
    if let Some(f) = pm.feats.iter().find(|f| f.name == base) {
        for i in f.copies(copy) {
            let fr: Frame = i.frame;
            out.push(NutAt { path: path.clone(), centre: fr.origin - fr.z * (nh / 2.0), axis: fr.z, height: nh, size: None, open: Some(fr.z) });
        }
    }
    out
}

/// Check a screw line's `nut:` clause against its screws. `screws`: each placed screw's entry
/// frame (the screw runs along −z), `d` and `len` its size. Returns how many screws found
/// their nut and the traps' names (for the bill of materials and the screws' note).
#[allow(clippy::too_many_arguments)]
pub(crate) fn check(ev: &mut Ev, model: &mut Model, what: &str, d: f64, len: f64, clauses: &[Clause], screws: &[(usize, String, Vec<Frame>)], span: Span) -> Option<(usize, String)> {
    let c = clauses.iter().find(|c| c.kw.name == "nut")?;
    let Some(e) = c.value.as_ref() else {
        ev.diags.push(Diag::error("E0580", "`nut:` names the nut traps the screws go into", c.kw.span).fix("e.g. `nut: base.traps`"));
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
            ev.diags.push(Diag::error("E0580", format!("`nut:` names the nut traps the screws go into, like `base.traps`; got {}", v.describe()), e.span));
            return None;
        }
        Err(Fail::D(dg)) => {
            ev.diags.push(dg);
            return None;
        }
        Err(_) => return None,
    };
    let nuts: Vec<NutAt> = targets.iter().flat_map(|(i, f)| nut_places(ev, *i, f, d)).collect();
    let trap_list = targets.iter().map(|(i, f)| format!("{}.{f}", ev.parts[*i].name)).collect::<Vec<_>>().join("`, `");
    let size = format!("M{}", trim(d));
    if nuts.is_empty() {
        ev.diags.push(Diag::warning("W0685", format!("`{trap_list}` did not build or is not a nut trap, so the {what} nuts were not checked"), span).fix(format!("cut the traps with `cut nut_trap({size}, …)` or `cut hex({size} nut)`")));
        return None;
    }
    let mut lines: Vec<String> = Vec::new();
    let mut short: Option<(f64, f64, String)> = None;
    let mut unmatched = 0usize;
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
                continue;
            };
            let _ = pi;
            let at = (n.centre - fr.origin).dot(dir);
            let far = at + n.height / 2.0;
            if len < far + 0.25 * d - 1e-9 {
                let need = LENGTHS.iter().copied().find(|l| *l >= far + 0.25 * d).unwrap_or((far + d).ceil());
                if short.as_ref().is_none_or(|s| s.0 > len - far) {
                    short = Some((len - far, need, format!("{}.{feat}", ev.parts[*pi].name)));
                }
            }
            if let Some(sz) = &n.size
                && !sz.eq_ignore_ascii_case(&size)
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
                lines.push(format!("the nut's middle is {} mm below the hole's face and the screw passes {} mm beyond it", r1(at), r1(spare.max(0.0))));
            }
        }
    }
    if unmatched > 0 {
        ev.diags.push(
            Diag::warning("W0685", format!("{unmatched} of {total} {what} screws have no nut trap on their axis in `{trap_list}`"), span)
                .fix("put a trap under each screw, at the same points (`at` the same point set)"),
        );
    }
    if let Some((_, need, path)) = &short {
        let (dd, ll) = (trim(d), trim(*need));
        ev.diags.push(
            Diag::warning("W0685", format!("the {what} screws at `{path}` stop short of passing through their nuts in `{trap_list}`: the thread does not take the nut's whole height"), span)
                .path(path.clone())
                .fix(format!("use M{dd}x{ll} (`hardware M{dd}x{ll} …`)")),
        );
    }
    let matched = total - unmatched;
    if matched == 0 {
        return None;
    }
    model.notes.push(crate::Note::new("N0201", format!("hardware: {what} screws into captive nuts in `{trap_list}`: {}", lines.join("; "))));
    Some((matched, trap_list))
}
