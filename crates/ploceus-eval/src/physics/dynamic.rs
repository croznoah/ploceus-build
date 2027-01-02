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
        let BodySpec { name, mesh, density, fixed, velocity, spin, friction, restitution, sample_spacing, centre } = b;
        key.text(name);
        key.mesh(&mesh.positions, &mesh.triangles);
        [*density, *friction, *restitution, *sample_spacing].into_iter().for_each(|x| key.num(x));
        key.word(*fixed as u64);
        key.point(*velocity);
        key.point(*spin);
        key.word(centre.is_some() as u64);
        key.point(centre.unwrap_or_default());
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

/// A run that says how it ends: gone on with while `open` (it is still on its way), and done again
/// at half the time step, which has to end as `verdict` says it does: how it is stepped through
/// must not be what decides.
pub(crate) fn ends(world: &World, secs: f64, verdict: impl Fn(&dynamics::Report) -> bool, open: impl Fn(&dynamics::Report) -> bool) -> Res<Arc<dynamics::Report>> {
    let dt = Settings::default().dt;
    let at = |dt: f64, secs: f64| run(world, &Settings { dt, duration: secs, budget: crate::sim::within(), ..Settings::default() });
    let mut secs = secs;
    let mut r = at(dt, secs);
    while open(&r) && secs < 16.0 {
        secs *= 2.0;
        r = at(dt, secs);
    }
    for finer in [2.0, 4.0, 8.0] {
        let again = at(dt / finer, secs);
        let same = verdict(&again) == verdict(&r) && !open(&again);
        r = again;
        if same {
            return Ok(r);
        }
    }
    Err("not proven: it is so close to going over that how finely its motion is stepped through decides it: give it a little more room".into())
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
    let first = match positional(args)[..] {
        [] => return Err("give the part: `stays_upright(lamp, push: 5 N)`".into()),
        [one] => one,
        [a, b, ..] => return Err(format!("this answers for one thing that stands: a line for each, or `{}, with: {}` where the two move as one", crate::expr::render(a), crate::expr::render(b))),
    };
    let mut parts = vec![cx.part_arg(first)?];
    if let Some(w) = named(args, "with") {
        for it in cx.ev.with_each(w) {
            let k = cx.part_arg(&it)?;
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
    let floor = mesh.positions.iter().map(|p| p.z).fold(f64::INFINITY, f64::min);
    let top = mesh.positions.iter().map(|p| p.z).fold(f64::NEG_INFINITY, f64::max);
    let mut foot: Vec<(f64, f64)> = mesh.positions.iter().filter(|p| p.z < floor + 0.05).map(|p| (p.x, p.y)).collect();
    let hull = crate::checks::convex_hull(&mut foot);
    let mu = parts.iter().map(|&k| crate::checks::friction_for(&cx.ev.parts[k])).fold(f64::INFINITY, f64::min);
    // The weighted centre of mass (parts of different materials).
    let mut com = Vec3::ZERO;
    for &k in &parts {
        let w = cx.weight(k)?;
        com += w.at * (w.grams / grams);
    }
    Ok(Group { parts, mesh, mass: grams * 1e-3, density: if vol > 0.0 { grams / vol * 1000.0 } else { 1.24 }, com, mu, floor, hull, top })
}

impl Group {
    fn names(&self, cx: &Cx) -> String {
        let of = || self.parts.iter().map(|&k| cx.ev.parts[k].name.as_str());
        of().map(|n| format!("`{n}`")).collect::<Vec<_>>().join(" + ") + &cx.ev.bought_text(of())
    }
    fn weight(&self) -> f64 {
        self.mass * G
    }
    /// The footprint's edges: which way each faces (horizontal, unit), and how far it is from the centre of mass.
    fn edges(&self) -> impl Iterator<Item = (Vec3, f64)> + '_ {
        let n = self.hull.len();
        (0..n).filter_map(move |i| {
            let ((ax, ay), (bx, by)) = (self.hull[i], self.hull[(i + 1) % n]);
            let out = v3(by - ay, ax - bx, 0.0);
            (out.length() > 1e-9).then(|| {
                let out = out.normalized();
                (out, (ax - self.com.x) * out.x + (ay - self.com.y) * out.y)
            })
        })
    }
    /// How far the footprint goes on from under the centre of mass toward `d` (horizontal, unit): to the edge it would
    /// go over, which need not lie across `d`, and not to the corner that reaches furthest that way.
    fn lever(&self, d: Vec3) -> f64 {
        self.edges().filter(|(out, _)| out.dot(d) > 1e-9).map(|(out, far)| far / out.dot(d)).fold(f64::INFINITY, f64::min)
    }
    /// The way it goes over most easily, and [`Self::lever`] that way: straight over the nearest edge.
    fn easiest(&self) -> (f64, Vec3) {
        let round = (0..16).map(|k| {
            let a = std::f64::consts::TAU * k as f64 / 16.0;
            v3(a.dcos(), a.dsin(), 0.0)
        });
        // (Round ones first: the edges of a round foot are its mesh's, and one is as good as the next.)
        let best = round.map(|d| (self.lever(d), d)).min_by(|a, b| a.0.total_cmp(&b.0)).expect("a direction");
        self.edges().map(|(d, far)| (far, d)).fold(best, |a, b| if b.0 < a.0 - 1e-3 * a.0.abs() - 1e-9 { b } else { a })
    }
    fn body(&self, name: &str) -> BodySpec {
        BodySpec::new(name, self.mesh.clone()).density(self.density).friction(self.mu).centre(self.com)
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
    let w = g.weight();
    let (lever, d) = match named(args, "toward") {
        Some(e) => match cx.eval(e)? {
            crate::Value::Dir(s) => {
                let d = horizontal(super::heat::dir(&s).ok_or("`toward` takes a direction like +x")?).ok_or("a push along z does not tip it: give a sideways direction (`toward +x`)")?;
                (g.lever(d), d)
            }
            _ => return Err("`toward` takes a direction like +x".into()),
        },
        None => g.easiest(),
    };
    let tip_f = w * lever.max(0.0) / h;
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
        let over = |r: &dynamics::Report| r.bodies[0].tipped || r.bodies[0].tilt > 25.0;
        // (Tilted, and neither over nor back down: it goes on.)
        let r = ends(&world, 1.0, over, |r| !over(r) && r.bodies[0].tilt > 0.5 && !matches!(r.stop, Stop::Settled(_)))?;
        let br = &r.bodies[0];
        let tipped = over(&r);
        pass = !tipped;
        detail += &format!(
            "; the run with momentum ({}): {}, tilted {} deg, moved {} mm [tier: {}]",
            if asked { "asked for" } else { "the push is within 30% of the limit" },
            if tipped { "it TIPS OVER" } else if br.moved > 2.0 { "it slides but stays upright" } else { "it stays upright" },
            r1(br.tilt),
            r1(br.moved),
            run_tier(&r)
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

/// What stands on a point or a line (a ball, a roller, a rounded base) on a slope: it rolls as long
/// as that takes its centre of mass lower than it started, and stops where it would have to climb.
/// Worked out from how far its lowest point is under its centre of mass at each angle it is rolled
/// to, every way down the slope: no run stepped through, whose facets and time step would decide.
fn rolls(cx: &Cx, g: &Group, slope: f64) -> Answer {
    let of = |t: String| format!("{} stands on a point or a line, on a {} deg slope: {t} [tier: reduced (the height of its centre of mass as it rolls)]", g.names(cx), trim((slope.to_degrees() * 100.0).round() / 100.0));
    let at: Vec<Vec3> = g.mesh.positions.iter().map(|&p| p - g.com).collect();
    let step = 1f64.to_radians();
    // (A round side is a mesh's flats: less than this up or down is those.)
    let slack = 0.006 * (g.com.z - g.floor).max(1e-6);
    let mut rocks = 0.0f64;
    let ways: Vec<Vec3> = (0..32).map(|k| {
        let a = std::f64::consts::TAU * k as f64 / 32.0;
        v3(a.dcos(), a.dsin(), 0.0)
    }).collect();
    let ends = ploceus_kernel::par::map(&ways, |&d| {
        let flat: Vec<(f64, f64)> = at.iter().map(|p| (p.dot(d), p.z)).collect();
        let under = |t: f64| {
            let (s, c) = (t.dsin(), t.dcos());
            flat.iter().map(|&(u, z)| u * s - z * c).fold(f64::NEG_INFINITY, f64::max)
        };
        let (h0, mut last, mut gone) = (under(0.0), under(0.0), 0.0);
        let (mut low, mut rest) = (0.0, 0.0);
        for k in 1..=360 {
            let t = k as f64 * step;
            let h = under(t);
            gone += 0.5 * (h + last) * step;
            last = h;
            let up = (h - h0) * slope.dcos() - gone * slope.dsin();
            if up < low {
                (low, rest) = (up, t);
            }
            if up < -slack && t > 25f64.to_radians() {
                return Err(gone);
            }
            if up > slack {
                return Ok(rest);
            }
        }
        if low < -slack { Err(gone) } else { Ok(0.0) }
    });
    for (d, e) in ways.iter().zip(ends) {
        match e {
            Err(_) => return Answer::Verdict(false, of(format!("it ROLLS away, {}, with nothing to climb. Give it a flat to stand on, or something that holds it", crate::checks::heading(*d)))),
            Ok(t) => rocks = rocks.max(t),
        }
    }
    if slope.dtan() >= g.mu {
        return Answer::Verdict(false, of(format!("it SLIDES away (past {} deg, friction {})", r1(g.mu.datan().to_degrees()), trim(g.mu))));
    }
    Answer::Verdict(true, of(format!("it stays put, rocking to about {} deg, where rolling on would lift it", r1(rocks.to_degrees()))))
}

/// `stays_put(part, slope: 10 deg, with: […])`: on a surface tilted that much.
pub(crate) fn stays_put(cx: &Cx, args: &[Arg]) -> Res<Answer> {
    let g = group(cx, args)?;
    let slope = match named(args, "slope") {
        Some(e) => cx.num(e, Dim::ANGLE, "slope")?,
        None => return Err("how steep? `stays_put(dish, slope: 10 deg)`".into()),
    };
    if g.hull.len() < 3 {
        return Ok(rolls(cx, &g, slope));
    }
    let h = (g.com.z - g.floor).max(1e-6);
    // The way it tips most easily.
    let (lever, d) = g.easiest();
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
    if slope >= tip {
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
        let goes = |r: &dynamics::Report| r.bodies[0].moved > 2.0 || r.bodies[0].tipped || r.bodies[0].tilt > 25.0;
        // (Creeping on, however slowly, it has not been put.)
        ends(&world, 1.5, goes, |r| !goes(r) && r.bodies[0].moved > 0.5 && !matches!(r.stop, Stop::Settled(_)))
    });
    let runs = runs.into_iter().collect::<Res<Vec<_>>>()?;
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
    detail += &format!("; tilted {toward}: {how} (moved {} mm, turned {} deg in {} s) [tier: {}]", r1(moved), r1(b.spun), trim((r.simulated * 100.0).round() / 100.0), run_tier(&r));
    detail += &super::wear::rubbing(cx, &r, &g.parts);
    if !pass {
        detail += ". Give it a flat foot (round bottoms roll), more grip (a TPU pad) or a wider base";
    }
    Ok(Answer::Verdict(pass, detail))
}

/// The same of a print that is not solid: its walls, and of the infill behind them what that carries of solid plastic.
/// (A cube with 15% infill was given all of its corner, 587 mm³, and survived a drop that cracks it.)
fn printed_near(m: &ploceus_kernel::Mesh, core: &ploceus_sim::infill::Core, c: Vec3, radius: f64) -> f64 {
    const STEP: f64 = 0.4;
    let deep = core.sides.max(core.flats);
    let near: Vec<([Vec3; 3], f64)> = m
        .triangles
        .iter()
        .map(|t| t.map(|k| m.positions[k as usize]))
        .filter(|[a, b, d]| (crate::loads::closest_on_triangle(c, *a, *b, *d) - c).length() < radius + deep)
        .filter_map(|t| {
            let n = (t[1] - t[0]).cross(t[2] - t[0]);
            (n.length() > 1e-12).then(|| (t, core.wall([n.x, n.y, n.z].map(|x| x / n.length()))))
        })
        .collect();
    let n = (2.0 * radius / STEP).ceil() as usize;
    let low = c - v3(1.0, 1.0, 1.0) * (0.5 * STEP * n as f64);
    let mesh = super::solid_mesh(m);
    let cols = mesh.column_crossings(low.x, low.y, STEP, n, n);
    let rows = ploceus_kernel::par::map(&(0..n * n).collect::<Vec<_>>(), |&k| {
        let inside = ploceus_sim::solidmesh::solid_intervals(&cols[k]);
        let at = |l: usize| low + v3(((k % n) as f64 + 0.5) * STEP, ((k / n) as f64 + 0.5) * STEP, (l as f64 + 0.5) * STEP);
        (0..n).map(at).filter(|p| (*p - c).length() <= radius && inside.iter().any(|&(a, b)| (a..=b).contains(&p.z))).map(|p| {
            let wall = near.iter().any(|([a, b, d], wall)| (crate::loads::closest_on_triangle(p, *a, *b, *d) - p).length() <= *wall);
            if wall { 1.0 } else { core.stiff }
        }).sum::<f64>()
    });
    rows.iter().sum::<f64>() * STEP.powi(3)
}

/// Volume of a part within `radius` of `c` (mm³), from its mesh's columns.
fn volume_near(m: &ploceus_kernel::Mesh, c: Vec3, radius: f64) -> f64 {
    let mesh = super::solid_mesh(m);
    let cell = (radius / 12.0).max(0.25);
    let n = (2.0 * radius / cell).ceil() as usize;
    // (Each column stands in the middle of its cell. On their edges, a corner of 524 mm³ had 587.)
    let (x0, y0) = (c.x - 0.5 * cell * (n as f64 - 1.0), c.y - 0.5 * cell * (n as f64 - 1.0));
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
    if !(hgt > 0.0) {
        return Err("`from:` is how high it falls from, more than 0: `survives_drop(case, from: 1 m)`".into());
    }
    // What lies inside it falls with it.
    let bounds = |k: usize| cx.ev.parts[k].body.as_ref().and_then(|b| b.bounds());
    let boxes: Vec<_> = g.parts.iter().filter_map(|&k| bounds(k)).collect();
    let (mut held, mut unknown) = (Vec::new(), Vec::new());
    let mut mass = g.mass;
    for k in (0..cx.ev.parts.len()).filter(|k| !g.parts.contains(k)) {
        let Some((lo, hi)) = bounds(k) else { continue };
        if !boxes.iter().any(|(a, b)| (0..3).all(|n| lo[n] >= a[n] - 0.01 && hi[n] <= b[n] + 0.01)) {
            continue;
        }
        let name = format!("`{}`", cx.ev.parts[k].name);
        match cx.mass_g(k) {
            Ok((grams, _)) => {
                mass += grams * 1e-3;
                held.push(name);
            }
            _ => unknown.push(name),
        }
    }
    let energy = mass * G * hgt; // N·mm
    let v = (2.0 * dynamics::G * hgt).sqrt();
    // The hardest landing is on a corner with the middle of its weight straight above: all of the
    // energy goes in there. Of those corners, the one with the least behind it that can take it.
    let c = g.com;
    let far = |d: Vec3| g.mesh.positions.iter().enumerate().map(|(n, p)| ((*p - c).dot(d), n)).max_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)));
    let mut tips: Vec<usize> = ploceus_kernel::par::map(&(0..400).collect::<Vec<_>>(), |&k| {
        let z = 1.0 - (2.0 * k as f64 + 1.0) / 400.0;
        let (s, co) = (2.399963229728653 * k as f64).dsin_cos();
        let r = (1.0 - z * z).sqrt();
        far(v3(r * co, r * s, z)).map(|x| x.1)
    })
    .into_iter()
    .flatten()
    .collect();
    tips.sort_unstable();
    tips.dedup();
    let mut spots: Vec<usize> = Vec::new();
    for n in tips {
        let p = g.mesh.positions[n];
        let out = p - c;
        let near = spots.iter().any(|&m| (g.mesh.positions[m] - p).length() < 4.0);
        if spots.len() < 48 && !near && out.length() > 1e-6 && far(out.normalized()).is_some_and(|x| x.0 <= out.length() + 0.02) {
            spots.push(n);
        }
    }
    let starts: Vec<usize> = g.parts.iter().scan(0, |at, &k| { let was = *at; *at += cx.mesh(k).map_or(0, |m| m.positions.len()); Some(was) }).collect();
    let cores: Vec<_> = g.parts.iter().map(|&k| crate::printing::core_of(&cx.ev.parts[k])).collect();
    let mut worst: Option<(f64, usize, f64, Vec3)> = None;
    for &n in &spots {
        let i = g.parts[starts.partition_point(|s| *s <= n) - 1];
        let (mesh, at) = (cx.mesh(i).ok_or("did not build")?, g.mesh.positions[n]);
        let near = match &cores[g.parts.iter().position(|k| *k == i).expect("one of them")] {
            Some(core) => printed_near(&mesh, core, at, 10.0),
            None => volume_near(&mesh, at, 10.0),
        };
        let can = breaks_at(&super::made_of(&cx.ev.parts[i])?.0) * near;
        if worst.as_ref().is_none_or(|w| can < w.0) {
            worst = Some((can, i, near, g.mesh.positions[n]));
        }
    }
    let (can, i, near, at) = worst.ok_or("it has no corner to land on")?;
    let (props, guessed) = super::made_of(&cx.ev.parts[i])?;
    let assumed = if guessed { "; assumes PLA (no material given)" } else { "" };
    let pass = energy <= can;
    let down = (at - c).normalized();
    let face = super::face_toward(cx, i, at, down).map(|f| format!(" (`{f}`)")).unwrap_or_default();
    let with = if held.is_empty() { String::new() } else { format!(" with {} in it", held.join(", ")) };
    let mut detail = format!(
        "{}{with} ({}) dropped {} lands hardest on its corner at {}{face}, at {} m/s with {} J; the {} mm³ of {} within 10 mm of that point take {} J before they {}",
        g.names(cx),
        show(mass * 1e-3, Dim::MASS),
        show(hgt, Dim::LENGTH),
        pt(at),
        trim((v / 1000.0 * 100.0).round() / 100.0),
        trim((energy / 1000.0 * 1000.0).round() / 1000.0),
        trim(near.round()),
        props.name,
        trim((can / 1000.0 * 1000.0).round() / 1000.0),
        if props.brittle { "crack" } else { "crack (a dent is likely sooner)" }
    );
    if pass {
        detail += ": it survives";
    } else {
        detail += &format!(": it CRACKS there ({}x what it can take). Round that corner (a 3 mm fillet spreads the blow), put more material behind it, or use a tougher material (PETG, or a TPU bumper)", trim((energy / can * 10.0).round() / 10.0));
    }
    if !unknown.is_empty() {
        detail += &format!("; {} in it not counted: no `material` or `mass` on {}", unknown.join(", "), if unknown.len() == 1 { "it" } else { "them" });
    }
    detail += &format!(" [tier: energy method on a hard floor (all the impact energy taken within 10 mm of the corner it lands on; strength along the layers: across them about half){assumed}]");
    Ok(Answer::Verdict(pass, detail))
}

/// What a mm³ of it takes before it cracks, N·mm: what it springs back from, and for what stretches
/// first, as much on top as it can be stretched once.
fn breaks_at(m: &ploceus_sim::material::Material) -> f64 {
    let springs = m.yield_xy / m.e_xy;
    let more = if m.brittle { 0.0 } else { (if m.class.is_metal() { 0.3 * m.elongation_xy } else { m.strain_single } - springs).max(0.0) };
    m.yield_xy * (0.5 * springs + more)
}

