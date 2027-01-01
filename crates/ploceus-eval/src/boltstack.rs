//! Nuts and washers on a bolt, said on its own line:
//! `hardware M10x70 hex bolt x1 at fork.hole nut: lock washer: both`.
//!
//! The nut goes on the far side of what the bolt passes through, on its washer; a washer under
//! the head moves the bolt out by its thickness. They are drawn, bought, and checked: whether
//! the bolt is long enough (and the length that is), whether there is room round the nut, and
//! whether it has something flat to pull against.

use crate::catalog;
use crate::hardware::{Line, Thing, head_seat, line, spans};
use crate::Ev;
use ploceus_geom::math::Math;
use ploceus_geom::{Frame, Vec3};
use ploceus_kernel::Body;
use ploceus_lang::Diag;
use ploceus_lang::ast::{Clause, Expr, ExprKind};
use ploceus_lang::diag::Span;
use ploceus_lang::units::trim;

/// The kinds of nut, as `nut:` names them, and the catalogue's words for each.
const NUTS: &[(&str, &str)] = &[
    ("lock", "lock nut"),
    ("lock_nut", "lock nut"),
    ("locknut", "lock nut"),
    ("nyloc", "lock nut"),
    ("nylock", "lock nut"),
    ("thin_lock", "thin lock nut"),
    ("plain", "hex nut"),
    ("hex", "hex nut"),
    ("hex_nut", "hex nut"),
    ("standard", "hex nut"),
    ("thin", "thin nut"),
    ("jam", "thin nut"),
    ("flange", "flange nut"),
    ("wing", "wing nut"),
    ("cap", "cap nut"),
    ("dome", "cap nut"),
    ("acorn", "cap nut"),
];
/// Standard bolt lengths, mm.
const LENGTHS: &[f64] = &[4.0, 5.0, 6.0, 8.0, 10.0, 12.0, 14.0, 16.0, 18.0, 20.0, 22.0, 25.0, 30.0, 35.0, 40.0, 45.0, 50.0, 55.0, 60.0, 65.0, 70.0, 75.0, 80.0, 90.0, 100.0, 110.0, 120.0, 130.0, 140.0, 150.0, 160.0, 180.0, 200.0];
/// The widest gap of air in the parts a bolt passes through (a fork's slot), mm, where the bolt
/// itself does not reach over a wider one.
const GAP: f64 = 25.0;

/// What a line asks for on its bolts.
pub(crate) struct Asked {
    nut: Option<&'static str>,
    under_head: bool,
    under_nut: bool,
    /// `large washer`, `small washer`, `washer`.
    washer: &'static str,
}

impl Asked {
    pub fn nut(&self) -> bool {
        self.nut.is_some()
    }
}

fn names(e: &Expr) -> Option<Vec<(String, Span)>> {
    match &e.kind {
        ExprKind::Name(n) => Some(vec![(n.clone(), e.span)]),
        ExprKind::Words(w) => Some(w.iter().map(|w| (w.clone(), e.span)).collect()),
        ExprKind::List(xs) => xs.iter().map(names).collect::<Option<Vec<_>>>().map(|v| v.concat()),
        _ => None,
    }
}

/// `nut:` and `washer:` on a hardware line, where they say what to put on the bolt (a `nut:`
/// that names a trap, `base.traps`, is not one of these).
pub(crate) fn asked(ev: &mut Ev, clauses: &[Clause]) -> Option<Asked> {
    let of = |k: &[&str]| clauses.iter().find(|c| k.contains(&c.kw.name.as_str()));
    let mut out = Asked { nut: None, under_head: false, under_nut: false, washer: "washer" };
    if let Some(e) = of(&["nut"]).and_then(|c| c.value.as_ref())
        && let ExprKind::Name(n) = &e.kind
        && !ev.parts.iter().any(|p| p.name == *n)
    {
        out.nut = NUTS.iter().find(|x| x.0 == *n).map(|x| x.1);
        if out.nut.is_none() {
            ev.diags.push(
                Diag::error("E0580", format!("`nut: {n}` is no kind of nut, and no part"), e.span)
                    .fix("`nut: hex`, `lock`, `thin`, `flange`, `wing` or `cap` puts one on the bolt's end; a nut in a pocket is named by its feature, `nut: base.traps`"),
            );
            return None;
        }
    }
    if let Some(c) = of(&["washer", "washers"]) {
        let bad = |ev: &mut Ev, what: String, span: Span| {
            ev.diags.push(Diag::error("E0580", what, span).fix("`washer: both` (under the head and the nut), `washer: nut` or `washer: head`; wide or narrow ones: `washer: [large, nut]`"));
        };
        let said = match &c.value {
            None => Vec::new(),
            Some(e) => match names(e) {
                Some(v) => v,
                None => {
                    bad(ev, "`washer:` says where the washers go".into(), e.span);
                    return None;
                }
            },
        };
        for (w, span) in said {
            match w.as_str() {
                "both" => (out.under_head, out.under_nut) = (true, true),
                "head" => out.under_head = true,
                "nut" => out.under_nut = true,
                "large" | "wide" | "penny" | "fender" => out.washer = "large washer",
                "small" | "narrow" => out.washer = "small washer",
                "plain" | "standard" => {}
                _ => {
                    bad(ev, format!("`washer: {w}` does not say where one goes"), span);
                    return None;
                }
            }
        }
        // Where is not said: under all there is.
        if !out.under_head && !out.under_nut {
            (out.under_head, out.under_nut) = (true, out.nut.is_some());
        }
        let trap = of(&["nut"]).is_some() && out.nut.is_none();
        if out.under_nut && out.nut.is_none() && !trap {
            bad(ev, "a washer under the nut, but no `nut:` on this line".into(), c.kw.span);
            return None;
        }
        // (A nut in a pocket pulls on the pocket's floor.)
        out.under_nut &= out.nut.is_some();
    }
    (out.nut.is_some() || out.under_head).then_some(out)
}

/// What was put on the bolts.
pub(crate) struct Put {
    /// How far a washer moves the head out.
    pub out: f64,
    /// In words, for the line's note.
    pub said: String,
    pub lines: Vec<Line>,
}

fn r1(x: f64) -> String {
    trim((x * 10.0 + x.signum() * 1e-7).round() / 10.0)
}

/// The material of `b` along `dir` through `o`, as distances from `o` (looked for from far
/// behind it, so `o` may lie in the material).
fn along(b: &Body, o: Vec3, dir: Vec3) -> Vec<(f64, f64)> {
    const FAR: f64 = 5000.0;
    spans(b, o - dir * FAR, dir).into_iter().map(|(a, z)| (a - FAR, z - FAR)).collect()
}

/// Put them on: `screws` as the line's holes give them, each bolt running along −z.
#[allow(clippy::too_many_arguments)]
pub(crate) fn put(ev: &mut Ev, a: &Asked, words: &[String], (d, len): (f64, f64), screws: &[(usize, String, Vec<Frame>)], count: u32, span: Span, relined: &dyn Fn(&str) -> String) -> Option<Put> {
    let what = words.join(" ");
    // The size as the line says it: `M10`, `1/4-20`.
    let size = words.iter().find(|w| w.contains(['x', 'X']) && w.contains(|c: char| c.is_ascii_digit())).map_or(format!("M{}", trim(d)), |w| w.split(['x', 'X']).next().unwrap_or(w).to_string());
    let own = ev.components.own_entries();
    let mut buy = |kind: &str| {
        let w: Vec<String> = std::iter::once(size.as_str()).chain(kind.split(' ')).map(str::to_string).collect();
        match catalog::find(&w, &own) {
            Ok(it) => Some((w, it)),
            Err(m) => {
                ev.diags.push(catalog::unknown(&w.join(" "), &m, span));
                None
            }
        }
    };
    let washer = if a.under_head || a.under_nut { Some(buy(a.washer)?) } else { None };
    let nut = match a.nut {
        Some(n) => Some(buy(n)?),
        None => None,
    };
    let wt = washer.as_ref().and_then(|w| w.1.value("t")).unwrap_or(0.0);
    let (out, on) = (if a.under_head { wt } else { 0.0 }, if a.under_nut { wt } else { 0.0 });
    let (mut heads, mut seats, mut nuts): (Vec<(String, Frame)>, Vec<(String, Frame)>, Vec<(String, Frame)>) = Default::default();
    let mut said = Vec::new();
    // How wide the nut is, and how high: a wing nut as wide as its wings.
    let across = nut.as_ref().map_or(0.0, |(_, n)| n.value("span").or(n.value("flange_d")).or(n.value("flats").map(|f| 1.1547 * f)).unwrap_or(1.8 * d));
    let high = nut.as_ref().map_or(0.0, |(_, n)| n.value("height").unwrap_or(0.8 * d));
    let pitch = nut.as_ref().and_then(|(_, n)| n.value("pitch")).unwrap_or(0.15 * d);
    let closed = a.nut == Some("cap nut");
    let mut worst: Option<(f64, f64, String)> = None;
    let mut told = (false, false);
    for (pi, feat, frames) in screws {
        for fr in frames {
            let dir = -fr.z;
            let pm = &ev.parts[*pi];
            let seat = head_seat(pm, feat, fr, d);
            heads.push((pm.name.clone(), Frame { origin: fr.origin + dir * seat, x: fr.x, y: fr.y, z: fr.z }));
            if nut.is_none() {
                continue;
            }
            // What its path goes through: the material round it, up to where something closes it.
            let floor = ev.parts.iter().filter_map(|q| q.body.as_ref()).flat_map(|b| along(b, fr.origin, dir)).map(|s| s.0).filter(|x| *x > -0.01).fold(f64::INFINITY, f64::min);
            let mut all: Vec<(f64, f64, usize)> = Vec::new();
            for (k, q) in ev.parts.iter().enumerate() {
                let Some(b) = &q.body else { continue };
                // (A wide clearance hole, an M12 in 14 mm: its wall is further out.)
                for r in [0.5 * d + 0.8, 0.64 * d] {
                    let before = all.len();
                    for side in [fr.x, fr.y, -fr.x, -fr.y] {
                        all.extend(along(b, fr.origin + side * r, dir).into_iter().filter(|s| s.0 < floor && s.1 > 0.05).map(|(x, z)| (x, z.min(floor), k)));
                    }
                    if all.len() > before || r >= 0.64 * d {
                        break;
                    }
                }
            }
            all.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.total_cmp(&y.1)));
            // The far side of each run of it that a nut could go behind.
            let mut ends: Vec<(f64, usize)> = Vec::new();
            for (x, z, k) in all {
                match ends.last_mut() {
                    Some(e) if x > e.0 + GAP && x >= seat + len - out => break,
                    Some(e) if x <= e.0 + on + high => {
                        if z > e.0 {
                            *e = (z, k);
                        }
                    }
                    _ => ends.push((z, k)),
                }
            }
            let tip = seat + len - out;
            // Its whole height on the thread, and a thread past it (a cap nut takes the end in).
            let need = |e: f64| e + on + high + if closed { 0.0 } else { pitch };
            let fits = |e: f64| tip >= need(e) - pitch - 0.05;
            let Some(&(end, k)) = ends.iter().rev().find(|e| fits(e.0)).or(ends.last()) else { continue };
            if !fits(end) && worst.as_ref().is_none_or(|w| need(end) - tip > w.0) {
                worst = Some((need(end) - tip, need(end) - seat + out, ev.parts[k].name.clone()));
            }
            let at = fr.origin + dir * end;
            let mut turned = Frame { origin: at, x: fr.x, y: dir.cross(fr.x), z: dir };
            let blocked = |o: Vec3, from: f64, to: f64| ev.parts.iter().find(|q| q.body.as_ref().is_some_and(|b| along(b, at + o, dir).iter().any(|s| s.1 > from + 0.05 && s.0 < to - 0.05))).map(|q| q.name.clone());
            // A plain hex nut in a pocket cut for it: a circle round its corners would run into the
            // pocket's flats, so it is tried as the hexagon it is, turned the way that fits.
            let flats = nut.as_ref().filter(|(_, n)| n.value("span").is_none() && n.value("flange_d").is_none()).and_then(|(_, n)| n.value("flats"));
            let sits = flats.is_some_and(|f| {
                let way = (0..24).map(|k| std::f64::consts::TAU / 6.0 * k as f64 / 24.0).find(|turn| {
                    (0..12).all(|i| {
                        let t = turn + std::f64::consts::TAU * i as f64 / 12.0;
                        let r = 0.98 * f * if i % 2 == 0 { 1.0 / 3f64.sqrt() } else { 0.5 };
                        blocked(turned.x * (r * t.dcos()) + turned.y * (r * t.dsin()), on, on + high).is_none()
                    })
                });
                if let Some(t) = way {
                    let x = turned.x * t.dcos() + turned.y * t.dsin();
                    turned = Frame { x, y: dir.cross(x), ..turned };
                }
                way.is_some()
            });
            let ring = |r: f64| (0..12).map(move |i| std::f64::consts::TAU * (i as f64 + 0.37) / 12.0).map(move |t| turned.x * (r * t.dcos()) + turned.y * (r * t.dsin()));
            // Room: nothing of any part where the nut and its washer go.
            let wide = washer.as_ref().filter(|_| on > 0.0).and_then(|w| w.1.value("od")).unwrap_or(0.0);
            let mut hit = None;
            for (r, from, to) in [(0.49 * wide, 0.0, on), (0.37 * wide, 0.0, on), (0.49 * across, on, on + high), (0.4 * across, on, on + high)] {
                if to - from < 0.1 || hit.is_some() || (sits && to > on + 1e-9) {
                    continue;
                }
                hit = ring(r).find_map(|o| blocked(o, from, to));
            }
            let bears = across.max(wide).min(if wide > 0.0 { wide } else { 1e9 });
            // Something flat under it: material right behind it, half way round at least.
            let held = ring(0.25 * (bears + d + 1.0)).filter(|o| ev.parts[k].body.as_ref().is_some_and(|b| along(b, at + *o, dir).iter().any(|s| s.0 < -0.3 && s.1 > -0.25))).count();
            let name = a.nut.unwrap_or("nut");
            let place = format!("({}, {}, {})", r1(at.x), r1(at.y), r1(at.z));
            if let Some(q) = hit.filter(|_| !told.0) {
                told.0 = true;
                ev.diags.push(
                    Diag::warning("W0584", format!("no room for the {name} on the {what} at `{}.{feat}`: it goes at {place}, {} mm across, and `{q}` is in its way there", ev.parts[*pi].name, r1(across.max(wide))), span)
                        .path(format!("{}.{feat}", ev.parts[*pi].name))
                        .fix(format!("make `{q}` clear it, or sink the nut in a pocket made for it: `cut hex({size} nut) on` that face, named in `nut:`")),
                );
            } else if held < 6 && !told.1 {
                told.1 = true;
                ev.diags.push(
                    Diag::warning("W0584", format!("the {name} on the {what} at `{}.{feat}` has nothing flat to pull against: at {place} `{}` is round or slopes, or the hole there is wider than the nut", ev.parts[*pi].name, ev.parts[k].name), span)
                        .path(format!("{}.{feat}", ev.parts[*pi].name))
                        .fix("give it a flat: a boss, or a shallow `cut cylinder(d: …, h: …)` round the hole's end; a large washer (`washer: [large, nut]`) spans a wide hole"),
                );
            }
            let part = ev.parts[k].name.clone();
            if on > 0.0 {
                seats.push((part.clone(), turned));
            }
            nuts.push((part.clone(), Frame { origin: at + dir * on, ..turned }));
            if said.is_empty() {
                said.push(format!("held by a {name}{} against `{part}`, {} mm from {}", if on > 0.0 { " and washer" } else { "" }, r1(end - seat), if seat > 0.0 { "the head's seat" } else { "the face it goes in at" }));
                let past = tip - end - on - high;
                if past > 0.05 {
                    said.push(format!("{} mm of the bolt past it", r1(past)));
                }
            }
        }
    }
    if let Some((short, need, part)) = worst {
        let name = a.nut.unwrap_or("nut");
        let l = LENGTHS.iter().copied().find(|l| *l >= need - 0.05).unwrap_or((need / 10.0).ceil() * 10.0);
        ev.diags.push(
            Diag::warning("W0685", format!("the {what} is {} mm too short for the {name} behind `{part}`: the parts, {}the nut and a thread past it take {} mm", r1(short), if washer.is_some() { "washers, " } else { "" }, r1(need)), span)
                .fix(format!("replace the line with `{}`", relined(&format!("{size}x{}", trim(l))))),
        );
    }
    let mut lines = Vec::new();
    let mut add = |(w, it): (Vec<String>, catalog::Item), placed: Vec<(String, Frame)>, n: u32, found: &str| {
        let th = Thing { item: Ok(it), screw: None, nut: None, insert: None };
        let mut l = line(&th, span, n, &w.join(" "), &Some(format!("on the {what}")));
        l.placed = placed;
        l.found = Some(found.to_string());
        lines.push(l);
    };
    if let Some(w) = washer {
        let n = count * (a.under_head as u32 + a.under_nut as u32);
        let under = [(a.under_head, "the head"), (a.under_nut, "the nut")].iter().filter(|x| x.0).map(|x| x.1).collect::<Vec<_>>().join(" and ");
        let mut placed = if a.under_head { heads } else { Vec::new() };
        placed.append(&mut seats);
        add(w, placed, n, &format!("under {under}"));
    }
    if let Some(n) = nut {
        add(n, nuts, count, "on the far side");
    }
    if out > 0.0 && a.nut.is_none() {
        said.push("a washer under the head".into());
    }
    Some(Put { out, said: said.join(", "), lines })
}
