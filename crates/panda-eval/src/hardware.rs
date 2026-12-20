//! Bought hardware (`hardware M3x14 countersunk x4 at lid.screws`) and the bill of materials.
//!
//! A hardware line is checked against the design: its count against the holes it goes in,
//! and a screw's length against the material along its path (how far it bites into the part
//! it holds, whether it bottoms out in a blind pilot hole, whether its tip comes out).

use crate::value::{PartRef, Value};
use crate::{Ev, Fail, Model};
use panda_geom::{Frame, Vec3};
use panda_kernel::{Body, ray_hits};
use panda_lang::Diag;
use panda_lang::ast::{File, Item};
use panda_lang::units::trim;

/// One line of the bill of materials.
#[derive(Clone, Debug)]
pub struct BomLine {
    pub count: u32,
    pub what: String,
    pub kind: BomKind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum BomKind {
    /// A part this design makes.
    Made,
    /// Bought hardware.
    Bought,
    /// A reference part: it exists already or is bought, and is not made here.
    Reference,
}

fn r1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

/// `M3x14` -> (3, 14).
fn screw_size(words: &[String]) -> Option<(f64, f64)> {
    words.iter().find_map(|w| {
        let w = w.strip_prefix('M').or_else(|| w.strip_prefix('m'))?;
        let (d, l) = w.split_once(['x', 'X'])?;
        Some((d.parse().ok()?, l.parse().ok()?))
    })
}

/// Material spans along a ray, from each body's entries and exits.
fn spans(b: &Body, o: Vec3, dir: Vec3) -> Vec<(f64, f64)> {
    let mut ts: Vec<f64> = ray_hits(b, o, dir).into_iter().map(|(t, _)| t).filter(|t| *t > 0.0).collect();
    ts.sort_by(|a, b| a.total_cmp(b));
    ts.dedup_by(|a, b| (*a - *b).abs() < 1e-7);
    ts.chunks(2).filter(|c| c.len() == 2).map(|c| (c[0], c[1])).collect()
}

pub(crate) fn check(ev: &mut Ev, file: &File, model: &mut Model) -> Vec<BomLine> {
    let bom = check_lines(ev, file, model);
    let mut lines = part_lines(ev);
    lines.extend(bom);
    lines
}

/// The `hardware` lines of a file, checked against the holes they go in.
pub(crate) fn check_lines(ev: &mut Ev, file: &File, model: &mut Model) -> Vec<BomLine> {
    let mut bom: Vec<BomLine> = Vec::new();
    for item in &file.items {
        let Item::Hardware { words, count, clauses, note, span } = item else { continue };
        let what = words.join(" ");
        bom.push(BomLine { count: *count, what: format!("{what}{}", note.as_ref().map(|n| format!(" ({n})")).unwrap_or_default()), kind: BomKind::Bought });
        let Some(at) = clauses.iter().find(|c| c.kw.name == "at").and_then(|c| c.value.as_ref()) else {
            model.notes.push(format!("hardware: {count}x {what} (not placed: add `at part.holes` to check it against the holes it goes in)"));
            continue;
        };
        let (pi, feat) = match ev.eval(at, None, false) {
            Ok(Value::Feature(PartRef::Other(i), f)) | Ok(Value::Faces(PartRef::Other(i), f, _)) => (i, f),
            Ok(v) => {
                ev.diags.push(Diag::error("E0580", format!("`at` names the holes the hardware goes in, like `lid.screws`; got {}", v.describe()), at.span));
                continue;
            }
            Err(Fail::D(d)) => {
                ev.diags.push(d);
                continue;
            }
            Err(_) => continue,
        };
        let pm = &ev.parts[pi];
        let path = format!("{}.{feat}", pm.name);
        // Screw holes know which way the screw runs; other features give their placements.
        let (base, copy) = crate::value::split_copy(&feat);
        let frames: Vec<Frame> = match pm.screws.iter().find(|s| s.0 == base) {
            // One copy of the holes: the screw path of that copy.
            Some(s) => match copy {
                Some(k) => s.3.get(k as usize - 1).copied().into_iter().collect(),
                None => s.3.clone(),
            },
            None => pm.feats.iter().find(|f| f.name == base).map(|f| f.copies(copy).map(|i| i.frame).collect()).unwrap_or_default(),
        };
        if frames.is_empty() {
            ev.diags.push(Diag::warning("W0580", format!("`{path}` did not build, so the {what} were not checked"), *span));
            continue;
        }
        let mut text = format!("hardware: {count}x {what} at `{path}`");
        if frames.len() as u32 != *count {
            ev.diags.push(
                Diag::warning("W0580", format!("{count}x {what}, but `{path}` has {} place{}", frames.len(), if frames.len() == 1 { "" } else { "s" }), *span)
                    .path(path.clone())
                    .fix("make the count match the holes (or the holes match the count)"),
            );
        }
        // Screws: what is along the path of the first one.
        if let Some((d, len)) = screw_size(words)
            && pm.screws.iter().any(|s| s.0 == feat)
        {
            let fr = frames[0];
            let dir = -fr.z;
            let countersunk = words.iter().any(|w| w.starts_with("countersunk") || w == "flat");
            let has_csk = pm.features.iter().any(|f| f.name == base && f.summary.contains("countersunk"))
                || pm.body.as_ref().is_some_and(|b| b.faces.iter().any(|f| f.tag.feature == base && f.tag.role == "countersink"));
            if countersunk && !has_csk {
                ev.diags.push(
                    Diag::warning("W0583", format!("the {what} screws are countersunk, but `{path}` is not a countersunk hole: the screw head will sit above the face"), *span)
                        .path(path.clone())
                        .fix("make the hole countersunk (`cut hole(M3 countersunk) …`), or use a socket-head or pan-head screw"),
                );
            }
            // Under the head: a counterbore's floor, or the face itself.
            let seat = pm
                .body
                .as_ref()
                .and_then(|b| {
                    b.faces.iter().enumerate().find(|(_, f)| f.tag.feature == feat && f.tag.role == "seat").map(|(i, _)| {
                        let (_, c) = panda_kernel::face_area_centroid(b, panda_kernel::FaceId(i as u32));
                        (c - fr.origin).dot(dir).max(0.0)
                    })
                })
                .unwrap_or(0.0);
            let start = fr.origin - dir * 0.01;
            let tip = seat + len + 0.01;
            let names: Vec<String> = ev.parts.iter().map(|p| p.name.clone()).collect();
            // Thread: material just inside the screw's outside; the hole's floor: on its axis.
            let mut bites: Vec<(String, f64)> = Vec::new();
            let mut floor: Option<(f64, String)> = None;
            let mut last_end: f64 = 0.0;
            for (k, q) in ev.parts.iter().enumerate() {
                let Some(b) = &q.body else { continue };
                let side = fr.x * (0.45 * d);
                let mut n = 0.0;
                for (a, z) in spans(b, start + side, dir) {
                    let (a, z) = (a.max(0.0), z.min(tip));
                    if z > a {
                        n += z - a;
                        last_end = last_end.max(z);
                    }
                }
                // Reference parts (like std.nema17()) often model threaded holes at the nominal
                // screw diameter `d`, so `0.45 * d` stays inside the air bore. Check just outside
                // `d` (`0.5 * d + 0.03`, matching `screws:`) when all 4 sides meet material.
                if n <= 1e-6 && q.reference && k != pi {
                    let mut all_hit = true;
                    let mut min_bite = f64::INFINITY;
                    let mut max_end = 0.0f64;
                    for s_i in 0..4 {
                        let a_rad = std::f64::consts::FRAC_PI_2 * s_i as f64 + 0.3;
                        let off = (fr.x * a_rad.cos() + fr.y * a_rad.sin()) * (0.5 * d + 0.03);
                        let mut sn = 0.0;
                        for (a, z) in spans(b, start + off, dir) {
                            let (a, z) = (a.max(0.0), z.min(tip));
                            if z > a {
                                sn += z - a;
                                max_end = max_end.max(z);
                            }
                        }
                        if sn <= 1e-6 {
                            all_hit = false;
                            break;
                        }
                        min_bite = min_bite.min(sn);
                    }
                    if all_hit && min_bite.is_finite() {
                        n = min_bite;
                        last_end = last_end.max(max_end);
                    }
                }
                if n > 1e-6 && k != pi {
                    bites.push((names[k].clone(), n));
                }
                if k != pi
                    && let Some(&(a, _)) = spans(b, start, dir).first()
                    && a < tip + 20.0
                    && floor.as_ref().is_none_or(|(f, _)| a < *f)
                {
                    floor = Some((a, names[k].clone()));
                }
            }
            let held = bites.iter().map(|(n, l)| format!("{} mm into `{n}`", trim(r1(*l)))).collect::<Vec<_>>().join(", ");
            text += &format!(
                ": {} mm long from {}; {}",
                trim(len),
                if countersunk && has_csk {
                    "the face (head sunk in)".to_string()
                } else if countersunk {
                    "the face (no countersink; head sits above)".to_string()
                } else if seat > 0.0 {
                    format!("the counterbore's floor {} mm down", trim(r1(seat)))
                } else {
                    "under the head".to_string()
                },
                if held.is_empty() { "bites into nothing in the design".to_string() } else { format!("thread {held}") }
            );
            if let Some((f, n)) = &floor
                && *f < tip - 0.01
            {
                ev.diags.push(
                    Diag::warning("W0581", format!("the {what} screws are {} mm too long: the hole in `{n}` ends {} mm below the head", trim(r1(tip - f)), trim(r1(f - seat))), *span)
                        .path(path.clone())
                        .fix(format!("use a {} mm screw, or make the hole in `{n}` deeper", (f - seat).floor().max(1.0))),
                );
            }
            // Into metal (a nut, an insert) a screw holds with its standard nut's height of
            // thread, about 0.8 of its diameter; the rule of twice the diameter is for plastic.
            let metal = |n: &str| {
                ev.parts.iter().find(|p| p.name == n).and_then(|p| p.material.as_deref()).and_then(crate::material::lookup).is_some_and(|m| m.density > 2.5)
            };
            let in_metal = bites.iter().any(|(n, l)| metal(n) && *l >= 0.6 * d);
            if !in_metal
                && let Some((n, l)) = bites.iter().filter(|(n, _)| !metal(n)).max_by(|a, b| a.1.total_cmp(&b.1))
                && *l < 2.0 * d - 1e-6
            {
                ev.diags.push(
                    Diag::warning("W0582", format!("the {what} screws bite only {} mm into `{n}`: in plastic a screw wants about twice its diameter ({} mm) of thread", trim(r1(*l)), trim(2.0 * d)), *span)
                        .path(path.clone())
                        .fix("use a longer screw, a deeper boss under the hole, a heat-set insert, or take it through and put a nut on the far side (a nut trap holds it: `cut hex(M3 nut) on …`)"),
                );
            }
            if bites.is_empty() && floor.is_none() && last_end > 0.0 && last_end < tip - 0.5 {
                text += &format!(", its tip {} mm out past the last material", trim(r1(tip - last_end)));
            }
        }
        model.notes.push(text);
    }
    bom
}

/// The parts, as lines of the bill of materials.
pub(crate) fn part_lines(ev: &Ev) -> Vec<BomLine> {
    let mut lines: Vec<BomLine> = Vec::new();
    for p in &ev.parts {
        if p.body.is_none() {
            continue;
        }
        if p.reference {
            lines.push(BomLine { count: 1, what: p.name.clone(), kind: BomKind::Reference });
        } else {
            let v = p.mass_props().map_or(0.0, |m| m.volume) / 1000.0;
            let what = match crate::material::mass_of(p) {
                Some((g, mat)) => format!("{} ({} g {mat}, {} cm³)", p.name, trim(r1(g)), trim(r1(v))),
                None => format!("{} ({} cm³ of {}, density unknown)", p.name, trim(r1(v)), p.material.clone().unwrap_or_default()),
            };
            lines.push(BomLine { count: 1, what, kind: BomKind::Made });
        }
    }
    lines
}

/// The bill of materials as one digest note.
pub(crate) fn note(lines: &[BomLine]) -> Option<String> {
    let group = |k: BomKind| lines.iter().filter(|l| l.kind == k).map(|l| if l.count > 1 { format!("{}x {}", l.count, l.what) } else { l.what.clone() }).collect::<Vec<_>>();
    let (made, bought, refs) = (group(BomKind::Made), group(BomKind::Bought), group(BomKind::Reference));
    if made.len() + bought.len() < 2 && refs.is_empty() {
        return None;
    }
    let mut s = format!("bill of materials: make {}", if made.is_empty() { "nothing".into() } else { made.join(", ") });
    if !bought.is_empty() {
        s += &format!("; buy {}", bought.join(", "));
    }
    if !refs.is_empty() {
        s += &format!("; not made here (reference) {}", refs.join(", "));
    }
    Some(s)
}
