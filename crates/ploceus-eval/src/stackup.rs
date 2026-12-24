//! Tolerance stack-up along a chain of parts: `check stackup(pcb, lid) >= 0.2`.
//!
//! The gap between the first part and the last, along the way they face each other, is a sum
//! of lengths, one per part in the chain of parts that rest on each other between them: the
//! first part from where it rests to its face nearest the last, each part between from one
//! contact to the next, the last from its contact to its face nearest the first. Each length
//! is as accurate as the part is made: a printed length is off by up to the printer's
//! tolerance (a quarter of the nozzle across layers, half a layer along them) plus the
//! material's shrink over the length; a bought part's by its drawing's tolerance (0.1 mm
//! assumed); and where the part says how exact that length is (`tolerance height(box) 0.05`, or
//! `general fine`), by that. The worst case adds them all; the statistical (RSS) case takes the square root of
//! the sum of squares (each tolerance taken as 3 standard deviations). `stackup` is the gap in
//! the worst case, `stackup_rss` the statistical one; both name every length and tolerance.
//!
//! The chain is found from the parts that touch along that direction (a board on posts of a
//! box, the box under its lid), or named in order: `stackup(pcb, box, lid)`.

use crate::plan::{Solid, dir_word, free_run};
use crate::{Ev, PartModel};
use crate::mate::Pose;
use ploceus_geom::Vec3;
use ploceus_lang::ast::{Arg, ExprKind};
use ploceus_lang::units::trim;

fn r2(x: f64) -> f64 {
    let v = (x * 100.0).round() / 100.0;
    if v == 0.0 { 0.0 } else { v }
}
fn r3(x: f64) -> f64 {
    let v = (x * 1000.0).round() / 1000.0;
    if v == 0.0 { 0.0 } else { v }
}

/// How much a printed material shrinks as it cools, as a share of the length.
fn shrink(material: &str) -> (f64, &'static str) {
    let m = material.to_ascii_lowercase();
    let pick = |k: &str| m.contains(k);
    if pick("cf") || pick("carbon") {
        (0.002, "CF blend")
    } else if pick("abs") {
        (0.007, "ABS")
    } else if pick("asa") {
        (0.005, "ASA")
    } else if pick("nylon") || pick("pa") {
        (0.015, "nylon")
    } else if pick("petg") || pick("pet") {
        (0.004, "PETG")
    } else if pick("tpu") || pick("tpe") {
        (0.005, "TPU")
    } else if pick("pc") || pick("polycarbonate") {
        (0.006, "PC")
    } else {
        (0.003, "PLA")
    }
}

/// One length of the chain: its part, its signed length along the gap's direction (what it
/// adds to the gap), its tolerance, and from what to what it runs.
struct Term {
    part: String,
    signed: f64,
    tol: f64,
    from: String,
    to: String,
    how: String,
}

/// The tolerance of a length `len` of part `pm` along `n` (± mm), and how it was made up.
fn tolerance(pm: &PartModel, len: f64, n: Vec3, base: Option<f64>) -> (f64, String) {
    let pr = crate::printer::current();
    if pm.reference || pm.fixed {
        let t = base.unwrap_or(0.1);
        return (t, format!("±{} bought", trim(r3(t))));
    }
    use crate::precision::General;
    if let Some(o) = crate::material::of(pm).filter(|o| o.made != crate::material::Made::Printed) {
        // ISO 2768-1: medium (m) for cut metal, coarse (c) for a casting.
        let class = if o.made == crate::material::Made::Cast { General::Coarse } else { General::Medium };
        let t = base.unwrap_or(class.at(len));
        return (t, if base.is_some() { format!("±{} {}", trim(r3(t)), o.made.word()) } else { format!("±{} {} (ISO 2768-{})", trim(r3(t)), o.made.word(), class.letter()) });
    }
    // Along the layers or across them: the way the part lies on the bed.
    let side = crate::printing::side_for(pm, &crate::printing::loads(), None).0.trim_start_matches(['-', '+']).to_string();
    let up = match side.as_str() {
        "x" => Vec3::X,
        "y" => Vec3::Y,
        _ => Vec3::Z,
    };
    let material = crate::printing::material_of(pm, &pr);
    let (k, mname) = shrink(&material);
    let (b, along) = if n.dot(up).abs() > 0.7 { (base.unwrap_or(pr.layer / 2.0), "half a layer") } else { (base.unwrap_or(pr.nozzle / 4.0), "a quarter nozzle") };
    let t = b + k * len.abs();
    (t, format!("±{} printed ({} {along} + {}% {mname} shrink)", trim(r3(t)), trim(r3(b)), trim(r2(k * 100.0))))
}

/// How far off a printed length is, plus or minus mm.
pub(crate) fn printed(pm: &PartModel, len: f64, n: Vec3) -> f64 {
    tolerance(pm, len, n, None).0
}

/// Where `a` touches `b` going along `d` (a contact within 0.06 mm): a point at the contact,
/// and the features that meet.
fn touch(a: &Solid, b: &Solid, d: Vec3) -> Option<(Vec3, String, String)> {
    let s = free_run(a, &Pose::at(a.centre), &[b], d);
    if s.t > 0.06 {
        return None;
    }
    let (f, p) = s.what?;
    Some((p, s.own.unwrap_or_else(|| a.name.clone()), f))
}

/// Where a ray from just short of `p` along `d` first meets the exact surface of `body`.
fn exact_hit(body: &ploceus_kernel::Body, p: Vec3, d: Vec3) -> Option<Vec3> {
    let o = p - d * 0.1;
    ploceus_kernel::ray_hits(body, o, d).first().filter(|h| h.0 < 0.5).map(|h| o + d * h.0)
}

/// `stackup(a, …, b)`: the gap from `a` to `b` in the worst case (or statistically, `rss`),
/// and the text that says how it adds up.
pub(crate) fn measure(ev: &Ev, args: &[Arg], rss: bool) -> Result<(f64, String), String> {
    let names: Vec<String> = args
        .iter()
        .filter(|a| a.name.is_none())
        .map(|a| match &a.value.kind {
            ExprKind::Name(n) => Ok(n.clone()),
            _ => Err("`stackup` takes parts: `stackup(pcb, lid)`, or the chain between them: `stackup(pcb, box, lid)`".to_string()),
        })
        .collect::<Result<_, _>>()?;
    if names.len() < 2 {
        return Err("`stackup` takes the two parts the gap is between: `stackup(pcb, lid)`".into());
    }
    let idx = |n: &str| ev.part_index.get(n).copied().filter(|&i| i < ev.parts.len()).ok_or_else(|| format!("no part `{n}` (write the check below the parts)"));
    let given: Vec<usize> = names.iter().map(|n| idx(n)).collect::<Result<_, _>>()?;
    let base = match args.iter().find(|a| a.name.as_ref().is_some_and(|n| n.name == "tolerance")) {
        Some(a) => match ev.eval(&a.value, None, false) {
            Ok(crate::value::Value::Num(v, _)) if v >= 0.0 => Some(v),
            _ => return Err("`tolerance` is a length, like `tolerance: 0.15`".into()),
        },
        None => None,
    };
    let along = match args.iter().find(|a| a.name.as_ref().is_some_and(|n| n.name == "along")) {
        Some(a) => match ev.eval(&a.value, None, false) {
            Ok(crate::value::Value::Dir(d)) => {
                let s = if d.starts_with('-') { -1.0 } else { 1.0 };
                Some(match d.trim_start_matches(['+', '-']) {
                    "x" => Vec3::X * s,
                    "y" => Vec3::Y * s,
                    _ => Vec3::Z * s,
                })
            }
            _ => return Err("`along` is a direction, like `along: +z`".into()),
        },
        None => None,
    };
    let solids: Vec<Option<Solid>> = ev.parts.iter().map(Solid::new).collect();
    let solid = |i: usize| solids[i].as_ref().ok_or_else(|| format!("`{}` did not build", ev.parts[i].name));
    let (a, b) = (given[0], *given.last().unwrap());
    let (sa, sb) = (solid(a)?, solid(b)?);
    // The way the gap runs: the way `a` meets `b` soonest.
    let dirs: Vec<Vec3> = match along {
        Some(d) => vec![d],
        None => vec![Vec3::Z, -Vec3::Z, Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y],
    };
    let mut best: Option<(Vec3, crate::plan::Stop)> = None;
    for d in dirs {
        let s = free_run(sa, &Pose::at(sa.centre), &[sb], d);
        if s.t.is_finite() && best.as_ref().is_none_or(|b| s.t < b.1.t) {
            best = Some((d, s));
        }
    }
    let (n, gap) = best.ok_or_else(|| format!("`{}` never meets `{}` going straight {}: there is no gap between them to stack up", names[0], names.last().unwrap(), along.map_or("along x, y or z".to_string(), |d| format!("along {}", dir_word(d)))))?;
    let (bfeat, bpt) = gap.what.clone().ok_or("no point found where they come closest")?;
    let afeat = gap.own.clone().unwrap_or_else(|| names[0].clone());
    // Measured on the exact surfaces where the meshes say they come closest.
    let pa = bpt - n * gap.t;
    let (h_a, h_b) = match (ev.parts[a].body.as_ref(), ev.parts[b].body.as_ref()) {
        (Some(ba), Some(bb)) => {
            let ea = exact_hit(ba, pa + n * 0.1, -n).map(|q| q.dot(n));
            let eb = ploceus_kernel::ray_hits(bb, pa - n * 0.05, n).first().map(|h| (pa - n * 0.05 + n * h.0).dot(n));
            match (ea, eb) {
                (Some(x), Some(y)) if ((y - x) - gap.t).abs() < 0.1 => (x, y),
                _ => (pa.dot(n), bpt.dot(n)),
            }
        }
        _ => (pa.dot(n), bpt.dot(n)),
    };
    // The chain from `a` to `b` through parts that touch along ±n.
    let chain: Vec<usize> = if given.len() > 2 {
        given.clone()
    } else {
        let mut prev: Vec<Option<usize>> = vec![None; ev.parts.len()];
        let mut seen = vec![false; ev.parts.len()];
        seen[a] = true;
        let mut queue = std::collections::VecDeque::from([a]);
        while let Some(i) = queue.pop_front() {
            if i == b {
                break;
            }
            let Some(si) = solids[i].as_ref() else { continue };
            for j in 0..ev.parts.len() {
                if seen[j] || j == i {
                    continue;
                }
                let Some(sj) = solids[j].as_ref() else { continue };
                // Boxes must meet (touching) first.
                if (0..3).any(|k| si.lo[k] > sj.hi[k] + 0.1 || sj.lo[k] > si.hi[k] + 0.1) {
                    continue;
                }
                if touch(si, sj, n).is_some() || touch(si, sj, -n).is_some() {
                    seen[j] = true;
                    prev[j] = Some(i);
                    queue.push_back(j);
                }
            }
        }
        if !seen[b] {
            return Err(format!(
                "`{}` and `{}` are {} mm apart along {}, but they do not rest on each other through parts that touch along it, so there is no chain to stack up: name it in order, `stackup({}, <the part between>, {})`, or mate them so they touch",
                names[0], names[1], trim(r2(h_b - h_a)), dir_word(n), names[0], names[1]
            ));
        }
        let mut c = vec![b];
        while let Some(p) = prev[*c.last().unwrap()] {
            c.push(p);
        }
        c.reverse();
        c
    };
    // Contacts between neighbours: where along n they touch.
    let mut contacts: Vec<(f64, String, String)> = Vec::new();
    for w in chain.windows(2) {
        let (p, q) = (solid(w[0])?, solid(w[1])?);
        let (c, d) = match touch(p, q, n) {
            Some(c) => (c, n),
            None => (touch(p, q, -n).ok_or_else(|| format!("`{}` and `{}` do not touch along {}: a stack-up runs through parts that rest on each other", ev.parts[w[0]].name, ev.parts[w[1]].name, dir_word(n)))?, -n),
        };
        // The contact's height on the exact surface of the part it rests against.
        let h = ev.parts[w[1]].body.as_ref().and_then(|b| exact_hit(b, c.0, d)).map_or(c.0.dot(n), |x| x.dot(n));
        contacts.push((h, c.1, c.2));
    }
    // The lengths: the first part from its face nearest `b` back to its contact, each part
    // between from contact to contact, the last from its contact to its face nearest `a`.
    let mut terms: Vec<Term> = Vec::new();
    let k = chain.len();
    for (ci, &i) in chain.iter().enumerate() {
        let pm = &ev.parts[i];
        let (from_h, from, to_h, to) = if ci == 0 {
            let (h, mine, _) = &contacts[0];
            (*h, format!("its contact `{mine}`"), h_a, format!("`{afeat}`"))
        } else if ci == k - 1 {
            let (h, _, theirs) = &contacts[k - 2];
            // The contact named from this part's side.
            let _ = theirs;
            (*h, "its contact".to_string(), h_b, format!("`{bfeat}`"))
        } else {
            let (h0, _, _) = &contacts[ci - 1];
            let (h1, _, _) = &contacts[ci];
            (*h0, "one contact".to_string(), *h1, "the next".to_string())
        };
        // What the length adds to the gap: from `a`'s side the gap closes as `a` grows.
        let len = to_h - from_h;
        let mut signed = if ci == 0 { -len } else { len };
        // A length of nothing (its contact is the face the gap is to: a flat lid on a rim)
        // is one face, not a size, so it adds no tolerance.
        let (tol, how) = if len.abs() < 1e-3 {
            (0.0, "the same face, no size to be off".to_string())
        } else if let Some((lo, hi, how)) = crate::precision::along(ev, pm, from_h, to_h, n) {
            // Its own line, or class: about the middle of what that allows.
            signed += (lo + hi) / 2.0 * signed.signum();
            ((hi - lo) / 2.0, how)
        } else {
            tolerance(pm, len, n, base)
        };
        terms.push(Term { part: pm.name.clone(), signed, tol, from, to, how });
    }
    let nominal: f64 = terms.iter().map(|t| t.signed).sum();
    let worst: f64 = terms.iter().map(|t| t.tol).sum();
    let stat: f64 = terms.iter().map(|t| t.tol * t.tol).sum::<f64>().sqrt();
    let value = if rss { nominal - stat } else { nominal - worst };
    let list: Vec<String> = terms
        .iter()
        .map(|t| format!("`{}` {} mm ({} to {}, {})", t.part, trim(r3(t.signed)), t.from, t.to, t.how))
        .collect();
    let detail = format!(
        " ({}; nominal {} mm along {}, ±{} worst case, ±{} statistical (RSS, 3 sigma): {} to {} mm worst case, {} to {} mm statistically; through {})",
        if rss { "statistical" } else { "worst case" },
        trim(r3(nominal)),
        dir_word(n),
        trim(r3(worst)),
        trim(r3(stat)),
        trim(r3(nominal - worst)),
        trim(r3(nominal + worst)),
        trim(r3(nominal - stat)),
        trim(r3(nominal + stat)),
        list.join("; ")
    );
    Ok((value, detail))
}
