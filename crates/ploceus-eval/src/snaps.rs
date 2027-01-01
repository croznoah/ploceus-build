//! Snap hooks (`snap_hook(w: 8, overlap: 0.8) on … toward +y`) as facts and checks:
//!
//! - a `snap hooks:` note per hook: where its arm, catch and holding face are in the world (for
//!   each copy), which way it bends, and how hard it is to put on and take off with how much it
//!   strains against what its material takes, from ploceus-sim's cantilever snap model (Bayer /
//!   Covestro: ε = 1.5·t·y/l², P = (b·t²/6)·E·ε/l, W = P·(μ + tan α)/(1 − μ·tan α)), with the
//!   arm's direction against the print's layers;
//! - W0586 when the arm strains past what its material takes once (it cracks going on);
//! - `check latched(lid.hooks, box)`: each copy's holding face has the other part right behind
//!   it (within 1 mm along the arm, over most of its catch), so the catch is engaged, not in the air or sunk in.
//!
//! A hook's geometry, in its own frame (see `freeform::SnapSpec`): the arm is x in [−t, 0]
//! (its front at 0, the hook toward +x), y across its width, z out of the face it stands on;
//! the holding face runs from (0, l − hold) to (overlap, l), facing back toward the root.

use ploceus_sim::material::Material;
use ploceus_geom::math::Math;
use crate::checks::pt;
use crate::{Ev, Model, PartModel};
use ploceus_geom::{Frame, Vec3, v3};
use ploceus_lang::Diag;
use ploceus_lang::ast::{Arg, File};
use ploceus_lang::units::trim;

/// How far behind the holding face the part it holds may be and still be latched, mm.
pub(crate) const LATCH_PLAY: f64 = 1.0;
/// The land at the hook's tip (as `freeform`).
const SNAP_LAND: f64 = 0.4;

/// A snap hook as built: read back from its feature line.
#[derive(Clone, Debug)]
pub(crate) struct Hook {
    pub w: f64,
    pub t: f64,
    pub l: f64,
    pub overlap: f64,
    pub lead: f64,
    pub release: f64,
}

impl Hook {
    /// From `snap_hook w8 arm 1.6x10 overlap 0.8 (1.9% strain), reaches 11.79 out, …`.
    pub(crate) fn parse(summary: &str) -> Option<Hook> {
        let rest = summary.strip_prefix("snap_hook w")?;
        let words: Vec<&str> = rest.split_whitespace().collect();
        let w = words.first()?.parse().ok()?;
        let arm = words.get(words.iter().position(|x| *x == "arm")? + 1)?;
        let (t, l) = arm.split_once('x')?;
        let (t, l): (f64, f64) = (t.parse().ok()?, l.parse().ok()?);
        let overlap: f64 = words.get(words.iter().position(|x| *x == "overlap")? + 1)?.parse().ok()?;
        let reach: f64 = words.get(words.iter().position(|x| *x == "reaches")? + 1)?.parse().ok()?;
        let release = match summary.find("pulls off by hand (") {
            Some(i) => summary[i + 19..].split_whitespace().next()?.parse().ok()?,
            None => 90.0,
        };
        // reach = l + land + overlap / tan(lead).
        let run = reach - l - SNAP_LAND;
        let lead = if run > 1e-6 { (overlap / run).datan().to_degrees().round() } else { 30.0 };
        Some(Hook { w, t, l, overlap, lead, release })
    }
    /// How far it is strained at its root as it goes on, near enough to tell two of a kind apart.
    pub(crate) fn strain(&self) -> f64 {
        1.5 * self.t * self.overlap / (self.l * self.l)
    }
    /// How far the holding face slopes down the arm (0 for a square one).
    fn hold(&self) -> f64 {
        if self.release >= 89.999 { 0.0 } else { self.overlap / self.release.to_radians().dtan() }
    }
}

/// A copy's frame as built: a mirrored copy keeps its placement frame's axes, but its hook
/// points the other way; found by where the hook's material is.
pub(crate) fn true_frame(body: Option<&ploceus_kernel::Body>, f: &Frame, h: &Hook) -> Frame {
    let Some(b) = body else { return *f };
    let probe = |fr: &Frame| crate::inside_body(b, fr.to_world(v3(-h.t * 0.5, 0.0, h.l * 0.5))) && crate::inside_body(b, fr.to_world(v3(h.overlap * 0.5, 0.0, h.l + 0.2)));
    if probe(f) {
        return *f;
    }
    let flipped = Frame { origin: f.origin, x: -f.x, y: -f.y, z: f.z };
    if probe(&flipped) { flipped } else { *f }
}

/// Of these copies of a hook the one that is nearest what it takes along its arm, as it was built, and where it is. (What is grown
/// against one changes how it bends, and round a hub some stand along the layers and some across.)
pub(crate) fn worst(body: Option<&ploceus_kernel::Body>, copies: &[crate::Inst], h: &Hook, takes: impl Fn(Vec3) -> f64) -> Option<(Hook, Frame)> {
    copies
        .iter()
        .map(|i| {
            let built = as_built(body, &i.frame, h);
            (built.strain() / takes(i.frame.z).max(1e-9), built, i.frame)
        })
        .reduce(|a, b| if b.0 > a.0 * (1.0 + 1e-9) { b } else { a })
        .map(|x| (x.1, x.2))
}

/// A hook as its arm bends in the body it ended up in: one of the same width, as thick and as long as an even arm that is
/// strained as much and takes as much to bend. What is grown against it, a rib down its back, a lip it runs through or a
/// slot cut in it are read off the body: by its section every so far along, bent by a push at its tip.
pub(crate) fn as_built(body: Option<&ploceus_kernel::Body>, f: &Frame, h: &Hook) -> Hook {
    let Some(b) = body else { return h.clone() };
    let f = true_frame(body, f, h);
    const FAR: f64 = 1000.0;
    const UP: usize = 56;
    const WIDE: usize = 12;
    let (dz, dy) = (h.l / UP as f64, h.w / WIDE as f64);
    // How far the tip goes, and how far it is strained at most, for one push.
    let mut even = (0.0, 0.0f64);
    let of = |i: f64, c: f64, arm: f64, so: &mut (f64, f64)| {
        so.0 += arm * arm / i * dz;
        so.1 = so.1.max(arm * c / i);
    };
    let mut so = (0.0, 0.0f64);
    let (mut held, mut plain) = ([false; 2], true);
    for k in 0..UP {
        let z = (k as f64 + 0.5) * dz;
        let arm = h.l - z;
        of(h.w * h.t.powi(3) / 12.0, 0.5 * h.t, arm, &mut even);
        let there = |y: f64| {
                let from = f.to_world(v3(-FAR, y, z));
                let mut at: Vec<f64> = ploceus_kernel::ray_hits(b, from, f.x).into_iter().map(|x| x.0 - FAR).collect();
                at.sort_by(f64::total_cmp);
                at.dedup_by(|a, b| (*a - *b).abs() < 1e-7);
                at.chunks(2).filter(|c| c.len() == 2).map(|c| (c[0], c[1])).find(|s| s.0 < -0.2 * h.t && s.1 > -0.8 * h.t)
        };
        let mut strips: Vec<(f64, f64)> = (0..WIDE).filter_map(|j| there((j as f64 + 0.5) * dy - 0.5 * h.w)).collect();
        plain &= strips.len() == WIDE && strips.iter().all(|s| (s.1 - s.0 - h.t).abs() < 0.03 * h.t);
        // What its edges are grown to bends with it, or holds it: as far to either side as it is wide.
        for (n, way) in [-1.0, 1.0].into_iter().enumerate() {
            if there(way * (0.5 * h.w + 0.02)).is_some() {
                held[n] = true;
                strips.extend((0..WIDE).map_while(|j| there(way * (0.5 * h.w + (j as f64 + 0.5) * dy))));
            }
        }
        let area: f64 = strips.iter().map(|s| s.1 - s.0).sum();
        if area <= 1e-9 {
            return h.clone();
        }
        let mid = strips.iter().map(|s| 0.5 * (s.1 * s.1 - s.0 * s.0)).sum::<f64>() / area;
        let i = dy * strips.iter().map(|s| ((s.1 - mid).powi(3) - (s.0 - mid).powi(3)) / 3.0).sum::<f64>();
        // (It bends away from what it catches, so its front is pulled and what is on its back pressed: Bayer, Snap-Fit Joints for
        // Plastics, has the surface that is pulled count. By a rib down its back it was strained three times what it is.)
        let c = strips.iter().map(|s| s.1 - mid).fold(0.0, f64::max);
        of(i, c, arm, &mut so);
    }
    let (goes, strained) = so;
    let (mut strain, mut force) = ((strained / goes) / (even.1 / even.0), even.0 / goes);
    // An arm held along an edge need not take what it is grown to along with it: bent across its width from there as well, it is
    // strained 1.5 t y / w² more, and between two such edges 12 t y / w², as a strip held at both ends.
    if plain && held != [false; 2] {
        let across = if held == [true; 2] { 8.0 } else { 1.0 };
        strain = strain.min(1.0 + across * (h.l / h.w).powi(2));
        force = force.min(1.0 + across * across * (h.l / h.w).powi(4));
    }
    if (strain - 1.0).abs() < 0.03 && (force - 1.0).abs() < 0.05 {
        return h.clone();
    }
    // (Strain goes by t / l², force by t³ / l³.)
    let slim = force.cbrt();
    Hook { t: h.t * slim * slim / strain, l: h.l * slim / strain, ..h.clone() }
}

fn r1(x: f64) -> String {
    trim((x * 10.0).round() / 10.0)
}
fn r2(x: f64) -> String {
    trim((x * 100.0).round() / 100.0)
}

/// A world direction in words: `+y`, or the vector when it is not along an axis.
fn dir_name(d: Vec3) -> String {
    for (a, n) in [(Vec3::X, "x"), (Vec3::Y, "y"), (Vec3::Z, "z")] {
        let c = d.dot(a);
        if c.abs() > 0.999 {
            return format!("{}{n}", if c > 0.0 { "+" } else { "-" });
        }
    }
    format!("({}, {}, {})", r2(d.x), r2(d.y), r2(d.z))
}

/// The direction the layers stack in for a part printed lying on `side` (`-z` by default).
fn print_up(side: &str) -> Vec3 {
    let s = if side == "flipped" { "+z" } else { side };
    let sign = if s.starts_with('+') { -1.0 } else { 1.0 };
    match s.trim_start_matches(['+', '-']) {
        "x" => Vec3::X * sign,
        "y" => Vec3::Y * sign,
        _ => Vec3::Z * sign,
    }
}

/// What a hook of `pm` is made of.
fn made_of(pm: &PartModel) -> Option<&'static Material> {
    crate::material::of(pm).map(|o| o.row)
}

/// ploceus-sim's cantilever snap for a hook of `m` whose layers (if it is printed) stack `up`.
fn sim(h: &Hook, frame: &Frame, m: &'static Material, up: Vec3) -> ploceus_sim::fasteners::SnapResult {
    let arm = ploceus_sim::fasteners::SnapArm {
        length: h.l,
        root_thickness: h.t,
        tip_thickness: h.t,
        width: h.w,
        undercut: h.overlap,
        insert_angle: h.lead,
        release_angle: h.release,
        friction: None,
        repeated: false,
    };
    let pf = m.printed(up);
    let along = frame.z;
    ploceus_sim::fasteners::snap_fit(&arm, &pf, along).expect("a built hook has positive sizes")
}

/// A copy of a snap hook that pulls off by hand (a sloped holding face), latched on another
/// part: it holds that part only up to its pull-off force.
pub(crate) struct Holding {
    /// The part it is on.
    pub part: usize,
    /// `part.feature[copy]`.
    pub name: String,
    /// The feature, whose faces are the hook.
    pub feature: String,
    /// The middle of its holding face.
    pub at: Vec3,
    /// The way the part it holds moves, against the hook, to come off.
    pub pull: Vec3,
    /// Its pull-off force, N.
    pub force: f64,
    pub release: f64,
}

/// The sloped snap hooks of made part `a` latched on `other`.
pub(crate) fn sloped_holds(ev: &Ev, model: &Model, a: usize, other: &ploceus_kernel::Body) -> Vec<Holding> {
    let pm = &ev.parts[a];
    let mut out = Vec::new();
    if pm.given {
        return out;
    }
    for f in pm.features.iter().filter(|f| f.status == crate::Status::Ok) {
        let Some(h) = Hook::parse(&f.summary) else { continue };
        if h.release >= 89.999 {
            continue;
        }
        let Some(fi) = pm.feats.iter().find(|x| x.name == f.name) else { continue };
        let Some(material) = made_of(pm) else { continue };
        let up = print_up(&crate::printing::side_for(pm, &model.loads, None).0);
        let n = fi.instances.len();
        for inst in &fi.instances {
            let fr = true_frame(pm.body.as_ref(), &inst.frame, &h);
            if !matches!(latch(&fr, &h, h.hold(), other), Latch::Engaged { .. }) {
                continue;
            }
            let Some(force) = sim(&h, &fr, material, up).release_force else { continue };
            let which = if n > 1 { format!("[{}]", inst.number) } else { String::new() };
            out.push(Holding {
                part: a,
                name: format!("{}.{}{which}", pm.name, f.name),
                feature: f.name.clone(),
                at: fr.to_world(v3(h.overlap * 0.5, 0.0, h.l - h.hold() * 0.5)),
                pull: fr.z,
                force,
                release: h.release,
            });
        }
    }
    out
}

/// The repeated-use strain allowed along the arm.
fn repeated(material: &Material, up: Vec3, along: Vec3) -> f64 {
    material.printed(up).strain_repeated_along(along)
}

/// Every snap hook of every made part: a note each, and W0586 for one that cracks going on.
pub(crate) fn facts(ev: &mut Ev, file: &File, model: &Model) -> Vec<crate::Note> {
    let mut notes: Vec<crate::Note> = Vec::new();
    let mut warns = Vec::new();
    for pm in ev.parts.iter().filter(|p| !p.given) {
        for f in pm.features.iter().filter(|f| f.status == crate::Status::Ok) {
            let Some(h) = Hook::parse(&f.summary) else { continue };
            let Some(fi) = pm.feats.iter().find(|x| x.name == f.name) else { continue };
            let Some(first) = fi.instances.first() else { continue };
            let Some(material) = made_of(pm) else { continue };
            let (mname, layered) = (material.name, material.grain == ploceus_sim::material::Grain::Layers);
            let side = crate::printing::side_for(pm, &model.loads, None).0;
            let up = print_up(&side);
            let (built, at) = worst(pm.body.as_ref(), &fi.instances, &h, |z| repeated(material, up, z)).unwrap_or_else(|| (h.clone(), first.frame));
            let fr = true_frame(pm.body.as_ref(), &at, &h);
            let r = sim(&built, &fr, material, up);
            let rep = repeated(material, up, fr.z);
            let across = layered && fr.z.dot(up).abs() > 0.7;
            let n = fi.instances.len();
            let copies = if n > 1 { format!(" x{n}") } else { String::new() };
            // Each copy: its root, and its holding face (where it sits and which way it faces).
            let hold = h.hold();
            let places: Vec<String> = fi
                .instances
                .iter()
                .take(4)
                .map(|i| {
                    let f = &true_frame(pm.body.as_ref(), &i.frame, &h);
                    let root = f.to_world(v3(-h.t / 2.0, 0.0, 0.0));
                    let a = f.to_world(v3(0.0, 0.0, h.l - hold));
                    let b = f.to_world(v3(h.overlap, 0.0, h.l));
                    let which = if n > 1 { format!("[{}] ", i.number) } else { String::new() };
                    format!("{which}root at {}, holding face from {} to {}", pt(root), pt(a), pt(b))
                })
                .collect();
            let more = if n > 4 { format!("; and {} more", n - 4) } else { String::new() };
            let face_dir = if hold > 0.0 { "slopes back toward the root" } else { "faces back toward the root" };
            let layers = if across { "the arm runs across the layers, the weak way" } else { "the arm runs along the layers" };
            let lies = if layered { format!("printed lying on its {side} side ({layers})") } else { crate::material::of(pm).map_or("", |o| o.made.word()).to_string() };
            let when = if across { ", with the arm across the layers" } else if layered { ", along the layers" } else { "" };
            let off = match r.release_force {
                Some(p) => format!("{} N to pull off", r1(p)),
                None => format!("does not pull off: it comes off only by pushing the hook back {} mm {}", r2(h.overlap), dir_name(-fr.x)),
            };
            notes.push(crate::Note::new("N0307", format!(
                "snap hooks: `{}.{}`{copies}: arm {} thick, {} wide, {} long out along {}, bending toward {} as it goes on; catch {} mm toward {}, its holding face {face_dir} ({}); {}{more}. {mname}, {lies}: {}% strain at the root (it takes {}% once, {}% over and over), {} N to bend it clear, {} N to push on (lead-in {} deg), {off} (ploceus-sim cantilever snap)",
                pm.name,
                f.name,
                r2(h.t),
                r2(h.w),
                r2(h.l),
                dir_name(fr.z),
                dir_name(-fr.x),
                r2(h.overlap),
                dir_name(fr.x),
                dir_name(-fr.z),
                places.join("; "),
                r2(r.strain * 100.0),
                r2(r.allowed_strain * 100.0),
                r2(rep * 100.0),
                r1(r.deflection_force),
                if r.insert_force.is_finite() { r1(r.insert_force) } else { "it jams: no force".into() },
                trim(h.lead),
            )));
            if r.strain > r.allowed_strain {
                let k = r.strain / r.allowed_strain;
                let need_l = ((h.l * k.sqrt() * 1.02) * 2.0).ceil() / 2.0;
                let need_t = ((h.t / k * 0.98) * 10.0).floor() / 10.0;
                let turn = if across {
                    let lie = if fr.z.z.abs() > 0.7 { if fr.x.x.abs() > 0.7 { "-y" } else { "-x" } } else { "-z" };
                    format!("print the part lying on a side so the arm runs along the layers (`part {} print: {lie} …`), or ", pm.name)
                } else {
                    String::new()
                };
                warns.push(
                    Diag::warning(
                        "W0586",
                        format!(
                            "the snap hook `{}.{}` strains {}% at its root going on, more than {mname} takes even once ({}%{when}): it cracks the first time it snaps in",
                            pm.name,
                            f.name,
                            r2(r.strain * 100.0),
                            r2(r.allowed_strain * 100.0)
                        ),
                        crate::feat_span(file, &pm.name, &f.name),
                    )
                    .path(format!("{}.{}", pm.name, f.name))
                    .fix(if (built.l, built.t) != (h.l, h.t) { format!("{turn}leave more of the arm free of what is grown against it") } else { format!("{turn}make the arm longer (`l: {}`), thinner (`t: {}`), or the catch shallower (`overlap: {}`)", trim(need_l), trim(need_t.max(0.4)), trim(((h.overlap / k * 0.98) * 100.0).floor() / 100.0)) }),
                );
            }
        }
    }
    ev.diags.extend(warns);
    notes
}

/// `check latched(lid.hooks, box)`: every copy of the hook has `box` right behind its holding
/// face (within `LATCH_PLAY`), over its catch, and is not sunk into it.
pub(crate) fn check_latched(ev: &Ev, args: &[Arg]) -> Result<(bool, String), String> {
    let pos: Vec<&ploceus_lang::ast::Expr> = args.iter().filter(|a| a.name.is_none()).map(|a| &a.value).collect();
    let onto = args.iter().find(|a| a.name.as_ref().is_some_and(|n| matches!(n.name.as_str(), "on" | "onto" | "in" | "to"))).map(|a| &a.value).or(pos.get(1).copied());
    let (Some(first), Some(second)) = (pos.first(), onto) else {
        return Err("`latched` takes the hook and what it holds: `latched(lid.hooks, box)`".into());
    };
    // `lid.hooks`, or one copy: `lid.hooks[2]`.
    let (pa, feat, copy) = ev.measure_target_copy(first)?;
    let Some(feat) = feat else {
        let hooks: Vec<String> = pa.features.iter().filter(|f| f.summary.starts_with("snap_hook")).map(|f| format!("`{}.{}`", pa.name, f.name)).collect();
        return Err(if hooks.is_empty() { format!("`latched` takes a snap hook feature, and `{}` has none (`hooks = add snap_hook(w: 8, overlap: 0.8) on … toward …`)", pa.name) } else { format!("name the hook: {}", hooks.join(", ")) });
    };
    let rep = pa.features.iter().find(|f| f.name == feat).ok_or_else(|| format!("`{}` has no feature `{feat}`", pa.name))?;
    if rep.status != crate::Status::Ok {
        let path = format!("{}.{feat}", pa.name);
        let code = ev.diags.iter().find(|d| d.severity == ploceus_lang::Severity::Error && d.path.as_deref() == Some(path.as_str())).map_or("see problems".to_string(), |d| format!("{} under problems", d.code));
        let why = if matches!(rep.status, crate::Status::Failed) { format!("failed to build ({code})") } else { "was not built".to_string() };
        return Err(format!("`{path}` {why}, so whether it latches is not checked: fix it first"));
    }
    let h = Hook::parse(&rep.summary).ok_or_else(|| format!("`{}.{feat}` is not a snap hook: `latched` checks a `snap_hook`", pa.name))?;
    // What it holds: a part, or a list of parts (each copy on one of them: a plate's hooks,
    // each holding its own bin).
    let others: Vec<&ploceus_lang::ast::Expr> = match &second.kind {
        ploceus_lang::ast::ExprKind::List(items) if !items.is_empty() => items.iter().collect(),
        _ => vec![second],
    };
    let mut pbs: Vec<(&crate::PartModel, &ploceus_kernel::Body)> = Vec::new();
    for e in others {
        let (pb, _) = ev.measure_target(e)?;
        if pb.name == pa.name {
            return Err("`latched` takes the hook, then the other part it holds onto".into());
        }
        let b = pb.body.as_ref().ok_or_else(|| format!("`{}` did not build", pb.name))?;
        pbs.push((pb, b));
    }
    let fi = pa.feats.iter().find(|x| x.name == feat).ok_or_else(|| format!("`{}.{feat}` did not build", pa.name))?;
    let mut bad: Vec<String> = Vec::new();
    let mut good: Vec<(f64, f64)> = Vec::new();
    let mut place: Vec<String> = Vec::new();
    let mut on: Vec<(u32, String)> = Vec::new();
    let hold = h.hold();
    let n = fi.instances.len();
    for inst in fi.instances.iter().filter(|i| copy.is_none_or(|k| i.number == k)) {
        let fr = true_frame(pa.body.as_ref(), &inst.frame, &h);
        // Against each part it may hold: the one it latches on, else the nearest miss (sunk
        // before in the air).
        let rank = |r: &Latch| match r {
            Latch::Engaged { .. } => (0, 0.0),
            Latch::Sunk { .. } => (1, 0.0),
            Latch::Free { nearest, .. } => (2, nearest.unwrap_or(f64::INFINITY)),
        };
        let (pb, b, r) = pbs.iter().map(|(pb, b)| (*pb, *b, latch(&fr, &h, hold, b))).min_by(|x, y| rank(&x.2).partial_cmp(&rank(&y.2)).unwrap_or(std::cmp::Ordering::Equal)).expect("one part at least");
        if !matches!(r, Latch::Engaged { .. }) && place.len() < 4 {
            // A name `pb` does not use yet, so the line can be added as it is.
            let name = |k: usize| {
                let base = if k == 1 { "window".to_string() } else { format!("window{k}") };
                if n > 1 { format!("{base}_{}", inst.number) } else { base }
            };
            let cut = (1..).map(name).find(|w| !pb.features.iter().any(|f| f.name == *w)).unwrap_or_default();
            let which = if n > 1 { format!(" copy [{}]", inst.number) } else { String::new() };
            place.push(where_it_catches(&fr, &h, b, &pb.name, which, &cut));
        }
        let which = if n > 1 { format!(" [{}]", inst.number) } else { String::new() };
        match r {
            Latch::Engaged { gap, over } => {
                good.push((gap, over));
                on.push((inst.number, pb.name.clone()));
            }
            Latch::Sunk { at, depth } => bad.push(format!("copy{which} sinks {} mm into `{}` near {}: the catch is inside it, not behind it", r2(depth), pb.name, pt(at))),
            Latch::Free { at, nearest } => bad.push(match nearest {
                Some(d) => format!("copy{which}: nothing of `{}` is within {} mm of its holding face toward the root at {} (the nearest is {} mm back): the catch is not engaged", pb.name, trim(LATCH_PLAY), pt(at), r2(d)),
                None => format!("copy{which}: nothing of `{}` is behind its holding face at {}: the catch is in the air", pb.name, pt(at)),
            }),
        }
    }
    let names: Vec<String> = pbs.iter().map(|(p, _)| format!("`{}`", p.name)).collect();
    let target = if names.len() == 1 { names[0].clone() } else { format!("any of {}", names.join(", ")) };
    let what = match copy {
        Some(k) => format!("`{}.{feat}[{k}]`", pa.name),
        None => format!("`{}.{feat}`{}", pa.name, if n > 1 { format!(" x{n}") } else { String::new() }),
    };
    if !bad.is_empty() {
        // Copies with nothing to hold (a plate with more hook places than parts on it) are
        // checked one at a time.
        let one = if copy.is_none() && n > 1 && !good.is_empty() { format!("; to check only the copies that hold something, name them: `latched({}.{feat}[{}], {})`", pa.name, on[0].0, on[0].1) } else { String::new() };
        let fix = format!("; the holding face must rest against the far side of a ledge or window edge of {target}: move the hook (or the ledge) so the ledge sits right behind it, between the catch and the root. Where it catches{}{one}", place.join(";"));
        return Ok((false, format!("{what} is not latched on {target}: {}{fix}", bad.join("; "))));
    }
    let gap = good.iter().map(|g| g.0).fold(0.0, f64::max);
    let over = good.iter().map(|g| g.1).fold(f64::INFINITY, f64::min);
    let first_fr = fi.instances.iter().find(|i| copy.is_none_or(|k| i.number == k)).map(|i| true_frame(pa.body.as_ref(), &i.frame, &h)).unwrap_or_else(|| true_frame(pa.body.as_ref(), &fi.instances[0].frame, &h));
    let off = if h.release >= 89.999 || made_of(pa).is_some_and(|m| sim(&h, &first_fr, m, first_fr.z).release_force.is_none()) { format!("it comes off only by pushing the hook back {} mm toward {}", r2(h.overlap), dir_name(-first_fr.x)) } else { format!("its {} deg holding face lets it pull off", trim(h.release)) };
    let held = if pbs.len() > 1 {
        let each: Vec<String> = on.iter().map(|(k, p)| format!("[{k}] on `{p}`")).collect();
        format!("{} ({})", target, each.join(", "))
    } else {
        target.clone()
    };
    let behind = if pbs.len() > 1 { "the part it holds".to_string() } else { target.clone() };
    Ok((true, format!("{what} latched on {held}: each holding face has {behind} {} behind it, toward the root, over {} mm of its {} mm catch; {off}", if gap < 0.01 { "right".to_string() } else { format!("{} mm", r2(gap)) }, r2(over), r2(h.overlap))))
}

enum Latch {
    Engaged { gap: f64, over: f64 },
    Sunk { at: Vec3, depth: f64 },
    Free { at: Vec3, nearest: Option<f64> },
}

/// One copy: rays from just off its holding face, back toward the root, into the other part.
fn latch(f: &Frame, h: &Hook, hold: f64, b: &ploceus_kernel::Body) -> Latch {
    // The holding face from (0, l − hold) to (overlap, l), in x and z.
    let (a, c) = (v3(0.0, 0.0, h.l - hold), v3(h.overlap, 0.0, h.l));
    // Pulled off, the hook moves along its arm toward the root: what stops it is there.
    let normal = v3(0.0, 0.0, -1.0);
    let nw = f.dir_to_world(normal);
    let mut gaps: Vec<Option<f64>> = Vec::new();
    let mut deepest: Option<(f64, Vec3)> = None;
    let xs = 5;
    let ys = 3;
    for i in 0..xs {
        let s = (i as f64 + 0.5) / xs as f64;
        for j in 0..ys {
            let y = (j as f64 / (ys - 1) as f64 - 0.5) * h.w * 0.8;
            let on = a + (c - a) * s + v3(0.0, y, 0.0);
            let p = f.to_world(on);
            // Sunk: just inside the hook, behind the face, is already inside the other part.
            let inner = f.to_world(on - normal * 0.05);
            if crate::inside_body(b, inner) {
                // How far the catch is in, sideways: back toward the arm to where it leaves.
                let xw = f.dir_to_world(v3(1.0, 0.0, 0.0));
                let back = ploceus_kernel::ray_hits(b, inner, -xw).into_iter().map(|(t, _)| t).filter(|t| *t > 1e-6).fold(f64::INFINITY, f64::min);
                let d = if back.is_finite() { back.min(h.overlap) } else { 0.05 };
                if deepest.is_none_or(|(x, _)| d > x) {
                    deepest = Some((d, p));
                }
                continue;
            }
            let o = p + nw * 1e-3;
            // Resting right on it (the ledge's face is the holding face's plane): touching,
            // not the far side of the ledge the ray would meet first from inside it.
            if crate::inside_body(b, o) {
                gaps.push(Some(0.0));
                continue;
            }
            let t = ploceus_kernel::ray_hits(b, o, nw).into_iter().map(|(t, _)| t).filter(|t| *t > 1e-6).fold(f64::INFINITY, f64::min);
            gaps.push(t.is_finite().then_some(t + 1e-3));
        }
    }
    let mid = f.to_world((a + c) * 0.5);
    if let Some((d, at)) = deepest
        && d > 0.02
    {
        return Latch::Sunk { at, depth: d };
    }
    // Engaged across the catch: of the five points across it, how far out the held ones reach.
    let mut over = 0.0;
    let mut worst: f64 = 0.0;
    for i in 0..xs {
        let col: Vec<Option<f64>> = (0..ys).filter_map(|j| gaps.get(i * ys + j).copied()).collect();
        if !col.is_empty() && col.iter().all(|g| g.is_some_and(|g| g <= LATCH_PLAY)) {
            over += h.overlap / xs as f64;
            worst = col.iter().map(|g| g.unwrap()).fold(worst, f64::max);
        }
    }
    // Most of the catch must bear on it: a corner grazing the ledge is not a latch.
    if over >= 0.5 * h.overlap - 1e-9 {
        return Latch::Engaged { gap: worst, over };
    }
    let nearest = gaps.iter().flatten().copied().fold(f64::INFINITY, f64::min);
    Latch::Free { at: mid, nearest: nearest.is_finite().then_some(nearest) }
}

/// Where the other part has to be for a hook to catch: its ledge right behind the holding face
/// (toward the root, out over the catch), and the opening the hook's head sits in past it, in
/// world coordinates, with a `cut` line that makes that opening (the hook square to the axes).
fn where_it_catches(f: &Frame, h: &Hook, b: &ploceus_kernel::Body, other: &str, which: String, cut: &str) -> String {
    let hold = h.hold();
    let reach = h.l + SNAP_LAND + h.overlap / h.lead.max(1.0).to_radians().dtan();
    let c = 0.2;
    // How far past the catch the other part's wall goes on, along the hook: the opening goes
    // through it.
    let xw = f.dir_to_world(Vec3::X);
    let start = f.to_world(v3(0.0, 0.0, (h.l + reach) * 0.5));
    let mut hits: Vec<f64> = ploceus_kernel::ray_hits(b, start, xw).into_iter().map(|(t, _)| t).filter(|t| *t > 1e-6).collect();
    hits.sort_by(f64::total_cmp);
    // The far side of the first wall met: its exit (the first hit when it starts inside one).
    let exit = if crate::inside_body(b, start) { hits.first() } else { hits.get(1) };
    let through = exit.copied().unwrap_or(h.overlap).clamp(h.overlap, h.overlap + 20.0);
    let world = |lo: Vec3, hi: Vec3| -> (Vec3, Vec3) {
        let mut out = (v3(f64::INFINITY, f64::INFINITY, f64::INFINITY), v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY));
        for k in 0..8 {
            let p = f.to_world(v3(if k & 1 == 0 { lo.x } else { hi.x }, if k & 2 == 0 { lo.y } else { hi.y }, if k & 4 == 0 { lo.z } else { hi.z }));
            out = (out.0.min(p), out.1.max(p));
        }
        out
    };
    let span = |(lo, hi): (Vec3, Vec3)| format!("x {}..{}, y {}..{}, z {}..{}", r2(lo.x), r2(hi.x), r2(lo.y), r2(hi.y), r2(lo.z), r2(hi.z));
    let ledge = world(v3(0.0, -h.w / 2.0, h.l - hold - 1.0), v3(h.overlap, h.w / 2.0, h.l - hold));
    // Its edge just behind the holding face (a little play, so the faces are not one plane).
    let open = world(v3(-c, -h.w / 2.0 - c, h.l - hold - 0.1), v3(through + c, h.w / 2.0 + c, reach + c));
    let square = [f.x, f.y, f.z].iter().all(|d| [Vec3::X, Vec3::Y, Vec3::Z].iter().any(|a| d.dot(*a).abs() > 1.0 - 1e-6));
    let line = if square {
        let (lo, hi) = open;
        let d = hi - lo;
        format!(
            ": `{cut} = cut box(x: {}, y: {}, z: {}) at {{x: {}, y: {}, z: {}}}` in `{other}`",
            r2(d.x),
            r2(d.y),
            r2(d.z),
            r2((lo.x + hi.x) / 2.0),
            r2((lo.y + hi.y) / 2.0),
            r2(lo.z)
        )
    } else {
        String::new()
    };
    format!("{which}: material of `{other}` right behind the holding face at {} (its face at the holding face), and room for the hook's head past it at {}{line}", span(ledge), span(open))
}
