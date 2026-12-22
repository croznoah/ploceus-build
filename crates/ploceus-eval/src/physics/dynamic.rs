//! Dynamics checks: `stays_upright(lamp, push: 5 N)` (a push at the top: the force that tips
//! it and the one that slides it, from statics; a rigid-body run with momentum confirms it
//! when the push is within 30% of either, or with `dynamic: true`), `stays_put(dish, slope:
//! 10 deg)` (on a tilted surface: slides, tips or rolls off, run with momentum), and
//! `survives_drop(case, from: 1 m)` (where it lands first and how hard, against the elastic
//! energy the material round that point can take).

use ploceus_geom::math::Math;
use super::{Answer, Cx, Res, named, positional, pt, r1};
use crate::kept::{Kept, Key};
use ploceus_geom::{Vec3, v3};
use ploceus_lang::ast::{Arg, ExprKind};
use ploceus_lang::units::{Dim, G, show, trim};
use ploceus_sim::dynamics::{self, BodySpec, LoadSpec, Settings, Stop, World};
use std::sync::Arc;

/// Runs with momentum already made (`kept`).
static RUNS: Kept<dynamics::Report> = Kept::new(64);

/// `dynamics::simulate`, kept by everything a run reads. One its time budget cut short is not
/// kept: how far it got is a matter of the moment.
pub(crate) fn run(world: &World, s: &Settings) -> Arc<dynamics::Report> {
    let mut key = Key::new(2);
    // Taken apart field by field, so that a new one cannot be left out unseen.
    let World { bodies, floor, floor_friction, floor_restitution, gravity, joints, springs, loads } = world;
    let Settings { dt, duration, budget, iterations, sleep, sleep_speed, sleep_time, impact_speed, wear_cell, margin, trace_every } = s;
    key.word(bodies.len() as u64);
    for b in bodies {
        let BodySpec { name, mesh, density, fixed, velocity, spin, friction, restitution, sample_spacing } = b;
        key.text(name);
        key.mesh(&mesh.positions, &mesh.triangles);
        [*density, *friction, *restitution, *sample_spacing].into_iter().for_each(|x| key.num(x));
        key.word(*fixed as u64);
        key.point(*velocity);
        key.point(*spin);
    }
    let maybe = |key: &mut Key, x: Option<&[f64]>| {
        key.word(x.is_some() as u64);
        x.unwrap_or_default().iter().for_each(|x| key.num(*x));
    };
    maybe(&mut key, floor.map(|z| [z]).as_ref().map(|x| &x[..]));
    key.num(*floor_friction);
    key.num(*floor_restitution);
    key.point(*gravity);
    key.word(joints.len() as u64);
    for j in joints {
        let dynamics::JointSpec { name, body, base, point, kind, limits, spring, motor, friction } = j;
        key.text(name);
        key.word(*body as u64);
        key.word(base.map_or(u64::MAX, |b| b as u64));
        key.point(*point);
        let (kind, axis) = match kind {
            dynamics::JointKind::Ball => (0, Vec3::ZERO),
            dynamics::JointKind::Hinge { axis } => (1, *axis),
            dynamics::JointKind::Slide { axis } => (2, *axis),
        };
        key.word(kind);
        key.point(axis);
        maybe(&mut key, limits.map(|(a, b)| [a, b]).as_ref().map(|x| &x[..]));
        maybe(&mut key, spring.map(|dynamics::JointSpring { k, rest, damping }| [k, rest, damping]).as_ref().map(|x| &x[..]));
        maybe(&mut key, motor.map(|dynamics::Motor { stall, free_speed }| [stall, free_speed]).as_ref().map(|x| &x[..]));
        let dynamics::JointFriction { coulomb, viscous } = friction;
        key.num(*coulomb);
        key.num(*viscous);
    }
    key.word(springs.len() as u64);
    for x in springs {
        let dynamics::SpringSpec { name, a, a_point, b, b_point, k, damping, rest } = x;
        key.text(name);
        key.word(*a as u64);
        key.point(*a_point);
        key.word(b.map_or(u64::MAX, |b| b as u64));
        key.point(*b_point);
        key.num(*k);
        key.num(*damping);
        maybe(&mut key, rest.map(|x| [x]).as_ref().map(|x| &x[..]));
    }
    key.word(loads.len() as u64);
    for LoadSpec { body, point, force } in loads {
        key.word(*body as u64);
        key.point(*point);
        key.point(*force);
    }
    [*dt, *duration, *sleep_speed, *sleep_time, *impact_speed, *wear_cell, *margin].into_iter().for_each(|x| key.num(x));
    [budget.as_nanos() as u64, *iterations as u64, *sleep as u64, *trace_every as u64].into_iter().for_each(|x| key.word(x));
    RUNS.get(key, || dynamics::simulate(world, s), |r| !matches!(r.stop, Stop::Budget { .. }))
}

/// The parts that stand together (the part and `with:`), merged into one body.
struct Group {
    parts: Vec<usize>,
    mesh: ploceus_sim::dynamics::TriMesh,
    /// kg, g/cm³, centre of mass, friction.
    mass: f64,
    density: f64,
    com: Vec3,
    mu: f64,
    floor: f64,
    hull: Vec<(f64, f64)>,
    top: f64,
}

fn group(cx: &Cx, args: &[Arg]) -> Res<Group> {
    let first = positional(args).into_iter().next().ok_or("give the part: `stays_upright(lamp, push: 5 N)`")?;
    let mut parts = vec![cx.part_arg(first)?];
    if let Some(w) = named(args, "with") {
        let items: Vec<&ploceus_lang::ast::Expr> = match &w.kind {
            ExprKind::List(v) => v.iter().collect(),
            _ => vec![w],
        };
        for it in items {
            let k = cx.part_arg(it)?;
            if !parts.contains(&k) {
                parts.push(k);
            }
        }
    }
    let mut mesh = ploceus_sim::dynamics::TriMesh::default();
    let (mut grams, mut vol) = (0.0, 0.0);
    for &k in &parts {
        let m = cx.mesh(k).ok_or("a part did not build")?;
        let off = mesh.positions.len() as u32;
        mesh.positions.extend_from_slice(&m.positions);
        mesh.triangles.extend(m.triangles.iter().map(|t| t.map(|x| x + off)));
        grams += cx.mass_g(k)?.0;
        vol += cx.ev.parts[k].mass_props().map_or(0.0, |p| p.volume);
    }
    let mm = mesh.mass();
    let floor = mesh.positions.iter().map(|p| p.z).fold(f64::INFINITY, f64::min);
    let top = mesh.positions.iter().map(|p| p.z).fold(f64::NEG_INFINITY, f64::max);
    let mut foot: Vec<(f64, f64)> = mesh.positions.iter().filter(|p| p.z < floor + 0.05).map(|p| (p.x, p.y)).collect();
    let hull = crate::checks::convex_hull(&mut foot);
    let mu = parts.iter().map(|&k| crate::checks::friction_for(&cx.ev.parts[k])).fold(f64::INFINITY, f64::min);
    // The weighted centre of mass (parts of different materials).
    let mut com = Vec3::ZERO;
    for &k in &parts {
        let g = cx.mass_g(k)?.0;
        let c = cx.ev.parts[k].mass_props().map_or(mm.centroid, |p| p.centroid);
        com += c * (g / grams);
    }
    Ok(Group { parts, mesh, mass: grams * 1e-3, density: if vol > 0.0 { grams / vol * 1000.0 } else { 1.24 }, com, mu, floor, hull, top })
}

impl Group {
    fn names(&self, cx: &Cx) -> String {
        self.parts.iter().map(|&k| format!("`{}`", cx.ev.parts[k].name)).collect::<Vec<_>>().join(" + ")
    }
    fn weight(&self) -> f64 {
        self.mass * G
    }
    /// How far the footprint reaches past the centre of mass toward `d` (horizontal, unit).
    fn lever(&self, d: Vec3) -> f64 {
        self.hull.iter().map(|&(x, y)| (x - self.com.x) * d.x + (y - self.com.y) * d.y).fold(f64::NEG_INFINITY, f64::max)
    }
    fn body(&self, name: &str) -> BodySpec {
        BodySpec::new(name, self.mesh.clone()).density(self.density).friction(self.mu)
    }
}

fn horizontal(d: Vec3) -> Option<Vec3> {
    let h = v3(d.x, d.y, 0.0);
    (h.length() > 1e-9).then(|| h.normalized())
}

fn run_tier(r: &dynamics::Report) -> String {
    let stop = match &r.stop {
        Stop::Settled(t) => format!("came to rest at {} s", trim((t * 100.0).round() / 100.0)),
        Stop::Duration => format!("ran {} s", trim((r.simulated * 100.0).round() / 100.0)),
        Stop::Budget { simulated, requested } => format!("STOPPED at its budget after {} of {} s (the rest was skipped)", trim((simulated * 100.0).round() / 100.0), trim(*requested)),
    };
    format!("rigid-body dynamics with momentum, {} steps, {stop}", r.steps)
}

/// `stays_upright(part, push: 5 N, toward: +x, at: {…}, with: […], dynamic: true)`.
pub(crate) fn stays_upright(cx: &Cx, args: &[Arg]) -> Res<Answer> {
    let g = group(cx, args)?;
    let push = named(args, "push").ok_or("how hard is it pushed? `stays_upright(lamp, push: 5 N)`")?;
    let f = cx.num(push, Dim::FORCE, "push")?;
    if g.hull.len() < 3 {
        return Ok(Answer::Verdict(false, format!("{} stands on a point or a line: any push tips it [tier: reduced (statics)]", g.names(cx))));
    }
    let at = match named(args, "at") {
        // A height above the floor (`at: 90 mm`), over the centre of mass.
        Some(e) if matches!(cx.eval(e), Ok(crate::Value::Num(_, Some(d))) if d == Dim::LENGTH) => v3(g.com.x, g.com.y, g.floor + cx.num(e, Dim::LENGTH, "at")?),
        Some(e) => cx.spot(e).map_err(|m| format!("{m}; or a height: `at: 90 mm`"))?.point,
        None => v3(g.com.x, g.com.y, g.top),
    };
    let h = (at.z - g.floor).max(1e-6);
    let dirs: Vec<Vec3> = match named(args, "toward") {
        Some(e) => match cx.eval(e)? {
            crate::Value::Dir(s) => vec![horizontal(super::heat::dir(&s).ok_or("`toward` takes a direction like +x")?).ok_or("a push along z does not tip it: give a sideways direction (`toward +x`)")?],
            _ => return Err("`toward` takes a direction like +x".into()),
        },
        None => (0..16).map(|k| {
            let a = std::f64::consts::TAU * k as f64 / 16.0;
            v3(a.dcos(), a.dsin(), 0.0)
        }).collect(),
    };
    let w = g.weight();
    let (tip_f, d) = dirs.iter().map(|&d| (w * g.lever(d).max(0.0) / h, d)).min_by(|a, b| a.0.total_cmp(&b.0)).expect("a direction");
    let slide_f = g.mu * w;
    let toward = crate::checks::heading(d);
    let mut detail = format!(
        "{} ({}) pushed {} at {} mm up: tips at {} {toward} (its centre of mass is {} mm from that edge of its footprint), slides at {} (friction {})",
        g.names(cx),
        show(g.mass * 1e-3, Dim::MASS),
        show(f, Dim::FORCE),
        r1(h),
        show((tip_f * 100.0).round() / 100.0, Dim::FORCE),
        r1(g.lever(d)),
        show((slide_f * 100.0).round() / 100.0, Dim::FORCE),
        trim(g.mu)
    );
    let mut pass = f < tip_f;
    // A push past the sliding force slides it before it can tip (if sliding comes first).
    if slide_f < tip_f && f >= slide_f {
        // Sliding, it accelerates: the push still tips it if it is far enough above the
        // centre of mass (moments about the leading edge, friction at the floor, inertia at the
        // centre of mass).
        let hc = (g.com.z - g.floor).max(0.0);
        let lever = g.lever(d).max(0.0);
        let tip_sliding = if h > hc + 1e-6 { (w * lever - slide_f * hc) / (h - hc) } else { f64::INFINITY };
        // Pushed below its centre of mass, a hard shove knocks the foot out from under it: it
        // falls back toward the push (moments about the back edge, the same terms).
        let tip_back = if h < hc - 1e-6 { (w * g.lever(-d).max(0.0) + slide_f * hc) / (hc - h) } else { f64::INFINITY };
        pass = f < tip_sliding && f < tip_back;
        detail += &if f >= tip_back {
            format!("; it slides, and pushed this hard below its centre of mass ({} mm up) its foot is knocked out: it falls back toward the push (from {})", r1(hc), show((tip_back * 100.0).round() / 100.0, Dim::FORCE))
        } else if pass {
            "; it slides before it tips".to_string()
        } else {
            format!("; it slides, and pushed this hard this high it tips while sliding (from {})", show((tip_sliding * 100.0).round() / 100.0, Dim::FORCE))
        };
    }
    let near = ((f - tip_f) / tip_f).abs() < 0.3 || (slide_f < tip_f && ((f - slide_f) / slide_f).abs() < 0.3);
    let asked = named(args, "dynamic").is_some_and(|e| matches!(e.kind, ExprKind::Bool(true)));
    if near || asked {
        let mut world = World::new().with_floor(g.floor);
        world.floor_friction = g.mu;
        let b = world.add(g.body("it"));
        world.loads.push(LoadSpec { body: b, point: at, force: d * f });
        let r = run(&world, &Settings { duration: 1.0, budget: std::time::Duration::from_millis(800), ..Settings::default() });
        let br = &r.bodies[0];
        let tipped = br.tipped || br.tilt > 25.0;
        pass = !tipped;
        detail += &format!(
            "; the run with momentum ({}): {}, tilted {} deg, moved {} mm [tier: {}]",
            if asked { "asked for" } else { "the push is within 30% of the limit" },
            if tipped { "it TIPS OVER" } else if br.moved > 2.0 { "it slides but stays upright" } else { "it stays upright" },
            r1(br.tilt),
            r1(br.moved),
            format!("{}{}", run_tier(&r), super::even_mass_note(cx, &g.parts))
        );
        detail += &super::wear::rubbing(cx, &r, &g.parts);
    } else {
        detail += " [tier: reduced (statics on the footprint); a run with momentum was not needed (the push is not within 30% of a limit; `dynamic: true` runs it)]";
    }
    if !pass {
        detail += &format!(". Widen the footprint {toward}, lower the weight, or add weight low down");
    }
    Ok(Answer::Verdict(pass, detail))
}

/// `stays_put(part, slope: 10 deg, with: […])`: on a surface tilted that much.
pub(crate) fn stays_put(cx: &Cx, args: &[Arg]) -> Res<Answer> {
    let g = group(cx, args)?;
    let slope = match named(args, "slope") {
        Some(e) => cx.num(e, Dim::ANGLE, "slope")?,
        None => return Err("how steep? `stays_put(dish, slope: 10 deg)`".into()),
    };
    if g.hull.len() < 3 {
        // A ball or a roller: it goes on any slope unless held.
    }
    let h = (g.com.z - g.floor).max(1e-6);
    // The way it tips most easily.
    let (lever, d) = (0..16).map(|k| {
        let a = std::f64::consts::TAU * k as f64 / 16.0;
        let d = v3(a.dcos(), a.dsin(), 0.0);
        (g.lever(d), d)
    }).min_by(|a, b| a.0.total_cmp(&b.0)).expect("a direction");
    let tip = lever.max(0.0).datan2(h);
    let mut detail = format!(
        "{} on a {} deg slope: tips past {} deg ({}), slides past {} deg (friction {})",
        g.names(cx),
        trim(slope.to_degrees().round()),
        r1(tip.to_degrees()),
        crate::checks::heading(d),
        r1(g.mu.datan().to_degrees()),
        trim(g.mu)
    );
    if g.hull.len() >= 3 && slope >= tip {
        return Ok(Answer::Verdict(false, format!("{detail}: it TIPS OVER. Widen the footprint {}, or lower the weight [tier: reduced (statics)]", crate::checks::heading(d))));
    }
    // Rolling and sliding need momentum: tilt gravity down the slope, the easy way first (each
    // way a run of its own, so on as many threads as there are).
    let ways = [d, -d, v3(-d.y, d.x, 0.0), v3(d.y, -d.x, 0.0)];
    let runs = ploceus_kernel::par::map(&ways, |&d| {
        let mut world = World::new().with_floor(g.floor);
        world.floor_friction = g.mu;
        world.gravity = (d * slope.dsin() - Vec3::Z * slope.dcos()) * dynamics::G;
        world.add(g.body("it"));
        run(&world, &Settings { duration: 1.5, budget: std::time::Duration::from_millis(400), ..Settings::default() })
    });
    let mut worst: Option<(f64, String, Arc<dynamics::Report>)> = None;
    for (d, r) in ways.into_iter().zip(runs) {
        let moved = r.bodies[0].moved;
        if worst.as_ref().is_none_or(|w| moved > w.0) {
            worst = Some((moved, crate::checks::heading(d), r));
        }
    }
    let (moved, toward, r) = worst.expect("runs");
    let b = &r.bodies[0];
    let how = if b.tipped || b.tilt > 25.0 {
        "it TIPS OVER"
    } else if b.spun > 90.0 && moved > 2.0 {
        "it ROLLS away"
    } else if moved > 2.0 {
        "it SLIDES away"
    } else {
        "it stays put"
    };
    let pass = moved <= 2.0 && !(b.tipped || b.tilt > 25.0);
    detail += &format!("; tilted {toward}: {how} (moved {} mm, turned {} deg in {} s) [tier: {}]", r1(moved), r1(b.spun), trim((r.simulated * 100.0).round() / 100.0), format!("{}{}", run_tier(&r), super::even_mass_note(cx, &g.parts)));
    detail += &super::wear::rubbing(cx, &r, &g.parts);
    if !pass {
        detail += ". Give it a flat foot (round bottoms roll), more grip (a TPU pad) or a wider base";
    }
    Ok(Answer::Verdict(pass, detail))
}

/// Volume of a part within `radius` of `c` (mm³), from its mesh's columns.
fn volume_near(m: &ploceus_kernel::Mesh, c: Vec3, radius: f64) -> f64 {
    let mesh = super::solid_mesh(m);
    let cell = (radius / 12.0).max(0.25);
    let n = (2.0 * radius / cell).ceil() as usize + 1;
    let (x0, y0) = (c.x - radius, c.y - radius);
    let cols = mesh.column_crossings(x0, y0, cell, n, n);
    let mut v = 0.0;
    for j in 0..n {
        for i in 0..n {
            let (x, y) = (x0 + i as f64 * cell, y0 + j as f64 * cell);
            let r2 = radius * radius - (x - c.x).powi(2) - (y - c.y).powi(2);
            if r2 <= 0.0 {
                continue;
            }
            let hz = r2.sqrt();
            for (a, b) in ploceus_sim::solidmesh::solid_intervals(&cols[j * n + i]) {
                let (lo, hi) = (a.max(c.z - hz), b.min(c.z + hz));
                if hi > lo {
                    v += (hi - lo) * cell * cell;
                }
            }
        }
    }
    v
}

/// `survives_drop(part, from: 1 m)`.
pub(crate) fn survives_drop(cx: &Cx, args: &[Arg]) -> Res<Answer> {
    let g = group(cx, args)?;
    let hgt = match named(args, "from") {
        Some(e) => cx.num(e, Dim::LENGTH, "from")?,
        None => return Err("from how high? `survives_drop(case, from: 1 m)`".into()),
    };
    let i = g.parts[0];
    let props = cx.ev.parts[i].material.as_deref().and_then(crate::matprops::props).or_else(|| crate::matprops::props("PLA")).ok_or("no material table")?;
    let assumed = if cx.ev.parts[i].material.is_none() { "; assumes PLA (no material given)" } else { "" };
    let energy = g.mass * G * hgt; // N·mm
    let v = (2.0 * dynamics::G * hgt).sqrt();
    // Land it as modelled and on a corner; keep the hardest first contact.
    let mut best: Option<(f64, Vec3, String, Vec3)> = None;
    let c = g.com;
    for (ax, ay) in [(0.0f64, 0.0f64), (35.0, 30.0), (-30.0, 40.0)] {
        let (sx, cxx) = ax.to_radians().dsin_cos();
        let (sy, cy) = ay.to_radians().dsin_cos();
        let rot = |p: Vec3| {
            let q = p - c;
            let q = v3(q.x, q.y * cxx - q.z * sx, q.y * sx + q.z * cxx);
            let q = v3(q.x * cy + q.z * sy, q.y, -q.x * sy + q.z * cy);
            q + c
        };
        let mesh = g.mesh.map(rot);
        let low = mesh.positions.iter().map(|p| p.z).fold(f64::INFINITY, f64::min);
        let mut world = World::new().with_floor(low - 0.05);
        world.floor_restitution = 0.3;
        world.add(BodySpec::new("it", mesh).density(g.density).friction(g.mu).velocity(v3(0.0, 0.0, -v)));
        let r = run(&world, &Settings { duration: 0.05, budget: std::time::Duration::from_millis(250), sleep: false, impact_speed: 10.0, ..Settings::default() });
        if let Some(imp) = r.impacts.first() {
            // Back to the part as modelled, to name the corner.
            let (s2, c2) = (-ay).to_radians().dsin_cos();
            let (s1, c1) = (-ax).to_radians().dsin_cos();
            let q = imp.point - c;
            let q = v3(q.x * c2 + q.z * s2, q.y, -q.x * s2 + q.z * c2);
            let q = v3(q.x, q.y * c1 - q.z * s1, q.y * s1 + q.z * c1) + c;
            // Straight down in the landing, in the part's own coordinates.
            let dn = v3(-s2, 0.0, -c2);
            let dn = v3(dn.x, dn.y * c1 - dn.z * s1, dn.y * s1 + dn.z * c1);
            let how = if ax == 0.0 && ay == 0.0 { "as modelled".to_string() } else { "on a corner".to_string() };
            if best.as_ref().is_none_or(|b| imp.impulse > b.0) {
                best = Some((imp.impulse, q, how, dn));
            }
        }
    }
    let (_, at, how, down) = best.unwrap_or((0.0, v3(c.x, c.y, g.floor), "as modelled".into(), v3(0.0, 0.0, -1.0)));
    let m = cx.mesh(i).ok_or("did not build")?;
    let near = volume_near(&m, at, 10.0);
    let u = props.yield_mpa * props.yield_mpa / (2.0 * props.e * 1000.0); // N·mm per mm³
    let can = u * near;
    let pass = energy <= can;
    let face = super::face_toward(cx, i, at, down).map(|f| format!(" (`{f}`)")).unwrap_or_default();
    let mut detail = format!(
        "{} ({}) dropped {} lands hardest {how}, first at {}{face}, at {} m/s with {} J; the {} mm³ of {} within 10 mm of that point can take {} J elastically",
        g.names(cx),
        show(g.mass * 1e-3, Dim::MASS),
        show(hgt, Dim::LENGTH),
        pt(at),
        trim((v / 1000.0 * 100.0).round() / 100.0),
        trim((energy / 1000.0 * 1000.0).round() / 1000.0),
        trim(near.round()),
        props.name,
        trim((can / 1000.0 * 1000.0).round() / 1000.0)
    );
    if pass {
        detail += ": it survives";
    } else {
        detail += &format!(": it CRACKS there ({}x what it can take). Round that corner (a 3 mm fillet spreads the blow), put more material behind it, or use a tougher material (PETG, or a TPU bumper)", trim((energy / can * 10.0).round() / 10.0));
    }
    detail += &format!(
        " [tier: energy method on a hard floor (all the impact energy taken within 10 mm of the first contact; strength along the layers: across them about half), first contact from rigid-body runs{assumed}]"
    );
    Ok(Answer::Verdict(pass, detail))
}
