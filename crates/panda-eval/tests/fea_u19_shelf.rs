//! Fine FEA on the u19 monitor shelf (eval round u5): a 0.8 mm fillet hung fine FEA far past
//! its 20 s budget in the mesher, and a point load next to the deck's end was taken for a sharp
//! inside edge, so the "peak away from it" came from far-off nodes and the safety factor jumped
//! between 79 and 1237 on near-identical geometry.

use panda_eval::evaluate;
use std::sync::Mutex;
use std::time::{Duration, Instant};

static ONE: Mutex<()> = Mutex::new(());

fn one() -> std::sync::MutexGuard<'static, ()> {
    let g = ONE.lock().unwrap_or_else(|e| e.into_inner());
    panda_eval::sim::fea::set_cache_dir(None);
    panda_eval::sim::fea::clear_memo();
    g
}

/// The design as the agent left it: 160 mm wide, chamfered fence, a 300 g point load near the
/// deck's back end.
const FINAL: &str = r#"design monitor_shelf "Clamp-on shelf for a monitor top edge: webcam + 300 g speaker"

param bezel = 28          // monitor top thickness
param slope = 25          // rear slope from vertical, degrees (typical 20-30)
param t = 4               // shelf plate thickness
param clr = 0.3           // fit clearance to the bezel
let lip_t = 2.5
let lclr = clr
let y_front = -lclr - lip_t          // shelf front edge flush with the front lip
let y_back = y_front + 70
let s = tan(slope)
let leg_h = 38
let leg_t = 5
let lip_h = 9
let fence_h = 6
let y0 = bezel + clr                // leg inner face at the top
let foot_y = y0 + leg_h * s         // leg inner face at the bottom

part monitor reference {
  bez = polygon([0, 0], [bezel, 0], [bezel + 60 * s, -60], [0, -60], h: 300) at {x: -150, y: 0, z: 0} along +x
}

part shelf material PLA print: -x {
  seat  = box(160, y0 - y_front, h: t) at {x: 0, y: (y_front + y0) / 2, z: 0}
  deck  = add box(160, y_back - y0, h: t) at {x: 0, y: (y0 + y_back) / 2, z: 0}
  // front lip hooks over the screen bezel
  lip   = add polygon([y_front, 0], [-lclr, 0], [-lclr, -lip_h], [y_front + 1, -lip_h], [y_front, -lip_h + 1], h: 160) at {x: -80, y: 0, z: 0} along +x
  // rear leg + diagonal brace: a full-width triangle truss resting on the sloped back
  leg   = add polygon([y0, 0], [foot_y, -leg_h], [foot_y + leg_t, -leg_h], [y0 + leg_t + 2, 0], h: 160) at {x: -80, y: 0, z: 0} along +x
  brace = add polygon([foot_y + 1, -leg_h + 4], [foot_y + leg_t, -leg_h], [y_back - 4, 0], [y_back - 10, 0], h: 160) at {x: -80, y: 0, z: 0} along +x
  // front lip on top so the speaker can't slide off (sloped back face, prints without support on its side)
  fence = add polygon([y_front, t], [y_front, t + fence_h], [y_front + 2, t + fence_h], [y_front + 4, t], h: 160) at {x: -80, y: 0, z: 0} along +x
  soft  = chamfer fence.top.edges 0.6
  foot  = chamfer edges(seat.side(-x), [seat, lip, leg]) 0.4
}

check single_solid(shelf)
check min_wall(shelf) >= 1.6
check moves(shelf, load: 300 g at {x: 70, y: 3, z: 4}) <= 1 mm
check moves(shelf, load: 300 g at {x: 70, y: 66, z: 4}) <= 1 mm
check moves(shelf, load: 300 g at {x: 0, y: 30, z: 4}) <= 1 mm
fixed shelf.seat.bottom, shelf.leg.side(1)
load 300 g at {x: 70, y: 66, z: 4}
check deflection(shelf, at: {x: 70, y: 66, z: 4}, fine: true) <= 1 mm
check safety_factor(shelf, fine: true) >= 3
check fits_bed(shelf, bed: size(220, 220, 250))
"#;

/// A 20 mm wide strip of it with the fence's top edges filleted 0.8 mm.
const FILLET: &str = r#"design monitor_shelf "Clamp-on shelf for a monitor top edge: webcam + 300 g speaker"

param bezel = 28          // monitor top thickness
param slope = 25          // rear slope from vertical, degrees (typical 20-30)
param t = 4               // shelf plate thickness
param clr = 0.3           // fit clearance to the bezel
let lip_t = 2.5
let lclr = clr
let y_front = -lclr - lip_t          // shelf front edge flush with the front lip
let y_back = y_front + 70
let s = tan(slope)
let leg_h = 38
let leg_t = 5
let lip_h = 9
let fence_h = 6
let y0 = bezel + clr                // leg inner face at the top
let foot_y = y0 + leg_h * s         // leg inner face at the bottom

part monitor reference {
  bez = polygon([0, 0], [bezel, 0], [bezel + 60 * s, -60], [0, -60], h: 300) at {x: -150, y: 0, z: 0} along +x
}

part shelf material PLA print: -x {
  seat  = box(20, y0 - y_front, h: t) at {x: 0, y: (y_front + y0) / 2, z: 0}
  deck  = add box(20, y_back - y0, h: t) at {x: 0, y: (y0 + y_back) / 2, z: 0}
  // front lip hooks over the screen bezel
  lip   = add polygon([y_front, 0], [-lclr, 0], [-lclr, -lip_h], [y_front + 1, -lip_h], [y_front, -lip_h + 1], h: 20) at {x: -10, y: 0, z: 0} along +x
  // rear leg + diagonal brace: a full-width triangle truss resting on the sloped back
  leg   = add polygon([y0, 0], [foot_y, -leg_h], [foot_y + leg_t, -leg_h], [y0 + leg_t + 2, 0], h: 20) at {x: -10, y: 0, z: 0} along +x
  brace = add polygon([foot_y + 1, -leg_h + 4], [foot_y + leg_t, -leg_h], [y_back - 4, 0], [y_back - 10, 0], h: 20) at {x: -10, y: 0, z: 0} along +x
  // front lip on top so the speaker can't slide off (sloped back face, prints without support on its side)
  fence = add polygon([y_front, t], [y_front, t + fence_h], [y_front + 2, t + fence_h], [y_front + 4, t], h: 20) at {x: -10, y: 0, z: 0} along +x
  soft  = fillet fence.top.edges 0.8
}

check single_solid(shelf)
check min_wall(shelf) >= 1.6
fixed shelf.seat.bottom, shelf.leg.side(1)
load 300 g at {x: 0, y: 66, z: 4}
check deflection(shelf, at: {x: 0, y: 66, z: 4}, fine: true) <= 1 mm
check safety_factor(shelf, fine: true) >= 3
check fits_bed(shelf, bed: size(220, 220, 250))
"#;

fn check<'a>(m: &'a panda_eval::Model, start: &str) -> &'a panda_eval::CheckReport {
    m.checks.iter().find(|c| c.text.starts_with(start)).unwrap_or_else(|| panic!("no check {start}: {:?}", m.checks.iter().map(|c| &c.text).collect::<Vec<_>>()))
}

/// The number after the first " is " in a check's detail.
fn value(detail: &str) -> f64 {
    let after = detail.split(" is ").nth(1).unwrap_or_else(|| panic!("no value in {detail}"));
    let num: String = after.chars().take_while(|ch| ch.is_ascii_digit() || *ch == '.').collect();
    num.parse().unwrap_or_else(|_| panic!("no number in {detail}"))
}

/// A figure written as `<what> <number> MPa` in the detail.
fn mpa(detail: &str, what: &str) -> f64 {
    let after = detail.split(what).nth(1).unwrap_or_else(|| panic!("no {what} in {detail}"));
    let num: String = after.trim_start().chars().take_while(|ch| ch.is_ascii_digit() || *ch == '.').collect();
    num.parse().unwrap_or_else(|_| panic!("no number after {what} in {detail}"))
}

#[test]
fn fine_fea_with_a_small_fillet_answers_or_refuses_inside_its_budget() {
    let _g = one();
    let t0 = Instant::now();
    let m = evaluate(FILLET);
    let took = t0.elapsed();
    assert_eq!(m.errors(), 0);
    // 20 s of FEA, and what cannot be stopped mid-step (a solve's last iteration)
    assert!(took < Duration::from_secs(30), "took {took:?}");
    for start in ["deflection(shelf", "safety_factor(shelf"] {
        let c = check(&m, start);
        match c.pass {
            Some(_) => assert!(c.detail.contains("FEA:"), "{}", c.detail),
            // a refusal names the faces that cost the time, and what to change
            None => assert!(c.detail.contains("`shelf.soft.") && c.detail.contains("larger radius"), "{}", c.detail),
        }
    }
}

#[test]
fn the_shelf_point_load_gives_a_sensible_stable_safety_factor() {
    let _g = one();
    let mut sf = Vec::new();
    // the design, and the same without its 0.4 mm foot chamfer (the agent's previous build)
    let nofoot = FINAL.replace("  foot  = chamfer edges(seat.side(-x), [seat, lip, leg]) 0.4\n", "");
    assert_ne!(nofoot, FINAL);
    for src in [FINAL, nofoot.as_str()] {
        let m = evaluate(src);
        let c = check(&m, "safety_factor(shelf");
        assert_eq!(c.pass, Some(true), "{}", c.detail);
        assert!(!c.detail.contains("sharp inside edge"), "{}", c.detail);
        assert!(c.detail.contains("under the point load") && c.detail.contains("spread it over the face"), "{}", c.detail);
        let n = m.notes.iter().map(|d| d.text.clone()).find(|t| t.starts_with("structural: `shelf`")).expect("structural note");
        // never a von Mises peak below a stress component of the same solution
        assert!(mpa(&n, "stress") >= mpa(&n, "pulls the layers apart at"), "{n}");
        sf.push(value(&c.detail));
    }
    // 300 g on a 4 mm deck 1.2 mm from its end, 4 mm past the brace: about 0.2-0.6 MPa there
    for s in &sf {
        assert!((20.0..=600.0).contains(s), "{sf:?}");
    }
    assert!(sf[0] / sf[1] < 3.0 && sf[1] / sf[0] < 3.0, "{sf:?}");
}
