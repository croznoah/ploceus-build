//! Randomized booleans: every result must be a valid closed solid whose volume obeys
//! vol(A ∪ B) + vol(A ∩ B) = vol(A) + vol(B) and vol(A − B) = vol(A) − vol(A ∩ B).
//!
//! Positions and sizes snap to a coarse grid so coplanar faces, coaxial cylinders and
//! touching boundaries come up often: those are the cases that break booleans.
//! Cases the kernel refuses (no closed-form intersection) are counted, never failures.
//!
//! `PLOCEUS_FUZZ=N` runs N cases (default 300).

use ploceus_geom::{Frame, Vec3, v3};
use ploceus_kernel::*;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn int(&mut self, lo: i64, hi: i64) -> i64 {
        lo + (self.next() % (hi - lo + 1) as u64) as i64
    }
    fn pick<T: Copy>(&mut self, xs: &[T]) -> T {
        xs[(self.next() % xs.len() as u64) as usize]
    }
}

#[derive(Debug, Clone, Copy)]
enum Shape {
    Block {
        at: Vec3,
        w: f64,
        d: f64,
        h: f64,
    },
    Cyl {
        at: Vec3,
        r: f64,
        h: f64,
    },
    Rounded {
        at: Vec3,
        w: f64,
        d: f64,
        h: f64,
        r: f64,
    },
    Slot {
        at: Vec3,
        l: f64,
        w: f64,
        h: f64,
    },
    /// A cylinder lying along x or y: crosses the upright ones.
    Lying {
        at: Vec3,
        r: f64,
        l: f64,
        along_y: bool,
    },
}

impl Shape {
    fn random(g: &mut Rng) -> Shape {
        Shape::random_with(g, true)
    }
    /// `grid_radii`: lying cylinders take radii on the 2.5 mm grid, so they are often tangent
    /// to faces; off it, they cross faces transversally (tangent stacks of three or more faces
    /// meeting at one point are a known gap; see FINDINGS).
    fn random_with(g: &mut Rng, grid_radii: bool) -> Shape {
        let at = v3(
            g.int(-4, 4) as f64 * 2.5,
            g.int(-4, 4) as f64 * 2.5,
            g.int(-2, 2) as f64 * 2.5,
        );
        let h = g.int(1, 4) as f64 * 5.0;
        let kinds = if std::env::var("PLOCEUS_FUZZ_FLAT").is_ok() { 3 } else { 4 };
        match g.int(0, kinds) {
            4 => Shape::Lying {
                at,
                r: if grid_radii { g.pick(&[1.5, 2.5, 4.0, 5.0, 7.5]) } else { g.pick(&[1.75, 3.25, 4.25, 6.25]) },
                l: g.int(2, 6) as f64 * 5.0,
                along_y: g.int(0, 1) == 1,
            },
            0 => Shape::Block {
                at,
                w: g.int(1, 6) as f64 * 5.0,
                d: g.int(1, 6) as f64 * 5.0,
                h,
            },
            1 => Shape::Cyl {
                at,
                r: g.pick(&[2.5, 5.0, 7.5, 10.0]),
                h,
            },
            2 => {
                let (w, d) = (g.int(2, 6) as f64 * 5.0, g.int(2, 6) as f64 * 5.0);
                Shape::Rounded {
                    at,
                    w,
                    d,
                    h,
                    r: g.pick(&[2.5, 5.0]),
                }
            }
            3 => Shape::Slot {
                at,
                l: g.int(3, 6) as f64 * 5.0,
                w: g.pick(&[5.0, 10.0]),
                h,
            },
            _ => unreachable!(),
        }
    }
    fn body(&self, name: &str) -> Body {
        let n = ExtrudeNames::new(name);
        let (at, prof, h) = match *self {
            Shape::Block { at, w, d, h } => (at, Profile::rect(w, d), h),
            Shape::Cyl { at, r, h } => (at, Profile::circle(r, "side"), h),
            Shape::Rounded { at, w, d, h, r } => (at, Profile::rounded_rect(w, d, r), h),
            Shape::Slot { at, l, w, h } => (at, Profile::slot(l, w), h),
            Shape::Lying { at, r, l, along_y } => {
                let axis = if along_y { Vec3::Y } else { Vec3::X };
                let start = at + v3(0.0, 0.0, 5.0) - axis * (l / 2.0);
                return extrude(&Frame::from_normal(start, axis), &Profile::circle(r, "side"), l, &n).unwrap();
            }
        };
        extrude(&Frame::WORLD.offset(at), &prof, h, &n).unwrap()
    }
}

fn valid(b: &Body) -> Result<(), String> {
    let r = check(b);
    if !r.is_valid() {
        return Err(format!("invalid: {}", r.problems.join("; ")));
    }
    let m = tessellate(b, &MeshParams::default());
    if !m.is_watertight() {
        if std::env::var_os("PLOCEUS_BOOL_DEBUG").is_some() {
            for (a, z, f) in m.open_edges() {
                eprintln!("open mesh edge {a:?} -> {z:?} on {}", b.faces[f.ix()].tag);
            }
        }
        return Err("mesh not watertight".into());
    }
    Ok(())
}

fn mesh_matches(b: &Body) -> Result<(), String> {
    let m = tessellate(b, &MeshParams::default());
    let mp = mass_props(b);
    let (mv, ev) = (m.volume(), mp.volume);
    // Chords cut inside curved faces by at most the chord tolerance.
    if (mv - ev).abs() > 0.005 * ev.abs() + 2.0 * MeshParams::default().chord_tol * mp.area {
        return Err(format!("mesh volume {mv:.3} far from exact {ev:.3}"));
    }
    Ok(())
}

thread_local! {
    static MESH: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// Volume of an operation's result; an empty result is 0.
fn op_vol(a: &Body, b: &Body, op: BoolOp) -> Result<Option<f64>, String> {
    match boolean(a, b, op) {
        Ok(r) => {
            valid(&r).map_err(|e| format!("{op:?}: {e}"))?;
            MESH.with(|m| {
                if let Err(e) = mesh_matches(&r) {
                    m.borrow_mut().get_or_insert(format!("{op:?}: {e}"));
                }
            });
            Ok(Some(mass_props(&r).volume))
        }
        Err(e) if e.message == "the result is empty" => Ok(Some(0.0)),
        Err(e) if e.message.starts_with("cannot intersect") => Ok(None),
        Err(e)
            if e.message
                .starts_with("the result would have zero thickness") =>
        {
            Ok(None)
        }
        Err(e) => Err(format!("{op:?}: {e}")),
    }
}

#[test]
fn random_booleans_keep_volume_identities() {
    let n: usize = std::env::var("PLOCEUS_FUZZ")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(300);
    let mut g = Rng(0x9e3779b97f4a7c15);
    let (mut ran, mut refused) = (0, 0);
    let mut failures = Vec::new();
    for case in 0..n {
        let (sa, sb) = (Shape::random(&mut g), Shape::random(&mut g));
        if let Ok(only) = std::env::var("PLOCEUS_FUZZ_CASE")
            && only.parse::<usize>().ok() != Some(case)
        {
            continue;
        }
        let (a, b) = (sa.body("a"), sb.body("b"));
        let (va, vb) = (mass_props(&a).volume, mass_props(&b).volume);
        MESH.with(|m| m.borrow_mut().take());
        let res = (|| -> Result<Option<()>, String> {
            let (Some(u), Some(i), Some(s)) = (
                op_vol(&a, &b, BoolOp::Union)?,
                op_vol(&a, &b, BoolOp::Intersect)?,
                op_vol(&a, &b, BoolOp::Subtract)?,
            ) else {
                return Ok(None);
            };
            let tol = 1e-6 * (va + vb);
            if (u + i - va - vb).abs() > tol {
                return Err(format!(
                    "union {u:.6} + intersect {i:.6} != {va:.6} + {vb:.6}"
                ));
            }
            if (s - (va - i)).abs() > tol {
                return Err(format!("subtract {s:.6} != {va:.6} - {i:.6}"));
            }
            if let Some(e) = MESH.with(|m| m.borrow_mut().take()) {
                return Err(e);
            }
            Ok(Some(()))
        })();
        match res {
            Ok(Some(())) => ran += 1,
            Ok(None) => refused += 1,
            Err(e) => failures.push((format!("case {case}: {sa:?} with {sb:?}"), e)),
        }
    }
    eprintln!(
        "{ran} cases checked, {refused} refused, {} failed",
        failures.len()
    );
    let mut kinds: std::collections::BTreeMap<String, usize> = Default::default();
    for f in &failures {
        let k = &f.1;
        let k: String = k
            .chars()
            .filter(|c| !c.is_ascii_digit() && *c != '.' && *c != '-')
            .collect();
        let k = k.split(" near ").next().unwrap().to_string();
        *kinds.entry(k.chars().take(90).collect()).or_default() += 1;
    }
    for (k, c) in &kinds {
        eprintln!("{c:4}  {k}");
    }
    let list: Vec<String> = failures.iter().map(|(c, e)| format!("{c}: {e}")).collect();
    assert!(
        failures.is_empty(),
        "{} of {n} cases failed:\n{}",
        failures.len(),
        list.join("\n")
    );
}

/// Chains of booleans, as parts are built: each step must keep the identities, and the next
/// step works on the result, so merged faces and split edges get exercised.
#[test]
fn random_boolean_chains() {
    let n: usize = std::env::var("PLOCEUS_FUZZ")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(300)
        / 5;
    let mut g = Rng(0x2545f4914f6cdd1d);
    let (mut steps, mut refused) = (0, 0);
    let mut failures = Vec::new();
    for case in 0..n {
        let mut body = Shape::Block {
            at: v3(0.0, 0.0, 0.0),
            w: 30.0,
            d: 25.0,
            h: 10.0,
        }
        .body("base");
        let mut log = Vec::new();
        for step in 0..5 {
            let sh = Shape::random_with(&mut g, false);
            let tool = sh.body(&format!("f{step}"));
            let va = mass_props(&body).volume;
            let vb = mass_props(&tool).volume;
            let mut results = Vec::new();
            let mut bad = None;
            if std::env::var("PLOCEUS_FUZZ_CHAIN").ok() == Some(format!("{case}:{step}")) {
                // SAFETY: tests here run one thread at a time when this is set (debugging only).
                unsafe { std::env::set_var("PLOCEUS_BOOL_DEBUG", "1") };
            }
            for op in [BoolOp::Union, BoolOp::Subtract, BoolOp::Intersect] {
                match boolean(&body, &tool, op) {
                    Ok(r) => match valid(&r) {
                        Ok(()) => results.push((op, Some(r))),
                        Err(e) => bad = Some(format!("{op:?}: {e}")),
                    },
                    Err(e) if e.message == "the result is empty" => results.push((op, None)),
                    Err(e)
                        if e.message.starts_with("cannot intersect")
                            || e.message
                                .starts_with("the result would have zero thickness") =>
                    {
                        if std::env::var_os("PLOCEUS_FUZZ_WHY").is_some() {
                            eprintln!(
                                "refused {op:?}: {}\n   chain {case} step {step}: {}\n   tool {sh:?}",
                                e.message,
                                log.join(" | ")
                            );
                        }
                    }
                    Err(e) => bad = Some(format!("{op:?}: {e}")),
                }
            }
            log.push(format!("then {sh:?}"));
            if let Some(e) = bad {
                failures.push(format!(
                    "chain {case} step {step}: {e}\n    {}",
                    log.join("\n    ")
                ));
                break;
            }
            if results.len() < 3 {
                refused += 1;
                continue;
            }
            let v = |i: usize| results[i].1.as_ref().map_or(0.0, |b| mass_props(b).volume);
            let (u, s, i) = (v(0), v(1), v(2));
            let tol = 1e-6 * (va + vb);
            if (u + i - va - vb).abs() > tol || (s + i - va).abs() > tol {
                failures.push(format!(
                    "chain {case} step {step}: u {u} s {s} i {i} a {va} b {vb}\n    {}",
                    log.join("\n    ")
                ));
                break;
            }
            steps += 1;
            // Mostly add and cut, as parts are made.
            let pick = if g.int(0, 2) == 0 { 0 } else { 1 };
            let last = log.len() - 1;
            log[last] = format!("{} {}", ["add", "cut"][pick], log[last]);
            if let Some(b) = results[pick].1.take() {
                body = b;
            }
        }
    }
    eprintln!(
        "{steps} chain steps checked, {refused} refused, {} failed",
        failures.len()
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Round shapes for the general (marched) intersection curves: tori and balls, some tilted.
#[derive(Debug, Clone, Copy)]
enum Round {
    Torus { at: Vec3, major: f64, minor: f64, tilt: Vec3 },
    Ball { at: Vec3, r: f64 },
}

impl Round {
    fn random(g: &mut Rng) -> Round {
        let at = v3(g.int(-4, 4) as f64 * 2.0 + 0.3, g.int(-4, 4) as f64 * 2.0 - 0.2, g.int(-2, 2) as f64 * 2.0 + 0.1);
        if g.int(0, 2) == 0 {
            Round::Ball { at, r: g.pick(&[3.0, 4.5, 6.0, 8.0]) }
        } else {
            let tilt = if g.int(0, 1) == 0 { v3(0.0, 0.0, 1.0) } else { v3(g.int(-3, 3) as f64 * 0.15, g.int(-3, 3) as f64 * 0.15, 1.0).normalized() };
            Round::Torus { at, major: g.pick(&[6.0, 8.0, 10.0]), minor: g.pick(&[1.5, 2.0, 3.0]), tilt }
        }
    }
    fn body(&self, name: &str) -> Body {
        let n = RevolveNames::new(name);
        match *self {
            Round::Torus { at, major, minor, tilt } => {
                let hint = if tilt.x.abs() > 0.9 { Vec3::Y } else { Vec3::X };
                let p = Profile { outer: circle_loop(ploceus_geom::v2(major, 0.0), minor, "tube"), holes: vec![] };
                revolve(&Frame::new(at, tilt, hint), &p, std::f64::consts::TAU, &n).unwrap()
            }
            Round::Ball { at, r } => {
                let segs = vec![
                    Seg::Arc { c: ploceus_geom::v2(0.0, 0.0), r, a0: -std::f64::consts::FRAC_PI_2, sweep: std::f64::consts::PI, role: "ball".into() },
                    Seg::Line { a: ploceus_geom::v2(0.0, r), b: ploceus_geom::v2(0.0, -r), role: "axis".into() },
                ];
                revolve(&Frame::WORLD.offset(at), &Profile { outer: ProfileLoop { segs }, holes: vec![] }, std::f64::consts::TAU, &n).unwrap()
            }
        }
    }
}

/// Tori and balls against each other and against the prismatic shapes: off-axis and tilted
/// pairs need marched intersection curves. `PLOCEUS_FUZZ` scales the count (a tenth of it).
#[test]
fn random_round_booleans() {
    let n: usize = std::env::var("PLOCEUS_FUZZ").ok().and_then(|s| s.parse().ok()).unwrap_or(300) / 10;
    let mut g = Rng(0x51f15e3b0c7a2d49);
    let (mut ran, mut refused) = (0, 0);
    let mut failures = Vec::new();
    let t = std::time::Instant::now();
    for case in 0..n {
        let ra = Round::random(&mut g);
        let other = g.int(0, 1) == 0;
        let (rb, sb) = (Round::random(&mut g), Shape::random(&mut g));
        if let Ok(only) = std::env::var("PLOCEUS_FUZZ_CASE")
            && only.parse::<usize>().ok() != Some(case)
        {
            continue;
        }
        let a = ra.body("a");
        let (b, what) = if other { (rb.body("b"), format!("{rb:?}")) } else { (sb.body("b"), format!("{sb:?}")) };
        let (va, vb) = (mass_props(&a).volume, mass_props(&b).volume);
        MESH.with(|m| m.borrow_mut().take());
        let res = (|| -> Result<Option<()>, String> {
            let (Some(u), Some(i), Some(s)) = (op_vol(&a, &b, BoolOp::Union)?, op_vol(&a, &b, BoolOp::Intersect)?, op_vol(&a, &b, BoolOp::Subtract)?) else {
                return Ok(None);
            };
            let tol = 1e-6 * (va + vb);
            if (u + i - va - vb).abs() > tol {
                return Err(format!("union {u:.6} + intersect {i:.6} != {va:.6} + {vb:.6}"));
            }
            if (s - (va - i)).abs() > tol {
                return Err(format!("subtract {s:.6} != {va:.6} - {i:.6}"));
            }
            if let Some(e) = MESH.with(|m| m.borrow_mut().take()) {
                return Err(e);
            }
            Ok(Some(()))
        })();
        match res {
            Ok(Some(())) => ran += 1,
            Ok(None) => refused += 1,
            Err(e) => failures.push(format!("case {case}: {ra:?} with {what}: {e}")),
        }
    }
    eprintln!("round: {ran} cases checked, {refused} refused, {} failed in {:?}", failures.len(), t.elapsed());
    assert!(failures.is_empty(), "{} of {n} cases failed:\n{}", failures.len(), failures.join("\n"));
}

/// The same round booleans with one or both operands in their exact NURBS form (faces and,
/// sometimes, edges as splines): volumes agree with the analytic results.
#[test]
fn random_spline_booleans_match_analytic() {
    let n: usize = std::env::var("PLOCEUS_FUZZ").ok().and_then(|s| s.parse().ok()).unwrap_or(300) / 60;
    let mut g = Rng(0x7e3a91c55d02f1b3);
    let (mut ran, mut refused) = (0, 0);
    let mut failures = Vec::new();
    let t = std::time::Instant::now();
    for case in 0..n {
        let ra = Round::random(&mut g);
        let other = g.int(0, 1) == 0;
        let (rb, sb) = (Round::random(&mut g), Shape::random(&mut g));
        let (curves, both) = (g.int(0, 1) == 0, g.int(0, 1) == 0);
        if let Ok(only) = std::env::var("PLOCEUS_FUZZ_CASE")
            && only.parse::<usize>().ok() != Some(case)
        {
            continue;
        }
        let a = ra.body("a");
        let (b, what) = if other { (rb.body("b"), format!("{rb:?}")) } else { (sb.body("b"), format!("{sb:?}")) };
        let sa = as_splines(&a, curves);
        let sbb = if both { as_splines(&b, !curves) } else { b.clone() };
        MESH.with(|m| m.borrow_mut().take());
        let res = (|| -> Result<Option<()>, String> {
            for op in [BoolOp::Union, BoolOp::Intersect, BoolOp::Subtract] {
                let (Some(want), Some(got)) = (op_vol(&a, &b, op)?, op_vol(&sa, &sbb, op)?) else {
                    return Ok(None);
                };
                if (want - got).abs() > 1e-6 * (want.abs() + 1.0) {
                    return Err(format!("{op:?}: spline {got:.9} vs analytic {want:.9}"));
                }
            }
            if let Some(e) = MESH.with(|m| m.borrow_mut().take()) {
                return Err(e);
            }
            Ok(Some(()))
        })();
        match res {
            Ok(Some(())) => ran += 1,
            Ok(None) => refused += 1,
            Err(e) => failures.push(format!("case {case} (curves {curves}, both {both}): {ra:?} with {what}: {e}")),
        }
    }
    eprintln!("spline: {ran} cases checked, {refused} refused, {} failed in {:?}", failures.len(), t.elapsed());
    assert!(failures.is_empty(), "{} of {n} cases failed:\n{}", failures.len(), failures.join("\n"));
}

/// A blend refusal that is the kernel failing, not the request being impossible.
fn kernel_failure(m: &str) -> bool {
    m.contains("kernel bug") || m.contains("invalid body") || m.contains("could not rebuild")
}

/// Fillets and chamfers on random edges of random unions and cuts: one edge, or every sharp
/// edge round one face (mitres, smooth chains). Every blend that builds must be a valid
/// closed solid whose mesh agrees with its volume, and must take material from outside
/// edges and add it at inside ones. Every third case with one edge also blends it with the
/// part in its exact NURBS form, which goes through the general rolling-ball blend: the two
/// volumes must agree. Refusals in plain words are counted, never failures; a kernel-bug
/// refusal is a failure. `PLOCEUS_FUZZ` scales the count (a fifth of it).
#[test]
fn random_blends() {
    let n: usize = std::env::var("PLOCEUS_FUZZ").ok().and_then(|s| s.parse().ok()).unwrap_or(300) / 5;
    let mut g = Rng(0x3c6ef372fe94f82b);
    let (mut built, mut refused, mut compared, mut spline_refused) = (0, 0, 0, 0);
    let mut failures = Vec::new();
    let mut reasons: std::collections::BTreeMap<String, usize> = Default::default();
    let t = std::time::Instant::now();
    for case in 0..n {
        let base = Shape::Block { at: v3(0.0, 0.0, 0.0), w: 30.0, d: 25.0, h: 10.0 }.body("base");
        let sh = Shape::random_with(&mut g, false);
        let op = if g.int(0, 1) == 0 { BoolOp::Union } else { BoolOp::Subtract };
        let kind = if g.int(0, 2) == 0 { BlendKind::Chamfer } else { BlendKind::Fillet };
        let size = g.pick(&[0.5, 1.0, 1.5, 2.5]);
        let whole_face = g.int(0, 3) == 0;
        let pick = g.next();
        let curves = g.int(0, 1) == 0;
        if let Ok(only) = std::env::var("PLOCEUS_FUZZ_CASE")
            && only.parse::<usize>().ok() != Some(case)
        {
            continue;
        }
        let Ok(body) = boolean(&base, &sh.body("f"), op) else { continue };
        let sharp: Vec<EdgeId> = (0..body.edges.len() as u32).map(EdgeId).filter(|&e| body.edge_faces(e).len() == 2 && !edge_is_smooth(&body, e)).collect();
        if sharp.is_empty() {
            continue;
        }
        let e0 = sharp[(pick % sharp.len() as u64) as usize];
        let edges: Vec<EdgeId> = if whole_face {
            let f = body.edge_faces(e0)[(pick / 7 % 2) as usize];
            sharp.iter().copied().filter(|&e| body.edge_faces(e).contains(&f)).collect()
        } else {
            vec![e0]
        };
        let outside: Vec<bool> = edges.iter().map(|&e| edge_is_sharp_outside(&body, e)).collect();
        let what = format!("case {case}: {op:?} {sh:?}, {kind:?} {size} on {} edge(s)", edges.len());
        if std::env::var_os("PLOCEUS_FUZZ_WHY").is_some() {
            for &e in &edges {
                let ed = &body.edges[e.ix()];
                let fs: Vec<String> = body.edge_faces(e).iter().map(|&f| format!("{} ({})", body.faces[f.ix()].tag, body.surface_of(f).kind())).collect();
                eprintln!("edge {} {:?}..{:?} between {}", e.ix(), ed.curve.eval(ed.t0), ed.curve.eval(ed.t1), fs.join(" and "));
                for v in [ed.start, ed.end] {
                    for (i, o) in body.edges.iter().enumerate() {
                        if (o.start == v || o.end == v) && i != e.ix() {
                            let fs: Vec<String> = body.edge_faces(EdgeId(i as u32)).iter().map(|&f| format!("{}", body.faces[f.ix()].tag)).collect();
                            eprintln!("   at {:?}: edge {i} between {}", body.vertices[v.ix()].point, fs.join(" and "));
                        }
                    }
                }
            }
        }
        let v0 = mass_props(&body).volume;
        MESH.with(|m| m.borrow_mut().take());
        let res = std::panic::catch_unwind(|| blend(&body, &edges, kind, size, "r"));
        let r = match res {
            Err(_) => {
                failures.push(format!("{what}: panicked"));
                continue;
            }
            Ok(Err(e)) => {
                if kernel_failure(&e.message) {
                    failures.push(format!("{what}: {}", e.message));
                } else {
                    refused += 1;
                    let k: String = e.message.chars().filter(|c| !c.is_ascii_digit() && *c != '.' && *c != '-').collect();
                    let k = k.split(" near ").next().unwrap().split(": ").take(2).collect::<Vec<_>>().join(": ");
                    *reasons.entry(k.chars().take(110).collect()).or_default() += 1;
                }
                continue;
            }
            Ok(Ok(r)) => r,
        };
        if let Err(e) = valid(&r).and_then(|_| mesh_matches(&r)) {
            failures.push(format!("{what}: {e}"));
            continue;
        }
        let v1 = mass_props(&r).volume;
        if outside.iter().all(|&o| o) && v1 >= v0 || outside.iter().all(|&o| !o) && v1 <= v0 {
            failures.push(format!("{what}: volume {v0:.6} -> {v1:.6} goes the wrong way"));
            continue;
        }
        built += 1;
        // One edge at a time: at corners the general blend's booleans meet the spline faces'
        // own seams and tangencies (equal rounds meeting at a corner), a known gap.
        if case % 3 == 0 && edges.len() == 1 {
            let sb = as_splines(&body, curves);
            match std::panic::catch_unwind(|| blend(&sb, &edges, kind, size, "r")) {
                Err(_) => failures.push(format!("{what} (spline form): panicked")),
                Ok(Err(e)) if kernel_failure(&e.message) => failures.push(format!("{what} (spline form): {}", e.message)),
                Ok(Err(_)) => spline_refused += 1,
                Ok(Ok(rs)) => {
                    if let Err(e) = valid(&rs) {
                        failures.push(format!("{what} (spline form): {e}"));
                        continue;
                    }
                    let vs = mass_props(&rs).volume;
                    // The general blend is fitted to 2e-7 mm; the boolean's own tolerance on
                    // tangent seams is some 1e-4 mm^3.
                    if (vs - v1).abs() > 1e-3 + 1e-7 * v1 {
                        failures.push(format!("{what} (spline form, curves {curves}): {vs:.6} vs exact {v1:.6}"));
                    } else {
                        compared += 1;
                    }
                }
            }
        }
    }
    eprintln!("blends: {built} built, {refused} refused, {compared} compared with the spline form ({spline_refused} refused there), {} failed in {:?}", failures.len(), t.elapsed());
    for (k, c) in &reasons {
        eprintln!("{c:4}  {k}");
    }
    assert!(failures.is_empty(), "{} of {n} cases failed:\n{}", failures.len(), failures.join("\n"));
}

/// A ruled loft between two outlines (rectangles, rounded rectangles, circles on the 5 mm
/// grid), standing on the grid: its caps often lie on another shape's faces, its cap edges on
/// their edges, and its sides lean out over them from there.
#[derive(Debug, Clone, Copy)]
struct Loft {
    at: Vec3,
    h: f64,
    outlines: [(u8, f64, f64); 2],
}

impl Loft {
    fn random(g: &mut Rng) -> Loft {
        let at = v3(g.int(-4, 4) as f64 * 2.5, g.int(-4, 4) as f64 * 2.5, g.int(-1, 4) as f64 * 5.0);
        let mut outline = || (g.int(0, 2) as u8, g.int(1, 6) as f64 * 5.0, g.int(1, 6) as f64 * 5.0);
        let outlines = [outline(), outline()];
        Loft { at, h: g.int(1, 3) as f64 * 5.0, outlines }
    }
    fn body(&self, name: &str) -> Option<Body> {
        let prof = |(k, w, d): (u8, f64, f64)| match k {
            0 => Profile::rect(w, d),
            1 if w.min(d) > 5.0 => Profile::rounded_rect(w, d, 2.5),
            1 => Profile::rect(w, d),
            _ => Profile::circle(w / 2.0, "side"),
        };
        let sections = [
            (prof(self.outlines[0]), Frame::WORLD.offset(self.at)),
            (prof(self.outlines[1]), Frame::WORLD.offset(self.at + v3(0.0, 0.0, self.h))),
        ];
        loft(&sections, false, &SweepNames::new(name)).ok()
    }
}

/// Lofts against the grid shapes: the same identities as `random_booleans_keep_volume_identities`.
#[test]
fn random_loft_booleans() {
    let n: usize = std::env::var("PLOCEUS_FUZZ").ok().and_then(|s| s.parse().ok()).unwrap_or(300) / 5;
    let mut g = Rng(0x51af3c8e7d2b9a61);
    let (mut ran, mut refused) = (0, 0);
    let mut failures = Vec::new();
    for case in 0..n {
        let (sa, lb) = (Shape::random(&mut g), Loft::random(&mut g));
        if let Ok(only) = std::env::var("PLOCEUS_FUZZ_CASE")
            && only.parse::<usize>().ok() != Some(case)
        {
            continue;
        }
        let Some(b) = lb.body("b") else {
            refused += 1;
            continue;
        };
        let a = sa.body("a");
        let (va, vb) = (mass_props(&a).volume, mass_props(&b).volume);
        MESH.with(|m| m.borrow_mut().take());
        let res = (|| -> Result<Option<()>, String> {
            let (Some(u), Some(i), Some(s)) = (
                op_vol(&a, &b, BoolOp::Union)?,
                op_vol(&a, &b, BoolOp::Intersect)?,
                op_vol(&a, &b, BoolOp::Subtract)?,
            ) else {
                return Ok(None);
            };
            let tol = 1e-6 * (va + vb);
            if (u + i - va - vb).abs() > tol {
                return Err(format!("union {u:.6} + intersect {i:.6} != {va:.6} + {vb:.6}"));
            }
            if (s - (va - i)).abs() > tol {
                return Err(format!("subtract {s:.6} != {va:.6} - {i:.6}"));
            }
            if let Some(e) = MESH.with(|m| m.borrow_mut().take()) {
                return Err(e);
            }
            Ok(Some(()))
        })();
        match res {
            Ok(Some(())) => ran += 1,
            Ok(None) => refused += 1,
            Err(e) => failures.push(format!("case {case}: {sa:?} with {lb:?}: {e}")),
        }
    }
    eprintln!("loft: {ran} cases checked, {refused} refused, {} failed", failures.len());
    assert!(failures.is_empty(), "{} of {n} cases failed:\n{}", failures.len(), failures.join("\n"));
}
