//! Designs in several files: `include` builds another file's parts here (its params set, its
//! parts named and placed); `use` brings in shared params. Cross-part features and checks work
//! across files, and problems point at their own file and line.

use std::path::{Path, PathBuf};

/// A folder of design files, written fresh for one test.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str, files: &[(&str, &str)]) -> Dir {
        let d = std::env::temp_dir().join(format!("panda-files-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for (path, text) in files {
            let p = d.join(path);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        Dir(d)
    }

    /// Build a file of the folder: the model and its digest.
    fn build(&self, file: &str) -> (panda_eval::Model, String) {
        let p = self.0.join(file);
        let src = std::fs::read_to_string(&p).unwrap();
        let m = panda_eval::evaluate_in(&src, p.parent());
        let d = panda_eval::digest(&m, &src, Path::new(file).file_name().unwrap().to_str().unwrap());
        (m, d)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn part<'a>(m: &'a panda_eval::Model, name: &str) -> &'a panda_eval::PartModel {
    m.parts.iter().find(|p| p.name == name).unwrap_or_else(|| panic!("no part {name}"))
}

fn bounds(m: &panda_eval::Model, name: &str) -> (panda_geom::Vec3, panda_geom::Vec3) {
    part(m, name).body.as_ref().unwrap().bounds().unwrap()
}

const PARAMS: &str = "param thick = 6\nlet gap = 0.5\n";
const GEAR: &str = "design gear\nuse \"../params.panda\"\nparam teeth = 20 in 8..80\npart gear {\n  body = cylinder(d: teeth, h: thick)\n  bore = cut hole(d: 5) on body.top through\n}\ncheck single_solid(gear)\n";

/// The same file twice: its params set per `include`, its part named and placed.
#[test]
fn include_sets_params_names_and_places() {
    let d = Dir::new(
        "basic",
        &[
            ("params.panda", PARAMS),
            ("parts/gear.panda", GEAR),
            ("main.panda", "design pair\nuse \"params.panda\"\nparam big = 40\ninclude \"parts/gear.panda\" (teeth: big) as a\ninclude \"parts/gear.panda\" (teeth: 10) as b at {x: 50, z: thick}\ncheck gap(a, b) >= 10\n"),
        ],
    );
    let (m, r) = d.build("main.panda");
    assert_eq!(m.errors(), 0, "{r}");
    assert_eq!(m.parts.len(), 2);
    let (lo, hi) = bounds(&m, "a");
    assert!((hi.x - lo.x - 40.0).abs() < 1e-9 && lo.z.abs() < 1e-9, "{lo:?} {hi:?}");
    let (lo, hi) = bounds(&m, "b");
    assert!((lo.x - 45.0).abs() < 1e-9 && (hi.x - 55.0).abs() < 1e-9 && (lo.z - 6.0).abs() < 1e-9, "{lo:?} {hi:?}");
    // The digest says where each part comes from; the file's own check runs for each copy.
    assert!(r.contains("part a (from parts/gear.panda)") && r.contains("part b (from parts/gear.panda)"), "{r}");
    assert!(r.contains("pass  single_solid(a)") && r.contains("pass  single_solid(b)"), "{r}");
    assert!(r.contains("pass  gap(a, b) >= 10"), "{r}");
    assert_eq!(m.part_file(0), Some("parts/gear.panda"));
    // The part file builds on its own.
    let (g, r) = d.build("parts/gear.panda");
    assert_eq!(g.errors(), 0, "{r}");
    assert_eq!(g.parts[0].name, "gear");
    assert!(!r.contains("from "), "{r}");
}

/// A lid's file includes the box it fits: built alone, both are there; in an assembly that
/// includes the box too, the box is built once. `fit`, placement on another part's faces, and
/// the checks across parts (overlap, gap, thread pairs) work across the files.
#[test]
fn a_part_file_names_the_part_it_fits() {
    let jar = "design jar\nuse \"params.panda\"\npart jar {\n  body = cylinder(d: 30, h: 20)\n  neck = add thread(d: 20, pitch: 2.5, l: 8, real: true) on body.top\n}\n";
    let lid = "design lid\nuse \"params.panda\"\ninclude \"jar.panda\"\npart lid {\n  cap = cylinder(d: 30, h: 10) on jar.body.top\n  tap = cut thread(d: 20.6, pitch: 2.5, depth: 8, real: true) on cap.bottom\n}\n";
    let bottle = "design bottle\npart bottle reference {\n  body = cylinder(d: 30, h: 60) at {x: 60}\n}\n";
    let holder = "design holder\nuse \"params.panda\"\ninclude \"bottle.panda\"\npart holder {\n  base = box(40, 40, h: 15) at {x: 60}\n  seat = cut fit(bottle, gap)\n}\n";
    let d = Dir::new(
        "fit",
        &[
            ("params.panda", PARAMS),
            ("jar.panda", jar),
            ("lid.panda", lid),
            ("bottle.panda", bottle),
            ("holder.panda", holder),
            ("all.panda", "design jar_set\nuse \"params.panda\"\ninclude \"jar.panda\"\ninclude \"lid.panda\"\ninclude \"holder.panda\"\ncheck gap(bottle, holder) >= 0.4\n"),
        ],
    );
    let (m, r) = d.build("lid.panda");
    assert_eq!(m.errors(), 0, "{r}");
    assert_eq!(m.parts.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["jar", "lid"]);
    assert!(r.contains("screw together"), "{r}");
    let (m, r) = d.build("all.panda");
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
    let boxf = "design box\nparam swing = 110\npart box {\n  body = box(60, 40, h: 30)\n  hollow = shell body.top 2\n}\npart lid {\n  plate = box(60, 40, h: 3) on box.body.top\n}\nassembly {\n  lid hinge -x at {y: 20, z: 33} range [0, swing]\n}\n";
    let d = Dir::new("joints", &[("box.panda", boxf), ("main.panda", "include \"box.panda\" (swing: 90) as b\n")]);
    let (m, r) = d.build("main.panda");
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
    let bad = "design bad\nparam teeth = 20 in 8..80\npart gear {\n  body = cylinder(d: teeth * modul, h: 5)\n}\n";
    let d = Dir::new(
        "errors",
        &[
            ("parts/gear.panda", bad),
            ("ok.panda", GEAR.replace("../params.panda", "params.panda").as_str()),
            ("params.panda", PARAMS),
            ("main.panda", "design m\ninclude \"parts/gear.panda\" (teath: 3, teeth: 100)\ninclude \"ok.panda\" as g1\ninclude \"ok.panda\" (teeth: 30) as g1\ninclude \"missing.panda\"\n"),
        ],
    );
    let (m, r) = d.build("main.panda");
    assert!(r.contains("error[E0206] unknown name `modul`\n  --> parts/gear.panda:4:30"), "{r}");
    assert!(r.contains("= included at main.panda:2"), "{r}");
    assert!(r.contains("error[E0567] `parts/gear.panda` has no param `teath`\n  --> main.panda:2:"), "{r}");
    assert!(r.contains("did you mean `teeth`?"), "{r}");
    assert!(r.contains("`teeth` = 100 is outside its range 8..80"), "{r}");
    assert!(r.contains("E0565") && r.contains("with other values"), "{r}");
    assert!(r.contains("cannot read `missing.panda`"), "{r}");
    // Listed in reading order: the included file's problem where its `include` line is.
    let at = |s: &str| r.find(s).unwrap_or_else(|| panic!("{s}: {r}"));
    assert!(at("E0206") < at("E0567") && at("E0567") < at("E0565"), "{r}");
    // `panda check` sees the same files.
    let src = std::fs::read_to_string(d.0.join("main.panda")).unwrap();
    let (diags, sources) = panda_eval::check_in(&src, Some(&d.0));
    let shown: String = diags.iter().map(|x| sources.render(x, &src, "main.panda")).collect();
    assert!(shown.contains("parts/gear.panda:4:30"), "{shown}");
    let _ = m;
}

/// Names: a part name taken twice across files, a file that includes itself, a param defined
/// both in a shared file and here, and a used file's params known to the checks.
#[test]
fn names_across_files() {
    let d = Dir::new(
        "names",
        &[
            ("params.panda", PARAMS),
            ("a.panda", "part plate {\n  b = box(10, 10, h: 1)\n}\n"),
            ("b.panda", "part plate {\n  b = box(20, 20, h: 1)\n}\n"),
            ("loop1.panda", "include \"loop2.panda\"\npart l1 {\n  b = box(1, 1, h: 1)\n}\n"),
            ("loop2.panda", "include \"loop1.panda\"\npart l2 {\n  b = box(1, 1, h: 1)\n}\n"),
            ("clash.panda", "include \"a.panda\"\ninclude \"b.panda\"\n"),
            ("twice.panda", "use \"params.panda\"\nparam thick = 3\npart p {\n  b = box(1, 1, h: thick)\n}\n"),
            ("used.panda", "use \"params.panda\"\npart p {\n  b = box(10, 10, h: thick + gap)\n}\n"),
        ],
    );
    let (_, r) = d.build("clash.panda");
    assert!(r.contains("part `plate` is defined twice: `b.panda` has one, and so does `a.panda`"), "{r}");
    assert!(r.contains("include \"b.panda\" as plate_2"), "{r}");
    let (_, r) = d.build("loop1.panda");
    assert!(r.contains("E0566"), "{r}");
    let (_, r) = d.build("twice.panda");
    assert!(r.contains("`thick` is defined twice: it comes from `params.panda`"), "{r}");
    let (m, r) = d.build("used.panda");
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
            ("knob.panda", "part knob {\n  k = cylinder(d: 10, h: 5)\n}\n"),
            ("main.panda", "part base {\n  b = box(40, 40, h: 8)\n}\ninclude \"knob.panda\" on base.b.top at {x: 10}\ninclude \"knob.panda\" as k2 along +x\n"),
        ],
    );
    let (m, r) = d.build("main.panda");
    let (lo, hi) = bounds(&m, "knob");
    assert!((lo.z - 8.0).abs() < 1e-9 && ((lo.x + hi.x) / 2.0 - 10.0).abs() < 1e-9, "{lo:?} {hi:?}");
    assert!(r.contains("E0568") && r.contains("`along` does not place an included file"), "{r}");
}

/// One copy of a feature made several times: `sockets[2]`, here and from another file.
#[test]
fn one_copy_of_a_feature() {
    let tray = "design tray\npart tray {\n  body = box(100, 50, h: 10)\n  sockets = cut hole(d: 16, depth: 8) on body.top at [{x: -25}, {x: 25}]\n}\n";
    let cup = "design cup\npart cup {\n  body = cylinder(d: 15, h: 40)\n}\n";
    let main = "design desk\ninclude \"parts/tray.panda\"\ninclude \"parts/cup.panda\" on tray.sockets[2].floor\ninclude \"parts/cup.panda\" as left on tray.sockets[1].floor\n";
    let d = Dir::new("copy", &[("parts/tray.panda", tray), ("parts/cup.panda", cup), ("desk.panda", main)]);
    let (m, digest) = d.build("desk.panda");
    assert!(!digest.contains("error["), "{digest}");
    let (lo, hi) = bounds(&m, "cup");
    assert!(((lo.x + hi.x) / 2.0 - 25.0).abs() < 1e-6 && (lo.z - 2.0).abs() < 1e-6, "cup in the second socket, on its floor: {lo:?} {hi:?}");
    let (lo, hi) = bounds(&m, "left");
    assert!(((lo.x + hi.x) / 2.0 + 25.0).abs() < 1e-6, "left in the first socket: {lo:?} {hi:?}");

    // Inside one part: placing on, at and rounding one copy.
    let one = "part plate {\n  body = box(80, 40, h: 4)\n  posts = add cylinder(d: 8, h: 10) on body.top at [{x: -25}, {x: 0}, {x: 25}]\n  tall = add cylinder(d: 4, h: 6) on posts[2].top\n  bore = cut hole(d: 3, depth: 5) on posts[3].top\n  soft = fillet posts[1].top.edges 1\n}\n";
    let d = Dir::new("copy1", &[("plate.panda", one)]);
    let (m, digest) = d.build("plate.panda");
    assert!(!digest.contains("error["), "{digest}");
    assert!(digest.contains("on posts[2].top") && digest.contains("on 1 edge"), "{digest}");
    let (lo, hi) = bounds(&m, "plate");
    assert!((hi.z - 20.0).abs() < 1e-6 && (lo.z).abs() < 1e-6);

    // A copy that is not there, and indexing what is not a feature.
    let bad = "part plate {\n  body = box(80, 40, h: 4)\n  posts = add cylinder(d: 8, h: 10) on body.top at [{x: -25}, {x: 25}]\n  tall = add cylinder(d: 4, h: 6) on posts[3].top\n  low = add cylinder(d: 4, h: 6) on body[2].top\n}\n";
    let d = Dir::new("copy2", &[("plate.panda", bad)]);
    let (_, digest) = d.build("plate.panda");
    assert!(digest.contains("`posts` has 2 copies, so there is no `posts[3]`"), "{digest}");
    assert!(digest.contains("`body` has 1 copy, so there is no `body[2]`"), "{digest}");
}

/// A lid's file includes its box bare: inside the assembly it gets the assembly's box, whatever
/// the order of the lines. A box asked for with other values after the bare line built it is
/// an error, not a quiet choice by line order.
#[test]
fn bare_include_takes_the_designs_copy() {
    let boxf = "design box\nparam w = 20 in 10..60\npart box { body = box(w, w, h: 10) }\n";
    let lid = "design lid\ninclude \"box.panda\"\npart lid { plate = plate(20, 20, t: 2) on box.body.top }\n";
    let d = Dir::new(
        "bare",
        &[
            ("parts/box.panda", boxf),
            ("parts/lid.panda", lid),
            ("first.panda", "design a\ninclude \"parts/box.panda\" (w: 50)\ninclude \"parts/lid.panda\"\n"),
            ("late.panda", "design a\ninclude \"parts/lid.panda\"\ninclude \"parts/box.panda\" (w: 50)\n"),
        ],
    );
    let (m, r) = d.build("first.panda");
    assert_eq!(m.errors(), 0, "{r}");
    assert!(!r.contains("E0565") && !r.contains("W0565"), "{r}");
    let (lo, hi) = bounds(&m, "box");
    assert!((hi.x - lo.x - 50.0).abs() < 1e-6, "{r}");
    let (m, r) = d.build("late.panda");
    assert!(m.errors() > 0 && r.contains("E0565") && r.contains("put this line before"), "{r}");
}
