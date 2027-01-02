//! `ploceus docs <topic>`: the short core reference (`syntax`) and one topic per area for the long
//! tails (sims, assembly, printing, params, freeform, features, mechanisms, codes, …), so the
//! core reference an agent reads first stays small as the language grows. The kit's
//! system.md points to each topic in one line; a test keeps both under their token budgets.

/// The topics, in the order `ploceus docs` lists them, each with what it covers.
pub const TOPICS: &[(&str, &str)] = &[
    ("syntax", "the core: parts, features, faces, placement, rules"),
    ("std", "the catalogue of bought parts (`ploceus hardware`), boards, devices"),
    ("assembly", "joints (`motion`), mates (`on`, `align`, `mate`), the steps to put it together (`assembly`), glue, hardware, bill of materials"),
    ("import", "a design from another CAD program: what its files leave out, and filling that in"),
    ("checks", "check and require lines"),
    ("sims", "loads, supports, load cases, strength checks; heat, air, water, motion"),
    ("materials", "every material by name, giving your own, how a part is made (`made: machined`)"),
    ("sheet", "folded trays and brackets, laser-cut and router-cut parts, hole patterns, flat patterns"),
    ("tolerances", "how exact: fits (`H7`), limits, `datum`s, shape and position, surface `finish`, the drawing"),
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

/// `ploceus docs [topic] [words]`: the topic, or of it only what has all of those words.
pub fn ask(args: &[String]) -> Result<String, String> {
    let topics = TOPICS.iter().map(|t| t.0).collect::<Vec<_>>().join(", ");
    if let Some(bad) = args.iter().find(|a| a.starts_with("--")) {
        return Err(format!("`ploceus docs` has no option {bad}: it is `ploceus docs <topic> [words]`, the topics being {topics}\n"));
    }
    let Some(name) = args.first() else { return Ok(topic("all")) };
    let words: Vec<String> = args[1..].iter().flat_map(|a| a.split_whitespace()).map(str::to_lowercase).collect();
    // The full guides, where they are at hand: `shapes`, `outlines`, `ploceus-sims`.
    let guide = guide(name);
    let known = TOPICS.iter().any(|t| t.0 == name);
    if let (Some(text), false) = (&guide, known) {
        if words.is_empty() {
            let heads: Vec<&str> = text.lines().filter(|l| l.starts_with("## ") || l.starts_with("# ")).map(|l| l.trim_start_matches('#').trim()).collect();
            let sections = if heads.is_empty() { String::new() } else { format!(". Its sections: {}", heads.join("; ")) };
            return Ok(format!("`{name}` is a guide of {} lines, at $PLOCEUS_DOCS/ploceus-{name}/SKILL.md: read it there, or `ploceus docs {name} <words>` for the lines that have them{sections}\n", text.lines().count()));
        }
        let found = lines(text, &words);
        if !found.is_empty() {
            return Ok(found);
        }
    }
    if guide.is_none() && name != "all" && !TOPICS.iter().any(|t| t.0 == name) && topic(name) == topic("all") {
        // (Most likely it is a word of one.)
        let of = having(&[name.to_lowercase()]);
        let hint = if of.is_empty() { String::new() } else { format!("; it is found in {}", of.iter().take(5).map(|t| format!("`ploceus docs {t} {name}`")).collect::<Vec<_>>().join(", ")) };
        let mut long: Vec<String> = guides().into_iter().filter(|g| !TOPICS.iter().any(|t| t.0 == g)).collect();
        long.sort();
        let long = if long.is_empty() { String::new() } else { format!("; and the full guides: {}", long.join(", ")) };
        return Err(format!("no topic `{name}`{hint}. The topics: {topics}{long}\n"));
    }
    if words.is_empty() {
        return Ok(topic(name));
    }
    let mut found = if known || name == "all" { lines(&topic(name), &words) } else { String::new() };
    if found.is_empty() && known {
        found = guide.map_or(String::new(), |g| lines(&g, &words));
    }
    if found.is_empty() {
        let of = having(&words);
        // (What the first of them says, with it: one question less to ask.)
        if let Some(first) = of.iter().find(|t| !matches!(t.as_str(), "codes" | "errors"))
            && let Ok(text) = ask(&[vec![first.clone()], words.clone()].concat())
        {
            // (A long answer by its start, up to the end of a line.)
            let text = if text.len() < 1500 {
                text
            } else {
                let end = text.match_indices('\n').map(|x| x.0).take_while(|&i| i < 1500).last().unwrap_or(0);
                format!("{}\n… (the rest: `ploceus docs {first} {}`)\n", &text[..end], words.join(" "))
            };
            let rest: Vec<String> = of.iter().filter(|t| *t != first).take(7).map(|t| format!("`ploceus docs {t} {}`", words.join(" "))).collect();
            let rest = if rest.is_empty() { String::new() } else { format!("; also in {}", rest.join(", ")) };
            return Ok(format!("`{name}` has no line with `{}`. From `{first}`{rest}:\n{text}", words.join(" ")));
        }
        // (All of them in one entry is nowhere: each by itself, where it is.)
        if of.is_empty() && words.len() > 1 {
            let each: Vec<String> = words.iter().filter(|w| w.chars().count() > 2).map(|w| match having(std::slice::from_ref(w)) {
                v if v.is_empty() => format!("  {w}: nowhere"),
                v => format!("  {w}: {}", v.iter().take(4).map(|t| format!("`ploceus docs {t} {w}`")).collect::<Vec<_>>().join(", ")),
            }).collect();
            return Err(format!("no entry has all of `{}` together. Each by itself:\n{}\n", words.join(" "), each.join("\n")));
        }
        let hint = if of.is_empty() { "no other topic has".to_string() } else { format!("found in {}", of.iter().take(5).map(|t| format!("`ploceus docs {t} {}`", words.join(" "))).collect::<Vec<_>>().join(", ")) };
        return Err(format!("`{name}` has no line with `{}`: {hint}\n", words.join(" ")));
    }
    Ok(found)
}

/// The topics with these words in one entry, those with the most such lines first.
fn having(words: &[String]) -> Vec<String> {
    let much = |text: &str| lines(text, words).lines().count();
    let mut all: Vec<(String, usize)> = TOPICS.iter().filter(|t| t.0 != "cli").map(|t| (t.0.to_string(), much(&topic(t.0)))).collect();
    for g in guides() {
        let n = guide(&g).map_or(0, |t| much(&t));
        match all.iter_mut().find(|x| x.0 == g) {
            // (`docs assembly` is the short one: the guide answers only where that has nothing.)
            Some(x) if x.1 > 0 => {}
            Some(x) => x.1 = n,
            None => all.push((g, n)),
        }
    }
    all.retain(|x| x.1 > 0);
    // (`soft` is a word of its own there, or the start of a name as `flex` of `flex_strain`; not the
    // front of `softens`.)
    let whole = |t: &str| {
        let has = |text: String| {
            let text = text.to_lowercase();
            words.iter().all(|w| text.match_indices(w.as_str()).any(|(i, _)| {
                let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
                edge(text[..i].chars().next_back()) && edge(text[i + w.len()..].chars().next())
            }))
        };
        has(topic(t)) || guide(t).is_some_and(has)
    };
    all.sort_by_cached_key(|a| (!whole(&a.0), std::cmp::Reverse(a.1), a.0.clone()));
    all.into_iter().map(|x| x.0).collect()
}

/// The folder of the full guides an agent is given (`$PLOCEUS_DOCS/ploceus-<name>/SKILL.md`).
fn guides() -> Vec<String> {
    let Some(dir) = std::env::var_os("PLOCEUS_DOCS").and_then(|d| std::fs::read_dir(d).ok()) else { return Vec::new() };
    dir.flatten().filter_map(|e| e.file_name().to_str()?.strip_prefix("ploceus-").map(str::to_string)).collect()
}

/// One of them, with or without its `ploceus-`.
fn guide(name: &str) -> Option<String> {
    let name = name.strip_prefix("ploceus-").unwrap_or(name);
    // (A name, not a way out of the folder.)
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return None;
    }
    std::fs::read_to_string(std::path::Path::new(&std::env::var_os("PLOCEUS_DOCS")?).join(format!("ploceus-{name}")).join("SKILL.md")).ok()
        // (Its front matter is for a program that picks guides.)
        .map(|t| t.strip_prefix("---\n").and_then(|r| r.split_once("\n---\n")).map_or(t.clone(), |(_, body)| body.to_string()))
}

/// Whether some word of the text begins so (`arc` is in `arcs`, not in `search`).
fn begins(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(i, _)| !word.starts_with(char::is_alphanumeric) || !text[..i].ends_with(char::is_alphanumeric))
}

/// The entries of a text (a line, with those under it that are further in) that have all the words,
/// each under the heading it stands under: a title, the first row of a table.
fn lines(text: &str, words: &[String]) -> String {
    const MOST: usize = 6000;
    let all: Vec<&str> = text.lines().collect();
    let deep = |l: &str| l.len() - l.trim_start().len();
    // `# …`, `THE TABLE (…)`: a section's.
    let top = |l: &str| l.starts_with('#') || l.split([' ', '(']).next().is_some_and(|w| w.len() > 1 && w.chars().all(|c| c.is_ascii_uppercase()));
    let title = |i: usize| {
        let l = all[i];
        top(l) || l.starts_with('|') && !all[..i].last().is_some_and(|p| p.starts_with('|')) || deep(l) == 0 && all.get(i + 1).is_some_and(|n| deep(n) > 0) && !l.starts_with(['|', '-', '`'])
    };
    let (mut o, mut heads, mut told): (String, Vec<usize>, Vec<usize>) = (String::new(), Vec::new(), Vec::new());
    let mut left = 0;
    let mut i = 0;
    while i < all.len() {
        if all[i].trim().is_empty() {
            i += 1;
            continue;
        }
        if title(i) {
            // (A table's heading, or a group's, stands under its section's.)
            heads.retain(|&h| !top(all[i]) && top(all[h]));
            heads.push(i);
            i += 1;
            continue;
        }
        let mut end = i + 1;
        while end < all.len() && !all[end].trim().is_empty() && deep(all[end]) > deep(all[i]) {
            end += 1;
        }
        // (A line that leads to an example has it with it.)
        if all[end - 1].trim_end().ends_with(':')
            && let Some(open) = (end..all.len()).find(|&k| !all[k].trim().is_empty()).filter(|&k| all[k].trim_start().starts_with("```"))
            && let Some(shut) = (open + 1..all.len()).find(|&k| all[k].trim_start().starts_with("```"))
        {
            end = shut + 1;
        }
        if !all[i].starts_with('|') {
            heads.retain(|&h| !all[h].starts_with('|'));
        }
        let entry = all[i..end].join("\n");
        let has = entry.to_lowercase();
        if words.iter().all(|w| begins(&has, w)) {
            if o.len() > MOST {
                left += 1;
            } else {
                for &h in heads.iter().filter(|h| !told.contains(h)) {
                    o += &format!("{}\n", all[h]);
                }
                told = heads.clone();
                o += &format!("{entry}\n");
            }
        }
        i = end;
    }
    if left > 0 {
        o += &format!("({left} more: add a word)\n");
    }
    // Words that only a heading has: what stands under it.
    if o.is_empty() {
        for i in (0..all.len()).filter(|&i| title(i) && words.iter().all(|w| begins(&all[i].to_lowercase(), w))) {
            let end = (i + 1..all.len()).find(|&k| if top(all[i]) { top(all[k]) } else { title(k) || deep(all[k]) == 0 }).unwrap_or(all.len());
            if o.len() < MOST {
                o += &format!("{}\n", all[i..end].join("\n").trim_end());
            }
        }
        if o.len() > MOST {
            let cut = o[..MOST.min(o.len())].rfind('\n').unwrap_or(0);
            o.truncate(cut);
            o += "\n(more: read the section)\n";
        }
    }
    o
}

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
        "materials" | "material" | "making" | "machining" | "machined" | "moulding" | "casting" | "metal" => materials(),
        "sheet" | "bending" | "folded" | "laser" | "router" | "dogbone" | "dxf" => skill(include_str!("../../../agent-eval/kit/skills/ploceus-sheet/SKILL.md")).to_string(),
        "tolerances" | "tolerance" | "datum" | "datums" | "finish" | "fit" | "drawing" | "drawings" => tolerances().to_string(),
        "edit" | "edits" => EDIT.to_string(),
        "assemblies" | "mates" | "joints" => crate::docs_text("assembly").to_string(),
        "import" | "imports" | "step" | "iges" | "stl" | "3mf" | "cad" => skill(include_str!("../../../agent-eval/kit/skills/ploceus-import/SKILL.md")).to_string(),
        "topics" => listing(),
        other => crate::docs_text(other).to_string(),
    }
}

/// The skill the agent loads is the topic too: one text to keep right.
fn tolerances() -> &'static str {
    skill(include_str!("../../../agent-eval/kit/skills/ploceus-drawings/SKILL.md"))
}

/// A skill's text without its header.
fn skill(all: &'static str) -> &'static str {
    all.splitn(3, "---\n").nth(2).unwrap_or(all).trim_start()
}

/// The materials there are, and how to say one.
fn materials() -> String {
    use ploceus_eval::material::{Class, Made, Material, all};
    let mut o = String::from(MATERIALS);
    o += "THE TABLE (yield in MPa, stiffness in GPa, weight in g/cm3, the warmest it is used)\n";
    let row = |m: &Material| {
        let n = |x: f64| format!("{:.*}", if x < 10.0 { 1 } else { 0 }, x);
        // (Wood along its grain, as it is sold.)
        let (e, y) = if m.grain == ploceus_eval::material::Grain::Along { (m.e_z, m.tensile_z) } else { (m.e_xy, m.yield_xy) };
        format!("  {:<18} {:<32} {:>5} MPa {:>6} GPa {:>5} {:>4.0} C\n", m.word(), m.name, n(y), if e < 100.0 { format!("{:.3}", e / 1000.0) } else { n(e / 1000.0) }, format!("{:.2}", m.density), m.warm.1)
    };
    for c in Class::ALL {
        let of: Vec<_> = all().filter(|m| m.class == c && m.made != Made::Printed).collect();
        if !of.is_empty() {
            o += &format!("{}{}\n", c.title(), if c == Class::Rubber { " (MPa: stretched by a third)" } else { "" });
            of.iter().for_each(|m| o += &row(m));
        }
    }
    o += "Printed, along the layers; pulled apart across them it breaks at\n";
    all().filter(|m| m.made == Made::Printed).for_each(|m| o += &format!("{}  {:.0} MPa\n", row(m).trim_end(), m.tensile_z));
    // (Any other plastic of the table, printed: `Material::layered`.)
    if let Some(m) = all().find(|m| m.name == "Polycarbonate") {
        let p = m.layered();
        o += &format!("  Another plastic, printed, holds {:.0}% of its figure above along the layers and {:.0}% across: polycarbonate {:.0} and {:.0} MPa.\n", 100.0 * p.yield_xy / m.yield_xy, 100.0 * p.tensile_z / m.tensile_xy, p.yield_xy, p.tensile_z);
    }
    o
}

pub const MATERIALS: &str = "\
MATERIALS
  part arm material al6061 { … }          // weight, strength, heat and making all follow it
  material my_alloy from al6061 { yield: 310 MPa }        // your own, from one of the table
  material ash { kind: wood, density: 0.67 g/cm3, E: 12 GPa, E_across: 1.2 GPa,
                 strength: 103 MPa, strength_across: 6.5 MPa }                     // or from nothing
  It takes density, E, yield, strength, fatigue, shear, poisson, elongation, softening, service,
  expansion, conductivity, specific_heat, friction, bend, k_factor, E_across, strength_across,
  kind, made, from.
  Give what you have a source for; a check that needs more says what is missing.
  part shelf material oak grain: x { … }  // wood is strong along its grain, weak across: say which way
  arm.material.yield, material(al6061).E  // as values in checks
  Every part has one: its own, or the printer's (`printer { material: PETG }`), else E0622. Only
  a `bought`, `reference` or `fixed` part may leave it out.
  A sheet stuck on (felt, foam, cork, rubber) is a part of its own, `part liner bought soft { … }`: the
  face's outline as thick as the sheet, or a `stroke` of that `w:` where it goes round. Its `soft`
  lets what lies in it press in. Leave its thickness out of the room, and give its flat size in the reply.
  Food and drink: printed layers hold dirt whatever the plastic is. PETG and PP are the usual ones,
  PLA goes soft in hot water (60 C), stainless 304 and 316 and silicone are sold as food safe; that
  the spool or the sheet is, only its maker can say. Tell the user, and suggest a coating or a liner.
  include \"arm.step\" material al6061      // for each part of a file that names none (or `bought`)
HOW A PART IS MADE
  part arm material al6061 made: machined { … }
  machined   cutters reach every face, inside corners rounded, holes a drill makes, walls that stand
  sheet      one thickness, bends no tighter than the metal takes, holes clear of the bends
  cut        flat sheet, cut straight through: holes and strips wide enough
  moulded    draft, even walls, nothing caught in the mould (cast: the same for metal)
  printed    layers, supports, the bed: `ploceus docs printing`
  Without `made:` it is made the material's usual way, and what would be in the way is only a note;
  with it, a warning (W0760 to W0772, each with its fix). Infill, layers and supports are for
  printed parts only.
  check makeable(arm, lid)                // nothing in the way of making them so
  check setups(arm) <= 2                  // how many ways up a machine has to hold it
FLAT PATTERNS
  A `sheet` or `cut` part is also laid flat, read off the finished shape: its outline, what is cut
  through, and a line where it bends. `ploceus build x.weave --dxf dir` writes one per part, mm,
  layers CUT, BEND_UP, BEND_DOWN; `ploceus drawing` adds a sheet with a table of the bends.
  Folded trays, brackets and router corners: `ploceus docs sheet`.
  What is not cut through (a thread, a countersink) is named as left for after cutting.
  check flat_length(arm) <= 300 mm        // the longer side of the blank; flat_width the shorter
  tolerance arm.bore H7                   // how exact it has to be: `ploceus docs tolerances`
  A bend uses up 90 deg x (r + k_factor x t); a shop that measured its own gives `k_factor: 0.42`.
";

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
  loadcase lean { load 150 N on bracket.arm.side(+y) toward -y }   // a named case; lines outside one hold in every case
  load 5 N at clip.tip toward -z cycles: 10000 for: 1 year   // comes and goes (fatigue), stays on (creep)

  check deflection(bracket, at: bracket.lip.top) <= 1 mm
  check stress(bracket) <= bracket.material.yield / 2
  check safety_factor(bracket, case: lean) >= 2
  also buckling, fatigue(p, cycles: N), creep(p, for: 1 year), snap_strain(p.hook),
  hinge_strain(p.f, angle: …), pullout(p.screws), strip_torque, bearing(p.holes, load: …, toward: …)
  `ploceus docs sims`: shaking (natural_frequency, shake_safety), strength when hot (heat_safety),
  bending far and rubber (flex), parts screwed or glued together (assembly_safety), welds (weld_safety), what can go (spare_material)
  A load `at` a point is spread over a small patch (the note gives it): the stress right under it is
  that patch's; `on` a face is exact.

WHEN THEY ARE SOLVED
  `ploceus build` solves nothing: such a check is `wait` until it is run, and keeps its answer for as
  long as the parts, loads and supports it is about stay the same.
  ploceus test x.weave                    // runs what is not answered yet: once, before you are done
  ploceus test x.weave safety_factor      // only these: a check's name, a part, or both
  ploceus test x.weave arm --again        // solves it anew
  One check on its own is solved as it is among all of them, and tells the loads and supports it was
  solved with: read them before you trust it. Each is solved finer and finer until the
  answer no longer moves, for as long as that takes. `not proven` is no pass: it keeps the limit by
  less than the answer may be off by, so give it more room. Airflow, air_rise, fatigue,
  weld_fatigue, creep, wear and survives_drop are estimates (`est.`): they can fail, never pass, so tell what they say. A clean beam, plate or vessel also gets a
  hand formula to compare with, in the `structural:` note of every build.
";

pub const FREEFORM: &str = "\
FREEFORM (more: the ploceus-freeform and ploceus-sculpt skills)
  polygon([x,y], [x,y], spline([x,y], [x,y]), h: 10)              // square brackets; a smooth run
  revolve(polygon([0,0],[r,0],spline([r1,z1],[r2,z2]),[r3,z3],[0,z3]))  // flat into the axis r=0
  revolve(circle(d: 10) at [30, 0], angle: 180, start: -90)       // half a ring of 10 mm bar, 30 mm radius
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
  Units: mm cm m inch ft, deg rad, mm2 cm2 mm3 cm3 ml, g kg lb oz, N kN lbf, Pa kPa MPa GPa psi ksi,
         N*mm N*m, s min h day year, degC degF K, W, rpm, g/cm3, m/s2. A bare number takes the unit its use expects.
  material(PETG).yield, box.material.softening    // material properties as values
  variant small { width: 40, wall: 1.6 }          // the design with those params changed:
                                                  // built and checked with it every build,
                                                  // and solved with it by `ploceus test`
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

    /// The designs the tolerance text shows build as they stand, with nothing to warn of.
    #[test]
    fn the_tolerance_examples_build_clean() {
        let doc = topic("tolerances");
        assert!(doc.starts_with("# How exact"), "{}", &doc[..60]);
        let shown: Vec<&str> = doc.split("```weave\n").skip(1).map(|x| x.split("```").next().unwrap()).collect();
        assert_eq!(shown.len(), 2);
        for src in shown {
            let m = ploceus_eval::evaluate(src);
            let bad: Vec<_> = m.diags.iter().filter(|d| d.code.starts_with(['E', 'W'])).collect();
            assert!(bad.is_empty() && m.precise.len() > 7 && m.checks.iter().all(|c| c.pass == Some(true)), "{bad:?}");
        }
        // Every kind of tolerance there is, is in it.
        for k in ploceus_eval::precision::Kind::ALL {
            assert!(doc.contains(&format!("`{}", k.word())), "{} is not taught", k.word());
        }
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
            ("weld", "sims"),
            ("glue", "assembly"),
            ("temperature", "sims"),
            ("printer", "printing"),
            ("print:", "printing"),
            ("made:", "materials"),
            ("tolerance", "tolerances"),
            ("datum", "tolerances"),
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
