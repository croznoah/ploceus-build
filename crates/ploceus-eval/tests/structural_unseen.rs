//! Structural checks on designs the implementation was not written against (the verifier's
//! inputs): closed forms for a bar held at both ends, a round lid, a rod under its own weight;
//! one FEA run per part and case answering every check on it; the default print orientation
//! being a face the part can rest on; creep and fatigue as the ploceus_sim laws give them; inserts
//! named by thread alone.

use ploceus_eval::{Model, evaluate};
use ploceus_eval_testmods::timing;

/// The FEA test turn, and the factor it scaled the simulation budgets by: a time limit
/// asserted under the turn must be scaled by at least that much (the budget it bounds was).
fn one() -> (ploceus_eval::sim::fea::TestTurn, f64) {
    let slow = timing::starved();
    let g = ploceus_eval::sim::fea::test_turn(slow);
    ploceus_eval::sim::fea::set_cache_dir(None);
    (g, slow)
}

fn rendered(m: &Model, src: &str) -> String {
    m.diags.iter().map(|d| d.render(src, "t.weave")).collect()
}

fn check<'a>(m: &'a Model, start: &str) -> &'a ploceus_eval::CheckReport {
    m.checks.iter().find(|c| c.text.starts_with(start)).unwrap_or_else(|| panic!("no check {start}: {:?}", m.checks.iter().map(|c| &c.text).collect::<Vec<_>>()))
}

fn value(c: &ploceus_eval::CheckReport) -> f64 {
    let after = c.detail.split(" is ").nth(1).unwrap_or_else(|| panic!("no value in {}", c.detail));
    let num: String = after.chars().take_while(|ch| ch.is_ascii_digit() || *ch == '.' || *ch == '-' || *ch == 'e').collect();
    num.parse().unwrap_or_else(|_| panic!("no number in {}", c.detail))
}

fn near(got: f64, want: f64, rel: f64, what: &str) {
    assert!((got - want).abs() <= rel * want.abs(), "{what}: got {got}, closed form {want} (within {}%)", rel * 100.0);
}

fn mat(n: &str) -> &'static ploceus_sim::material::Material {
    ploceus_sim::material::lookup(n).unwrap()
}

#[test]
fn a_bar_held_at_both_ends_matches_the_fixed_fixed_formulas() {
    let _g = one();
    let src = "printer { material: PLA }\npart bar print: -z {\n  b = box(120, 10, h: 4)\n}\nfixed bar.b.side(-x)\nfixed bar.b.side(+x)\nload 20 N at {x: 0, y: 0, z: 4} toward -z\ncheck deflection(bar) <= 3 mm\ncheck stress(bar) <= 30 MPa\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    let (p, l, e, i) = (20.0f64, 120.0f64, mat("PLA").e_xy, 10.0 * 64.0 / 12.0);
    let g = e / (2.0 * (1.0 + mat("PLA").poisson));
    // P L³ / 192 E I plus shear P L / (4 κ G A).
    near(value(check(&m, "deflection(bar")), p * l.powi(3) / (192.0 * e * i) + p * l / (4.0 * 5.0 / 6.0 * g * 40.0), 0.02, "centre deflection");
    // M = P L / 8 at the ends and the middle.
    near(value(check(&m, "stress(bar")), p * l / 8.0 * 2.0 / i, 0.02, "end stress");
    assert!(check(&m, "stress(bar").detail.contains("beam fixed at both ends"));
}

#[test]
fn a_round_lid_clamped_at_its_rim_matches_the_plate_formulas() {
    let _g = one();
    let src = "printer { material: PETG }\npart lid {\n  d = cylinder(d: 80, h: 2)\n}\nfixed lid.d.side\npressure 0.02 MPa on lid.d.top\ncheck deflection(lid) <= 2 mm\ncheck stress(lid) <= 20 MPa\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    let (q, a, t, e, nu) = (0.02f64, 40.0f64, 2.0f64, mat("PETG").e_xy, mat("PETG").poisson);
    let d = e * t.powi(3) / (12.0 * (1.0 - nu * nu));
    near(value(check(&m, "deflection(lid")), q * a.powi(4) / (64.0 * d), 0.02, "centre deflection");
    near(value(check(&m, "stress(lid")), 3.0 * q * a * a / (4.0 * t * t), 0.02, "rim stress");
}

#[test]
fn a_rod_under_its_own_weight_matches_the_uniform_load_formulas() {
    let _g = one();
    let src = "printer { material: PLA }\npart rod print: -z {\n  r = box(200, 6, h: 3)\n}\nfixed rod.r.side(-x)\ngravity\ncheck deflection(rod) <= 10 mm\ncheck stress(rod) <= 10 MPa\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    // w = ρ A g (N/mm), δ = w L⁴ / 8 E I, σ = w L² / 2 · c / I.
    let w = mat("PLA").density * 1e-9 * 18.0 * 9806.65;
    let (l, e, i) = (200.0f64, mat("PLA").e_xy, 6.0 * 27.0 / 12.0);
    near(value(check(&m, "deflection(rod")), w * l.powi(4) / (8.0 * e * i), 0.02, "tip deflection");
    near(value(check(&m, "stress(rod")), w * l * l / 2.0 * 1.5 / i, 0.02, "root stress");
}

#[test]
fn one_fea_run_answers_every_check_on_a_part() {
    let _g = one();
    ploceus_eval::sim::fea::clear_memo();
    // A hole splits the section: not a clean beam; a pad near its tip makes it more than one
    // thickness: not a flat plate. So FEA; a deflection at a point and a stress check on the
    // same part and case must share one run (and so one budget).
    let src = "printer { material: PETG }\npart arm print: -z {\n  bar = box(100, 20, h: 5)\n  holes = cut hole(d: 8) on bar.top at {x: 0, y: 0} through\n  pad = add box(6, 20, h: 2) on bar.top at {x: 40, y: 0}\n}\nfixed arm.bar.side(-x)\nload 10 N at arm.bar.side(+x) toward -z\ncheck stress(arm) <= 40 MPa\ncheck deflection(arm, at: {x: 0, y: 8, z: 5}) <= 20 mm\ncheck deflection(arm, at: arm.bar.side(+x)) <= 20 mm\n";
    let m = evaluate(src);
    let tier = |c: &ploceus_eval::CheckReport| c.detail.split("[FEA: ").nth(1).and_then(|t| t.split(';').next()).map(str::to_string).unwrap_or_else(|| panic!("not FEA: {}", c.detail));
    let (a, b, c) = (tier(&m.checks[0]), tier(&m.checks[1]), tier(&m.checks[2]));
    assert_eq!(a, b, "{} / {}", m.checks[0].detail, m.checks[1].detail);
    assert_eq!(a, c);
    // Each deflection is at its own point, not the peak.
    assert!(m.checks[1].detail.contains("at (0, 8, 5)") && !m.checks[1].detail.contains("its peak"), "{}", m.checks[1].detail);
    assert!(value(&m.checks[1]) < value(&m.checks[2]), "{} / {}", m.checks[1].detail, m.checks[2].detail);
    // The fact the build writes is that run's.
    assert!(m.notes.iter().any(|n| n.starts_with("structural: `arm` case main, FEA: ") && n.contains(&a)), "{:?}", m.notes);
}

#[test]
fn the_default_print_orientation_is_as_modelled() {
    let _g = one();
    // With no `print:`, a part is read lying as modelled, as the printing notes, supports and
    // exports take it, whichever of its faces is largest.
    let src = "printer { material: PLA }\npart beam {\n  base = box(10, 40, h: 10)\n  arm = add box(6, 12, h: 60) on base.side(+x)\n}\nfixed beam.base.side(-x)\nload 10 N at beam.arm.top toward +y\ncheck stress(beam) <= 20 MPa\n";
    let m = evaluate(src);
    let n = m.notes.iter().find(|n| n.starts_with("structural: `beam`")).unwrap();
    assert!(n.contains("as modelled, its -z side down"), "{n}");
    // A plain plate lies on its bottom.
    let m = evaluate("printer { material: PLA }\npart p {\n  b = box(80, 10, h: 4)\n}\nfixed p.b.side(-x)\nload 1 N at p.b.side(+x) toward -z\n");
    let n = m.notes.iter().find(|n| n.starts_with("structural: `p`")).unwrap();
    assert!(n.contains("its -z side down"), "{n}");
}

#[test]
fn creep_follows_the_creep_law_and_says_why_it_fails() {
    let _g = one();
    let base = "printer { material: PLA }\npart lever print: -z {\n  bar = box(60, 8, h: 3)\n}\nfixed lever.bar.side(-x)\nload 2 N at lever.bar.side(+x) toward -z\n";
    let m = evaluate(&format!("{base}check stress(lever) <= 100 MPa\ncheck deflection(lever) <= 100 mm\ncheck creep(lever, for: 30 days) <= 10 mm\ncheck creep(lever, for: 1 year, temp: 50 degC) <= 30 mm\ncheck creep(lever, for: 1 year, temp: 70 degC) <= 30 mm\n"));
    let (s, d0) = (value(&m.checks[0]), value(&m.checks[1]));
    // Thirty days at room temperature: the elastic deflection times the law's growth.
    let r = ploceus_sim::creep::creep(mat("PLA"), s, 30.0 * 24.0, 23.0);
    assert!(!r.fails);
    near(value(&m.checks[2]), d0 * r.growth, 0.02, "creep deflection");
    assert_eq!(m.checks[2].pass, Some(true), "{}", m.checks[2].detail);
    // A year at 50 °C: it does not rupture within the year, it strains past half its
    // elongation; the detail says so, not "rupture".
    let r = ploceus_sim::creep::creep(mat("PLA"), s, 24.0 * 365.25, 50.0);
    assert!(r.fails && r.rupture_hours > 24.0 * 365.25, "{r:?}");
    let c = &m.checks[3];
    assert_eq!(c.pass, Some(false), "{}", c.detail);
    assert!(c.detail.contains("elongation at break") && !c.detail.contains("breaks by creep rupture"), "{}", c.detail);
    assert!(c.detail.contains("after 1 year at") && !c.detail.contains("1 years"), "{}", c.detail);
    // Past the heat deflection temperature: it sags.
    assert!(m.checks[4].detail.contains("heat deflection temperature"), "{}", m.checks[4].detail);
}

#[test]
fn fatigue_is_the_allowed_amplitude_over_the_goodman_amplitude() {
    let _g = one();
    let src = "printer { material: PLA }\npart lever print: -z {\n  bar = box(60, 8, h: 3)\n}\nfixed lever.bar.side(-x)\nload 2 N at lever.bar.side(+x) toward -z cycles: 1000000\ncheck stress(lever) <= 100 MPa\ncheck fatigue(lever) >= 2\ncheck fatigue(lever, reversed: true) >= 2\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    let s = value(&m.checks[0]);
    let p = mat("PLA");
    let allowed = ploceus_sim::fatigue::allowed_amplitude(p, 1e6, 0.0);
    // From nothing to s: amplitude and mean s/2, Goodman: s/2 / (1 - s/2 / UTS).
    let goodman = 0.5 * s / (1.0 - 0.5 * s / p.tensile_xy);
    near(value(&m.checks[1]), allowed / goodman, 0.02, "fatigue factor, from nothing");
    // Fully reversed: amplitude s, no mean.
    near(value(&m.checks[2]), allowed / s, 0.02, "fatigue factor, reversed");
}

#[test]
fn an_insert_named_by_its_thread_has_its_common_length() {
    let _g = one();
    let src = "printer { material: PETG }\npart shell {\n  body = box(70, 40, h: 20)\n  hollow = shell body.top 2\n  bosses = add cylinder(d: 8, h: 18) on hollow.floor at {x: -28, y: 0}, {x: 28, y: 0}\n  pockets = cut hole(d: 4, depth: 6) on bosses.top\n}\npart cover {\n  plate = box(70, 40, h: 2) on shell.body.top\n  screws = cut hole(M3 clearance) on plate.top at {x: -28, y: 0}, {x: 28, y: 0} through\n}\nhardware M3 insert x2 at shell.pockets\nhardware M3x8 socket x2 at cover.screws\ncheck pullout(shell.pockets) >= 100 N\ncheck pullout(cover.screws) >= 100 N\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    let one = ploceus_sim::fasteners::heat_set_insert(mat("PETG"), 4.6, 5.7, None).pullout;
    near(value(&m.checks[0]), 2.0 * one, 0.01, "two M3 inserts");
    // The screws go into the inserts: the check names the one that answers.
    assert!(m.checks[1].detail.contains("`pullout(shell.pockets)`"), "{}", m.checks[1].detail);
}

#[test]
fn a_screw_fix_offers_an_insert_line_that_builds() {
    let _g = one();
    let src = "printer { material: PLA }\npart box {\n  body = box(60, 40, h: 25)\n  hollow = shell body.top 2\n  posts = add cylinder(d: 7, h: 23) on hollow.floor at corners(48, 28)\n  pilot = cut hole(M3 tap, depth: 4) on posts.top\n}\ncheck pullout(box.pilot) >= 5000 N\nhardware M3x4 socket x4 at box.pilot\n";
    let m = evaluate(src);
    let c = check(&m, "pullout(box.pilot");
    assert_eq!(c.pass, Some(false), "{}", c.detail);
    let fix = ploceus_eval::finding::from_check(c).fix.expect("a fix");
    let line = fix.rsplit('`').nth(1).expect("a line in backticks").to_string();
    assert!(line.starts_with("hardware M3 insert x4 at box.pilot"), "{fix}");
    // The line builds and the check then reads the insert.
    let fixed = src.replace("hardware M3x4 socket x4 at box.pilot", &line);
    let m2 = evaluate(&fixed);
    assert_eq!(m2.errors(), 0, "{}", rendered(&m2, &fixed));
    assert!(check(&m2, "pullout(box.pilot").detail.contains("heat-set insert"), "{}", check(&m2, "pullout(box.pilot").detail);
}

#[test]
fn the_fea_budget_is_shared_so_every_part_gets_an_answer() {
    let (_g, budget_scale) = one();
    ploceus_eval::sim::fea::clear_memo();
    // Three L brackets: none is a clean beam, so each stress check needs FEA. The first run must
    // not take the whole 2 s and leave the others unanswered.
    let l = |n: &str, x: f64| format!("part {n} material PLA {{\n  up = box(10, 6, h: 50) at {{x: {x}}}\n  out = add box(10, 6, h: 30) on up.side(+y) at {{z: 47}}\n}}\nfixed {n}.up.bottom\nload 10 N at {n}.out.top toward -z\ncheck stress({n}) <= 30 MPa\n");
    let src = format!("printer {{ material: PETG }}\n{}{}{}", l("a", 0.0), l("b", 40.0), l("c", 80.0));
    let slow = timing::starved().max(budget_scale);
    let t0 = std::time::Instant::now();
    let m = evaluate(&src);
    let took = t0.elapsed();
    for c in &m.checks {
        assert!(c.pass == Some(true) && c.detail.contains("[FEA: "), "{}", c.detail);
    }
    // The same bracket three times: the same answer (to the digest's rounding, within 2%).
    let (a, c) = (value(&m.checks[0]), value(&m.checks[2]));
    near(a, c, 0.02, "same bracket, same stress");
    // Inside the build's budget (with slack for a loaded machine).
    assert!(took.as_secs_f64() < timing::scale(6.0, slow), "{took:?}");
}

#[test]
fn a_point_off_the_part_and_a_floppy_part_are_said_so() {
    let _g = one();
    let src = "part a material PLA {\n  bar = box(80, 10, h: 4)\n}\npart b material: TPU {\n  bar = box(80, 10, h: 4) at {y: 30}\n}\nfixed a.bar.side(-x)\nfixed b.bar.side(-x)\nload 5 N at a.bar.side(+x) toward -z\nload 5 N at b.bar.side(+x) toward -z\ncheck deflection(a, at: b.bar.top) <= 1 mm\ncheck deflection(b) <= 10 mm\n";
    let m = evaluate(src);
    // Another part's face is not a place on `a`.
    assert_eq!(m.checks[0].pass, None, "{}", m.checks[0].detail);
    assert!(m.checks[0].detail.contains("outside `a`"), "{}", m.checks[0].detail);
    // TPU bends far past what linear theory covers: the check fails and says the figure is rough.
    assert_eq!(m.checks[1].pass, Some(false));
    assert!(m.checks[1].detail.contains("linear theory is off"), "{}", m.checks[1].detail);
}

#[test]
fn buckling_near_the_limit_never_reports_a_cut_short_eigen_solve() {
    let _g = one();
    ploceus_eval::sim::fea::clear_memo();
    // Euler gives 1.11 against a limit of 1: near, so FEA buckling is tried inside the build's
    // budget. Whether or not it converges in time on this machine, the answer is Euler's or a
    // converged FEA one, never the overestimate of an unfinished Lanczos run.
    let src = "printer { material: PLA }\npart post print: -y {\n  c = box(6, 6, h: 120)\n}\nfixed post.c.bottom\nload 50 N at post.c.top toward -z\ncheck buckling(post) >= 1\n";
    let m = evaluate(src);
    let e = mat("PLA").e_xy;
    let pcr = std::f64::consts::PI.powi(2) * e * (6f64.powi(4) / 12.0) / (240.0f64).powi(2);
    near(value(&m.checks[0]), pcr / 50.0, 0.06, "buckling factor");
}

#[test]
fn a_part_too_thin_to_mesh_in_the_budget_is_refused_at_once() {
    let (_g, budget_scale) = one();
    ploceus_eval::sim::fea::clear_memo();
    // A 1 mm plate 160 mm across with ribs under it: not a clean case nor one thickness, and its
    // first mesh is far past what solves in 2 s. Refused before meshing, with `fine: true` to ask
    // for it.
    let src = "printer { material: PLA }\npart lid {\n  p = box(160, 160, h: 1)\n  ribs = add box(160, 1, h: 5) on p.top at [for i in 0..11: {x: 0, y: -77 + i*14}]\n}\nfixed lid.p.bottom\npressure 0.01 MPa on lid.ribs.top\ncheck deflection(lid) <= 1 mm\n";
    let slow = timing::starved().max(budget_scale);
    let t0 = std::time::Instant::now();
    let m = evaluate(src);
    assert!(t0.elapsed().as_secs_f64() < timing::scale(1.5, slow), "{:?}", t0.elapsed());
    assert_eq!(m.checks[0].pass, None, "{}", m.checks[0].detail);
    assert!(m.checks[0].detail.contains("tetrahedra") && m.checks[0].detail.contains("`fine: true`"), "{}", m.checks[0].detail);
}

#[test]
fn a_thin_plate_held_all_under_is_answered_one_element_through() {
    let _g = one();
    ploceus_eval::sim::fea::clear_memo();
    let m = evaluate("printer { material: PLA }\npart lid {\n  p = box(100, 100, h: 2)\n}\nfixed lid.p.bottom\npressure 0.01 MPa on lid.p.top\ncheck deflection(lid) <= 1 mm\ncheck stress(lid) <= 1 MPa\n");
    assert_eq!(m.checks[0].pass, Some(true), "{}", m.checks[0].detail);
    // It is only pressed: no more than the pressure itself.
    assert!((0.004..0.013).contains(&value(&m.checks[1])), "{}", m.checks[1].detail);
}

#[test]
fn a_snap_fix_writes_the_longer_arm_and_it_passes() {
    let _g = one();
    let src = "printer { material: PETG }\npart cover {\n  plate = box(70, 40, h: 2)\n  catch = add snap_hook(w: 6, overlap: 1) on plate.bottom at {x: 0, y: 16} toward +y\n}\ncheck snap_strain(cover.catch) <= 0.0075\n";
    let m = evaluate(src);
    let c = &m.checks[0];
    assert_eq!(c.pass, Some(false), "{}", c.detail);
    let fix = ploceus_eval::finding::from_check(c).fix.expect("a fix");
    // `catch = add snap_hook(w: 6, overlap: 1, t: 1.6, l: 18) …`: its arguments go in the line.
    let args = fix.split("snap_hook(").last().and_then(|r| r.split(')').next()).expect("a snap_hook line");
    assert!(args.contains("l: "), "{fix}");
    let fixed = src.replace("snap_hook(w: 6, overlap: 1)", &format!("snap_hook({args})"));
    let m2 = evaluate(&fixed);
    assert_eq!(m2.errors(), 0, "{}", rendered(&m2, &fixed));
    assert_eq!(m2.checks[0].pass, Some(true), "{}", m2.checks[0].detail);
}
