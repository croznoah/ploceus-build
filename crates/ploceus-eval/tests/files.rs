//! Designs in several files: `include` builds another file's parts here (its params set, its
//! parts named and placed); `use` brings in shared params. Cross-part features and checks work
//! across files, and problems point at their own file and line.

use std::path::{Path, PathBuf};

/// A folder of design files, written fresh for one test.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str, files: &[(&str, &str)]) -> Dir {
        let d = std::env::temp_dir().join(format!("ploceus-files-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for (path, text) in files {
            let p = d.join(path);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        Dir(d)
    }

    /// Build a file of the folder: the model and its digest.
    fn build(&self, file: &str) -> (ploceus_eval::Model, String) {
        let p = self.0.join(file);
        let src = std::fs::read_to_string(&p).unwrap();
        let m = ploceus_eval::evaluate_in(&src, p.parent());
        let d = ploceus_eval::digest(&m, &src, Path::new(file).file_name().unwrap().to_str().unwrap());
        (m, d)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn part<'a>(m: &'a ploceus_eval::Model, name: &str) -> &'a ploceus_eval::PartModel {
    m.parts.iter().find(|p| p.name == name).unwrap_or_else(|| panic!("no part {name}"))
}

fn bounds(m: &ploceus_eval::Model, name: &str) -> (ploceus_geom::Vec3, ploceus_geom::Vec3) {
    part(m, name).body.as_ref().unwrap().bounds().unwrap()
}

const PARAMS: &str = "param thick = 6\nlet gap = 0.5\n";
const GEAR: &str = "design gear\nuse \"../params.weave\"\nparam teeth = 20 in 8..80\npart gear material PLA {\n  body = cylinder(d: teeth, h: thick)\n  bore = cut hole(d: 5) on body.top through\n}\ncheck single_solid(gear)\n";

/// The same file twice: its params set per `include`, its part named and placed.
#[test]
fn include_sets_params_names_and_places() {
    let d = Dir::new(
        "basic",
        &[
            ("params.weave", PARAMS),
            ("parts/gear.weave", GEAR),
            ("main.weave", "design pair\nuse \"params.weave\"\nparam big = 40\ninclude \"parts/gear.weave\" (teeth: big) as a\ninclude \"parts/gear.weave\" (teeth: 10) as b at {x: 50, z: thick}\ncheck gap(a, b) >= 10\n"),
        ],
    );
    let (m, r) = d.build("main.weave");
    assert_eq!(m.errors(), 0, "{r}");
    assert_eq!(m.parts.len(), 2);
    let (lo, hi) = bounds(&m, "a");
    assert!((hi.x - lo.x - 40.0).abs() < 1e-9 && lo.z.abs() < 1e-9, "{lo:?} {hi:?}");
    let (lo, hi) = bounds(&m, "b");
    assert!((lo.x - 45.0).abs() < 1e-9 && (hi.x - 55.0).abs() < 1e-9 && (lo.z - 6.0).abs() < 1e-9, "{lo:?} {hi:?}");
    // The digest says where each part comes from; the file's own check runs for each copy.
    assert!(r.contains("part a (from parts/gear.weave, PLA)") && r.contains("part b (from parts/gear.weave, PLA)"), "{r}");
    assert!(r.contains("pass  single_solid(a)") && r.contains("pass  single_solid(b)"), "{r}");
    assert!(r.contains("pass  gap(a, b) >= 10"), "{r}");
    assert_eq!(m.part_file(0), Some("parts/gear.weave"));
    // The part file builds on its own.
    let (g, r) = d.build("parts/gear.weave");
    assert_eq!(g.errors(), 0, "{r}");
    assert_eq!(g.parts[0].name, "gear");
    assert!(!r.contains("from "), "{r}");
}

/// A lid's file includes the box it fits: built alone, both are there; in an assembly that
/// includes the box too, the box is built once. `fit`, placement on another part's faces, and
/// the checks across parts (overlap, gap, thread pairs) work across the files.
#[test]
fn a_part_file_names_the_part_it_fits() {
    let jar = "design jar\nuse \"params.weave\"\npart jar material PLA {\n  body = cylinder(d: 30, h: 20)\n  neck = add thread(d: 20, pitch: 2.5, l: 8, real: true) on body.top\n}\n";
    let lid = "design lid\nuse \"params.weave\"\ninclude \"jar.weave\"\npart lid material PLA {\n  cap = cylinder(d: 30, h: 10) on jar.body.top\n  tap = cut thread(d: 20.6, pitch: 2.5, depth: 8, real: true) on cap.bottom\n}\n";
    let bottle = "design bottle\npart bottle reference {\n  body = cylinder(d: 30, h: 60) at {x: 60}\n}\n";
    let holder = "design holder\nuse \"params.weave\"\ninclude \"bottle.weave\"\npart holder material PLA {\n  base = box(40, 40, h: 15) at {x: 60}\n  seat = cut fit(bottle, gap)\n}\n";
    let d = Dir::new(
        "fit",
        &[
            ("params.weave", PARAMS),
            ("jar.weave", jar),
            ("lid.weave", lid),
            ("bottle.weave", bottle),
            ("holder.weave", holder),
            ("all.weave", "design jar_set\nuse \"params.weave\"\ninclude \"jar.weave\"\ninclude \"lid.weave\"\ninclude \"holder.weave\"\ncheck gap(bottle, holder) >= 0.4\n"),
        ],
    );
    let (m, r) = d.build("lid.weave");
    assert_eq!(m.errors(), 0, "{r}");
    assert_eq!(m.parts.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["jar", "lid"]);
    assert!(r.contains("screw together"), "{r}");
    let (m, r) = d.build("all.weave");
    assert_eq!(m.errors(), 0, "{r}");
    assert_eq!(m.parts.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["jar", "lid", "bottle", "holder"], "{r}");
    assert!((bounds(&m, "lid").0.z - 20.0).abs() < 1e-5, "{:?} {r}", bounds(&m, "lid"));
    assert!(r.contains("screw together"), "{r}");
    assert!(r.contains("`bottle` to `holder` 0.49 mm at the closest"), "{r}");
    assert!(r.contains("pass  gap(bottle, holder) >= 0.4"), "{r}");
    assert!(!r.contains("W0520"), "{r}");
}

/// An assembly block and hardware lines in a part file are read with that file's values.
#[test]
fn joints_in_a_part_file_use_its_params() {
    let boxf = "design box\nparam swing = 110\npart box material PLA {\n  body = box(60, 40, h: 30)\n  hollow = shell body.top 2\n}\npart lid material PLA {\n  plate = box(60, 40, h: 3) on box.body.top\n}\nassembly {\n  lid hinge -x at {y: 20, z: 33} range [0, swing]\n}\n";
    let d = Dir::new("joints", &[("box.weave", boxf), ("main.weave", "include \"box.weave\" (swing: 90) as b\n")]);
    let (m, r) = d.build("main.weave");
    assert_eq!(m.errors(), 0, "{r}");
    assert_eq!(m.parts.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["b_box", "b_lid"]);
    assert_eq!(m.joints.len(), 1, "{r}");
    assert_eq!(m.joints[0].part, "b_lid");
    assert!((m.joints[0].range.1 - 90.0).abs() < 1e-9, "{:?}", m.joints[0].range);
    assert!(r.contains("moves freely"), "{r}");
}

/// Problems in an included file are shown at its own file and line, with the line that
/// includes it; values given that the file has no param for are reported where they are given.
#[test]
fn problems_point_at_their_file() {
    let bad = "design bad\nparam teeth = 20 in 8..80\npart gear material PLA {\n  body = cylinder(d: teeth * modul, h: 5)\n}\n";
    let d = Dir::new(
        "errors",
        &[
            ("parts/gear.weave", bad),
            ("ok.weave", GEAR.replace("../params.weave", "params.weave").as_str()),
            ("params.weave", PARAMS),
            ("main.weave", "design m\ninclude \"parts/gear.weave\" (teath: 3, teeth: 100)\ninclude \"ok.weave\" as g1\ninclude \"ok.weave\" (teeth: 30) as g1\ninclude \"missing.weave\"\n"),
        ],
    );
    let (m, r) = d.build("main.weave");
    assert!(r.contains("error[E0206] unknown name `modul`\n  --> parts/gear.weave:4:30"), "{r}");
    assert!(r.contains("= included at main.weave:2"), "{r}");
    assert!(r.contains("error[E0567] `parts/gear.weave` has no param `teath`\n  --> main.weave:2:"), "{r}");
    assert!(r.contains("did you mean `teeth`?"), "{r}");
    assert!(r.contains("`teeth` = 100 is outside its range 8..80"), "{r}");
    assert!(r.contains("E0565") && r.contains("with other values"), "{r}");
    assert!(r.contains("cannot read `missing.weave`"), "{r}");
    // Listed in reading order: the included file's problem where its `include` line is.
    let at = |s: &str| r.find(s).unwrap_or_else(|| panic!("{s}: {r}"));
    assert!(at("E0206") < at("E0567") && at("E0567") < at("E0565"), "{r}");
    // `ploceus check` sees the same files.
    let src = std::fs::read_to_string(d.0.join("main.weave")).unwrap();
    let (diags, sources) = ploceus_eval::check_in(&src, Some(&d.0));
    let shown: String = diags.iter().map(|x| sources.render(x, &src, "main.weave")).collect();
    assert!(shown.contains("parts/gear.weave:4:30"), "{shown}");
    let _ = m;
}

/// Names: a part name taken twice across files, a file that includes itself, a param defined
/// both in a shared file and here, and a used file's params known to the checks.
#[test]
fn names_across_files() {
    let d = Dir::new(
        "names",
        &[
            ("params.weave", PARAMS),
            ("a.weave", "part plate material PLA {\n  b = box(10, 10, h: 1)\n}\n"),
            ("b.weave", "part plate material PLA {\n  b = box(20, 20, h: 1)\n}\n"),
            ("loop1.weave", "include \"loop2.weave\"\npart l1 material PLA {\n  b = box(1, 1, h: 1)\n}\n"),
            ("loop2.weave", "include \"loop1.weave\"\npart l2 material PLA {\n  b = box(1, 1, h: 1)\n}\n"),
            ("clash.weave", "include \"a.weave\"\ninclude \"b.weave\"\n"),
            ("twice.weave", "use \"params.weave\"\nparam thick = 3\npart p material PLA {\n  b = box(1, 1, h: thick)\n}\n"),
            ("used.weave", "use \"params.weave\"\npart p material PLA {\n  b = box(10, 10, h: thick + gap)\n}\n"),
        ],
    );
    let (_, r) = d.build("clash.weave");
    assert!(r.contains("part `plate` is defined twice: `b.weave` has one, and so does `a.weave`"), "{r}");
    assert!(r.contains("include \"b.weave\" as plate_2"), "{r}");
    let (_, r) = d.build("loop1.weave");
    assert!(r.contains("E0566"), "{r}");
    let (_, r) = d.build("twice.weave");
    assert!(r.contains("`thick` is defined twice: it comes from `params.weave`"), "{r}");
    let (m, r) = d.build("used.weave");
    assert_eq!(m.errors(), 0, "{r}");
    assert!((bounds(&m, "p").1.z - 6.5).abs() < 1e-9);
    assert!(m.params.iter().any(|p| p.name == "thick"), "a used file's params are listed");
}

/// Placing an included file on another part's face; only `on`, `at`, `spin` and `tilt` place.
#[test]
fn placing_an_include() {
    let d = Dir::new(
        "place",
        &[
            ("knob.weave", "part knob material PLA {\n  k = cylinder(d: 10, h: 5)\n}\n"),
            ("main.weave", "part base material PLA {\n  b = box(40, 40, h: 8)\n}\ninclude \"knob.weave\" on base.b.top at {x: 10}\ninclude \"knob.weave\" as k2 through\n"),
        ],
    );
    let (m, r) = d.build("main.weave");
    let (lo, hi) = bounds(&m, "knob");
    assert!((lo.z - 8.0).abs() < 1e-9 && ((lo.x + hi.x) / 2.0 - 10.0).abs() < 1e-9, "{lo:?} {hi:?}");
    assert!(r.contains("E0568") && r.contains("`through` does not place an included file"), "{r}");
}

/// One copy of a feature made several times: `sockets[2]`, here and from another file.
#[test]
fn one_copy_of_a_feature() {
    let tray = "design tray\npart tray material PLA {\n  body = box(100, 50, h: 10)\n  sockets = cut hole(d: 16, depth: 8) on body.top at [{x: -25}, {x: 25}]\n}\n";
    let cup = "design cup\npart cup material PLA {\n  body = cylinder(d: 15, h: 40)\n}\n";
    let main = "design desk\ninclude \"parts/tray.weave\"\ninclude \"parts/cup.weave\" on tray.sockets[2].floor\ninclude \"parts/cup.weave\" as left on tray.sockets[1].floor\n";
    let d = Dir::new("copy", &[("parts/tray.weave", tray), ("parts/cup.weave", cup), ("desk.weave", main)]);
    let (m, digest) = d.build("desk.weave");
    assert!(!digest.contains("error["), "{digest}");
    let (lo, hi) = bounds(&m, "cup");
    assert!(((lo.x + hi.x) / 2.0 - 25.0).abs() < 1e-6 && (lo.z - 2.0).abs() < 1e-6, "cup in the second socket, on its floor: {lo:?} {hi:?}");
    let (lo, hi) = bounds(&m, "left");
    assert!(((lo.x + hi.x) / 2.0 + 25.0).abs() < 1e-6, "left in the first socket: {lo:?} {hi:?}");

    // Inside one part: placing on, at and rounding one copy.
    let one = "part plate material PLA {\n  body = box(80, 40, h: 4)\n  posts = add cylinder(d: 8, h: 10) on body.top at [{x: -25}, {x: 0}, {x: 25}]\n  tall = add cylinder(d: 4, h: 6) on posts[2].top\n  bore = cut hole(d: 3, depth: 5) on posts[3].top\n  soft = fillet posts[1].top.edges 1\n}\n";
    let d = Dir::new("copy1", &[("plate.weave", one)]);
    let (m, digest) = d.build("plate.weave");
    assert!(!digest.contains("error["), "{digest}");
    assert!(digest.contains("on posts[2].top") && digest.contains("on 1 edge"), "{digest}");
    let (lo, hi) = bounds(&m, "plate");
    assert!((hi.z - 20.0).abs() < 1e-6 && (lo.z).abs() < 1e-6);

    // A copy that is not there, and indexing what is not a feature.
    let bad = "part plate material PLA {\n  body = box(80, 40, h: 4)\n  posts = add cylinder(d: 8, h: 10) on body.top at [{x: -25}, {x: 25}]\n  tall = add cylinder(d: 4, h: 6) on posts[3].top\n  low = add cylinder(d: 4, h: 6) on body[2].top\n}\n";
    let d = Dir::new("copy2", &[("plate.weave", bad)]);
    let (_, digest) = d.build("plate.weave");
    assert!(digest.contains("`posts` has 2 copies, so there is no `posts[3]`"), "{digest}");
    assert!(digest.contains("`body` has 1 copy, so there is no `body[2]`"), "{digest}");
}

/// A lid's file includes its box bare: inside the assembly it gets the assembly's box, whatever
/// the order of the lines. A box asked for with other values after the bare line built it is
/// an error, not a quiet choice by line order.
#[test]
fn bare_include_takes_the_designs_copy() {
    let boxf = "design box\nparam w = 20 in 10..60\npart box material PLA { body = box(w, w, h: 10) }\n";
    let lid = "design lid\ninclude \"box.weave\"\npart lid material PLA { plate = plate(20, 20, t: 2) on box.body.top }\n";
    let d = Dir::new(
        "bare",
        &[
            ("parts/box.weave", boxf),
            ("parts/lid.weave", lid),
            ("first.weave", "design a\ninclude \"parts/box.weave\" (w: 50)\ninclude \"parts/lid.weave\"\n"),
            ("late.weave", "design a\ninclude \"parts/lid.weave\"\ninclude \"parts/box.weave\" (w: 50)\n"),
        ],
    );
    let (m, r) = d.build("first.weave");
    assert_eq!(m.errors(), 0, "{r}");
    assert!(!r.contains("E0565") && !r.contains("W0565"), "{r}");
    let (lo, hi) = bounds(&m, "box");
    assert!((hi.x - lo.x - 50.0).abs() < 1e-6, "{r}");
    let (m, r) = d.build("late.weave");
    assert!(m.errors() > 0 && r.contains("E0565") && r.contains("put this line before"), "{r}");
}

/// Values made in a `for`, functions and lists of a used file work in the files that use it, and
/// a part a `for` makes in an included file is `peg[2]` in the assembly too.
#[test]
fn loops_and_functions_reach_across_files() {
    let d = Dir::new(
        "loops",
        &[
            ("params.weave", "let n = 3\nlet xs = [0, 20, 45]\nfor i in 1..3 { let r[i] = 2 + i }\nlet knob(d, h: 6) = cylinder(d: d, h: h)\n"),
            ("parts/peg.weave", "design peg\nuse \"../params.weave\"\nfor i in 1..n { part peg[i] material PETG {\n  body = knob(2 * r[i]) at {x: xs[i], y: 0, z: 0}\n} }\n"),
            ("main.weave", "design pegs\nuse \"params.weave\"\ninclude \"parts/peg.weave\"\npart cap material PETG { body = knob(9, h: r[2]) on peg[2].body.top }\nfor i, x in xs { check width(peg[i]) >= 6 }\ncheck top(cap) == 6 + r[2]\n"),
        ],
    );
    let (m, r) = d.build("main.weave");
    assert_eq!(m.errors(), 0, "{r}");
    assert_eq!(m.checks.iter().filter(|c| c.pass == Some(true)).count(), 4, "{r}");
    assert!((bounds(&m, "peg3").1.x - 50.0).abs() < 0.01, "{r}");
}

/// Welds, tolerances and a plain `material` in an included file are read with that file's values and
/// mean its parts; a file of materials alone is one to `use`.
#[test]
fn an_included_file_welds_and_measures_with_its_own_values() {
    let d = Dir::new(
        "welded",
        &[
            ("metals.weave", "design metals\nmaterial my_steel from S235 { yield: 200 MPa }\n"),
            ("parts/tee.weave", "design tee\nuse \"../metals.weave\"\nparam leg = 5\nparam off = 0.05\npart base material my_steel { plate = box(120, 80, h: 10) }\npart rib material my_steel { r = box(60, 10, h: 80) at {x: 0, y: 0, z: 10} }\ntolerance base.plate.top parallelism off to A\nweld rib to base fillet leg\ndatum A base.plate.bottom\ncheck material.yield == 200 MPa\n"),
            ("main.weave", "design stand\nparam leg = 9\npart cap material PETG { c = box(20, 20, h: 5) at {x: 200, y: 0, z: 0} }\ndatum A cap.c.bottom\ninclude \"parts/tee.weave\" as t\ntolerance cap.c.top parallelism 0.4 to A\n"),
        ],
    );
    let (m, r) = d.build("main.weave");
    assert_eq!(m.errors(), 0, "{r}");
    assert!(!r.contains("W0563"), "{r}");
    assert_eq!((m.welds.len(), m.welds[0].kind), (1, ploceus_eval::welds::Kind::Fillet(5.0)), "{r}");
    assert_eq!(m.precise.len(), 4, "{r}");
    assert_eq!(m.checks[0].pass, Some(true), "{r}");
}

/// Loads in the design's own file, on parts of included files placed by their `include` line:
/// the parts' own checks are answered, with `ignore:` too, which builds the part again there.
#[test]
fn included_parts_are_simulated_where_they_stand() {
    let part = "part arm material PETG {\n  body = box(80, w, h: 8)\n  dimple = cut cylinder(d: 1, h: 1) at {x: 0, y: 0, z: 7.5}\n}\n";
    let lines = "fixed arm.body.side(-x)\nload 20 N at {x: X, y: Y, z: 38} on arm toward -z\ncheck deflection(arm, ignore: dimple) <= 5 mm\ncheck flex(arm) <= 9 mm\n";
    let whole = format!("design one\nprinter {{ material: PETG, infill: 100 }}\nparam w = 10\n{part}{}", lines.replace("X", "38").replace("Y", "0").replace("z: 38", "z: 8"));
    let d = Dir::new(
        "simulated",
        &[
            ("whole.weave", &whole),
            ("parts/arm.weave", &format!("design arm\nparam w = 10\n{part}")),
            ("main.weave", &format!("design one\nprinter {{ material: PETG, infill: 100 }}\ninclude \"parts/arm.weave\" at {{x: 100, y: 0, z: 30}}\n{}", lines.replace("X", "138").replace("Y", "0"))),
        ],
    );
    let (a, b) = (d.build("whole.weave"), d.build("main.weave"));
    // (Meshed where each stands, so the same to a hundredth, not to the last figure.)
    let said = |m: &ploceus_eval::Model| -> Vec<f64> { m.checks.iter().map(|c| c.detail.split(" is ").nth(1).and_then(|v| v.split(' ').next()).and_then(|v| v.parse().ok()).unwrap_or(f64::NAN)).collect() };
    for m in [&a, &b] {
        assert!(m.0.checks.len() == 2 && m.0.checks.iter().all(|c| c.pass == Some(true)), "{}", m.1);
    }
    for (x, y) in said(&a.0).into_iter().zip(said(&b.0)) {
        assert!((x - y).abs() < 0.02 * x, "{x} and {y}\n{}\n{}", a.1, b.1);
    }
}

/// `include` brings the parts only: a param, `let` or function of that file used here says so.
#[test]
fn a_name_of_an_included_file_says_which_line_brings_it() {
    let d = Dir::new(
        "named",
        &[
            ("d.weave", "param w = 40\nlet r = w / 4\nlet twice(x) = 2 * x\npart block material PLA {\n  body = box(w, w, h: 20)\n}\n"),
            ("a.weave", "include \"d.weave\"\npart cap material PLA {\n  body = cylinder(r: r, h: 6) on block.body.top\n}\npart cap2 material PLA {\n  body = cylinder(r: 4, h: twice(3)) at {x: 50}\n}\n"),
            ("b.weave", "use \"d.weave\"\ninclude \"d.weave\"\npart cap material PLA {\n  body = cylinder(r: r, h: twice(3)) on block.body.top\n}\n"),
        ],
    );
    let (m, r) = d.build("a.weave");
    let fixes: Vec<_> = m.diags.iter().filter_map(|d| d.fix.as_deref()).filter(|f| f.contains("add `use \"d.weave\"`")).collect();
    assert_eq!(fixes.len(), 2, "{r}");
    let (m, r) = d.build("b.weave");
    assert_eq!(m.errors(), 0, "{r}");
}
