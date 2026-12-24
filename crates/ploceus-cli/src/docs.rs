//! `ploceus docs <topic>`: the short core reference (`syntax`) and one topic per area for the long
//! tails (sims, assembly, printing, params, freeform, features, mechanisms, codes, …), so the
//! core reference an agent reads first stays small as the language grows. The kit's
//! system.md points to each topic in one line; a test keeps both under their token budgets.

/// The topics, in the order `ploceus docs` lists them, each with what it covers.
pub const TOPICS: &[(&str, &str)] = &[
    ("syntax", "the core: parts, features, faces, placement, rules"),
    ("std", "the catalogue of bought parts (`ploceus hardware`), boards, devices"),
    ("assembly", "joints, mates (`on`, `align`, `mate`), hardware, bill of materials"),
    ("checks", "check and require lines"),
    ("sims", "loads, supports, load cases, strength checks; heat, air, water, motion"),
    ("printing", "`printer { }`, the side a part prints on, fits, mass and filament"),
    ("params", "units, params and lets, `variant`s"),
    ("freeform", "splines, revolve, loft, sweep, draft, threads, bend/twist/bulge/pinch, wrapped text, textures"),
    ("features", "directions, named points, rows from faces, laws, ribs, webs, bosses, teardrop holes"),
    ("mechanisms", "gears, springs, living hinges, flexures, nut traps, lattice cores"),
    ("edit", "changing a design by name (`ploceus edit`, the `edit` tool)"),
    ("cli", "commands and options"),
    ("codes", "every diagnostic code and what it means"),
    ("colours", "filament colours by name"),
];

/// The text of a topic (`all` or anything unknown: the quick reference).
pub fn topic(name: &str) -> String {
    match name {
        "codes" | "code" => ploceus_eval::codes::listing(),
        "sim" | "sims" | "simulation" | "simulations" | "heat" | "water" | "dynamics" | "loads" | "supports" | "strength" | "structural" => {
            format!("{LOADS}\n{}", ploceus_eval::physics::docs())
        }
        "colours" | "colors" => crate::view::colours_doc().to_string(),
        "freeform" | "loft" | "sweep" | "revolve" | "spline" | "sculpt" => FREEFORM.to_string(),
        "params" | "units" | "variant" | "variants" | "param" => PARAMS.to_string(),
        "edit" | "edits" => EDIT.to_string(),
        "assemblies" | "mates" | "joints" => crate::docs_text("assembly").to_string(),
        "topics" => listing(),
        other => crate::docs_text(other).to_string(),
    }
}

/// The topic list.
pub fn listing() -> String {
    let mut o = String::from("TOPICS (`ploceus docs <topic>`)\n");
    for (t, what) in TOPICS {
        o += &format!("  {t:<11} {what}\n");
    }
    o
}

pub const LOADS: &str = "\
LOADS, SUPPORTS AND STRENGTH (structural boundary conditions, not print supports)
  fixed bracket.plate.side(-y)                 // faces held still (several: a, b)
  load 20 N at hook.tip toward -z              // a force at a point or a face's middle
  load 2 kg on shelf.board.top                 // a weight on a face, down
  pressure 0.2 MPa on tank.cavity              // pushes on a cut's faces (or one face)
  torque 2 N*m on shaft.end around +z
  gravity                                      // the made parts' own weight
  loadcase lean { load 150 N on bracket.arm.side(+y) }   // a named case; lines outside one hold in every case
  load 5 N at clip.tip cycles: 10000 for: 1 year         // comes and goes (fatigue), stays on (creep)

  check deflection(bracket, at: bracket.lip.top) <= 1 mm
  check stress(bracket) <= bracket.material.yield / 2
  check safety_factor(bracket, case: lean) >= 2
  also buckling, fatigue(p, cycles: N), creep(p, for: 1 year), snap_strain(p.hook),
  hinge_strain(p.f, angle: …), pullout(p.screws), strip_torque, bearing(p.holes, load: …, toward: …)
  `ploceus docs sims`: shaking (natural_frequency), strength when hot (heat_safety), bending far and
  rubber (flex), parts screwed or glued together (assembly_safety), what can go (spare_material)
  `fine: true` on a check (or `ploceus build --sim fine`) runs fine FEA: up to 20 s per part and
  case, each run named on stderr. A load `at` a point is spread over a patch about one element
  across (the note gives it): the stress right under it is that patch's; `on` a face is exact.

  Every build answers with a `structural:` note per loaded, held part and case: deflection, peak
  stress, safety factor, and the tier that answered (a beam, a flat part of one thickness with
  any outline loaded across or in its plane, or a vessel model in ms; FEA, cached and within ~2 s, when the part is not a clean
  case or the answer is within 30% of its limit), its assumptions and what it did not run. A
  check FEA cannot finish in the build's time is skipped, saying why and giving the line with
  `fine: true`; keep the check (it runs again every build) rather than deleting it.
";

pub const FREEFORM: &str = "\
FREEFORM (more: the ploceus-freeform and ploceus-sculpt skills)
  polygon([x,y], [x,y], spline([x,y], [x,y]), h: 10)              // square brackets; a smooth run
  revolve(polygon([0,0],[r,0],spline([r1,z1],[r2,z2]),[r3,z3],[0,z3]))  // flat into the axis r=0
  sweep(circle(d:12)|rect(w,h,r:2), along: path([x,y,z],...,r:18))  // also helix(d:, pitch:, turns:)
  loft(rect(40,24,r:6), circle(d:20), h: 30)                      // or at: [0, 10, 48] per outline
  loft(circle(d:20), rect(12,12), along: path(...))               // along a spine
  loft(circle(d:30), rect(20,20,r:4), h: 60, rail: path(..., smooth: true))   // shaped by a rail
  boss = add box(20, 15, h: 12) on base.top draft 3               // sides lean in (cuts: toward the floor)
  stud = add thread(M8, l: 20) on base.top                        // cosmetic; real: true for a printed thread
  screw = add thread(d: 12, pitch: 1.75, l: 40, real: true, mates: base.nut) on head.top   // turned to mesh with it
  curl = bend(90 deg, toward: +z, r: 5, at: 30) | twist(45 deg, along: +z) | bulge(4) | pinch(3, from:, to:)
                                                                  // own line, no verb: the whole part
  cut text(\"HI\", size: 8, depth: 0.6) on mug.side at {angle: 0, z: 40}   // wrapped round a curved face
  cut knurl(pitch: 1.6, depth: 0.5) | cut dimples(d: 3, depth: 0.5) | add bumps(d: 2, h: 0.6) on <face>
  eyes = add sphere(d: 8) on body.side(2) at {angle: -20, z: 45}  // features on a revolved spline's side
  neck_in = blend head to neck 4                                  // where two features meet: G2 unless `continuity: G1`
  soft = fillet body.top.edges 3 continuity: G2                   // a curvature-continuous round
";

pub const PARAMS: &str = "\
PARAMS, UNITS AND VARIANTS (more: the ploceus-params skill)
  param wall = 2.4 in 1.6..5 @user \"note\"      // adjustable, with its allowed range and source
  let outer = size(40 + 2*wall, 30)               // worked out
  Units: mm cm m inch, deg rad, mm2 cm2 mm3 cm3 ml, g kg, N kN, Pa kPa MPa GPa, N*mm N*m,
         s min h day year, degC K, W, rpm, g/cm3, m/s2. A bare number takes the unit its use expects.
  material(PETG).yield, box.material.softening    // material properties as values
  variant small { width: 40, wall: 1.6 }          // the design with those params changed:
                                                  // built and checked with it every build
  printer { nozzle: 0.4 mm, layer: 0.2 mm, bed: size(256, 256, 256), material: PETG }   // `ploceus docs printing`
";

pub const EDIT: &str = "\
EDITING BY NAME (`ploceus edit <file> <op> <target> [text]`, or the MCP `edit` tool)
  ops: replace, insert-after, insert-before, append, delete, rename, set
  targets: box.cavity (a feature; its bare name when one part has it), wall (a param, let, part,
           component, sketch, loadcase or variant), printer, assembly, assembly.lid (its line),
           check:min_wall (a check by its words, or check:2), hardware:, load:, line:12
  ploceus edit design.weave set wall 2.4
  ploceus edit design.weave set box.cavity.depth 16          // a feature's named argument
  ploceus edit design.weave replace box.cavity \"cut pocket(inset: wall, depth: 16, r: 2) on body.top\"
  ploceus edit design.weave insert-after box.cavity \"ribs = add rib() between cavity.floor and cavity.side(-y)\"
  ploceus edit design.weave append lid \"edge = chamfer plate.top.edges 0.5\"
  ploceus edit design.weave rename box.cavity pocket          // every reference follows
  ploceus edit design.weave delete box.vent --then set wall 2 // several, in order, all or none
  Comments and layout elsewhere stay as written. Refused, with the file unchanged: text that does
  not parse, a rename to a taken name, a delete of something still used (it names the users), a
  name not there (with a did-you-mean). After an edit the design is built and the digest shown.
";

#[cfg(test)]
mod tests {
    use super::*;

    /// About four characters a token.
    fn tokens(s: &str) -> usize {
        s.chars().count().div_ceil(4)
    }

    fn kit() -> String {
        std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../agent-eval/kit/system.md")).unwrap()
    }

    /// The core reference in the kit: the example and the rules.
    fn core(kit: &str) -> String {
        let a = kit.find("# The language in one example").expect("system.md has the example");
        let b = kit[a..].find("\n# Skills").map_or(kit.len(), |i| a + i);
        kit[a..b].to_string()
    }

    /// The core references stay under ~4k tokens however the language grows: the long tails go
    /// to topics.
    #[test]
    fn core_references_stay_under_budget() {
        const BUDGET: usize = 4000;
        let k = kit();
        let c = core(&k);
        assert!(tokens(&c) <= BUDGET, "system.md's language reference is {} tokens, over {BUDGET}: move long tails into a `ploceus docs` topic and leave a one-line pointer", tokens(&c));
        for t in ["syntax", "all"] {
            let d = topic(t);
            assert!(tokens(&d) <= BUDGET, "`ploceus docs {t}` is {} tokens, over {BUDGET}", tokens(&d));
        }
        // And the whole system prompt does not run away either.
        assert!(tokens(&k) <= 9000, "system.md is {} tokens", tokens(&k));
    }

    /// Each recent area is reachable from the core reference: a word of it there, a pointer to
    /// its topic, and the topic itself teaching that word.
    #[test]
    fn every_area_is_one_pointer_away() {
        let c = core(&kit());
        let syntax = topic("syntax");
        let areas: &[(&str, &str)] = &[
            ("load", "sims"),
            ("fixed", "sims"),
            ("loadcase", "sims"),
            ("temperature", "sims"),
            ("printer", "printing"),
            ("print:", "printing"),
            ("variant", "params"),
            ("mate", "assembly"),
            ("hinge", "assembly"),
            ("loft", "freeform"),
            ("bend", "freeform"),
            ("rib", "features"),
            ("gear", "mechanisms"),
            ("code", "codes"),
        ];
        for (word, t) in areas {
            assert!(c.contains(word), "system.md's core reference never mentions `{word}`");
            assert!(c.contains(&format!("`{t}`")) || c.contains(&format!("ploceus docs {t}")), "system.md's core reference has no pointer to `ploceus docs {t}` (for `{word}`)");
            assert!(syntax.contains(&format!("ploceus docs {t}")) || syntax.contains(&format!("`{t}`")) || *t == "codes", "`ploceus docs syntax` has no pointer to `{t}`");
            let doc = topic(t);
            assert!(doc.contains(word), "`ploceus docs {t}` does not teach `{word}`");
            assert_ne!(doc, topic("all"), "`ploceus docs {t}` is not a topic");
        }
        for (t, _) in TOPICS {
            assert_ne!(topic(t), topic("all"), "listed topic `{t}` falls back to the quick reference");
        }
    }
}
